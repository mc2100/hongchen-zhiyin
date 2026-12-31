//! Folia community style mods (Folium mod market, `visualizer` category).
//!
//! Downloads verified zip packages from the same catalog the stock Folia
//! desktop app reads, installs them into `<style-packs>/folia-mods/<id>/`, and
//! exposes them to the embedded Folia WebView through a tiny
//! `window.electron.mods` shim plus `/jiyin-mods/...` static routes. The page
//! itself stays the untouched Folia build; its own mod loader imports each
//! client entry and registers the visualizer modes with the real renderer.

use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet};
use std::io::Read;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, OnceLock};

pub const MARKET_ORIGIN: &str = "https://folium-compound.cielaniska.top";

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct MarketEntry {
    pub id: String,
    pub name: String,
    pub version: String,
    pub author: String,
    pub description: String,
    pub download_url: String,
    pub sha256: String,
    pub size: u64,
    pub preview_url: String,
    pub category: String,
}

#[derive(Clone, Debug)]
pub struct InstalledMod {
    pub id: String,
    pub name: String,
    pub version: String,
    pub author: String,
    pub description: String,
    pub enabled: bool,
}

#[derive(Clone, Debug)]
pub struct ModStyle {
    pub mode_id: String,
    pub mod_id: String,
    pub label_zh: String,
    pub label_en: String,
}

pub fn mods_dir() -> PathBuf {
    crate::style_pack::install_dir().join("folia-mods")
}

/// Compatibility shim for the shared Folia community stage bridge.
///
/// The bridge projects timed words to `chars` for stage iframes and puts
/// `null` holes where a character has no word timing (spaces, punctuation,
/// inter-word gaps). Several Lizi-derived stages assume every entry is a
/// `{ c, t }` object and throw on the first null, which aborts their lyric
/// build (leaving the default 20-line timeline behind, so seeking far into a
/// song looks frozen until the next track reloads the stage). Fill holes with
/// the previous timed character (or line start for leading holes) before the
/// bridge builds its char objects. Applied when serving mod JS so existing
/// installs are fixed immediately and future downloads stay compatible.
const BRIDGE_NULL_CHAR_NEEDLE: &str =
    "if (times) chars = times.map((value, index) => value === null ? null : { c: text[index], t: value });";
const BRIDGE_NULL_CHAR_FILL: &str =
    "if (times) { var __fill = start; for (var __i = 0; __i < times.length; __i += 1) { if (times[__i] === null || times[__i] === undefined) times[__i] = __fill; else __fill = times[__i]; } chars = times.map(function(value, index) { return { c: text[index] == null ? '' : text[index], t: value }; }); }";

pub fn patch_served_mod_asset(rel: &std::path::Path, bytes: Vec<u8>) -> Vec<u8> {
    let is_js = rel
        .extension()
        .and_then(|e| e.to_str())
        .is_some_and(|e| e.eq_ignore_ascii_case("js") || e.eq_ignore_ascii_case("mjs"));
    if !is_js {
        return bytes;
    }
    match String::from_utf8(bytes) {
        Ok(text) => {
            if text.contains(BRIDGE_NULL_CHAR_NEEDLE) {
                text.replace(BRIDGE_NULL_CHAR_NEEDLE, BRIDGE_NULL_CHAR_FILL).into_bytes()
            } else {
                text.into_bytes()
            }
        }
        Err(err) => err.into_bytes(),
    }
}

fn cache_file() -> PathBuf {
    crate::style_pack::install_dir().join("folia-mods-catalog.json")
}

fn disabled_file() -> PathBuf {
    mods_dir().join(".disabled")
}

fn valid_id(id: &str) -> bool {
    !id.is_empty()
        && id.len() <= 64
        && id.bytes().all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-' || b == b'_')
}

fn write_cache_atomic(path: &std::path::Path, content: &str) {
    if let Some(parent) = path.parent() {
        let _ = std::fs::create_dir_all(parent);
    }
    let tmp = path.with_extension(format!("tmp-{}", std::process::id()));
    if std::fs::write(&tmp, content).is_ok() {
        let _ = std::fs::remove_file(path);
        if std::fs::rename(&tmp, path).is_err() {
            let _ = std::fs::remove_file(&tmp);
        }
    } else {
        let _ = std::fs::remove_file(&tmp);
    }
}

/// Writes a cache file only when its contents actually changed, avoiding a
/// rewrite of the same catalog JSON on every market refresh.
fn write_cache_if_changed(path: &std::path::Path, content: &str) {
    if std::fs::read_to_string(path).map(|old| old == content).unwrap_or(false) {
        return;
    }
    write_cache_atomic(path, content);
}

/// Fetches the live Folium market catalog, falling back to the last cached
/// copy when offline. Only community style (visualizer) mods are returned.
pub fn fetch_catalog() -> Result<Vec<MarketEntry>, String> {
    let url = format!("{MARKET_ORIGIN}/catalog.json");
    match jiyin_net::get_text(&url, std::time::Duration::from_secs(20), 8 * 1024 * 1024) {
        Ok(text) => parse_catalog(&text).map(|items| {
            if let Ok(saved) = serde_json::to_string(&items) {
                write_cache_if_changed(&cache_file(), &saved);
            }
            items
        }),
        Err(err) => {
            if let Ok(saved) = std::fs::read_to_string(cache_file()) {
                if let Ok(items) = serde_json::from_str::<Vec<MarketEntry>>(&saved) {
                    if !items.is_empty() {
                        return Ok(items);
                    }
                }
            }
            Err(format!("插件市场连接失败: {err}"))
        }
    }
}

/// Base origin + path directory for resolving relative catalog URLs.
fn source_base(source: &str) -> String {
    let clean = source.trim();
    let without_query = clean.split(['?', '#']).next().unwrap_or(clean);
    let stem = without_query.trim_end_matches('/');
    if stem.ends_with(".json") {
        match stem.rfind('/') {
            Some(pos) => format!("{}/", &stem[..pos]),
            None => format!("{MARKET_ORIGIN}/"),
        }
    } else {
        format!("{stem}/")
    }
}

fn github_raw_catalog(source: &str) -> Option<String> {
    let clean = source.trim().trim_end_matches('/').trim_end_matches(".git");
    let rest = clean
        .strip_prefix("https://github.com/")
        .or_else(|| clean.strip_prefix("http://github.com/"))?;
    let mut parts = rest.split('/');
    let owner = parts.next()?;
    let repo = parts.next()?;
    if parts.next().is_some() || owner.is_empty() || repo.is_empty() {
        return None;
    }
    Some(format!("https://raw.githubusercontent.com/{owner}/{repo}/HEAD/catalog.json"))
}

fn custom_catalog_cache(url: &str) -> PathBuf {
    use std::hash::{Hash, Hasher};
    let mut hasher = std::collections::hash_map::DefaultHasher::new();
    url.hash(&mut hasher);
    crate::style_pack::install_dir().join(format!("folia-mods-catalog-{:016x}.json", hasher.finish()))
}

fn fetch_catalog_url(url: &str) -> Result<Vec<MarketEntry>, String> {
    let timeout = std::time::Duration::from_secs(20);
    let max = 8 * 1024 * 1024;
    let fetched = if jiyin_net::is_github_url(url) {
        jiyin_net::get_github_text(url, timeout, max).map_err(|err| format!("{url}: {err}"))
    } else {
        jiyin_net::get_text(url, timeout, max).map_err(|err| format!("{url}: {err}"))
    };
    match fetched {
        Ok(text) => {
            let items = parse_catalog_with_base(&text, &source_base(url))?;
            if let Ok(saved) = serde_json::to_string(&items) {
                write_cache_if_changed(&custom_catalog_cache(url), &saved);
            }
            Ok(items)
        }
        Err(err) => {
            if let Ok(saved) = std::fs::read_to_string(custom_catalog_cache(url)) {
                if let Ok(items) = serde_json::from_str::<Vec<MarketEntry>>(&saved) {
                    return Ok(items);
                }
            }
            Err(err)
        }
    }
}

/// Fetches the built-in Folia catalog plus every custom stage community link.
/// Custom sources are fetched in parallel and cached per URL so one slow or
/// offline community never blocks the others or loses its last known list.
pub fn fetch_catalog_sources(custom: &[String]) -> (Vec<MarketEntry>, Vec<String>) {
    let mut unique: Vec<String> = Vec::new();
    for source in custom {
        let source = source.trim();
        if !source.is_empty() && !unique.iter().any(|s| s == source) {
            unique.push(source.to_string());
        }
    }
    let (builtin, fetched): (
        Result<Vec<MarketEntry>, String>,
        Vec<(String, Result<Vec<MarketEntry>, String>)>,
    ) = std::thread::scope(|scope| {
        let builtin_handle = scope.spawn(fetch_catalog);
        let handles: Vec<_> = unique
            .into_iter()
            .map(|source| {
                scope.spawn(move || {
                    let url = if jiyin_net::is_github_url(&source) {
                        github_raw_catalog(&source).unwrap_or_else(|| source.clone())
                    } else {
                        source.clone()
                    };
                    let result = fetch_catalog_url(&url);
                    (source, result)
                })
            })
            .collect();
        let fetched = handles.into_iter().filter_map(|handle| handle.join().ok()).collect();
        let builtin = builtin_handle
            .join()
            .unwrap_or_else(|_| Err("Folia 插件市场加载线程异常退出".into()));
        (builtin, fetched)
    });
    let mut items = Vec::new();
    let mut warnings = Vec::new();
    let mut seen = HashSet::new();
    match builtin {
        Ok(list) => {
            for entry in list {
                if seen.insert(entry.id.clone()) {
                    items.push(entry);
                }
            }
        }
        Err(err) => warnings.push(err),
    }
    for (source, result) in fetched {
        match result {
            Ok(list) => {
                for entry in list {
                    if seen.insert(entry.id.clone()) {
                        items.push(entry);
                    }
                }
            }
            Err(err) => warnings.push(format!("{source}: {err}")),
        }
    }
    (items, warnings)
}

