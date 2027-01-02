//! Covers fetched off the UI thread and kept in a folder, as `artCache` in
//! `artwork.go` loads them: asked for at the size they show, with the headers
//! a plugin's requestHeaders give for its hosts, and kept so the same cover
//! is not fetched again.

use gpui_kit::{App, Image, ImageFormat, ImageSource};
use jiyin_core::Source;
use std::collections::{HashMap, HashSet};
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, OnceLock, RwLock};
use std::time::Duration;

/// The size a cover whose URL says where its size goes is asked for at where
/// nothing asks for one: the most the app shows one at, as `placeholderSize`
/// in `fetch.go` is 600.
pub const PLACEHOLDER_SIZE: u32 = 600;

/// The most a cover may take, as `maxFetch` in `fetch.go` is 64 MB.
const MAX_FETCH: u64 = 64 << 20;

/// The most room the kept covers may take, after which the oldest go, keeping
/// the cache bounded as `artLimit` in `artwork.go` keeps the covers in memory.
const MAX_CACHE: u64 = 64 << 20;

/// How many decoded cover textures GPUI may keep loaded around the visible
/// ones. GPUI's asset cache keeps every image it ever loaded until it is
/// explicitly removed, so without this a long session accumulates hundreds of
/// decoded covers in RAM and GPU memory even though only a screenful shows.
const LIVE_BUDGET: u64 = 16 << 20;
const LIVE_LIMIT: usize = 96;

/// A cover currently (or recently) drawn, and how large its decoded texture
/// is, for dropping the ones that scrolled away.
struct LiveCover {
    seen: std::time::Instant,
    bytes: u64,
}

/// The share, in percent, of its shown size a cover is asked for at. One
/// hundred keeps the sizes the layout asks for; lower values fetch and decode
/// smaller pictures, saving network, GPU memory and decode time on the UI.
static COVER_SCALE: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(100);

/// Sets the cover quality percentage, clamped to a sensible range, and makes
/// covers already asked for at another size come in at the new one. Returns
/// the image files that were on screen so the caller can drop their decoded
/// assets from GPUI, freeing the old size's textures at once.
pub(crate) fn set_scale(percent: u32) -> Vec<PathBuf> {
    let percent = crate::settings::clamp_cover_scale(percent);
    let old = COVER_SCALE.swap(percent, Ordering::AcqRel);
    if old == percent {
        return Vec::new();
    }
    let mut stale = Vec::new();
    if let Some(art) = ART.get() {
        if let Ok(mut failed) = art.failed.lock() {
            failed.clear();
        }
        if let Ok(mut fetching) = art.fetching.lock() {
            fetching.clear();
        }
        if let Ok(mut live) = art.live.lock() {
            stale.extend(live.drain().map(|(path, _)| path));
        }
        if let Ok(mut colors) = art.color.lock() {
            colors.clear();
        }
        art.generation.fetch_add(1, Ordering::Release);
        // The old resolution's files are dead weight now; make room for the
        // new ones and keep the folder small when the listener switches size.
        prune(&art.dir, 32 << 20);
    }
    stale
}

/// Drops the decoded assets of covers that scrolled out of the rendered
/// window, keeping the visible ones and a modest budget of recent ones.
pub(crate) fn evict_stale(cx: &mut App) -> usize {
    let Some(art) = ART.get() else {
        return 0;
    };
    let mut stale: Vec<PathBuf> = Vec::new();
    if let Ok(mut live) = art.live.lock() {
        let now = std::time::Instant::now();
        let mut entries: Vec<(PathBuf, std::time::Instant, u64)> = live
            .iter()
            .map(|(path, entry)| (path.clone(), entry.seen, entry.bytes))
            .collect();
        entries.sort_by(|a, b| b.1.cmp(&a.1));
        let mut kept_bytes = 0u64;
        let mut kept = 0usize;
        for (path, seen, bytes) in entries {
            let recent = now.saturating_duration_since(seen) < Duration::from_secs(2);
            if recent || (kept < LIVE_LIMIT && kept_bytes + bytes <= LIVE_BUDGET) {
                kept += 1;
                kept_bytes += bytes;
            } else {
                live.remove(&path);
                stale.push(path);
            }
        }
    }
    let removed = stale.len();
    for path in stale {
        ImageSource::from(path.as_path()).remove_asset(cx);
    }
    removed
}

/// Drops every decoded cover asset, as when the window is minimized: the
/// player keeps running but no UI texture stays in memory. They come back
/// from the disk cache when the window shows again.
pub(crate) fn drop_all_assets(cx: &mut App) {
    let Some(art) = ART.get() else {
        return;
    };
    let stale: Vec<PathBuf> = art
        .live
        .lock()
        .map(|mut live| live.drain().map(|(path, _)| path).collect())
        .unwrap_or_default();
    for path in stale {
        ImageSource::from(path.as_path()).remove_asset(cx);
    }
    cx.refresh_windows();
}

/// The cover quality percentage in force.
pub(crate) fn scale() -> u32 {
    COVER_SCALE.load(Ordering::Acquire)
}

/// The pixel size to ask a cover shown `size` across for, after the
/// listener's quality percentage is applied.
fn scaled_size(size: u32) -> u32 {
    let base = if size == 0 { PLACEHOLDER_SIZE } else { size };
    let scaled = (base as f32 * scale() as f32 / 100.0).round() as u32;
    scaled.clamp(24, 2048)
}

/// The URL to fetch the picture at `url` with to show it `size` pixels
/// across, as `SizedImage` in `fetch.go` does: its `{size}` placeholder,
/// as a source gives it or escaped, filled in, else the URL itself.
pub(crate) fn sized_url(url: &str, size: u32) -> String {
    sized_url_direct(url, scaled_size(size))
}

/// 与 `sized_url` 相同，但直接按给定的像素尺寸填充，不再套用全局封面质量百分比。
pub(crate) fn sized_url_direct(url: &str, size: u32) -> String {
    let size = size.clamp(24, 4096);
    if !url.contains("size") {
        // NetEase's picture CDN accepts `?param=WxH` on any image and
        // returns that size directly. Asking for it avoids downloading and
        // decoding multi-thousand-pixel originals just to draw them small.
        if let Ok(mut parsed) = url::Url::parse(url) {
            if parsed
                .host_str()
                .is_some_and(|host| host.ends_with(".music.126.net"))
                && !parsed.query_pairs().any(|(key, _)| key == "param")
            {
                parsed
                    .query_pairs_mut()
                    .append_pair("param", &format!("{size}y{size}"));
                return parsed.to_string();
            }
        }
        return url.to_string();
    }
    let bytes = url.as_bytes();
    let mut out = String::with_capacity(url.len());
    let mut copied = 0;
    let mut index = 0;
    while index < bytes.len() {
        let length = placeholder_at(&bytes[index..]);
        if let Some(length) = length {
            out.push_str(&url[copied..index]);
            out.push_str(&size.to_string());
            index += length;
            copied = index;
        } else {
            index += 1;
        }
    }
    out.push_str(&url[copied..]);
    out
}

/// How long the `{size}` or `%7Bsize%7D` placeholder starting `bytes` is, if
/// one does.
fn placeholder_at(bytes: &[u8]) -> Option<usize> {
    const BRACED: &[u8] = b"{size}";
    const ESCAPED: &[u8] = b"%7bsize%7d";
    let matches = |pattern: &[u8]| {
        bytes.len() >= pattern.len()
            && bytes[..pattern.len()]
                .iter()
                .zip(pattern)
                .all(|(a, b)| a.eq_ignore_ascii_case(b))
    };
    if matches(BRACED) {
        Some(BRACED.len())
    } else if matches(ESCAPED) {
        Some(ESCAPED.len())
    } else {
        None
    }
}

