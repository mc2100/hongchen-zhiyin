//! Covers fetched off the UI thread and kept in a folder, as `artCache` in
//! `artwork.go` loads them: asked for at the size they show, with the headers
//! a plugin's requestHeaders give for its hosts, and kept so the same cover
//! is not fetched again.

use gpui_kit::{Image, ImageFormat, ImageSource};
use jiyin_core::Source;
use std::collections::{HashMap, HashSet};
use std::io::Read;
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
const MAX_CACHE: u64 = 128 << 20;

/// The share, in percent, of its shown size a cover is asked for at. One
/// hundred keeps the sizes the layout asks for; lower values fetch and decode
/// smaller pictures, saving network, GPU memory and decode time on the UI.
static COVER_SCALE: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(100);

/// Sets the cover quality percentage, clamped to a sensible range, and makes
/// covers already asked for at another size come in at the new one.
pub(crate) fn set_scale(percent: u32) {
    let percent = crate::settings::clamp_cover_scale(percent);
    let old = COVER_SCALE.swap(percent, Ordering::AcqRel);
    if old == percent {
        return;
    }
    if let Some(art) = ART.get() {
        if let Ok(mut failed) = art.failed.lock() {
            failed.clear();
        }
        art.generation.fetch_add(1, Ordering::Release);
    }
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
    let size = scaled_size(size);
    if !url.contains("size") {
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
    failed: Mutex<HashSet<String>>,
    generation: AtomicU64,
}

static ART: OnceLock<Art> = OnceLock::new();

fn cache() -> &'static Art {
    ART.get_or_init(|| {
        let dir = jiyin_platform::data_dir().join("artwork");
        let _ = std::fs::create_dir_all(&dir);
        Art {
            dir,
            fetching: Mutex::new(HashSet::new()),
            failed: Mutex::new(HashSet::new()),
            generation: AtomicU64::new(0),
        }
    })
}

/// Sets the folder covers are kept in, the first time it is asked for.
pub(crate) fn init(dir: PathBuf) {
    let _ = ART.get_or_init(|| {
        let _ = std::fs::create_dir_all(&dir);
        Art {
            dir,
            fetching: Mutex::new(HashSet::new()),
            failed: Mutex::new(HashSet::new()),
            generation: AtomicU64::new(0),
        }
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

/// A picture's image source: a path for what is on this machine, a cached
/// file for what is fetched, and a note while a cover is on its way.
pub(crate) fn artwork(url: &str, size: u32) -> ImageSource {
    if url.is_empty() {
        return placeholder();
    }
    let Ok(parsed) = url::Url::parse(url) else {
        return ImageSource::from(url.to_string());
    };
    match parsed.scheme() {
        "file" => {
            if let Ok(path) = parsed.to_file_path() {
                return ImageSource::from(path);
            }
            return placeholder();
        }
        "http" | "https" => {}
        _ => return ImageSource::from(url.to_string()),
    }
    let fetch_url = sized_url(url, size);
    let art = cache();
    let path = art.dir.join(format!("{:016x}", cache_key(&fetch_url)));
    if path.is_file() {
        return ImageSource::from(path);
    }
    if art
        .failed
        .lock()
        .map(|failed| failed.contains(&fetch_url))
        .unwrap_or(false)
    {
        return placeholder();
    }
    let started = art
        .fetching
        .lock()
        .map(|mut fetching| fetching.insert(fetch_url.clone()))
        .unwrap_or(false);
    if started {
        let headers = image_headers(&fetch_url);
        let target = path;
        let key = fetch_url.clone();
        // A fixed handful of fetchers, not a thread per cover: a page can
        // show fifty covers at once, and fifty threads all starting their own
        // TLS client at the same moment cost far more than the downloads.
        pool().submit(FetchJob {
            key,
            headers,
            target,
        });
    }
    placeholder()
}

/// One cover to bring in.
struct FetchJob {
    key: String,
    headers: Option<HashMap<String, String>>,
    target: PathBuf,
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
        let result = fetch(&job.key, job.headers.as_ref(), &job.target);
        if let Ok(mut fetching) = art.fetching.lock() {
            fetching.remove(&job.key);
        }
        if result.is_err() {
            if let Ok(mut failed) = art.failed.lock() {
                failed.insert(job.key);
            }
        }
        art.generation.fetch_add(1, Ordering::Release);
    }
}

/// The shared client every cover fetch goes through, so the TLS setup is done
/// once rather than per picture. Redirects are followed by hand in `fetch`,
/// which decides which headers may cross hosts.
fn agent() -> &'static ureq::Agent {
    static AGENT: OnceLock<ureq::Agent> = OnceLock::new();
    AGENT.get_or_init(|| {
        ureq::AgentBuilder::new()
            .redirects(0)
            .timeout_connect(Duration::from_secs(10))
            .timeout(Duration::from_secs(25))
            .build()
    })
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
        let mut bytes = Vec::new();
        response
            .into_reader()
            .take(MAX_FETCH)
            .read_to_end(&mut bytes)
            .map_err(|error| error.to_string())?;
        if bytes.is_empty() {
            return Err("the cover was empty".to_string());
        }
        let part = target.with_extension("part");
        std::fs::write(&part, &bytes).map_err(|error| error.to_string())?;
        std::fs::rename(&part, target).map_err(|error| error.to_string())?;
        if let Some(dir) = target.parent() {
            prune(dir, MAX_CACHE);
        }
        return Ok(());
    }
    Err("too many redirects".to_string())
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

    use std::io::Write as _;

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
}