fn parse_catalog(text: &str) -> Result<Vec<MarketEntry>, String> {
    parse_catalog_with_base(text, &format!("{MARKET_ORIGIN}/"))
}

fn parse_catalog_with_base(text: &str, base: &str) -> Result<Vec<MarketEntry>, String> {
    let raw: serde_json::Value = serde_json::from_str(text).map_err(|e| format!("解析插件市场目录失败: {e}"))?;
    let mut out = Vec::new();
    let Some(mods) = raw.get("mods").and_then(|v| v.as_array()) else {
        return Ok(out);
    };
    for m in mods {
        let category = m.get("category").and_then(|v| v.as_str()).unwrap_or("");
        if category != "visualizer" {
            continue;
        }
        let kind = m.get("kind").and_then(|v| v.as_str()).unwrap_or("standard");
        if kind != "standard" {
            continue;
        }
        let Some(id) = m.get("id").and_then(|v| v.as_str()) else { continue };
        if !valid_id(id) {
            continue;
        }
        let Some(dl) = m.get("download") else { continue };
        let Some(path) = dl.get("url").and_then(|v| v.as_str()) else { continue };
        let sha = dl.get("sha256").and_then(|v| v.as_str()).unwrap_or("").to_string();
        let size = dl.get("size").and_then(|v| v.as_u64()).unwrap_or(0);
        let download_url = absolute_url_with_base(path, base);
        let preview_url = m
            .get("preview")
            .and_then(|p| p.get("url"))
            .and_then(|v| v.as_str())
            .map(|p| absolute_url_with_base(p, base))
            .unwrap_or_default();
        out.push(MarketEntry {
            id: id.to_string(),
            name: m.get("name").and_then(|v| v.as_str()).unwrap_or(id).to_string(),
            version: m.get("version").and_then(|v| v.as_str()).unwrap_or("1.0.0").to_string(),
            author: m.get("author").and_then(|v| v.as_str()).unwrap_or("").to_string(),
            description: m.get("description").and_then(|v| v.as_str()).unwrap_or("").to_string(),
            download_url,
            sha256: sha,
            size,
            preview_url,
            category: category.to_string(),
        });
    }
    Ok(out)
}

fn absolute_url_with_base(path: &str, base: &str) -> String {
    if path.starts_with("http://") || path.starts_with("https://") {
        path.to_string()
    } else if path.starts_with('/') {
        let origin = if let Some(pos) = base.find("://") {
            let rest = &base[pos + 3..];
            match rest.find('/') {
                Some(slash) => &base[..pos + 3 + slash],
                None => base.trim_end_matches('/'),
            }
        } else {
            base.trim_end_matches('/')
        };
        format!("{origin}{path}")
    } else {
        format!("{}{}", base.trim_end_matches('/'), format!("/{path}"))
    }
}

fn disabled_cache() -> &'static Mutex<Option<HashSet<String>>> {
    static CACHE: OnceLock<Mutex<Option<HashSet<String>>>> = OnceLock::new();
    CACHE.get_or_init(|| Mutex::new(None))
}

fn disabled_ids() -> HashSet<String> {
    {
        let guard = disabled_cache().lock().unwrap_or_else(|e| e.into_inner());
        if let Some(set) = guard.as_ref() {
            return set.clone();
        }
    }
    let set: HashSet<String> = std::fs::read_to_string(disabled_file())
        .map(|s| s.lines().map(|l| l.trim().to_string()).filter(|l| !l.is_empty()).collect())
        .unwrap_or_default();
    let mut guard = disabled_cache().lock().unwrap_or_else(|e| e.into_inner());
    *guard = Some(set.clone());
    set
}

pub fn is_enabled(id: &str) -> bool {
    !disabled_ids().contains(id)
}

pub fn set_enabled(id: &str, enabled: bool) {
    let _ = std::fs::create_dir_all(mods_dir());
    let mut set = disabled_ids();
    if enabled {
        set.remove(id);
    } else {
        set.insert(id.to_string());
    }
    let mut lines: Vec<&String> = set.iter().collect();
    lines.sort();
    let text = lines.iter().map(|s| s.as_str()).collect::<Vec<_>>().join("\n");
    write_cache_atomic(&disabled_file(), &text);
    *disabled_cache().lock().unwrap_or_else(|e| e.into_inner()) = Some(set);
    *installed_mods_cache().lock().unwrap_or_else(|e| e.into_inner()) = None;
    *style_modes_cache().lock().unwrap_or_else(|e| e.into_inner()) = None;
    tuning_cache().lock().unwrap_or_else(|e| e.into_inner()).clear();
    mod_params_cache().lock().unwrap_or_else(|e| e.into_inner()).clear();
}

/// Installed mod ids (fast directory scan, no JSON parsing).
pub fn installed_ids() -> Vec<String> {
    let mut out = Vec::new();
    if let Ok(rd) = std::fs::read_dir(mods_dir()) {
        for entry in rd.flatten() {
            if !entry.file_type().map(|t| t.is_dir()).unwrap_or(false) {
                continue;
            }
            let id = entry.file_name().to_string_lossy().to_string();
            if id.starts_with('.') || !valid_id(&id) {
                continue;
            }
            if entry.path().join("mod.json").is_file() {
                out.push(id);
            }
        }
    }
    out.sort();
    out
}

pub fn is_installed(id: &str) -> bool {
    valid_id(id) && mods_dir().join(id).join("mod.json").is_file()
}

fn manifest_cache() -> &'static Mutex<HashMap<String, Arc<serde_json::Value>>> {
    static CACHE: OnceLock<Mutex<HashMap<String, Arc<serde_json::Value>>>> = OnceLock::new();
    CACHE.get_or_init(|| Mutex::new(HashMap::new()))
}

fn manifest_value(id: &str) -> Option<Arc<serde_json::Value>> {
    {
        let guard = manifest_cache().lock().unwrap_or_else(|e| e.into_inner());
        if let Some(value) = guard.get(id) {
            return Some(value.clone());
        }
    }
    let text = std::fs::read_to_string(mods_dir().join(id).join("mod.json")).ok()?;
    let value = Arc::new(serde_json::from_str::<serde_json::Value>(&text).ok()?);
    let mut guard = manifest_cache().lock().unwrap_or_else(|e| e.into_inner());
    if guard.len() < 256 {
        guard.insert(id.to_string(), value.clone());
    }
    Some(value)
}

fn installed_mods_cache() -> &'static Mutex<Option<Vec<InstalledMod>>> {
    static CACHE: OnceLock<Mutex<Option<Vec<InstalledMod>>>> = OnceLock::new();
    CACHE.get_or_init(|| Mutex::new(None))
}

/// Drops the cached installed-mod list so the next read rescans disk. Called
/// after every install / uninstall / enable change.
pub fn invalidate_installed_cache() {
    *installed_mods_cache().lock().unwrap_or_else(|e| e.into_inner()) = None;
    *style_modes_cache().lock().unwrap_or_else(|e| e.into_inner()) = None;
    manifest_cache().lock().unwrap_or_else(|e| e.into_inner()).clear();
    tuning_cache().lock().unwrap_or_else(|e| e.into_inner()).clear();
    mod_params_cache().lock().unwrap_or_else(|e| e.into_inner()).clear();
}

fn installed_mods_uncached() -> Vec<InstalledMod> {
    let disabled = disabled_ids();
    installed_ids()
        .into_iter()
        .filter_map(|id| {
            let m = manifest_value(&id)?;
            let client = m.get("client").and_then(|v| v.as_str()).unwrap_or("");
            if client.is_empty() {
                return None;
            }
            Some(InstalledMod {
                name: m.get("name").and_then(|v| v.as_str()).unwrap_or(&id).to_string(),
                version: m.get("version").and_then(|v| v.as_str()).unwrap_or("").to_string(),
                author: m.get("author").and_then(|v| v.as_str()).unwrap_or("").to_string(),
                description: m.get("description").and_then(|v| v.as_str()).unwrap_or("").to_string(),
                enabled: !disabled.contains(&id),
                id,
            })
        })
        .collect()
}

pub fn installed_mods() -> Vec<InstalledMod> {
    if let Ok(guard) = installed_mods_cache().lock() {
        if let Some(cached) = guard.as_ref() {
            return cached.clone();
        }
    }
    let mods = installed_mods_uncached();
    if let Ok(mut guard) = installed_mods_cache().lock() {
        *guard = Some(mods.clone());
    }
    mods
}

/// Installs a catalog package into the Folia mods folder. The zip is verified
/// against the catalog's SHA-256 and size before it is unpacked.
pub fn install(entry: &MarketEntry) -> Result<String, String> {
    if !valid_id(&entry.id) {
        return Err("无效的插件 ID".into());
    }
    let dir = mods_dir();
    let _ = std::fs::create_dir_all(&dir);
    // Stream to a temporary file and verify its SHA-256 as a file stream:
    // large style packages never occupy a matching Vec in RAM.
    let tmp = dir.join(format!(".download-{}.zip", entry.id));
    let result = (|| {
        let size = jiyin_net::download_to_file(
            &entry.download_url,
            &tmp,
            std::time::Duration::from_secs(180),
            160 * 1024 * 1024,
        )
        .map_err(|e| format!("下载失败: {e}"))?;
        if entry.size > 0 && size != entry.size {
            return Err(format!("插件包大小不匹配（{size} != {}）", entry.size));
        }
        if !entry.sha256.is_empty() {
            let digest = sha256_file(&tmp).map_err(|e| format!("校验插件包失败: {e}"))?;
            if !digest.eq_ignore_ascii_case(&entry.sha256) {
                return Err("插件包校验失败（SHA-256 不匹配）".into());
            }
        }
        let staging = dir.join(format!(".staging-{}", entry.id));
        let _ = std::fs::remove_dir_all(&staging);
        std::fs::create_dir_all(&staging).map_err(|e| format!("创建安装目录失败: {e}"))?;
        if let Err(err) = extract_zip(&tmp, &staging, &entry.id) {
            let _ = std::fs::remove_dir_all(&staging);
            return Err(err);
        }
        let target = dir.join(&entry.id);
        let backup = dir.join(format!(".backup-{}", entry.id));
        if backup.exists() && !target.exists() {
            let _ = std::fs::rename(&backup, &target);
        }
        let _ = std::fs::remove_dir_all(&backup);
        let had_target = target.exists();
        if had_target {
            if let Err(e) = std::fs::rename(&target, &backup) {
                let _ = std::fs::remove_dir_all(&staging);
                return Err(format!("无法替换旧插件: {e}"));
            }
        }
        if let Err(e) = std::fs::rename(&staging, &target) {
            let _ = std::fs::remove_dir_all(&staging);
            if had_target {
                let _ = std::fs::rename(&backup, &target);
            }
            return Err(format!("安装插件失败: {e}"));
        }
        if had_target {
            let _ = std::fs::remove_dir_all(&backup);
        }
        invalidate_installed_cache();
        set_enabled(&entry.id, true);
        Ok(entry.id.clone())
    })();
    let _ = std::fs::remove_file(&tmp);
    result
}