/// Where covers are kept, which URLs are on their way or have failed, and a
/// count that moves whenever one lands, for the UI to draw again.
struct Art {
    dir: PathBuf,
    fetching: Mutex<HashSet<String>>,
    /// When a cover last failed, so it can be tried again after a while
    /// instead of staying a gray note for the rest of the run; `None` means
    /// it failed for good (a 4xx answer), which retrying won't change.
    failed: Mutex<HashMap<String, Option<std::time::Instant>>>,
    live: Mutex<HashMap<PathBuf, LiveCover>>,
    /// Covers the UI asked for while they are still missing. Workers skip
    /// queued jobs whose request is stale (the user already scrolled past), so
    /// a long scroll never leaves a backlog of off-screen downloads delaying
    /// the covers actually on screen.
    wanted: Mutex<HashMap<PathBuf, std::time::Instant>>,
    /// Representative cover colours already decoded, keyed by URL: the Now
    /// Playing backdrop asks for this every repaint, so the thumbnail is
    /// decoded once and reused instead of reopened each frame.
    color: Mutex<HashMap<String, [u8; 3]>>,
    generation: AtomicU64,
    /// A wake is already waiting to refresh the covers after a failed one's
    /// retry wait, so a burst of failures only wakes once.
    retry_wake: std::sync::atomic::AtomicBool,
}

/// Upper bounds on the in-memory failure/wanted/colour maps so a long session
/// browsing a large catalog cannot grow them without limit.
const FAILED_CAP: usize = 1024;
const WANTED_CAP: usize = 256;
const COLOR_CAP: usize = 128;

/// How long a cover that failed to come in waits before it is asked for
/// again; a handshake that lost a race is usually fine by then.
const FAIL_RETRY: Duration = Duration::from_secs(8);

static ART: OnceLock<Art> = OnceLock::new();

fn cache() -> &'static Art {
    ART.get_or_init(|| {
        let dir = jiyin_platform::data_dir().join("artwork");
        let _ = std::fs::create_dir_all(&dir);
        Art {
            dir,
            fetching: Mutex::new(HashSet::new()),
            failed: Mutex::new(HashMap::new()),
            live: Mutex::new(HashMap::new()),
            wanted: Mutex::new(HashMap::new()),
            color: Mutex::new(HashMap::new()),
            generation: AtomicU64::new(0),
            retry_wake: std::sync::atomic::AtomicBool::new(false),
        }
    })
}

/// Sets the folder covers are kept in, the first time it is asked for.
pub(crate) fn init(dir: PathBuf) {
    let _ = std::fs::create_dir_all(&dir);
    // Reclaim an over-budget artwork folder at startup, instead of waiting for
    // the first cover fetch to trigger the post-fetch prune.
    prune(&dir, MAX_CACHE);
    let _ = ART.get_or_init(|| Art {
        dir,
        fetching: Mutex::new(HashSet::new()),
        failed: Mutex::new(HashMap::new()),
        live: Mutex::new(HashMap::new()),
        wanted: Mutex::new(HashMap::new()),
        color: Mutex::new(HashMap::new()),
        generation: AtomicU64::new(0),
        retry_wake: std::sync::atomic::AtomicBool::new(false),
    });
}

/// A count that moves whenever a cover lands, so the app knows to draw again.
pub(crate) fn generation() -> u64 {
    ART.get()
        .map(|art| art.generation.load(Ordering::Acquire))
        .unwrap_or(0)
}

/// The sources that are on, whose image `requestHeaders` go with the covers
/// they serve, as `headerPlugins` in `request_headers.go` holds them.
static SOURCES: OnceLock<RwLock<Vec<Arc<dyn Source>>>> = OnceLock::new();

/// Takes the sources that are on: the local one asks for no headers, and a
/// plugin turned off is not asked for any.
pub(crate) fn set_sources(sources: &[Arc<dyn Source>], disabled: &[String]) {
    let registry = SOURCES.get_or_init(|| RwLock::new(Vec::new()));
    let on: Vec<Arc<dyn Source>> = sources
        .iter()
        .filter(|source| {
            let id = source.info().id;
            id != "local" && !disabled.contains(&id)
        })
        .cloned()
        .collect();
    if let Ok(mut list) = registry.write() {
        *list = on;
    }
}

/// The headers to fetch the picture at `url` with: those of the first source
/// on whose `requestHeaders` are for its host, as `headerPlugins.image` in
/// `request_headers.go` answers.
fn image_headers(url: &str) -> Option<HashMap<String, String>> {
    let list = SOURCES.get()?.read().ok()?;
    for source in list.iter() {
        if let Some(headers) = source.image_headers(url) {
            if !headers.is_empty() {
                return Some(headers);
            }
        }
    }
    None
}

/// A stable name for a URL, so the same cover lands in the same file: FNV-1a,
/// which unlike the standard hasher stays the same between runs and versions.
fn cache_key(url: &str) -> u64 {
    let mut hash: u64 = 0xcbf2_9ce4_8422_2325;
    for byte in url.as_bytes() {
        hash ^= u64::from(*byte);
        hash = hash.wrapping_mul(0x0000_0100_0000_01b3);
    }
    hash
}

/// 原始封面 URL 的身份（去掉 `{size}` 与 NetEase `param` 尺寸参数后的基础地址），
/// 用来记录封面原始像素尺寸，供播放页按“原始清晰度的百分比”请求背景图。
fn native_key(url: &str) -> Option<u64> {
    let parsed = url::Url::parse(url).ok()?;
    if !matches!(parsed.scheme(), "http" | "https") {
        return None;
    }
    let host = parsed.host_str().unwrap_or("");
    let mut base = format!("{}://{}{}", parsed.scheme(), host, parsed.path());
    let pairs: Vec<(String, String)> = parsed
        .query_pairs()
        .filter(|(k, _)| k != "param")
        .map(|(k, v)| (k.into_owned(), v.into_owned()))
        .collect();
    if !pairs.is_empty() {
        base.push('?');
        for (i, (k, v)) in pairs.iter().enumerate() {
            if i > 0 {
                base.push('&');
            }
            base.push_str(k);
            base.push('=');
            base.push_str(v);
        }
    }
    Some(cache_key(&base))
}

fn native_dir(art: &Art) -> PathBuf {
    art.dir.join("native")
}

/// 记录某张封面下载回来后实际解码出的最大边（只增不减）。
fn record_native(art: &Art, key: u64, dims: (u32, u32)) {
    let dir = native_dir(art);
    let _ = std::fs::create_dir_all(&dir);
    let path = dir.join(format!("{key:016x}"));
    let side = dims.0.max(dims.1);
    let old = std::fs::read_to_string(&path).ok().and_then(|s| s.trim().parse::<u32>().ok()).unwrap_or(0);
    if side > old {
        let _ = std::fs::write(&path, side.to_string());
    }
}

/// 已记录的封面原始像素最大边（未知返回 None）。
pub(crate) fn native_side(url: &str) -> Option<u32> {
    let key = native_key(url)?;
    let art = cache();
    std::fs::read_to_string(native_dir(art).join(format!("{key:016x}")))
        .ok()
        .and_then(|s| s.trim().parse::<u32>().ok())
        .filter(|v| *v > 0)
}