fn extract_zip(zip_path: &Path, staging: &PathBuf, expect_id: &str) -> Result<(), String> {
    let file = std::fs::File::open(zip_path).map_err(|e| format!("打开插件包失败: {e}"))?;
    let mut archive = zip::ZipArchive::new(file).map_err(|e| format!("无效的插件包: {e}"))?;
    if archive.len() > 3000 {
        return Err("插件包文件数量异常".into());
    }
    // Find the mod root (the folder holding mod.json, or the zip root).
    let mut names: Vec<String> = Vec::new();
    for i in 0..archive.len() {
        let f = archive.by_index(i).map_err(|e| format!("读取插件包失败: {e}"))?;
        let Some(p) = f.enclosed_name() else { continue };
        names.push(p.to_string_lossy().replace('\\', "/"));
    }
    let manifest_name = names
        .iter()
        .filter(|n| *n == "mod.json" || n.ends_with("/mod.json"))
        .min_by_key(|n| n.matches('/').count())
        .cloned()
        .ok_or_else(|| "插件包缺少 mod.json".to_string())?;
    let prefix = match manifest_name.rsplit_once('/') {
        Some((p, _)) => format!("{p}/"),
        None => String::new(),
    };
    const MAX_UNPACKED: u64 = 200 * 1024 * 1024;
    let mut total: u64 = 0;
    for i in 0..archive.len() {
        let mut f = archive.by_index(i).map_err(|e| format!("读取插件包失败: {e}"))?;
        let Some(p) = f.enclosed_name() else { continue };
        let name = p.to_string_lossy().replace('\\', "/");
        if !prefix.is_empty() && !name.starts_with(&prefix) {
            continue;
        }
        let rel = &name[prefix.len()..];
        if rel.is_empty() {
            continue;
        }
        let out = staging.join(rel);
        if f.is_dir() {
            let _ = std::fs::create_dir_all(&out);
            continue;
        }
        if let Some(parent) = out.parent() {
            std::fs::create_dir_all(parent).map_err(|e| format!("解压失败: {e}"))?;
        }
        let mut outfile = std::fs::File::create(&out).map_err(|e| format!("写入插件文件失败: {e}"))?;
        let remaining = MAX_UNPACKED.saturating_sub(total);
        let written = std::io::copy(&mut f.by_ref().take(remaining + 1), &mut outfile)
            .map_err(|e| format!("解压失败: {e}"))?;
        total = total.saturating_add(written);
        if total > MAX_UNPACKED {
            return Err("插件包解压后过大".into());
        }
    }
    let manifest: serde_json::Value = serde_json::from_str(
        &std::fs::read_to_string(staging.join("mod.json")).map_err(|e| format!("读取 mod.json 失败: {e}"))?,
    )
    .map_err(|e| format!("解析 mod.json 失败: {e}"))?;
    let id = manifest.get("id").and_then(|v| v.as_str()).unwrap_or("");
    if id != expect_id {
        return Err(format!("插件 ID 不匹配（{id} != {expect_id}）"));
    }
    let client = manifest.get("client").and_then(|v| v.as_str()).unwrap_or("");
    if client.is_empty() || !staging.join(client).is_file() {
        return Err("插件缺少客户端入口文件".into());
    }
    Ok(())
}

pub fn remove(id: &str) {
    if !valid_id(id) {
        return;
    }
    let _ = std::fs::remove_dir_all(mods_dir().join(id));
    let _ = std::fs::remove_dir_all(mods_dir().join(format!(".staging-{id}")));
    invalidate_installed_cache();
}

/// Snapshot of enabled installed mods for the Folia runtime's `window.electron.mods`.
pub fn runtime_mods() -> Vec<serde_json::Value> {
    let mut out = Vec::new();
    for m in installed_mods() {
        if !m.enabled {
            continue;
        }
        let Some(manifest) = manifest_value(&m.id) else { continue };
        let client = manifest.get("client").and_then(|v| v.as_str()).unwrap_or("");
        if client.is_empty() || client.contains("..") {
            continue;
        }
        let client_path = format!("/jiyin-mods/{}/{}", m.id, client.trim_start_matches('/'));
        let experimental: Vec<String> = manifest
            .get("experimental")
            .and_then(|v| v.as_array())
            .map(|a| a.iter().filter_map(|v| v.as_str().map(|s| s.to_string())).collect())
            .unwrap_or_default();
        let embed: Vec<String> = manifest
            .get("embedOrigins")
            .and_then(|v| v.as_array())
            .map(|a| a.iter().filter_map(|v| v.as_str().map(|s| s.to_string())).collect())
            .unwrap_or_default();
        out.push(serde_json::json!({
            "id": m.id,
            "name": m.name,
            "version": m.version,
            "author": m.author,
            "description": m.description,
            "permissions": [],
            "status": "loaded",
            "error": null,
            "enabled": true,
            "trustStale": false,
            "signature": { "status": "verified" },
            "devSource": false,
            "experimental": experimental,
            "embedOrigins": embed,
            "folia": manifest.get("folia").cloned().unwrap_or(serde_json::json!(1)),
            "hasMain": false,
            "clientPath": client_path,
            "loadOrder": 0,
        }));
    }
    out
}

/// Mod ids needed to render `style`: the style mod itself, plus any enabled
/// tuning mods targeting a builtin style. Loading only these (instead of every
/// installed mod in sequence) makes heavy-stage startup and style switches
/// immediate even with dozens of community styles installed.
pub fn mod_ids_for_style(style: &str) -> Vec<String> {
    let mut ids = std::collections::BTreeSet::new();
    if let Some(rest) = style.strip_prefix("mod:") {
        if let Some(mod_id) = rest.split(':').next() {
            if valid_id(mod_id) {
                ids.insert(mod_id.to_string());
            }
        }
    } else if !style.trim().is_empty() {
        for (full_id, _) in tuning_mods_for_style(style) {
            if let Some((mod_id, _)) = full_id.split_once(':') {
                if valid_id(mod_id) {
                    ids.insert(mod_id.to_string());
                }
            }
        }
    }
    ids.into_iter().collect()
}

/// Snapshot of enabled installed mods limited to the ones required by `style`.
/// An empty style (page booted before the host config arrived) falls back to
/// the full enabled list so late configs still find their mod.
pub fn runtime_mods_for_style(style: &str) -> Vec<serde_json::Value> {
    if style.trim().is_empty() {
        return runtime_mods();
    }
    let ids = mod_ids_for_style(style);
    if ids.is_empty() {
        return Vec::new();
    }
    runtime_mods()
        .into_iter()
        .filter(|m| {
            m.get("id")
                .and_then(|v| v.as_str())
                .map(|id| ids.iter().any(|wanted| wanted == id))
                .unwrap_or(false)
        })
        .collect()
}

fn style_modes_cache() -> &'static Mutex<Option<Vec<ModStyle>>> {
    static CACHE: OnceLock<Mutex<Option<Vec<ModStyle>>>> = OnceLock::new();
    CACHE.get_or_init(|| Mutex::new(None))
}

fn tuning_cache() -> &'static Mutex<HashMap<String, Vec<(String, Vec<ModParam>)>>> {
    static CACHE: OnceLock<Mutex<HashMap<String, Vec<(String, Vec<ModParam>)>>>> = OnceLock::new();
    CACHE.get_or_init(|| Mutex::new(HashMap::new()))
}

fn mod_params_cache() -> &'static Mutex<HashMap<String, Vec<ModParam>>> {
    static CACHE: OnceLock<Mutex<HashMap<String, Vec<ModParam>>>> = OnceLock::new();
    CACHE.get_or_init(|| Mutex::new(HashMap::new()))
}

/// Visualizer modes contributed by installed + enabled community style mods.
/// Mode ids follow Folia's own prefix rule: `mod:<modId>:<registeredId>`.
pub fn style_modes() -> Vec<ModStyle> {
    if let Ok(guard) = style_modes_cache().lock() {
        if let Some(cached) = guard.as_ref() {
            return cached.clone();
        }
    }
    let modes = style_modes_uncached();
    if let Ok(mut guard) = style_modes_cache().lock() {
        *guard = Some(modes.clone());
    }
    modes
}

fn style_modes_uncached() -> Vec<ModStyle> {
    let mut out = Vec::new();
    for m in installed_mods() {
        if !m.enabled {
            continue;
        }
        let Some(manifest) = manifest_value(&m.id) else { continue };
        let client = manifest.get("client").and_then(|v| v.as_str()).unwrap_or("");
        if client.is_empty() {
            continue;
        }
        let dir = mods_dir().join(&m.id);
        let path = dir.join(client);
        let Ok(text) = std::fs::read_to_string(path) else { continue };
        let mut modes = parse_visualizer_modes(&text, &m.name);
        if modes.is_empty() {
            // Mods may register through a helper split into another module
            // (e.g. lizi's `registerLiziStage` in bridge.mjs). Walk the mod
            // directory shallowly until we find the registration call.
            let mut stack = vec![dir.clone()];
            let mut depth_guard = 0usize;
            while let Some(d) = stack.pop() {
                depth_guard += 1;
                if depth_guard > 24 { break; }
                let Ok(rd) = std::fs::read_dir(&d) else { continue };
                for ent in rd.flatten() {
                    let p = ent.path();
                    let name = ent.file_name().to_string_lossy().to_string();
                    if p.is_dir() {
                        if name != "tests" && name != "node_modules" && name != "lib" || name == "lib" {
                            if name != "tests" && name != "node_modules" && stack.len() < 16 { stack.push(p); }
                        }
                        continue;
                    }
                    if !(name.ends_with(".mjs") || name.ends_with(".js")) { continue; }
                    let Ok(src) = std::fs::read_to_string(&p) else { continue };
                    let found = parse_visualizer_modes(&src, &m.name);
                    if !found.is_empty() { modes = found; break; }
                }
                if !modes.is_empty() { break; }
            }
        }
        let mut seen = std::collections::HashSet::new();
        for (mode, zh, en) in modes {
            let mode_id = format!("mod:{}:{}", m.id, mode);
            if seen.insert(mode_id.clone()) {
                out.push(ModStyle {
                    mode_id,
                    mod_id: m.id.clone(),
                    label_zh: zh,
                    label_en: en,
                });
            }
        }
    }
    out
}

fn parse_visualizer_modes(text: &str, fallback: &str) -> Vec<(String, String, String)> {
    let mut out = Vec::new();
    let bytes = text.as_bytes();
    let mut from = 0usize;
    while let Some(rel) = text[from..].find("visualizers") {
        let idx = from + rel;
        from = idx + 11;
        // `.register` should follow within a few dozen bytes.
        let window_end = utf8_floor(text, idx + 80);
        let Some(reg_rel) = text[idx..window_end].find("register") else { continue };
        let reg = idx + reg_rel;
        let end = utf8_floor(text, reg + 2200);
        let chunk = &text[reg..end];
        let Some((mode, _)) = find_js_string_key(chunk, "id", 0) else { continue };
        if mode.is_empty()
            || !mode.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
        {
            continue;
        }
        let mut zh = String::new();
        let mut en = String::new();
        if let Some((v1, v2)) = parse_first_call_strings(chunk, "label") {
            zh = if !v1.is_empty() { v1 } else { v2.clone() };
            en = v2;
        }
        if en.is_empty() {
            if let Some((v, _)) = find_js_string_key(chunk, "label", 0) {
                en = v;
                if zh.is_empty() { zh = en.clone(); }
            }
        }
        if en.is_empty() {
            en = fallback.to_string();
        }
        if zh.is_empty() {
            zh = en.clone();
        }
        out.push((mode, zh, en));
    }
    if out.is_empty() {
        // Wrapper helpers such as `registerLiziStage(folium, { id: 'stage', ... })`.
        let mut from = 0usize;
        while let Some(rel) = text[from..].find("register") {
            let abs = from + rel;
            from = abs + 8;
            let win = utf8_floor(text, abs + 180);
            if win <= abs { continue; }
            let Some(ob) = text[abs..win].find('{') else { continue };
            let brace = abs + ob;
            let Some(chunk) = balanced_slice(text, brace, '{', '}') else { continue };
            let Some((mode, _)) = find_js_string_key(chunk, "id", 0) else { continue };
            if mode.is_empty() || !mode.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_') { continue; }
            if !out.iter().any(|(m, _, _): &(String, String, String)| m == &mode) {
                out.push((mode, fallback.to_string(), fallback.to_string()));
            }
        }
    }
    out
}

fn parse_first_call_strings(chunk: &str, func: &str) -> Option<(String, String)> {
    let needle = format!("{func}(");
    let pos = chunk.find(&needle)? + needle.len() - 1;
    let inner = balanced_slice(chunk, pos, '(', ')')?;
    let inner = &inner[1..inner.len() - 1];
    let bytes = inner.as_bytes();
    let mut vals: Vec<String> = Vec::new();
    let mut i = 0usize;
    while i < bytes.len() && vals.len() < 2 {
        let c = bytes[i];
        if c == b'\'' || c == b'"' || c == b'`' {
            let q = c;
            let start = i + 1;
            let mut j = start;
            while j < bytes.len() {
                if bytes[j] == b'\\' { j += 2; continue; }
                if bytes[j] == q { break; }
                j += 1;
            }
            vals.push(inner[start..utf8_floor(inner, j.min(bytes.len()))].to_string());
            i = j + 1;
        } else {
            i += 1;
        }
    }
    if vals.is_empty() {
        None
    } else {
        let second = vals.get(1).cloned().unwrap_or_else(|| vals[0].clone());
        Some((vals[0].clone(), second))
    }
}

fn find_js_string_key(chunk: &str, key: &str, from: usize) -> Option<(String, usize)> {
    let needle = format!("{key}:");
    let needle_q = format!("{key} :");
    let pos = chunk[from..].find(&needle).map(|p| from + p + needle.len()).or_else(|| {
        chunk[from..].find(&needle_q).map(|p| from + p + needle_q.len())
    })?;
    let rest = chunk[pos..].trim_start();
    let quote = rest.chars().next()?;
    if quote != '\'' && quote != '"' && quote != '`' {
        return None;
    }
    let after = &rest[quote.len_utf8()..];
    let end = after.find(quote)?;
    let value = after[..end].to_string();
    Some((value, pos + end))
}

fn write_mods_js_header() -> String {
    // helper kept for server side tests only
    String::new()
}

/// JavaScript shim injected before Folia's bundle. It publishes the tiny
/// subset of the Electron mod bridge the renderer's client loader needs.
pub fn bridge_script() -> &'static str {
    r#"(function(){
  try {
    var raw = '[]';
    try {
      var xhr = new XMLHttpRequest();
      xhr.open('GET', '/jiyin-mod-list.json', false);
      xhr.send(null);
      if (xhr.status >= 200 && xhr.status < 300) raw = xhr.responseText || '[]';
    } catch (e) {}
    var list = [];
    try {
      list = JSON.parse(raw) || [];
      for (var i = 0; i < list.length; i++) {
        var m = list[i];
        if (m.clientPath) m.clientUrl = window.location.origin + m.clientPath;
      }
    } catch (e) { list = []; }
    var noop = function(){};
    var ok = function(v){ return Promise.resolve(v); };
    var api = {
      listMods: function(){ return ok({ mods: list, ffmpeg: { available: false, path: null, version: null, candidates: [] }, directories: [], startSkipped: false }); },
      getModCallStats: function(){ return ok({ stats: {} }); },
      reportModsStartSettled: function(){ return ok(); },
      reportModsStartAlive: function(){ return ok(); },
      setModEnabled: function(){ return ok({ ok: false, error: 'managed-by-host', mods: list }); },
      reloadMods: function(){ return ok(list); },
      unsubscribeModsState: noop,
      subscribeModsState: noop,
      onModsStateChanged: function(){ return noop; },
      onModLog: function(){ return noop; },
      getFfmpegStatus: function(){ return ok({ available: false, path: null, version: null, candidates: [] }); },
      openModsDirectory: function(){ return ok({ ok: false, error: 'no-electron-bridge' }); },
      installModFromZip: function(){ return ok({ ok: false, error: 'no-electron-bridge' }); },
      invokeModStorage: function(){ return ok({ ok: false, error: 'no-electron-bridge' }); },
      invokeModSecrets: function(){ return ok({ ok: false, error: 'no-electron-bridge' }); },
      invokeModNetFetch: function(){ return ok({ ok: false, error: 'no-electron-bridge' }); },
      invokeModPickFile: function(){ return ok({ ok: false, error: 'no-electron-bridge' }); },
      invokeModRestoreFile: function(){ return ok({ ok: false, error: 'no-electron-bridge' }); },
      invokeModReleaseFile: function(){ return ok({ ok: false, error: 'no-electron-bridge' }); },
      pushRuntimeSnapshot: noop,
      getModStorageUsage: function(){ return ok({ ok: false, error: 'no-electron-bridge' }); },
      clearModCache: function(){ return ok({ ok: false, error: 'no-electron-bridge' }); },
      subscribeExportProgress: noop,
      subscribeModLogs: noop,
      subscribeModRpcMessages: noop,
      subscribeModSecretChanges: noop,
      getSourceStates: function(){ return ok({ ok: true, states: {}, sources: [], hasSourceMods: false, sourcesOnboarding: false, externalSources: {} }); },
      reportSourcesRegistered: function(){ return ok({ ok: true }); }
    };
    // Folia's web bundle probes dozens of optional Electron preload methods via
    // `window.electron?.foo()`. Defining `window.electron` without them throws
    // inside React render and blanks the whole stage, so expose a callable
    // fallback for every method we do not implement here.
    var hostElectron = window.electron || {};
    try { Object.defineProperty(hostElectron, 'mods', { value: api, configurable: true, writable: true }); } catch (e) { hostElectron.mods = api; }
    var asyncNoop = function(){ return Promise.resolve(undefined); };
    var falseAsync = function(){ return Promise.resolve(false); };
    var offNoop = function(){ return function(){}; };
    window.electron = new Proxy(hostElectron, {
      get: function(t, p){
        if (p in t) return t[p];
        if (p === 'platform') return 'win32';
        if (p === 'hasNativeTrafficLights' || p === 'isLinuxX11' || p === 'nativeBlurSupported' || p === 'isWindowFullscreen' || p === 'isWindowMaximized') return falseAsync;
        if (p === 'ipcRenderer') return { invoke: asyncNoop, send: function(){}, on: offNoop, once: offNoop, removeListener: function(){}, removeAllListeners: function(){} };
        if (typeof p === 'string' && (p.indexOf('on') === 0 || p.indexOf('subscribe') === 0)) return offNoop;
        return asyncNoop;
      }
    });
    window.__jiyinFoliaMods = list;
    // Live bridge for tuning-mod multipliers (K3Panel etc.): poll the host's
    // visualizerTunings projection and notify Folia's renderer subscribers.
    var pullTunings = function(){
      try {
        var x = new XMLHttpRequest();
        x.open('GET', '/jiyin-mod-params.json', true);
        x.onload = function(){
          try {
            var o = JSON.parse(x.responseText || '{}');
            if (typeof window.__jiyinApplyModParams === 'function') window.__jiyinApplyModParams(o);
            window.dispatchEvent(new CustomEvent('jiyin-tunings-changed'));
          } catch (e) {}
        };
        x.send(null);
      } catch (e) {}
    };
    pullTunings();
    setInterval(pullTunings, 350);
  } catch (e) {}
})();"#
}