/// A music note in a quiet gray, shown while a cover loads, when it fails,
/// or where a song has none.
fn placeholder() -> ImageSource {
    // A music note at about a third of the room, centered, as `iconNote` in
    // `ui_kit.go` draws one at 0.3 of the cover's size.
    //
    // Made once: every cover still on its way asks for it on every frame, and
    // parsing the same SVG each time was wasted work on the UI thread.
    std::thread_local! {
        static NOTE: std::cell::RefCell<Option<ImageSource>> =
            const { std::cell::RefCell::new(None) };
    }
    NOTE.with(|note| {
        note.borrow_mut()
            .get_or_insert_with(|| {
                const NOTE_SVG: &str = r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 60 60" fill="none" stroke="#8a8a92" stroke-width="1.5" stroke-linecap="round" stroke-linejoin="round"><g transform="translate(21 21) scale(0.75)"><path d="M9 18V5l12-2v13"/><circle cx="6" cy="18" r="3"/><circle cx="18" cy="16" r="3"/></g></svg>"##;
                ImageSource::from(Arc::new(Image::from_bytes(
                    ImageFormat::Svg,
                    NOTE_SVG.as_bytes().to_vec(),
                )))
            })
            .clone()
    })
}

fn note_live(art: &Art, path: &Path, pixels: u32) {
    if let Ok(mut live) = art.live.lock() {
        live.insert(
            path.to_path_buf(),
            LiveCover {
                seen: std::time::Instant::now(),
                bytes: (pixels as u64) * (pixels as u64) * 4,
            },
        );
    }
}

fn is_failed(art: &Art, key: &str) -> bool {
    art.failed
        .lock()
        .map(|failed| {
            failed.get(key).is_some_and(|entry| match entry {
                None => true,
                Some(at) => at.elapsed() < FAIL_RETRY,
            })
        })
        .unwrap_or(false)
}

/// A picture's image source: a path for what is on this machine, a cached
/// file for what is fetched, and a note while a cover is on its way.
///
/// Every cover shown from a URL or a local file is cached at the pixel size
/// it is actually drawn at (after the listener's cover-scale percentage).
/// Servers often ignore requested sizes and local album art can be thousands
/// of pixels wide; decoding those at full size used to cost hundreds of
/// megabytes of GPU textures and RAM in a burst. Shrinking them once in the
/// worker pool keeps every decoded cover small and cheap to upload.
pub(crate) fn artwork(url: &str, size: u32) -> ImageSource {
    artwork_pixels(url, scaled_size(size))
}

/// 按精确像素尺寸取图（不套用全局封面质量百分比），供播放页背景清晰度使用。
pub(crate) fn artwork_pixels(url: &str, pixels: u32) -> ImageSource {
    let pixels = pixels.clamp(24, 4096);
    if url.is_empty() {
        return placeholder();
    }
    let Ok(parsed) = url::Url::parse(url) else {
        return ImageSource::from(url.to_string());
    };
    let art = cache();
    let (key, kind) = match parsed.scheme() {
        "file" => {
            let Ok(path) = parsed.to_file_path() else {
                return placeholder();
            };
            let meta = std::fs::metadata(&path).ok();
            let len = meta.as_ref().map(|m| m.len()).unwrap_or(0);
            let modified = meta
                .as_ref()
                .and_then(|m| m.modified().ok())
                .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
                .map(|d| d.as_nanos())
                .unwrap_or(0);
            let key = format!("local\0{}\0{len}\0{modified}\0{pixels}", path.display());
            (key, FetchKind::Local(path))
        }
        "http" | "https" => {
            let fetch_url = sized_url_direct(url, pixels);
            // The requested size is part of the cache identity even when
            // the URL already carries a {size}: the file on disk is now a
            // thumbnail at that size, never a full-resolution original.
            let key = format!("{fetch_url}\0{pixels}");
            let headers = image_headers(&fetch_url);
            (key, FetchKind::Url { url: fetch_url, headers })
        }
        _ => return ImageSource::from(url.to_string()),
    };
    let path = art.dir.join(format!("{:016x}", cache_key(&key)));
    if path.is_file() {
        note_live(art, &path, pixels);
        return ImageSource::from(path);
    }
    if is_failed(art, &key) {
        return placeholder();
    }
    // Remember that this cover is on screen right now: the worker uses this
    // to drop jobs the user already scrolled past instead of fetching them.
    if let Ok(mut wanted) = art.wanted.lock() {
        if wanted.len() >= WANTED_CAP {
            if let Some(oldest) = wanted
                .iter()
                .min_by_key(|(_, seen)| *seen)
                .map(|(key, _)| key.clone())
            {
                wanted.remove(&oldest);
            }
        }
        wanted.insert(path.clone(), std::time::Instant::now());
    }
    let started = art
        .fetching
        .lock()
        .map(|mut fetching| fetching.insert(key.clone()))
        .unwrap_or(false);
    if started {
        pool().submit(FetchJob {
            key,
            kind,
            target: path,
            max_side: pixels,
            native: native_key(url),
        });
    }
    placeholder()
}

/// A square, unblurred backdrop texture for the `blur = 0` playback setting:
/// centre-crops and scales the cover to `pixels × pixels` once in the worker
/// cache. Keeping the texture square lets the UI paint it with `ObjectFit::Fill`
/// instead of GPUI's `Cover` path, which recomputes and rounds source crop
/// bounds every frame while the backdrop zooms.
pub(crate) fn plain_backdrop_pixels(url: &str, pixels: u32) -> ImageSource {
    blurred_backdrop_pixels(url, pixels, pixels, 0.0, "plain")
}

/// 播放页背景专用的“真模糊”封面：在 artwork 工作线程里把 720px 源封面解码、
/// 按显示所需尺寸做三遍可分离盒式模糊（近似高斯），再写回磁盘缓存。GPU 只需要
/// 上传一张已经柔焦的几百像素小图，比每帧在界面里拉伸超低分辨率缩略图（会露出
/// 大像素块）既好看又省显存/带宽。
///
/// - `mode = "gaussian"`：纯净柔焦高斯；
/// - `mode = "glass"`：更重的柔焦 + 提亮/去饱和 + 细微霜面颗粒；
/// - `mode = "pixel"`：不做平滑，按模糊值输出低分辨率马赛克并量化色阶。
///
/// 源图/结果还没就绪时先返回普通封面占位，后台线程完成后递增 `generation`，
/// 界面下一帧自动换成本函数生成的柔焦图。
pub(crate) fn blurred_backdrop_pixels(
    url: &str,
    out_pixels: u32,
    src_pixels: u32,
    radius: f32,
    mode: &str,
) -> ImageSource {
    let out_pixels = out_pixels.clamp(16, 1024);
    let src_pixels = src_pixels.clamp(64, 2048);
    if url.is_empty() {
        return placeholder();
    }
    let Ok(parsed) = url::Url::parse(url) else {
        return ImageSource::from(url.to_string());
    };
    let art = cache();
    let src_path = match parsed.scheme() {
        "file" => parsed.to_file_path().ok().and_then(|original| {
            let meta = std::fs::metadata(&original).ok()?;
            let len = meta.len();
            let modified = meta
                .modified()
                .ok()
                .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
                .map(|d| d.as_nanos())
                .unwrap_or(0);
            let key = format!("local\0{}\0{len}\0{modified}\0{src_pixels}", original.display());
            Some(art.dir.join(format!("{:016x}", cache_key(&key))))
        }),
        "http" | "https" => {
            let fetch_url = sized_url_direct(url, src_pixels);
            let key = format!("{fetch_url}\0{src_pixels}");
            Some(art.dir.join(format!("{:016x}", cache_key(&key))))
        }
        _ => None,
    };
    let Some(src_path) = src_path else {
        return ImageSource::from(url.to_string());
    };
    if !src_path.is_file() {
        // Enqueue the ordinary 720px cover download; generation bumps when it
        // lands and we get called again.
        let _ = artwork_pixels(url, src_pixels);
        return placeholder();
    }
    let radius_tenths = (radius.clamp(0.0, 64.0) * 10.0).round() as u32;
    let key = format!(
        "backdrop-blur\0{}\0{out_pixels}\0{radius_tenths}\0{mode}",
        src_path.display()
    );
    let path = art.dir.join(format!("{:016x}", cache_key(&key)));
    if path.is_file() {
        note_live(art, &path, out_pixels);
        return ImageSource::from(path);
    }
    let started = art
        .fetching
        .lock()
        .map(|mut fetching| fetching.insert(key.clone()))
        .unwrap_or(false);
    if started {
        let src = src_path.clone();
        let target = path.clone();
        let mode = mode.to_string();
        let _ = std::thread::Builder::new()
            .name("jiyin-art-blur".into())
            .spawn(move || {
                let result = make_blurred_cover(&src, &target, out_pixels, radius, &mode);
                if result.is_err() {
                    let _ = std::fs::remove_file(&target);
                }
                if let Ok(mut fetching) = cache().fetching.lock() {
                    fetching.remove(&key);
                }
                cache().generation.fetch_add(1, Ordering::Release);
            });
    }
    // Show the ordinary cover until the blurred copy is ready (never a blank).
    artwork_pixels(url, src_pixels)
}