fn sha256_file(path: &Path) -> Result<String, String> {
    use sha2::{Digest, Sha256};
    let mut file = std::fs::File::open(path).map_err(|e| e.to_string())?;
    let mut hasher = Sha256::new();
    let mut buf = [0u8; 64 * 1024];
    loop {
        let n = file.read(&mut buf).map_err(|e| e.to_string())?;
        if n == 0 {
            break;
        }
        hasher.update(&buf[..n]);
    }
    let digest = hasher.finalize();
    let mut out = String::with_capacity(64);
    for byte in digest {
        out.push_str(&format!("{byte:02x}"));
    }
    Ok(out)
}
#[derive(Clone, Debug)]
pub struct ModParam {
    pub key: String,
    pub kind: String,
    pub default: f32,
    pub default_str: String,
    pub min: f32,
    pub max: f32,
    pub step: f32,
    pub label_zh: String,
    pub label_en: String,
    pub options: Vec<(String, String, String)>,
}

/// Reads tuning descriptors from the active community style's client bundle
/// (`settings: [...]` or `const SETTINGS = [...]` passed to
/// `folium.registries.visualizers.register`). These are the same definitions
/// Folia itself would render; values live in `heavy_stage_params` and are sent
/// back inside `visualizerTunings[modeId]`, so the mod's renderer reads them
/// through Folia's normal tuning pipeline.
pub fn mod_params(mode_id: &str) -> Vec<ModParam> {
    if let Ok(cache) = mod_params_cache().lock() {
        if let Some(hit) = cache.get(mode_id) {
            return hit.clone();
        }
    }
    let parsed = mod_params_uncached(mode_id);
    if let Ok(mut cache) = mod_params_cache().lock() {
        cache.insert(mode_id.to_string(), parsed.clone());
    }
    parsed
}

fn mod_params_uncached(mode_id: &str) -> Vec<ModParam> {
    let Some(rest) = mode_id.strip_prefix("mod:") else { return Vec::new() };
    let mut parts = rest.splitn(2, ':');
    let mod_id = parts.next().unwrap_or("");
    let reg_id = parts.next().unwrap_or("");
    if !valid_id(mod_id) || reg_id.is_empty() {
        return Vec::new();
    }
    let Some(manifest) = manifest_value(mod_id) else { return Vec::new() };
    let client = manifest.get("client").and_then(|v| v.as_str()).unwrap_or("");
    if client.is_empty() {
        return Vec::new();
    }
    let Ok(text) = std::fs::read_to_string(mods_dir().join(mod_id).join(client)) else {
        return Vec::new();
    };
    parse_mod_params(&text, reg_id, &mods_dir().join(mod_id))
}

fn find_const_array_pos(text: &str, ident: &str) -> Option<usize> {
    let mut from = 0usize;
    while let Some(p) = text[from..].find(ident) {
        let abs = from + p;
        from = abs + ident.len();
        let prev_ok = abs == 0 || {
            let b = text.as_bytes()[abs - 1];
            !(b.is_ascii_alphanumeric() || b == b'_' || b == b'$')
        };
        if !prev_ok { continue; }
        let after = abs + ident.len();
        if !text.is_char_boundary(after) { continue; }
        let tail = text[after..].trim_start();
        if !tail.starts_with('=') { continue; }
        let rest = tail[1..].trim_start();
        if !rest.starts_with('[') { continue; }
        let lead = (text[after..].len() - tail.len()) + 1 + (tail[1..].len() - rest.len());
        return Some(after + lead);
    }
    None
}

fn find_const_object<'a>(text: &'a str, ident: &str) -> Option<&'a str> {
    let mut from = 0usize;
    while let Some(p) = text[from..].find(ident) {
        let abs = from + p;
        from = abs + ident.len();
        let prev_ok = abs == 0 || {
            let b = text.as_bytes()[abs - 1];
            !(b.is_ascii_alphanumeric() || b == b'_' || b == b'$')
        };
        if !prev_ok { continue; }
        let after = abs + ident.len();
        if !text.is_char_boundary(after) { continue; }
        let tail = text[after..].trim_start();
        if !tail.starts_with('=') { continue; }
        let rest = tail[1..].trim_start();
        if !rest.starts_with('{') { continue; }
        let lead = (text[after..].len() - tail.len()) + 1 + (tail[1..].len() - rest.len());
        let pos = after + lead;
        if let Some(obj) = balanced_slice(text, pos, '{', '}') {
            return Some(obj);
        }
    }
    None
}

fn read_raw_js_value(val: &str) -> String {
    let t = val.trim_start();
    let Some(q) = t.chars().next() else { return String::new() };
    if q == '\'' || q == '"' || q == '`' {
        if let Some(s) = read_js_value(t) { return s; }
        return String::new();
    }
    t.chars().take_while(|c| !c.is_whitespace() && *c != ',' && *c != '}' && *c != ']').collect()
}

fn raw_prop_value(obj: &str, key: &str) -> Option<String> {
    let pos = find_top_prop(obj, key)?;
    let s = read_raw_js_value(&obj[pos..]);
    if s.is_empty() { None } else { Some(s) }
}

fn resolve_string_value(raw: &str, scope: &str) -> Option<String> {
    let t = raw.trim().trim_end_matches(';');
    if t.is_empty() { return None; }
    let first = t.chars().next()?;
    if first == '\'' || first == '"' || first == '`' {
        return read_js_value(t);
    }
    if let Some((obj, prop)) = t.split_once('.') {
        let obj = obj.trim();
        let prop = prop.trim();
        if let Some(lit) = find_const_object(scope, obj) {
            if let Some(s) = prop_string(lit, prop) { return Some(s); }
            if let Some(pos) = find_top_prop(lit, prop) {
                let rest = lit[pos..].trim_start();
                if rest.chars().next().map(|c| c == '\'' || c == '"' || c == '`').unwrap_or(false) {
                    return read_js_value(rest);
                }
            }
        }
    }
    Some(t.to_string())
}

fn resolve_number_value(raw: &str, scope: &str) -> Option<f32> {
    let t = raw.trim();
    if let Ok(v) = t.parse::<f32>() { return Some(v); }
    if let Some((obj, prop)) = t.split_once('.') {
        if let Some(lit) = find_const_object(scope, obj.trim()) {
            if let Some(s) = raw_prop_value(lit, prop.trim()) {
                if let Ok(v) = s.parse::<f32>() { return Some(v); }
                // Number('...') or arithmetic like 1 / 2 are ignored; plain numbers dominate.
            }
        }
    }
    if let Some(rest) = t.strip_prefix('-') {
        if let Some(v) = resolve_number_value(rest, scope) { return Some(-v); }
    }
    None
}

fn split_top_args(s: &str) -> Vec<String> {
    let bytes = s.as_bytes();
    let mut out = Vec::new();
    let mut start = 0usize;
    let mut i = 0usize;
    let mut depth = 0i32;
    let mut quote: Option<u8> = None;
    while i < bytes.len() {
        let c = bytes[i];
        if let Some(q) = quote {
            if c == b'\\' { i += 2; continue; }
            if c == q { quote = None; }
            i += 1;
            continue;
        }
        if c == b'\'' || c == b'"' || c == b'`' {
            quote = Some(c);
        } else if c == b'(' || c == b'[' || c == b'{' {
            depth += 1;
        } else if c == b')' || c == b']' || c == b'}' {
            depth -= 1;
        } else if c == b',' && depth == 0 {
            out.push(s[start..i].trim().to_string());
            start = i + 1;
        }
        i += 1;
    }
    let tail = s[start..].trim();
    if !tail.is_empty() { out.push(tail.to_string()); }
    out
}

fn has_cjk(s: &str) -> bool {
    s.chars().any(|c| ('\u{4e00}'..='\u{9fff}').contains(&c))
}

/// Largest UTF-8 char boundary <= `i` (clamped to the string length).
/// Every byte-offset window/truncation must go through this before slicing:
/// community mod sources are full of CJK labels, and slicing mid-character
/// panics (and aborts the whole app under panic=abort).
fn utf8_floor(s: &str, mut i: usize) -> usize {
    if i > s.len() { i = s.len(); }
    while i > 0 && !s.is_char_boundary(i) {
        i -= 1;
    }
    i
}

fn parse_label_value(val: &str) -> (String, String) {
    let v = val.trim_start();
    if v.starts_with('{') {
        if let Some(o) = balanced_slice(v, 0, '{', '}') {
            let zh = prop_string(o, "zh-CN").or_else(|| prop_string(o, "zh")).unwrap_or_default();
            let en = prop_string(o, "en").unwrap_or_default();
            if !zh.is_empty() || !en.is_empty() {
                let z = if zh.is_empty() { en.clone() } else { zh };
                let e = if en.is_empty() { z.clone() } else { en };
                return (z, e);
            }
        }
    }
    // Helper call like L('English', 'Español') / label('中文', 'English').
    let ident_len = v.chars().take_while(|c| c.is_ascii_alphanumeric() || *c == '_' || *c == '$').count();
    if ident_len > 0 {
        let after = &v[ident_len..];
        let t = after.trim_start();
        if t.starts_with('(') {
            let open = v.len() - t.len();
            if let Some(call) = balanced_slice(v, open, '(', ')') {
                let args = split_top_args(&call[1..call.len() - 1]);
                let vals: Vec<String> = args.iter().filter_map(|a| {
                    let t = a.trim();
                    let first = t.chars().next()?;
                    if first == '\'' || first == '"' || first == '`' { read_js_value(t) } else if t.contains(' ') { None } else { Some(t.to_string()) }
                }).take(3).collect();
                if vals.len() >= 2 {
                    if has_cjk(&vals[0]) {
                        return (vals[0].clone(), vals[1].clone());
                    }
                    // Non-CJK first argument: treat it as the English label fallback for both locales.
                    return (vals[0].clone(), vals[0].clone());
                } else if vals.len() == 1 {
                    return (vals[0].clone(), vals[0].clone());
                }
            }
        }
    }
    match read_js_value(v) {
        Some(s) => (s.clone(), s),
        None => ("参数".into(), "Option".into()),
    }
}

fn normalize_kind(raw: &str) -> String {
    match raw.to_ascii_lowercase().as_str() {
        "boolean" | "bool" | "toggle" | "switch" => "boolean".into(),
        "select" | "dropdown" | "enum" => "select".into(),
        "color" | "colour" => "color".into(),
        "text" | "string" | "hex" => "text".into(),
        _ => "number".into(),
    }
}

fn parse_object_param(obj: &str, scope: &str) -> Option<ModParam> {
    let key = prop_string(obj, "key")?;
    let kind = normalize_kind(&prop_string(obj, "type").unwrap_or_else(|| "number".into()));
    let (label_zh, label_en) = match find_top_prop(obj, "label") {
        Some(pos) => parse_label_value(&obj[pos..]),
        None => (key.clone(), key.clone()),
    };
    let mut options = Vec::new();
    if let Some(oval) = find_top_prop(obj, "options") {
        let tr = obj[oval..].trim_start();
        let oval = oval + (obj[oval..].len() - tr.len());
        if let Some(opt_arr) = balanced_slice(obj, oval, '[', ']') {
            for oi in split_top_args(&opt_arr[1..opt_arr.len() - 1]) {
                let oi = oi.trim();
                if oi.starts_with('{') {
                    let Some(value_raw) = raw_prop_value(oi, "value") else { continue };
                    let value = resolve_string_value(&value_raw, scope).unwrap_or_else(|| value_raw.clone());
                    let (oz, oe) = match find_top_prop(oi, "label") {
                        Some(pos) => parse_label_value(&oi[pos..]),
                        None => (value.clone(), value.clone()),
                    };
                    options.push((value, oz, oe));
                } else if oi.starts_with('\'') || oi.starts_with('"') || oi.starts_with('`') {
                    if let Some(v) = read_js_value(oi) {
                        options.push((v.clone(), v.clone(), v));
                    }
                }
            }
        }
    }
    let default_raw = raw_prop_value(obj, "defaultValue").or_else(|| raw_prop_value(obj, "default")).unwrap_or_default();
    let resolved_str = resolve_string_value(&default_raw, scope).unwrap_or_else(|| default_raw.clone());
    let min = raw_prop_value(obj, "min").and_then(|s| resolve_number_value(&s, scope)).unwrap_or(0.0);
    let max = raw_prop_value(obj, "max").and_then(|s| resolve_number_value(&s, scope)).unwrap_or(1.0);
    let step = raw_prop_value(obj, "step").and_then(|s| resolve_number_value(&s, scope)).unwrap_or(0.05);
    let (default, default_str) = match kind.as_str() {
        "color" | "text" => (0.0, resolved_str.clone()),
        "select" => {
            let idx = options.iter().position(|o| o.0 == resolved_str).unwrap_or(0) as f32;
            (idx, resolved_str.clone())
        }
        "boolean" => {
            let b = matches!(default_raw.trim(), "true" | "1");
            (if b { 1.0 } else { 0.0 }, default_raw.clone())
        }
        _ => {
            let v = resolve_number_value(&default_raw, scope).unwrap_or(0.0);
            (v, default_raw.clone())
        }
    };
    Some(ModParam {
        key,
        kind,
        default,
        default_str,
        min,
        max,
        step,
        label_zh,
        label_en,
        options,
    })
}

fn helper_param_names(scope: &str, ident: &str) -> Option<Vec<String>> {
    let pos = scope.find(&format!("const {ident}"))?;
    let after = &scope[pos + 5 + ident.len()..];
    let eq = after.find('=')?;
    let rest = after[eq + 1..].trim_start();
    if !rest.starts_with('(') { return None; }
    let open = scope.len() - rest.len();
    let params = balanced_slice(scope, open, '(', ')')?;
    Some(split_top_args(&params[1..params.len() - 1]).into_iter().map(|s| s.trim().trim_start_matches("...").to_string()).collect())
}

fn parse_call_param(expr: &str, scope: &str) -> Option<ModParam> {
    let t = expr.trim();
    let ident_len = t.chars().take_while(|c| c.is_ascii_alphanumeric() || *c == '_' || *c == '$').count();
    if ident_len == 0 { return None; }
    let ident = &t[..ident_len];
    let rest = t[ident_len..].trim_start();
    if !rest.starts_with('(') { return None; }
    let open = t.len() - rest.len();
    let call = balanced_slice(t, open, '(', ')')?;
    let args = split_top_args(&call[1..call.len() - 1]);
    let names = helper_param_names(scope, ident)?;
    let arg_of = |pred: &dyn Fn(&str) -> bool| -> Option<&String> {
        names.iter().position(|n| pred(&n.to_ascii_lowercase())).and_then(|i| args.get(i))
    };
    let arg_str = |a: &String| -> String {
        let raw = a.trim();
        resolve_string_value(raw, scope).unwrap_or_else(|| read_raw_js_value(raw))
    };
    let key_arg = arg_of(&|n| n.contains("key"))?;
    let key = arg_str(key_arg);
    if key.is_empty() { return None; }
    // Only numeric-descriptor helpers are inferred here; label args use zh/en names.
    let helper_is_number = ident.to_ascii_lowercase().contains("num") || names.iter().any(|n| {
        let l = n.to_ascii_lowercase();
        l == "min" || l == "max" || l == "step" || l == "def" || l == "default"
    }) || args.iter().filter(|a| resolve_number_value(a.trim(), scope).is_some()).count() >= 3;
    if !helper_is_number { return None; }
    let en_arg = arg_of(&|n| n == "en" || n == "labelen" || n == "label_en" || n == "label" || n == "title" || n == "name");
    let zh_arg = arg_of(&|n| n == "zh" || n == "zh-cn" || n == "zhcn" || n == "labelzh" || n == "label_zh");
    let en = en_arg.map(arg_str).unwrap_or_else(|| key.clone());
    let zh = zh_arg.map(arg_str).filter(|s| has_cjk(s)).unwrap_or_else(|| en.clone());
    let min = arg_of(&|n| n == "min").and_then(|a| resolve_number_value(a.trim(), scope)).unwrap_or(0.0);
    let max = arg_of(&|n| n == "max").and_then(|a| resolve_number_value(a.trim(), scope)).unwrap_or(1.0);
    let step = arg_of(&|n| n == "step").and_then(|a| resolve_number_value(a.trim(), scope)).unwrap_or(0.05);
    let default = arg_of(&|n| n == "def" || n == "default" || n == "defaultvalue" || n == "value")
        .and_then(|a| resolve_number_value(a.trim(), scope)).unwrap_or(0.0);
    Some(ModParam {
        key,
        kind: "number".into(),
        default,
        default_str: format!("{default}"),
        min,
        max,
        step,
        label_zh: zh,
        label_en: en,
        options: Vec::new(),
    })
}

/// Index of a top-level shorthand property (`settings,` / `settings }`) in a JS object literal.
fn find_top_shorthand(obj: &str, key: &str) -> Option<usize> {
    let bytes = obj.as_bytes();
    let mut i = 0usize;
    let mut depth = 0i32;
    let mut quote: Option<u8> = None;
    while i < bytes.len() {
        let c = bytes[i];
        if let Some(q) = quote {
            if c == b'\\' { i += 2; continue; }
            if c == q { quote = None; }
            i += 1;
            continue;
        }
        if c == b'\'' || c == b'"' || c == b'`' {
            quote = Some(c);
            i += 1;
            continue;
        }
        if c == b'{' || c == b'[' || c == b'(' { depth += 1; i += 1; continue; }
        if c == b'}' || c == b']' || c == b')' { depth -= 1; i += 1; continue; }
        if (depth == 1 || depth == 0) && obj.is_char_boundary(i) && obj[i..].starts_with(key) {
            let before_ok = i == 0 || !(bytes[i - 1].is_ascii_alphanumeric() || bytes[i - 1] == b'_' || bytes[i - 1] == b'$');
            let after = i + key.len();
            let next_ok = after >= bytes.len() || !(bytes[after].is_ascii_alphanumeric() || bytes[after] == b'_' || bytes[after] == b'$');
            if before_ok && next_ok {
                let rest = obj[after..].trim_start();
                if rest.starts_with(',') || rest.starts_with('}') {
                    return Some(i);
                }
            }
        }
        i += 1;
    }
    None
}

fn find_register_object(text: &str, reg_id: &str) -> Option<usize> {
    let mut from = 0usize;
    while let Some(rel) = text[from..].find("register") {
        let abs = from + rel;
        from = abs + 8;
        let win_end = utf8_floor(text, abs + 220);
        if win_end <= abs { continue; }
        let Some(ob) = text[abs..win_end].find('{') else { continue };
        if text[abs..abs + ob].contains(';') { continue; }
        let brace = abs + ob;
        let end = utf8_floor(text, brace + 6000);
        let chunk = &text[brace..end];
        if let Some((id, _)) = find_js_string_key(chunk, "id", 0) {
            if id == reg_id { return Some(brace); }
        }
    }
    None
}