fn make_blurred_cover(src: &Path, target: &Path, out_pixels: u32, radius: f32, mode: &str) -> Result<(), String> {
    use image::GenericImageView;
    let reader = image::ImageReader::open(src)
        .map_err(|e| e.to_string())?
        .with_guessed_format()
        .map_err(|e| e.to_string())?;
    let img = reader.decode().map_err(|e| e.to_string())?;
    let (w, h) = img.dimensions();
    let side = w.min(h).max(1);
    let crop = img.crop_imm((w - side) / 2, (h - side) / 2, side, side);
    let mut rgba = crop
        .resize_exact(out_pixels, out_pixels, image::imageops::FilterType::Triangle)
        .to_rgba8();
    if mode == "pixel" {
        for px in rgba.pixels_mut() {
            for c in 0..3 {
                px[c] = (px[c] / 24) * 24 + 12;
            }
        }
    } else {
        let r = radius.round().max(0.0) as usize;
        if r > 0 {
            box_blur_rgba(&mut rgba, r, 3);
        }
        if mode == "glass" {
            // Frosted glass: slightly brighter, lower saturation, plus fine
            // deterministic frost grain so it reads differently from Gaussian.
            let mut seed: u32 = 0x9e37_79b9;
            for px in rgba.pixels_mut() {
                let r0 = px[0] as f32;
                let g0 = px[1] as f32;
                let b0 = px[2] as f32;
                let gray = (r0 * 0.30 + g0 * 0.59 + b0 * 0.11) * 0.30;
                seed = seed.wrapping_mul(1664525).wrapping_add(1013904223);
                let grain = ((seed >> 24) as i32 - 127) as f32 * 0.055;
                px[0] = ((r0 * 0.70 + gray) * 1.10 + grain).clamp(0.0, 255.0) as u8;
                px[1] = ((g0 * 0.70 + gray) * 1.10 + grain).clamp(0.0, 255.0) as u8;
                px[2] = ((b0 * 0.70 + gray) * 1.11 + grain).clamp(0.0, 255.0) as u8;
            }
        }
    }
    let tmp = target.with_extension("tmp");
    rgba.save_with_format(&tmp, image::ImageFormat::Png).map_err(|e| e.to_string())?;
    std::fs::rename(&tmp, target).map_err(|e| e.to_string())
}

/// 三遍盒式模糊 ≈ 高斯；水平/垂直分离，对 480px 级小图只要几毫秒。
fn box_blur_rgba(img: &mut image::RgbaImage, radius: usize, passes: usize) {
    let (w, h) = img.dimensions();
    let (w, h) = (w as usize, h as usize);
    let mut tmp = vec![0u8; w * h * 4];
    let win = (radius * 2 + 1) as u32;
    let clamp = |v: isize, n: usize| -> usize { v.clamp(0, n as isize - 1) as usize };
    for _ in 0..passes {
        // horizontal (src -> tmp)
        let src = img.as_raw();
        for y in 0..h {
            for x in 0..w {
                let mut sum = [0u32; 4];
                for dx in -(radius as isize)..=(radius as isize) {
                    let sx = clamp(x as isize + dx, w);
                    let i = (y * w + sx) * 4;
                    for c in 0..4 { sum[c] += src[i + c] as u32; }
                }
                let o = (y * w + x) * 4;
                for c in 0..4 { tmp[o + c] = (sum[c] / win) as u8; }
            }
        }
        // vertical (tmp -> img)
        let dst: &mut [u8] = img.as_mut();
        for y in 0..h {
            for x in 0..w {
                let mut sum = [0u32; 4];
                for dy in -(radius as isize)..=(radius as isize) {
                    let sy = clamp(y as isize + dy, h);
                    let i = (sy * w + x) * 4;
                    for c in 0..4 { sum[c] += tmp[i + c] as u32; }
                }
                let o = (y * w + x) * 4;
                for c in 0..4 { dst[o + c] = (sum[c] / win) as u8; }
            }
        }
    }
}

/// 封面主体色提取：先在多种已缓存缩略尺寸里找到真实存在的那张图（播放页请求的
/// 尺寸与 600 往往不同，以前只查 600 导致大量歌曲取不到色而退化成哈希随机色），
/// 再用「加权颜色直方图 → 最高票色簇邻域合并求均值」提取真正的主色，而不是把整张
/// 封面所有像素混成一团泥色。
pub(crate) fn dominant_color(url: &str, size: u32) -> Option<[u8; 3]> {
    if url.is_empty() {
        return None;
    }
    let parsed = url::Url::parse(url).ok()?;
    let art = cache();
    let candidates: [u32; 18] = [
        size, 600, 620, 500, 480, 400, 360, 320, 300, 280, 240, 200, 180, 160, 128, 96, 64, 48,
    ];
    let mut found: Option<PathBuf> = None;
    for s in candidates {
        let pixels = scaled_size(s);
        let path = match parsed.scheme() {
            "file" => {
                let Ok(original) = parsed.to_file_path() else { continue };
                let Ok(meta) = std::fs::metadata(&original) else { continue };
                let len = meta.len();
                let modified = meta
                    .modified()
                    .ok()
                    .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
                    .map(|d| d.as_nanos())
                    .unwrap_or(0);
                let key = format!("local\0{}\0{len}\0{modified}\0{pixels}", original.display());
                art.dir.join(format!("{:016x}", cache_key(&key)))
            }
            "http" | "https" => {
                let fetch_url = sized_url(url, s);
                let key = format!("{fetch_url}\0{pixels}");
                art.dir.join(format!("{:016x}", cache_key(&key)))
            }
            _ => return None,
        };
        if path.is_file() {
            found = Some(path);
            break;
        }
    }
    let path = found?;
    let color_key = path.to_string_lossy().into_owned();
    if let Some(found_color) = art.color.lock().ok().and_then(|m| m.get(&color_key).copied()) {
        return Some(found_color);
    }
    let img = image::open(&path).ok()?.thumbnail(64, 64).to_rgba8();
    let color = dominant_from_image(&img);
    if let Ok(mut colors) = art.color.lock() {
        if colors.len() >= COLOR_CAP {
            if let Some(oldest) = colors.keys().next().cloned() {
                colors.remove(&oldest);
            }
        }
        colors.insert(color_key, color);
    }
    Some(color)
}

/// 从解码后的封面像素提取主体色：4 位/通道颜色直方图，按「饱和 + 中亮」加权投票，
/// 取最高票色簇并合并邻域求均值。灰色/极暗/极亮像素只作兜底。
fn dominant_from_image(img: &image::RgbaImage) -> [u8; 3] {
    // 每个 bin：权重和、r/g/b 加权和、色度加权和
    let mut bins: Vec<[f32; 5]> = vec![[0.0; 5]; 4096];
    let mut gray_w = 0.0f32;
    let mut gray_sum = [0.0f32; 3];
    for p in img.pixels() {
        let [r, g, b, a] = p.0;
        if a < 128 {
            continue;
        }
        let rf = r as f32 / 255.0;
        let gf = g as f32 / 255.0;
        let bf = b as f32 / 255.0;
        let max = rf.max(gf).max(bf);
        let min = rf.min(gf).min(bf);
        let chroma = max - min;
        let lum = 0.2126 * rf + 0.7152 * gf + 0.0722 * bf;
        if lum < 0.045 || lum > 0.97 {
            continue;
        }
        if chroma < 0.05 {
            // 近灰像素：仅用于整张封面都没有彩色时兜底
            let w = 0.02 + (1.0 - (lum - 0.5).abs() * 2.0).max(0.0) * 0.2;
            gray_w += w;
            gray_sum[0] += rf * w;
            gray_sum[1] += gf * w;
            gray_sum[2] += bf * w;
            continue;
        }
        // 饱和越高、亮度越居中，权重越大；同一颜色聚到同一 bin。
        let mid = (1.0 - (lum - 0.52).abs() * 1.7).max(0.0);
        let w = 0.06 + chroma * chroma * 4.0 + mid * 0.45;
        let idx = ((r >> 4) as usize) << 8 | ((g >> 4) as usize) << 4 | (b >> 4) as usize;
        let bin = &mut bins[idx];
        bin[0] += w;
        bin[1] += rf * w;
        bin[2] += gf * w;
        bin[3] += bf * w;
        bin[4] += chroma * w;
    }
    // 种子：票数最高的色簇
    let mut seed = 0usize;
    let mut seed_w = 0.0f32;
    for (i, bin) in bins.iter().enumerate() {
        if bin[0] > seed_w {
            seed_w = bin[0];
            seed = i;
        }
    }
    if seed_w <= 0.0 {
        // 纯灰封面：用灰度加权均值，至少给出稳定的明暗
        if gray_w > 0.0 {
            return [
                (gray_sum[0] / gray_w * 255.0).round().clamp(0.0, 255.0) as u8,
                (gray_sum[1] / gray_w * 255.0).round().clamp(0.0, 255.0) as u8,
                (gray_sum[2] / gray_w * 255.0).round().clamp(0.0, 255.0) as u8,
            ];
        }
        return [32, 32, 36];
    }
    let seed_rgb = [bins[seed][1] / bins[seed][0], bins[seed][2] / bins[seed][0], bins[seed][3] / bins[seed][0]];
    // 合并与种子颜色接近（RGB 距离 < 0.24）的邻域 bin，得到平滑而集中的主色均值。
    let mut w_sum = 0.0f32;
    let mut sum = [0.0f32; 3];
    for bin in &bins {
        if bin[0] <= 0.0 {
            continue;
        }
        let c = [bin[1] / bin[0], bin[2] / bin[0], bin[3] / bin[0]];
        let dr = c[0] - seed_rgb[0];
        let dg = c[1] - seed_rgb[1];
        let db = c[2] - seed_rgb[2];
        let d2 = dr * dr + dg * dg + db * db;
        if d2 < 0.24 * 0.24 {
            // 越靠近种子权重越大，避免邻域把主色拉偏
            let k = 1.0 - (d2.sqrt() / 0.24) * 0.65;
            let w = bin[0] * k;
            w_sum += w;
            sum[0] += bin[1] * k;
            sum[1] += bin[2] * k;
            sum[2] += bin[3] * k;
        }
    }
    if w_sum <= 0.0 {
        return [32, 32, 36];
    }
    [
        (sum[0] / w_sum * 255.0).round().clamp(0.0, 255.0) as u8,
        (sum[1] / w_sum * 255.0).round().clamp(0.0, 255.0) as u8,
        (sum[2] / w_sum * 255.0).round().clamp(0.0, 255.0) as u8,
    ]
}

/// Whether `url` at `size` already has its thumbnail on disk.
pub(crate) fn is_cached(url: &str, size: u32) -> bool {
    if url.is_empty() {
        return false;
    }
    let Ok(parsed) = url::Url::parse(url) else {
        return false;
    };
    let pixels = scaled_size(size);
    let key = match parsed.scheme() {
        "file" => {
            let Ok(path) = parsed.to_file_path() else {
                return false;
            };
            let meta = std::fs::metadata(&path).ok();
            let len = meta.as_ref().map(|m| m.len()).unwrap_or(0);
            let modified = meta
                .as_ref()
                .and_then(|m| m.modified().ok())
                .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
                .map(|d| d.as_nanos())
                .unwrap_or(0);
            format!("local\0{}\0{len}\0{modified}\0{pixels}", path.display())
        }
        "http" | "https" => format!("{}\0{pixels}", sized_url(url, size)),
        _ => return false,
    };
    let dir = ART.get().map(|art| art.dir.clone()).unwrap_or_else(|| {
        jiyin_platform::data_dir().join("artwork")
    });
    dir.join(format!("{:016x}", cache_key(&key))).is_file()
}

/// The quiet music note used while a cover is not being drawn yet.
pub(crate) fn placeholder_source() -> ImageSource {
    placeholder()
}

enum FetchKind {
    Url {
        url: String,
        headers: Option<HashMap<String, String>>,
    },
    Local(PathBuf),
}

/// One cover to bring in.
struct FetchJob {
    key: String,
    kind: FetchKind,
    target: PathBuf,
    /// Longest side of the cached thumbnail, in pixels.
    max_side: u32,
    /// 原始封面身份（用于记录原始分辨率）。
    native: Option<u64>,
}

/// How many covers are brought in at a time.
const FETCH_WORKERS: usize = 6;

struct Pool {
    queue: Arc<(Mutex<std::collections::VecDeque<FetchJob>>, std::sync::Condvar)>,
}

static POOL: OnceLock<Pool> = OnceLock::new();

fn pool() -> &'static Pool {
    POOL.get_or_init(|| {
        let queue = Arc::new((
            Mutex::new(std::collections::VecDeque::new()),
            std::sync::Condvar::new(),
        ));
        for index in 0..FETCH_WORKERS {
            let queue = queue.clone();
            let _ = std::thread::Builder::new()
                .name(format!("jiyin-artwork-{index}"))
                .spawn(move || fetch_worker(queue));
        }
        Pool { queue }
    })
}

impl Pool {
    fn submit(&self, job: FetchJob) {
        if let Ok(mut pending) = self.queue.0.lock() {
            // Cap the waiting backlog: a fast scroll must not leave hundreds of
            // stale jobs queued in memory; the oldest off-screen ones go first.
            const QUEUE_CAP: usize = 64;
            while pending.len() >= QUEUE_CAP {
                pending.pop_front();
            }
            pending.push_back(job);
            self.queue.1.notify_one();
        }
    }
}