fn parse_mod_params(text: &str, reg_id: &str, base_dir: &std::path::Path) -> Vec<ModParam> {
    let Some(brace_start) = find_register_object(text, reg_id) else { return Vec::new() };
    let reg_pos = brace_start;
    let reg_end = utf8_floor(text, reg_pos + 12000);
    let brace_start = text[reg_pos..reg_end].find('{').map(|p| reg_pos + p).unwrap_or(reg_pos);
    let reg_chunk = &text[brace_start..reg_end];
    // Locate `settings:` at top level of the register object. Newer mods often
    // use shorthand `settings,` (referencing `const settings = [...]`).
    let sval = match find_top_prop(reg_chunk, "settings") {
        Some(pos) => pos,
        None => match find_top_shorthand(reg_chunk, "settings") {
            Some(pos) => pos,
            None => return Vec::new(),
        },
    };
    let after = &reg_chunk[sval..];
    let trimmed = after.trim_start();
    let offset_in_after = after.len() - trimmed.len();
    if trimmed.starts_with('[') {
        let array_pos = sval + offset_in_after;
        if let Some(arr) = balanced_slice(reg_chunk, array_pos, '[', ']') {
            return parse_settings_array(arr, text);
        }
        return Vec::new();
    }
    let ident: String = trimmed
        .chars()
        .take_while(|c| c.is_ascii_alphanumeric() || *c == '_' || *c == '$')
        .collect();
    if ident.is_empty() {
        return Vec::new();
    }
    // 1. Same file: `const SETTINGS = [ ... ]`
    if let Some(p) = find_const_array_pos(text, &ident) {
        if let Some(arr) = balanced_slice(text, p, '[', ']') {
            return parse_settings_array(arr, text);
        }
    }
    // 2. Imported module: `import { SETTINGS } from './lib/settings.mjs'`
    let mut from = 0usize;
    while let Some(p) = text[from..].find("import") {
        let abs = from + p;
        from = abs + 6;
        let line_end = text[abs..].find('\n').map(|x| abs + x).unwrap_or(text.len());
        let line = &text[abs..line_end];
        if !line.contains(&ident) { continue; }
        let Some(from_pos) = line.find("from") else { continue };
        let tail = line[from_pos + 4..].trim_start();
        let Some(q) = tail.chars().next() else { continue };
        if q != '\'' && q != '"' && q != '`' { continue; }
        let Some(endq) = tail[1..].find(q) else { continue };
        let rel = &tail[1..1 + endq];
        if !rel.starts_with('.') { continue; }
        let path = base_dir.join(rel);
        let Ok(imported) = std::fs::read_to_string(&path) else { continue };
        if let Some(p) = find_const_array_pos(&imported, &ident) {
            if let Some(arr) = balanced_slice(&imported, p, '[', ']') {
                return parse_settings_array(arr, &imported);
            }
        }
    }
    Vec::new()
}

fn parse_settings_array(arr: &str, scope: &str) -> Vec<ModParam> {
    let inner = arr.strip_prefix('[').unwrap_or(arr);
    let inner = inner.strip_suffix(']').unwrap_or(inner);
    let mut out = Vec::new();
    for item in split_top_args(inner) {
        let it = item.trim();
        if it.is_empty() || it.starts_with("...") || it.starts_with("//") || it.starts_with("/*") { continue; }
        let parsed = if it.starts_with('{') {
            if let Some(o) = balanced_slice(it, 0, '{', '}') {
                parse_object_param(o, scope)
            } else { None }
        } else {
            parse_call_param(it, scope)
        };
        if let Some(p) = parsed {
            out.push(p);
        }
    }
    out
}

fn split_top_objects(s: &str) -> Vec<String> {
    let mut out = Vec::new();
    let bytes = s.as_bytes();
    let mut i = 0usize;
    while i < bytes.len() {
        if bytes[i] == b'{' {
            let start = i;
            let mut depth = 0i32;
            let mut quote: Option<u8> = None;
            while i < bytes.len() {
                let c = bytes[i];
                if let Some(q) = quote {
                    if c == b'\\' { i += 2; continue; }
                    if c == q { quote = None; }
                } else if c == b'\'' || c == b'"' || c == b'`' {
                    quote = Some(c);
                } else if c == b'{' {
                    depth += 1;
                } else if c == b'}' {
                    depth -= 1;
                    if depth == 0 {
                        i += 1;
                        out.push(s[start..i].to_string());
                        break;
                    }
                }
                i += 1;
            }
        } else {
            i += 1;
        }
    }
    out
}

fn balanced_slice<'a>(s: &'a str, start: usize, open: char, close: char) -> Option<&'a str> {
    let bytes = s.as_bytes();
    if start >= bytes.len() || bytes[start] as char != open {
        return None;
    }
    let mut depth = 0i32;
    let mut quote: Option<u8> = None;
    let mut i = start;
    while i < bytes.len() {
        let c = bytes[i];
        if let Some(q) = quote {
            if c == b'\\' { i += 2; continue; }
            if c == q { quote = None; }
        } else if c == b'\'' || c == b'"' || c == b'`' {
            quote = Some(c);
        } else if c as char == open {
            depth += 1;
        } else if c as char == close {
            depth -= 1;
            if depth == 0 {
                return Some(&s[start..=i]);
            }
        }
        i += 1;
    }
    None
}

/// Index of the value of a top-level `key:` property in a JS object literal.
fn find_top_prop(obj: &str, key: &str) -> Option<usize> {
    let bytes = obj.as_bytes();
    let mut i = 0usize;
    let mut depth = 0i32;
    let mut quote: Option<u8> = None;
    while i < bytes.len() {
        if !obj.is_char_boundary(i) {
            i += 1;
            continue;
        }
        let c = bytes[i];
        if let Some(q) = quote {
            if c == b'\\' { i += 2; continue; }
            if c == q { quote = None; }
            i += 1;
            continue;
        }
        if (depth == 1 || depth == 0) && (c == b'\'' || c == b'"') {
            // Quoted property name (`"key": ...`) used by JSON-style schemas.
            let mut j = i + 1;
            while j < bytes.len() {
                if bytes[j] == b'\\' { j += 2; continue; }
                if bytes[j] == c { break; }
                j += 1;
            }
            if j < bytes.len() && obj.get(i + 1..j) == Some(key) {
                let after = &obj[j + 1..];
                let trimmed = after.trim_start();
                if trimmed.starts_with(':') {
                    let colon = j + 1 + (after.len() - trimmed.len());
                    return Some(colon + 1);
                }
            }
        }
        if c == b'\'' || c == b'"' || c == b'`' {
            quote = Some(c);
            i += 1;
            continue;
        }
        if c == b'{' || c == b'[' || c == b'(' {
            depth += 1;
            i += 1;
            continue;
        }
        if c == b'}' || c == b']' || c == b')' {
            depth -= 1;
            i += 1;
            continue;
        }
        if depth == 1 || depth == 0 {
            if obj[i..].starts_with(key) {
                let before_ok = i == 0 || !(bytes[i - 1].is_ascii_alphanumeric() || bytes[i - 1] == b'_' || bytes[i - 1] == b'$');
                let after = i + key.len();
                if before_ok && after < bytes.len() {
                    let rest = &obj[after..];
                    let trimmed = rest.trim_start();
                    if trimmed.starts_with(':') {
                        let colon_pos = after + (rest.len() - trimmed.len());
                        return Some(colon_pos + 1);
                    }
                }
            }
        }
        i += 1;
    }
    None
}

fn read_js_value(val: &str) -> Option<String> {
    let t = val.trim_start();
    let q = t.chars().next()?;
    if q == '\'' || q == '"' || q == '`' {
        let after = &t[q.len_utf8()..];
        let end = after.find(q)?;
        return Some(after[..end].to_string());
    }
    let token: String = t.chars().take_while(|c| !c.is_whitespace() && *c != ',' && *c != '}' && *c != ']').collect();
    if token.is_empty() { None } else { Some(token) }
}

fn prop_string(obj: &str, key: &str) -> Option<String> {
    let pos = find_top_prop(obj, key)?;
    read_js_value(&obj[pos..])
}

fn prop_number(obj: &str, key: &str) -> Option<f32> {
    prop_string(obj, key)?.trim().trim_end_matches(['f', 'F']).parse::<f32>().ok()
}

fn prop_default(obj: &str) -> Option<(f32, String)> {
    let pos = find_top_prop(obj, "defaultValue")?;
    let raw = read_js_value(&obj[pos..])?;
    let val = if raw == "true" { 1.0 } else if raw == "false" { 0.0 } else { raw.parse::<f32>().unwrap_or(0.0) };
    Some((val, raw))
}

fn prop_label(obj: &str, key: &str) -> (String, String) {
    let Some(pos) = find_top_prop(obj, key) else { return ("参数".into(), "Option".into()) };
    let val = obj[pos..].trim_start();
    if val.starts_with("label(") || val.starts_with("label (") {
        let open = val.find('(').unwrap_or(0);
        if let Some(inner) = balanced_slice(val, open, '(', ')') {
            let inner = &inner[1..inner.len() - 1];
            let mut vals = Vec::new();
            let mut i = 0usize;
            let b = inner.as_bytes();
            while i < b.len() {
                let c = b[i] as char;
                if c == '\'' || c == '"' || c == '`' {
                    let q = b[i];
                    let start = i + 1;
                    let mut j = start;
                    while j < b.len() {
                        if b[j] == b'\\' { j += 2; continue; }
                        if b[j] == q { break; }
                        j += 1;
                    }
                    if j <= b.len() {
                        vals.push(inner[start..utf8_floor(inner, j.min(b.len()))].to_string());
                    }
                    i = j + 1;
                } else {
                    i += 1;
                }
            }
            if vals.len() >= 2 {
                return (vals[0].clone(), vals[1].clone());
            } else if vals.len() == 1 {
                return (vals[0].clone(), vals[0].clone());
            }
        }
    }
    if val.starts_with('{') {
        if let Some(o) = balanced_slice(val, 0, '{', '}') {
            let zh = prop_string(o, "zh-CN").or_else(|| prop_string(o, "zh")).unwrap_or_default();
            let en = prop_string(o, "en").unwrap_or_default();
            if !zh.is_empty() || !en.is_empty() {
                return (if zh.is_empty() { en.clone() } else { zh }, if en.is_empty() { "Option".into() } else { en });
            }
        }
    }
    match read_js_value(val) {
        Some(s) => (s.clone(), s),
        None => ("参数".into(), "Option".into()),
    }
}