fn fetch_worker(
    queue: Arc<(Mutex<std::collections::VecDeque<FetchJob>>, std::sync::Condvar)>,
) {
    loop {
        let job = {
            let (lock, ready) = &*queue;
            let Ok(mut pending) = lock.lock() else {
                return;
            };
            loop {
                if let Some(job) = pending.pop_front() {
                    break job;
                }
                let Ok(next) = ready.wait(pending) else {
                    return;
                };
                pending = next;
            }
        };
        let art = cache();
        // The user may have scrolled past this cover while it waited in the
        // queue. Fetching it now would only steal a worker from what is on
        // screen, so drop it quietly; it will be queued again if it returns.
        let stale = art
            .wanted
            .lock()
            .map(|wanted| {
                wanted
                    .get(&job.target)
                    .is_some_and(|at| at.elapsed() > Duration::from_secs(12))
            })
            .unwrap_or(false);
        if stale {
            if let Ok(mut fetching) = art.fetching.lock() {
                fetching.remove(&job.key);
            }
            if let Ok(mut wanted) = art.wanted.lock() {
                wanted.remove(&job.target);
            }
            // Nudge the UI so covers still in view ask again; covers that
            // scrolled away stay quiet and are never downloaded.
            art.generation.fetch_add(1, Ordering::Release);
            continue;
        }
        // A cover that failed is tried again after `FAIL_RETRY`, at a
        // mirror of its CDN when it has one. Every successful download or
        // local picture is then shrunk to the size it will be shown at.
        let result = match &job.kind {
            FetchKind::Url { url, headers } => {
                fetch_resilient(url, headers.as_ref(), &job.target).and_then(|()| {
                    if let Some(native) = job.native {
                        if let Ok(dims) = image_file_dimensions(&job.target) {
                            record_native(art, native, dims);
                        }
                    }
                    shrink_cover_file(&job.target, job.max_side)
                })
            }
            FetchKind::Local(source) => prepare_local_cover(source, &job.target, job.max_side),
        };
        if result.is_err() {
            let _ = std::fs::remove_file(&job.target);
        }
        if let Ok(mut fetching) = art.fetching.lock() {
            fetching.remove(&job.key);
        }
        if let Ok(mut wanted) = art.wanted.lock() {
            wanted.remove(&job.target);
        }
        if result.is_err() {
            let permanent = result.as_ref().err().is_some_and(|error| {
                error.starts_with("status 4")
                    || error.starts_with("permanent")
                    || error.starts_with("unsupported")
            });
            if let Ok(mut failed) = art.failed.lock() {
                if failed.len() >= FAILED_CAP {
                    // Permanent failures (None) sort ahead of timed ones, so
                    // evicting the oldest drops them first.
                    if let Some(oldest) = failed
                        .iter()
                        .min_by_key(|(_, at)| *at)
                        .map(|(key, _)| key.clone())
                    {
                        failed.remove(&oldest);
                    }
                }
                let at = if permanent {
                    None
                } else {
                    Some(std::time::Instant::now())
                };
                failed.insert(job.key.clone(), at);
            }
            if !permanent {
                schedule_retry_wake();
            }
        } else if let Ok(mut failed) = art.failed.lock() {
            failed.remove(&job.key);
        }
        art.generation.fetch_add(1, Ordering::Release);
    }
}

/// Decodes one image and writes a smaller copy at `target`, keeping its
/// aspect ratio. If the picture already fits `max_side`, the original bytes
/// are kept untouched. Runs only on artwork workers.
fn resize_image_bytes(
    bytes: &[u8],
    target: &Path,
    max_side: u32,
) -> Result<(), String> {
    use image::ImageFormat;
    let head = bytes.iter().skip_while(|b| b.is_ascii_whitespace()).take(5).copied().collect::<Vec<_>>();
    if head.starts_with(b"<svg") || head.starts_with(b"<?xml") || bytes.starts_with(b"\xef\xbb\xbf<svg") {
        std::fs::write(target, bytes).map_err(|error| error.to_string())?;
        return Ok(());
    }
    let reader = image::ImageReader::new(std::io::Cursor::new(bytes))
        .with_guessed_format()
        .map_err(|error| error.to_string())?;
    let format = reader
        .format()
        .ok_or_else(|| "unsupported image format".to_string())?;
    // Guard against decompression bombs: refuse pictures too large to decode
    // safely on a background worker instead of letting one cover cost
    // hundreds of megabytes.
    let (w, h) = reader
        .into_dimensions()
        .map_err(|error| format!("permanent {error}"))?;
    if u64::from(w) * u64::from(h) > 24_000_000 {
        return Err("permanent picture too large".into());
    }
    if w <= max_side && h <= max_side {
        std::fs::write(target, bytes).map_err(|error| error.to_string())?;
        return Ok(());
    }
    // One full-size decode at a time: several huge covers arriving together
    // used to each hold their uncompressed pixels at once, which is what
    // made memory jump by hundreds of megabytes in a single burst.
    static DECODE_LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());
    let _decoding = DECODE_LOCK
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner());
    let img = image::load_from_memory_with_format(bytes, format)
        .map_err(|error| format!("permanent {error}"))?;
    let scale = max_side as f32 / w.max(h).max(1) as f32;
    let nw = ((w as f32 * scale).round() as u32).clamp(1, max_side);
    let nh = ((h as f32 * scale).round() as u32).clamp(1, max_side);
    let resized = img.resize_exact(nw, nh, image::imageops::FilterType::Triangle);
    let temp = target.with_extension("part");
    let mut writer = std::io::BufWriter::new(
        std::fs::File::create(&temp).map_err(|error| error.to_string())?,
    );
    if resized.color().has_alpha() {
        resized
            .write_to(&mut writer, ImageFormat::Png)
            .map_err(|error| error.to_string())?;
    } else {
        use image::codecs::jpeg::JpegEncoder;
        JpegEncoder::new_with_quality(&mut writer, 86)
            .encode_image(&resized)
            .map_err(|error| error.to_string())?;
    }
    drop(writer);
    let _ = std::fs::remove_file(target);
    std::fs::rename(&temp, target).map_err(|error| error.to_string())?;
    Ok(())
}

/// Shrinks the file a fetch already wrote at `target`, if its decoded size
/// is larger than it will be shown.
fn image_file_dimensions(path: &Path) -> Result<(u32, u32), image::ImageError> {
    // Cache files have no extension, so the format must come from the bytes.
    image::ImageReader::open(path)?
        .with_guessed_format()?
        .into_dimensions()
}

/// Shrinks the file a fetch already wrote at `target`, if its decoded size
/// is larger than it will be shown.
fn shrink_cover_file(target: &Path, max_side: u32) -> Result<(), String> {
    let dims = match image_file_dimensions(target) {
        Ok(dims) => dims,
        Err(_) => {
            // Not a raster format we know; SVG covers stay as downloaded.
            let len = std::fs::metadata(target).map(|m| m.len()).unwrap_or(0);
            if len > 0 && len < 2 << 20 {
                return Ok(());
            }
            return Err("unsupported image data".into());
        }
    };
    if dims.0 <= max_side && dims.1 <= max_side {
        return Ok(());
    }
    // Drop the original before decoding its replacement to keep peak memory
    // to one picture.
    let bytes = std::fs::read(target).map_err(|error| error.to_string())?;
    let _ = std::fs::remove_file(target);
    resize_image_bytes(&bytes, target, max_side)
}

/// Copies and shrinks a local album-cover picture into the artwork cache,
/// so file covers get the same bounded texture size as fetched ones.
fn prepare_local_cover(source: &Path, target: &Path, max_side: u32) -> Result<(), String> {
    let meta = std::fs::metadata(source).map_err(|error| format!("permanent {error}"))?;
    if meta.len() == 0 {
        return Err("permanent empty picture".into());
    }
    if meta.len() > MAX_FETCH {
        return Err("permanent picture too large".into());
    }
    let bytes = std::fs::read(source).map_err(|error| format!("permanent {error}"))?;
    if image_file_dimensions(source)
        .map(|(w, h)| w <= max_side && h <= max_side)
        .unwrap_or(false)
    {
        std::fs::write(target, &bytes).map_err(|error| error.to_string())?;
        return Ok(());
    }
    resize_image_bytes(&bytes, target, max_side)
}

/// Wakes the UI once a failed cover's retry wait is over, so the covers on
/// screen are asked for again instead of staying gray until some other redraw.
fn schedule_retry_wake() {
    let Some(art) = ART.get() else {
        return;
    };
    if art.retry_wake.swap(true, Ordering::AcqRel) {
        return;
    }
    let spawned = std::thread::Builder::new()
        .name("jiyin-art-retry".into())
        .spawn(move || {
            std::thread::sleep(FAIL_RETRY + Duration::from_millis(150));
            if let Some(art) = ART.get() {
                art.retry_wake.store(false, Ordering::Release);
                art.generation.fetch_add(1, Ordering::Release);
            }
        });
    if spawned.is_err() {
        art.retry_wake.store(false, Ordering::Release);
    }
}

/// The shared client every cover fetch goes through, so the TLS setup is done
/// once rather than per picture. Redirects are followed by hand in `fetch`,
/// which decides which headers may cross hosts.
fn agent() -> &'static ureq::Agent {
    jiyin_net::image_agent()
}

/// The hosts to try for a cover: the one its URL names, and for NetEase's
/// CDN, whose p1 to p4 copies serve the same pictures, the others after it,
/// so one slow or failed handshake doesn't leave a cover gray.
fn cover_hosts(url: &str) -> Vec<String> {
    let Ok(parsed) = url::Url::parse(url) else {
        return vec![url.to_string()];
    };
    let Some(host) = parsed.host_str() else {
        return vec![url.to_string()];
    };
    let cdn = host
        .strip_prefix('p')
        .and_then(|rest| rest.strip_suffix(".music.126.net"))
        .is_some_and(|number| !number.is_empty() && number.chars().all(|c| c.is_ascii_digit()));
    if !cdn {
        return vec![url.to_string()];
    }
    let mut hosts = vec![url.to_string()];
    for number in [1u8, 2, 3, 4] {
        let mirror = format!("p{number}.music.126.net");
        if mirror == host {
            continue;
        }
        if let Ok(mut copy) = url::Url::parse(url) {
            if copy.set_host(Some(&mirror)).is_ok() {
                let text = copy.to_string();
                if !hosts.contains(&text) {
                    hosts.push(text);
                }
            }
        }
    }
    hosts
}

/// Fetches a cover, trying its CDN mirrors and one more round after a short
/// pause when every host failed: a handshake lost in a burst of covers
/// usually succeeds a moment later.
/// Fetches a cover from its CDN mirrors within one short time budget. A cover
/// that times out does not hold a worker for tens of seconds through mirror
/// rounds: it is marked failed and asked for again after `FAIL_RETRY`, so the
/// covers behind it (often the one actually in the middle of the screen) keep
/// moving instead of being stuck behind a dead host.
fn fetch_resilient(
    url: &str,
    headers: Option<&HashMap<String, String>>,
    target: &Path,
) -> Result<(), String> {
    let candidates = cover_hosts(url);
    let deadline = std::time::Instant::now() + Duration::from_millis(6500);
    let mut last = String::new();
    for candidate in &candidates {
        if std::time::Instant::now() >= deadline {
            break;
        }
        match fetch(candidate, headers, target) {
            Ok(()) => return Ok(()),
            // A missing picture is missing on every mirror; asking again
            // would only waste requests.
            Err(error) if error.starts_with("status 4") => return Err(error),
            Err(error) => last = error,
        }
    }
    if last.is_empty() {
        last = "timed out".into();
    }
    Err(last)
}

/// Fetches the picture at `url` with `headers` for its host, keeping them
/// from going past it on a redirect, to the file at `target`: what `Fetch`
/// and `HeadersStay` in `fetch.go` do.
fn fetch(url: &str, headers: Option<&HashMap<String, String>>, target: &Path) -> Result<(), String> {
    let agent = agent();
    let origin = url::Url::parse(url)
        .map_err(|error| error.to_string())?
        .host_str()
        .unwrap_or_default()
        .to_lowercase();
    let mut current = url.to_string();
    let mut keep: HashMap<String, String> = headers.cloned().unwrap_or_default();
    for _ in 0..10 {
        let mut request = agent
            .get(&current)
            .set("User-Agent", "jiyin")
            .set("Accept", "image/*,*/*;q=0.8");
        for (name, value) in &keep {
            if !name.eq_ignore_ascii_case("host") && !name.eq_ignore_ascii_case("content-length") {
                request = request.set(name, value);
            }
        }
        let response = match request.call() {
            Ok(response) => response,
            Err(ureq::Error::Status(_, response)) => response,
            Err(error) => return Err(error.to_string()),
        };
        let status = response.status();
        if (300..400).contains(&status) {
            let Some(location) = response.header("location") else {
                return Err(format!("redirect {status} without a location"));
            };
            let next = url::Url::parse(&current)
                .ok()
                .and_then(|base| base.join(location).ok())
                .ok_or_else(|| format!("bad redirect to {location}"))?;
            let host = next.host_str().unwrap_or_default().to_lowercase();
            // Headers reach the host they were asked for, and hosts below it,
            // and no other, as `HeadersStay` in `fetch.go` keeps them.
            if host != origin && !host.ends_with(&format!(".{origin}")) {
                keep.clear();
            }
            current = next.to_string();
            continue;
        }
        if !(200..300).contains(&status) {
            return Err(format!("status {status}"));
        }
        let part = target.with_extension("part");
        {
            let mut file = std::fs::File::create(&part).map_err(|error| error.to_string())?;
            let mut reader = response.into_reader().take(MAX_FETCH.saturating_add(1));
            let mut buf = [0u8; 64 * 1024];
            let mut written: u64 = 0;
            let result: Result<(), String> = loop {
                match reader.read(&mut buf) {
                    Ok(0) => break Ok(()),
                    Ok(n) => {
                        written += n as u64;
                        if written > MAX_FETCH {
                            break Err("the cover is too large".to_string());
                        }
                        if let Err(error) = file.write_all(&buf[..n]) {
                            break Err(error.to_string());
                        }
                    }
                    Err(error) => break Err(error.to_string()),
                }
            };
            if let Err(error) = result {
                drop(file);
                let _ = std::fs::remove_file(&part);
                return Err(error);
            }
            let _ = file.flush();
        }
        if std::fs::metadata(&part).map(|m| m.len() == 0).unwrap_or(true) {
            let _ = std::fs::remove_file(&part);
            return Err("the cover was empty".to_string());
        }
        std::fs::rename(&part, target).map_err(|error| error.to_string())?;
        if let Some(dir) = target.parent() {
            prune_throttled(dir, MAX_CACHE);
        }
        return Ok(());
    }
    Err("too many redirects".to_string())
}

/// 滚动封面时每取一张都全目录扫描 + 排序是明显的磁盘浪费；限制为每
/// 15 秒最多回收一次，封面仍持续写入，只是把清理合并成低频操作。
fn prune_throttled(dir: &Path, max_bytes: u64) {
    static GATE: OnceLock<Mutex<Option<std::time::Instant>>> = OnceLock::new();
    let now = std::time::Instant::now();
    let Ok(mut last) = GATE.get_or_init(|| Mutex::new(None)).lock() else {
        return;
    };
    if let Some(previous) = *last {
        if now.duration_since(previous) < Duration::from_secs(15) {
            return;
        }
    }
    *last = Some(now);
    drop(last);
    prune(dir, max_bytes);
}