/// Builds the `visualizerTunings[modeId]` object for the active community
/// style from the values saved in `heavy_stage_params`.
pub fn mod_tuning_json(mode_id: &str, params: &std::collections::BTreeMap<String, f32>, text_params: &std::collections::BTreeMap<String, String>) -> Option<serde_json::Value> {
    let defs = mod_params(mode_id);
    if defs.is_empty() {
        return None;
    }
    let mut obj = serde_json::Map::new();
    for d in defs {
        let full = format!("{mode_id}:{}", d.key);
        let saved = params.get(&full).copied();
        let val = saved.unwrap_or(d.default);
        let jv = match d.kind.as_str() {
            "boolean" => serde_json::Value::Bool(val > 0.5),
            "select" => {
                let idx = val.round().max(0.0) as usize;
                let chosen = d.options.get(idx).map(|o| o.0.clone()).unwrap_or_else(|| d.default_str.clone());
                serde_json::Value::String(chosen)
            }
            "color" | "text" => serde_json::Value::String(
                text_params.get(&full).cloned().unwrap_or_else(|| d.default_str.clone())
            ),
            _ => serde_json::Number::from_f64((val as f64 * 1e6).round() / 1e6).map(serde_json::Value::Number).unwrap_or(serde_json::Value::Null),
        };
        obj.insert(d.key, jv);
    }
    Some(serde_json::Value::Object(obj))
}

/// Parameters contributed by Folia tuning mods targeting a builtin style
/// (`folium.registries.tunings.register({ target: 'sonnet', params: ... })`).
/// They are shown under that style's tunables in the stage Tune panel and sent
/// inside `visualizerTunings[style]` so the mod's own tuning adapter feeds them
/// to the builtin renderer.
fn tuning_id_for_style(text: &str, style: &str) -> String {
    let mut search = 0usize;
    while let Some(rel) = text[search..].find("tunings") {
        let idx = search + rel;
        search = idx + 7;
        let win = utf8_floor(text, idx + 100);
        if win <= idx { continue; }
        let Some(rr) = text[idx..win].find("register") else { continue };
        let rp = idx + rr;
        let end = utf8_floor(text, rp + 4000);
        if end <= rp { continue; }
        let chunk = &text[rp..end];
        if let Some((_, _)) = prop_string(chunk, "target").map(|t| (t.clone(), ())).filter(|(t, _)| t == style) {
            if let Some(id) = prop_string(chunk, "id") {
                if !id.is_empty() { return id; }
            }
        }
        if chunk.contains(&format!("target: '{}'", style)) || chunk.contains(&format!("target:'{}'", style)) || chunk.contains(&format!("target: \"{}\"", style)) {
            if let Some(id) = prop_string(chunk, "id") {
                if !id.is_empty() { return id; }
            }
        }
    }
    String::new()
}

pub fn tuning_mods_for_style(style: &str) -> Vec<(String, Vec<ModParam>)> {
    if let Ok(cache) = tuning_cache().lock() {
        if let Some(hit) = cache.get(style) {
            return hit.clone();
        }
    }
    let parsed = tuning_mods_for_style_uncached(style);
    if let Ok(mut cache) = tuning_cache().lock() {
        cache.insert(style.to_string(), parsed.clone());
    }
    parsed
}

fn tuning_mods_for_style_uncached(style: &str) -> Vec<(String, Vec<ModParam>)> {
    let mut out = Vec::new();
    for m in installed_mods() {
        if !m.enabled { continue; }
        let Some(manifest) = manifest_value(&m.id) else { continue };
        let client = manifest.get("client").and_then(|v| v.as_str()).unwrap_or("");
        if client.is_empty() { continue; }
        if let Ok(text) = std::fs::read_to_string(mods_dir().join(&m.id).join(client)) {
            let ps = parse_tuning_mod_params(&text, style);
            if ps.is_empty() { continue; }
            let mut tid = tuning_id_for_style(&text, style);
            if tid.is_empty() { tid = m.id.clone(); }
            out.push((format!("{}:{}", m.id, tid), ps));
        }
    }
    out
}

pub fn tuning_params_for_style(style: &str) -> Vec<ModParam> {
    tuning_mods_for_style(style).into_iter().flat_map(|(_, ps)| ps).collect()
}

/// Values for tuning-mod parameters of `style`, resolved from saved settings
/// (or the mod's declared default). Inserted into the style's tuning object.
pub fn tuning_mod_values(style: &str, params: &std::collections::BTreeMap<String, f32>) -> Vec<(String, serde_json::Value)> {
    let mut out = Vec::new();
    for d in tuning_params_for_style(style) {
        let full = format!("{style}:{}", d.key);
        let val = params.get(&full).copied().unwrap_or(d.default);
        let jv = match d.kind.as_str() {
            "boolean" => serde_json::Value::Bool(val > 0.5),
            "select" => {
                let idx = val.round().max(0.0) as usize;
                serde_json::Value::String(d.options.get(idx).map(|o| o.0.clone()).unwrap_or_else(|| d.default_str.clone()))
            }
            "text" => serde_json::Value::String(d.default_str.clone()),
            _ => serde_json::Number::from_f64((val as f64 * 1e6).round() / 1e6).map(serde_json::Value::Number).unwrap_or(serde_json::Value::Null),
        };
        out.push((d.key, jv));
    }
    out
}

fn parse_tuning_mod_params(text: &str, target_style: &str) -> Vec<ModParam> {
    let mut out = Vec::new();
    let mut search = 0usize;
    while let Some(rel) = text[search..].find("tunings") {
        let idx = search + rel;
        search = idx + 7;
        let window_end = utf8_floor(text, idx + 100);
        let Some(rr) = text[idx..window_end].find("register") else { continue };
        let rp = idx + rr;
        let end = utf8_floor(text, rp + 14000);
        let brace = match text[rp..end].find('{') {
            Some(p) => rp + p,
            None => continue,
        };
        let chunk = &text[brace..end];
        let Some(target) = prop_string(chunk, "target") else { continue };
        if target != target_style {
            continue;
        }
        let Some(pos) = find_top_prop(chunk, "params") else { continue };
        let val = chunk[pos..].trim_start();
        if val.starts_with('[') {
            if let Some(arr) = balanced_slice(chunk, chunk.len() - val.len(), '[', ']') {
                out.extend(parse_settings_array(arr, text));
            }
            continue;
        }
        // Declarative map form, e.g. KNOBS.map((knob) => ({ key: knob.key,
        // type: 'number', label: { zh-CN: knob.zh, en: knob.en }, min, max,
        // step, defaultValue })).
        let ident: String = val
            .chars()
            .take_while(|c| c.is_ascii_alphanumeric() || *c == '_' || *c == '$')
            .collect();
        if ident.is_empty() {
            continue;
        }
        let Some(dotmap) = val.find(".map") else { continue };
        let open = match val[dotmap..].find('(') {
            Some(p) => dotmap + p,
            None => continue,
        };
        let Some(map_call) = balanced_slice(val, open, '(', ')') else { continue };
        let Some(obj_open) = map_call.find('{') else { continue };
        let Some(map_obj) = balanced_slice(map_call, obj_open, '{', '}') else { continue };
        let kind = prop_string(map_obj, "type").unwrap_or_else(|| "number".into());
        let min = prop_number(map_obj, "min").unwrap_or(0.0);
        let max = prop_number(map_obj, "max").unwrap_or(1.0);
        let step = prop_number(map_obj, "step").unwrap_or(0.01);
        let (default, default_str) = prop_default(map_obj).unwrap_or_else(|| (1.0, "1".into()));
        // Find the source knob array (`const KNOBS = [...]`) in the file.
        let decl = format!("{ident}");
        let mut from = 0usize;
        let mut arr_pos = None;
        while let Some(p) = text[from..].find(&decl) {
            let abs = from + p;
            from = abs + decl.len();
            let tail = text[abs + decl.len()..].trim_start();
            if tail.starts_with('=') {
                let rest = tail[1..].trim_start();
                if rest.starts_with('[') {
                    let lead = (text[abs + decl.len()..].len() - tail.len()) + 1 + (tail[1..].len() - rest.len());
                    arr_pos = Some(abs + decl.len() + lead);
                    break;
                }
            }
        }
        let Some(arr_pos) = arr_pos else { continue };
        let Some(arr) = balanced_slice(text, arr_pos, '[', ']') else { continue };
        let inner = &arr[1..arr.len() - 1];
        for knob in split_top_objects(inner) {
            let Some(key) = prop_string(&knob, "key") else { continue };
            let zh = prop_string(&knob, "zh").or_else(|| prop_string(&knob, "zh-CN")).unwrap_or_default();
            let en = prop_string(&knob, "en").unwrap_or_else(|| key.clone());
            out.push(ModParam {
                key,
                kind: kind.clone(),
                default,
                default_str: default_str.clone(),
                min,
                max,
                step,
                label_zh: if zh.is_empty() { en.clone() } else { zh },
                label_en: en,
                options: Vec::new(),
            });
        }
    }
    out
}

#[cfg(test)]
mod tests {
    #[test]
    fn parse_k3panel_tuning() {
        let base = std::env::var("APPDATA").unwrap() + "\\jiyin\\style-packs\\folia-mods\\";
        if let Ok(text) = std::fs::read_to_string(base.clone() + "k3panel\\client.mjs") {
            let ps = super::parse_tuning_mod_params(&text, "sonnet");
            println!("K3_COUNT={}", ps.len());
            assert_eq!(ps.len(), 11);
        }
    }
    #[test]
    fn parse_installed_mod_params() {
        for (id, mode) in [("cocteau-dreams", "lyric"), ("lizi-008-snow", "stage"), ("lizi-010-embers", "stage")] {
            let dir = std::path::PathBuf::from(std::env::var("APPDATA").unwrap()).join("jiyin/style-packs/folia-mods").join(id);
            let Ok(text) = std::fs::read_to_string(dir.join("client.mjs")) else { continue };
            let ps = super::parse_mod_params(&text, mode, &dir);
            println!("MOD {id} count={} params={:?}", ps.len(), ps.iter().map(|p| (p.key.clone(), p.kind.clone(), p.default, p.default_str.clone(), p.min, p.max, p.step, p.label_zh.clone(), p.options.len())).collect::<Vec<_>>());
            if id == "cocteau-dreams" { assert!(ps.len() >= 28); }
            if id == "lizi-008-snow" { assert_eq!(ps.len(), 5); }
            if id == "lizi-010-embers" { assert_eq!(ps.len(), 2); }
        }
    }
}