/// Drops the covers asked for longest ago once those kept take more than
/// `max_bytes`, as `add` in `artwork.go` drops the least recently used.
fn prune(dir: &Path, max_bytes: u64) {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    let mut files: Vec<(std::time::SystemTime, u64, PathBuf)> = entries
        .filter_map(|entry| {
            let entry = entry.ok()?;
            let path = entry.path();
            let metadata = entry.metadata().ok()?;
            if !metadata.is_file() {
                return None;
            }
            let at = metadata.modified().unwrap_or(std::time::SystemTime::UNIX_EPOCH);
            Some((at, metadata.len(), path))
        })
        .collect();
    let mut total: u64 = files.iter().map(|(_, size, _)| size).sum();
    if total <= max_bytes {
        return;
    }
    files.sort_by(|a, b| a.0.cmp(&b.0));
    for (_, size, path) in files {
        if total <= max_bytes || !path.exists() {
            break;
        }
        if std::fs::remove_file(&path).is_ok() {
            total = total.saturating_sub(size);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fills_the_size_placeholder_as_fetch_go_does() {
        for (url, size, want) in [
            (
                "https://img.example.com/a.jpg?param={size}y{size}",
                96,
                "https://img.example.com/a.jpg?param=96y96",
            ),
            (
                "https://img.example.com/%7Bsize%7D/a.jpg",
                240,
                "https://img.example.com/240/a.jpg",
            ),
            (
                "https://img.example.com/%7bsize%7d/a.jpg",
                240,
                "https://img.example.com/240/a.jpg",
            ),
            (
                "https://img.example.com/a.jpg?w={size}",
                0,
                "https://img.example.com/a.jpg?w=600",
            ),
            (
                "https://img.example.com/a.jpg?size=big",
                96,
                "https://img.example.com/a.jpg?size=big",
            ),
        ] {
            assert_eq!(sized_url(url, size), want);
        }
    }

    #[test]
    fn keys_a_url_the_same_between_runs() {
        assert_eq!(
            cache_key("https://img.example.com/a.jpg"),
            cache_key("https://img.example.com/a.jpg")
        );
        assert_ne!(
            cache_key("https://img.example.com/a.jpg"),
            cache_key("https://img.example.com/b.jpg")
        );
    }

    #[test]
    fn netease_cdn_covers_get_mirror_hosts_to_fall_back_on() {
        let url = "https://p2.music.126.net/a.jpg?param=200y200";
        let hosts = cover_hosts(url);
        assert_eq!(hosts.len(), 4);
        assert_eq!(hosts[0], url);
        assert!(hosts.iter().any(|h| h.starts_with("https://p1.music.126.net/")));
        assert!(hosts.iter().any(|h| h.starts_with("https://p3.music.126.net/")));
        assert!(hosts.iter().any(|h| h.starts_with("https://p4.music.126.net/")));
        assert_eq!(hosts.iter().filter(|h| h.contains("p2.")).count(), 1);
        let other = "https://img.example.com/a.jpg";
        assert_eq!(cover_hosts(other), vec![other.to_string()]);
    }

    /// Serves one response, answering the request it read.
    fn serve_once(response: String) -> (String, std::thread::JoinHandle<String>) {
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = listener.local_addr().unwrap();
        let handle = std::thread::spawn(move || {
            let (mut stream, _) = listener.accept().unwrap();
            let mut request = Vec::new();
            let mut buffer = [0u8; 1024];
            loop {
                let read = stream.read(&mut buffer).unwrap();
                if read == 0 {
                    break;
                }
                request.extend_from_slice(&buffer[..read]);
                if request.windows(4).any(|window| window == b"\r\n\r\n") {
                    break;
                }
            }
            stream.write_all(response.as_bytes()).unwrap();
            stream.flush().unwrap();
            String::from_utf8_lossy(&request).into_owned()
        });
        (format!("http://{addr}"), handle)
    }

    #[test]
    fn fetches_with_the_headers_given() {
        let (base, handle) = serve_once(
            "HTTP/1.1 200 OK\r\nContent-Length: 5\r\nConnection: close\r\n\r\ncover".into(),
        );
        let dir = std::env::temp_dir().join(format!("jiyin-art-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let target = dir.join("cover");
        let mut headers = HashMap::new();
        headers.insert("Cookie".to_string(), "music-token=abc".to_string());
        fetch(&format!("{base}/cover?id=1"), Some(&headers), &target).unwrap();
        let request = handle.join().unwrap().to_ascii_lowercase();
        assert!(request.contains("cookie: music-token=abc"), "{request}");
        assert_eq!(std::fs::read(&target).unwrap(), b"cover");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn keeps_the_kept_covers_under_their_limit() {
        let dir = std::env::temp_dir().join(format!("jiyin-art-prune-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let now = std::time::SystemTime::now();
        for (index, name) in ["a", "b", "c"].iter().enumerate() {
            let path = dir.join(name);
            std::fs::write(&path, vec![0u8; 10]).unwrap();
            let file = std::fs::OpenOptions::new().write(true).open(&path).unwrap();
            file.set_modified(now - Duration::from_secs(30 - index as u64 * 10))
                .unwrap();
        }
        prune(&dir, 15);
        let mut left: Vec<String> = std::fs::read_dir(&dir)
            .unwrap()
            .filter_map(|entry| Some(entry.ok()?.file_name().to_string_lossy().into_owned()))
            .collect();
        left.sort();
        assert_eq!(left, vec!["c"]);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn headers_go_no_further_than_their_host() {
        let (other, other_handle) = serve_once(
            "HTTP/1.1 200 OK\r\nContent-Length: 5\r\nConnection: close\r\n\r\ncover".into(),
        );
        // 127.0.0.1 and localhost are different hosts to the rule.
        let port = other.rsplit(':').next().unwrap();
        let (origin, origin_handle) = serve_once(format!(
            "HTTP/1.1 302 Found\r\nLocation: http://localhost:{port}/c.jpg\r\nContent-Length: 0\r\nConnection: close\r\n\r\n"
        ));
        let dir = std::env::temp_dir().join(format!("jiyin-art-redirect-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let target = dir.join("cover");
        let mut headers = HashMap::new();
        headers.insert("X-Token".to_string(), "secret".to_string());
        fetch(&format!("{origin}/c.jpg"), Some(&headers), &target).unwrap();
        let _ = origin_handle.join();
        let request = other_handle.join().unwrap().to_ascii_lowercase();
        assert!(!request.contains("x-token"), "{request}");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn plain_backdrop_is_cached_as_a_square_texture() {
        let dir = std::env::temp_dir().join(format!("jiyin-art-plain-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let src = dir.join("wide.png");
        let target = dir.join("square.png");
        let mut wide = image::RgbaImage::new(120, 60);
        for (x, _, px) in wide.enumerate_pixels_mut() {
            px.0 = [x as u8, 80, 200, 255];
        }
        wide.save_with_format(&src, image::ImageFormat::Png).unwrap();
        super::make_blurred_cover(&src, &target, 96, 0.0, "plain").unwrap();
        let out = image::open(&target).unwrap().to_rgba8();
        assert_eq!(out.dimensions(), (96, 96));
        // Centre crop only: the left edge of the 120px source (x < 30) is cut off.
        assert!(out.get_pixel(0, 48).0[0] < out.get_pixel(95, 48).0[0]);
        let _ = std::fs::remove_dir_all(&dir);
    }
}
