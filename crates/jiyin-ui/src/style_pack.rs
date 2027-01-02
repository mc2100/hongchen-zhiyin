//! 美化样式插件包（Style Packs）。
//!
//! 进度条 / 音量条只内嵌「极简方条」与「极简圆角」两种；其余条样式、全部律动样式
//! 以及舞台演出都以插件包（`.jpack`，zip + `manifest.json`）的形式安装：
//! - 本地统一目录：`<exe 目录>/packs/style-packs/*.jpack`（随程序分发、可上传到远端）；
//! - 已安装目录：`<data_dir>/style-packs/<id>.jpack`；
//! - 支持默认/自定义地址在线下载、以及本地文件导入。

use std::collections::HashSet;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, OnceLock};
use std::time::Duration;

/// 默认在线索引地址：随项目仓库发布的 `style-packs/` 目录（含 `index.json`
/// 与各 `.jpack` 文件）。可在设置里改成本地镜像或自建社区地址。
pub const DEFAULT_SOURCE: &str = "https://gcore.jsdelivr.net/gh/mc2100/hongchen-zhiyin@main/style-packs";

#[derive(Clone, Copy, Debug)]
pub struct PackInfo {
    pub id: &'static str,
    pub name_en: &'static str,
    pub name_zh: &'static str,
    /// `bar` | `rhythm` | `stage`
    pub kind: &'static str,
    pub version: &'static str,
    pub author: &'static str,
    pub desc_en: &'static str,
    pub desc_zh: &'static str,
}

/// 全部可安装的美化插件包目录。渲染内核仍在程序内，插件包决定“是否拥有 / 是否启用”。
pub const CATALOG: &[PackInfo] = &[
    PackInfo { id: "bar-jelly", name_en: "Liquid Jelly", name_zh: "液体果冻", kind: "bar", version: "1.0.0", author: "红尘之音", desc_en: "Flowing liquid bar with foam, glare and feathering.", desc_zh: "流动液体条：气泡、水面辉光、多色流光与羽化边缘。" },
    PackInfo { id: "bar-wave", name_en: "Wavy Slider · Material 3", name_zh: "波浪滑块 · Material 3", kind: "bar", version: "1.0.0", author: "红尘之音", desc_en: "Material 3 expressive wavy slider (played wave + handle only).", desc_zh: "Material 3 波浪滑块：仅绘制已播放波浪曲线与恒定粗细滑块。" },
    PackInfo { id: "bar-wavem2", name_en: "Wavy Slider · Material 2", name_zh: "波浪滑块 · Material 2", kind: "bar", version: "1.0.0", author: "红尘之音", desc_en: "Material 2 wavy slider variant.", desc_zh: "Material 2 风格波浪滑块。" },
    PackInfo { id: "bar-mosaic", name_en: "Mosaic", name_zh: "马赛克", kind: "bar", version: "1.0.0", author: "红尘之音", desc_en: "Segmented mosaic tiles.", desc_zh: "方块马赛克样式。" },
    PackInfo { id: "bar-segments", name_en: "Segments", name_zh: "分段", kind: "bar", version: "1.0.0", author: "红尘之音", desc_en: "Discrete segmented bar.", desc_zh: "分段式进度条。" },
    PackInfo { id: "bar-glow", name_en: "Neon Tube", name_zh: "霓虹灯管", kind: "bar", version: "1.0.0", author: "红尘之音", desc_en: "Neon glowing tube.", desc_zh: "霓虹发光灯管样式。" },
    PackInfo { id: "bar-bubbles", name_en: "Bubbles", name_zh: "气泡", kind: "bar", version: "1.0.0", author: "红尘之音", desc_en: "Rising bubbles inside the bar.", desc_zh: "气泡上升样式。" },
    PackInfo { id: "bar-aurora", name_en: "Luminous Flow · Aurora", name_zh: "流光溢彩", kind: "bar", version: "1.0.0", author: "红尘之音", desc_en: "Aurora light flow bar.", desc_zh: "极光流光样式。" },
    PackInfo { id: "rhythm-bars", name_en: "Pitch Spectrum (Follow / Mirror)", name_zh: "音阶频谱（跟随 / 镜像）", kind: "rhythm", version: "1.0.0", author: "红尘之音", desc_en: "Spectrum bands driven by the real audio spectrum.", desc_zh: "由真实频谱驱动的音阶柱状律动。" },
    PackInfo { id: "rhythm-wave", name_en: "Aurora Ribbon", name_zh: "声浪绸带", kind: "rhythm", version: "1.0.0", author: "红尘之音", desc_en: "Flowing aurora ribbon spectrum.", desc_zh: "极光绸带式声浪律动。" },
    PackInfo { id: "rhythm-dots", name_en: "Spectrum Beads", name_zh: "音阶珠链", kind: "rhythm", version: "1.0.0", author: "红尘之音", desc_en: "Bead chain spectrum.", desc_zh: "珠链式频谱律动。" },
    PackInfo { id: "rhythm-pulse", name_en: "Pulse Bars", name_zh: "脉冲律动", kind: "rhythm", version: "1.0.0", author: "红尘之音", desc_en: "Pulsing beat bars.", desc_zh: "随节拍脉冲的律动条。" },
    PackInfo { id: "stage-folia", name_en: "Stage · Folia Live Show", name_zh: "舞台 · Folia 演出", kind: "stage", version: "1.0.0", author: "红尘之音", desc_en: "Heavy live stage backdrop and lyric effects (Folia).", desc_zh: "重型舞台背景与歌词演出效果（Folia）。" },
];

#[allow(dead_code)] // 目录按 id 查询元信息，供插件卡片详情复用
pub fn info(id: &str) -> Option<&'static PackInfo> {
    CATALOG.iter().find(|p| p.id == id)
}

/// 应用启动 / 修改存储位置时调用。`default_dir` 是默认安装目录
/// （`<data_dir>/style-packs`）；`custom_root` 非空时改用
/// `<custom_root>/style-packs/`，其下仍按类别分为 `.jpack`、`stage-folia/`、
/// `folia-mods/` 与 WebView2 数据目录。
pub fn init(default_dir: PathBuf, custom_root: &str) {
    let dir = {
        let root = custom_root.trim();
        if root.is_empty() {
            default_dir
        } else {
            PathBuf::from(root).join("style-packs")
        }
    };
    if let Ok(mut g) = dir_slot().write() {
        *g = Some(dir);
    }
    refresh();
}

/// 将旧插件目录里的已安装内容（样式包、舞台组件、Folia 社区样式、禁用列表）
/// 复制到新的集中目录；WebView2 运行缓存不复制，交由下次启动重建。
pub fn copy_installed_to(from: &Path, to: &Path) -> std::io::Result<()> {
    fn walk(src: &Path, dst: &Path) -> std::io::Result<()> {
        std::fs::create_dir_all(dst)?;
        for entry in std::fs::read_dir(src)? {
            let entry = entry?;
            let name = entry.file_name();
            let name_str = name.to_string_lossy();
            if name_str == ".stage-folia-webview2" {
                continue;
            }
            let s = entry.path();
            let d = dst.join(&name);
            if s.is_dir() {
                walk(&s, &d)?;
            } else if !d.exists() {
                std::fs::copy(&s, &d)?;
            }
        }
        Ok(())
    }
    if from == to || !from.is_dir() {
        return Ok(());
    }
    walk(from, to)
}

fn dir_slot() -> &'static std::sync::RwLock<Option<PathBuf>> {
    static D: OnceLock<std::sync::RwLock<Option<PathBuf>>> = OnceLock::new();
    D.get_or_init(|| std::sync::RwLock::new(None))
}

pub fn install_dir() -> PathBuf {
    dir_slot()
        .read()
        .ok()
        .and_then(|g| g.clone())
        .unwrap_or_else(|| PathBuf::from("style-packs"))
}

/// 随程序分发的本地插件包目录（按优先级）。
pub fn local_dirs() -> Vec<PathBuf> {
    let mut dirs = Vec::new();
    if let Ok(env) = std::env::var("JIYIN_STYLE_PACKS") {
        if !env.trim().is_empty() {
            dirs.push(PathBuf::from(env));
        }
    }
    if let Ok(exe) = std::env::current_exe() {
        if let Some(root) = exe.parent() {
            dirs.push(root.join("packs").join("style-packs"));
            dirs.push(root.join("style-packs"));
            if let Some(up) = root.parent() {
                dirs.push(up.join("packs").join("style-packs"));
            }
        }
    }
    if let Ok(cwd) = std::env::current_dir() {
        dirs.push(cwd.join("packs").join("style-packs"));
        dirs.push(cwd.join("style-packs"));
    }
    dirs
}

fn installed_set() -> &'static Mutex<HashSet<String>> {
    static SET: OnceLock<Mutex<HashSet<String>>> = OnceLock::new();
    SET.get_or_init(|| Mutex::new(HashSet::new()))
}

fn disabled_set() -> &'static Mutex<HashSet<String>> {
    static SET: OnceLock<Mutex<HashSet<String>>> = OnceLock::new();
    SET.get_or_init(|| Mutex::new(HashSet::new()))
}

fn disabled_file() -> PathBuf {
    install_dir().join("disabled.txt")
}

pub fn refresh() {
    let dir = install_dir();
    let mut set = HashSet::new();
    if let Ok(rd) = std::fs::read_dir(&dir) {
        for entry in rd.flatten() {
            let name = entry.file_name().to_string_lossy().to_string();
            if let Some(id) = name.strip_suffix(".jpack") {
                // The old placeholder `stage-folia.jpack` is not a usable
                // WebView2 component; only an extracted complete component
                // directory counts as installed.
                if id == "stage-folia" {
                    continue;
                }
                set.insert(id.to_string());
            } else if entry.path().is_dir() && entry.path().join("manifest.json").is_file() {
                if name == "stage-folia" {
                    let p = entry.path();
                    if p.join("WebView2Loader.dll").is_file() && p.join("folia").join("index.html").is_file() {
                        set.insert(name);
                    }
                } else {
                    set.insert(name);
                }
            }
        }
    }
    if let Ok(mut g) = installed_set().lock() {
        *g = set;
    }
    let mut off = HashSet::new();
    if let Ok(text) = std::fs::read_to_string(disabled_file()) {
        for line in text.lines() {
            let id = line.trim();
            if !id.is_empty() {
                off.insert(id.to_string());
            }
        }
    }
    if let Ok(mut g) = disabled_set().lock() {
        *g = off;
    }
}

/// 已安装且启用（开关打开）。卸载或关闭开关都视为不可用。
pub fn is_enabled(id: &str) -> bool {
    is_installed(id)
        && !disabled_set()
            .lock()
            .map(|g| g.contains(id))
            .unwrap_or(false)
}

/// 打开 / 关闭某个样式包的启用开关（持久化到安装目录 disabled.txt）。
pub fn set_enabled(id: &str, enabled: bool) {
    if let Ok(mut g) = disabled_set().lock() {
        if enabled {
            g.remove(id);
        } else {
            g.insert(id.to_string());
        }
        let text = g.iter().cloned().collect::<Vec<_>>().join("\n");
        let _ = std::fs::write(disabled_file(), text);
    }
}

pub fn is_installed(id: &str) -> bool {
    installed_set()
        .lock()
        .map(|g| g.contains(id))
        .unwrap_or(false)
}

#[allow(dead_code)] // 已安装目录 id 列表，供已安装管理列表复用
pub fn installed_ids() -> Vec<&'static str> {
    CATALOG
        .iter()
        .filter(|p| is_installed(p.id))
        .map(|p| p.id)
        .collect()
}

/// 启动时把随程序分发的本地插件包自动装入（只执行一次；之后用户卸载不会被重新装回）。
pub fn auto_install_local() {
    let dir = install_dir();
    let marker = dir.join(".local-auto-v1");
    if marker.is_file() {
        return;
    }
    let _ = std::fs::create_dir_all(&dir);
    let _ = install_all_local();
    let _ = std::fs::write(&marker, b"1");
}

pub fn has_local(id: &str) -> bool {
    find_local_file(id).is_some()
}

/// 本地统一目录的显示路径（用于插件页提示）。
#[allow(dead_code)] // 插件页存储位置提示，供设置/插件页复用
pub fn local_dir_display() -> String {
    local_dirs()
        .into_iter()
        .find(|d| d.is_dir())
        .map(|d| d.display().to_string())
        .unwrap_or_else(|| "<exe>/packs/style-packs".to_string())
}

fn find_local_file(id: &str) -> Option<PathBuf> {
    for dir in local_dirs() {
        let direct = dir.join(format!("{id}.jpack"));
        if direct.is_file() {
            return Some(direct);
        }
        if let Ok(rd) = std::fs::read_dir(&dir) {
            for entry in rd.flatten() {
                let name = entry.file_name().to_string_lossy().to_string();
                if name.starts_with(&format!("{id}-")) && (name.ends_with(".jpack") || name.ends_with(".zip")) {
                    return Some(entry.path());
                }
            }
        }
    }
    None
}

/// 读取并校验插件包，返回 manifest 中的 id。
pub fn read_pack_id(path: &Path) -> Result<String, String> {
    let file = std::fs::File::open(path).map_err(|e| format!("打开失败: {e}"))?;
    let mut archive = zip::ZipArchive::new(file).map_err(|_| "不是有效的 .jpack（zip）插件包".to_string())?;
    let mut manifest_text = String::new();
    // 允许 manifest.json 位于压缩包根或单一子目录内。
    for i in 0..archive.len() {
        let mut entry = match archive.by_index(i) {
            Ok(e) => e,
            Err(_) => continue,
        };
        let name = entry.name().to_string();
        if name == "manifest.json" || (name.ends_with("/manifest.json") && name.matches('/').count() == 1) {
            manifest_text.clear();
            let _ = entry.read_to_string(&mut manifest_text);
            if name == "manifest.json" {
                break;
            }
        }
    }
    if manifest_text.trim().is_empty() {
        return Err("插件包缺少 manifest.json".into());
    }
    let value: serde_json::Value = serde_json::from_str(&manifest_text).map_err(|e| format!("manifest.json 解析失败: {e}"))?;
    let id = value.get("id").and_then(|v| v.as_str()).unwrap_or("").trim().to_string();
    if id.is_empty() || id.len() > 48 || !id.chars().all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_') {
        return Err("manifest.json 中的 id 无效".into());
    }
    if !CATALOG.iter().any(|p| p.id == id) {
        return Err(format!("未知的样式包 id: {id}"));
    }
    Ok(id)
}

use std::io::Write as _;

fn is_component_archive(path: &Path) -> bool {
    let Ok(file) = std::fs::File::open(path) else { return false; };
    let Ok(mut archive) = zip::ZipArchive::new(file) else { return false; };
    for i in 0..archive.len() {
        let Ok(mut entry) = archive.by_index(i) else { continue; };
        let name = entry.name().to_string();
        if name == "manifest.json" || (name.ends_with("/manifest.json") && name.matches('/').count() == 1) {
            let mut text = String::new();
            let _ = std::io::Read::read_to_string(&mut entry, &mut text);
            if let Ok(v) = serde_json::from_str::<serde_json::Value>(&text) {
                let stage = v.get("id").and_then(|x| x.as_str()) == Some("stage-folia");
                let component = v.get("component").and_then(|x| x.as_bool()).unwrap_or(false)
                    || v.get("runtime").and_then(|x| x.as_str()) == Some("webview2");
                return stage || component;
            }
        }
    }
    false
}

/// Extracts a WebView2 component archive into `<install_dir>/<id>/`, replacing
/// any previous version. Returns the component directory.
fn extract_component_archive(src: &Path, id: &str) -> Result<PathBuf, String> {
    let dir = install_dir();
    std::fs::create_dir_all(&dir).map_err(|e| format!("无法创建插件目录: {e}"))?;
    let tmp = dir.join(format!("{id}.extract.tmp"));
    let dst = dir.join(id);
    if tmp.exists() {
        let _ = std::fs::remove_dir_all(&tmp);
    }
    std::fs::create_dir_all(&tmp).map_err(|e| format!("无法创建临时目录: {e}"))?;
    let result = (|| -> Result<(), String> {
        let file = std::fs::File::open(src).map_err(|e| format!("打开组件包失败: {e}"))?;
        let mut archive = zip::ZipArchive::new(file).map_err(|e| format!("组件包不是有效 zip: {e}"))?;
        if archive.len() > 6000 {
            return Err("组件包文件数量异常".into());
        }
        // Allow the manifest and runtime sitting at archive root or under one
        // top-level directory.
        let mut prefix = String::new();
        for i in 0..archive.len() {
            let name = archive.by_index(i).map_err(|e| e.to_string())?.name().replace('\\', "/");
            if name.ends_with("/manifest.json") && name.matches('/').count() == 1 {
                prefix = name.trim_end_matches("manifest.json").to_string();
                break;
            }
        }
        let mut extracted_total: u64 = 0;
        for i in 0..archive.len() {
            let mut entry = archive.by_index(i).map_err(|e| e.to_string())?;
            let raw_name = entry.name().replace('\\', "/");
            let name = if !prefix.is_empty() && raw_name.starts_with(&prefix) {
                raw_name[prefix.len()..].to_string()
            } else {
                raw_name
            };
            let name = name.trim_start_matches('/');
            if name.is_empty() { continue; }
            let mut rel = PathBuf::new();
            for part in name.split('/') {
                if part.is_empty() || part == "." { continue; }
                if part == ".." || part.contains(':') {
                    return Err("组件包包含非法路径".into());
                }
                rel.push(part);
            }
            if rel.as_os_str().is_empty() { continue; }
            let out = tmp.join(&rel);
            if entry.is_dir() || name.ends_with('/') {
                std::fs::create_dir_all(&out).map_err(|e| e.to_string())?;
            } else {
                if let Some(parent) = out.parent() {
                    std::fs::create_dir_all(parent).map_err(|e| e.to_string())?;
                }
                let mut f = std::fs::File::create(&out).map_err(|e| e.to_string())?;
                const MAX_EXTRACTED: u64 = 512 * 1024 * 1024;
                let remaining = MAX_EXTRACTED.saturating_sub(extracted_total);
                let written = std::io::copy(&mut (&mut entry).take(remaining + 1), &mut f)
                    .map_err(|e| e.to_string())?;
                if written > remaining {
                    return Err("组件包解压后过大".into());
                }
                extracted_total += written;
                let _ = f.flush();
            }
        }
        if !tmp.join("manifest.json").is_file() {
            return Err("组件包缺少 manifest.json".into());
        }
        // Validate the two runtime entry points up front so enabling cannot
        // half-start a broken installation.
        if !tmp.join("WebView2Loader.dll").is_file() || !tmp.join("folia").join("index.html").is_file() {
            return Err("Folia 舞台组件缺少 WebView2Loader.dll 或 folia/index.html".into());
        }
        // Remove the old archive-style install if present.
        let old_pack = dir.join(format!("{id}.jpack"));
        if old_pack.is_file() {
            let _ = std::fs::remove_file(&old_pack);
        }
        // Swap atomically enough for Windows: keep the old component until the
        // new one is in place, so a failed rename can restore it.
        let backup = dir.join(format!("{id}.backup.tmp"));
        if backup.exists() && !dst.exists() {
            let _ = std::fs::rename(&backup, &dst);
        }
        let _ = std::fs::remove_dir_all(&backup);
        let had_dst = dst.exists();
        if had_dst {
            std::fs::rename(&dst, &backup).map_err(|e| format!("无法备份旧组件: {e}"))?;
        }
        if let Err(e) = std::fs::rename(&tmp, &dst) {
            if had_dst {
                let _ = std::fs::rename(&backup, &dst);
            }
            return Err(format!("安装组件失败: {e}"));
        }
        if had_dst {
            let _ = std::fs::remove_dir_all(&backup);
        }
        Ok(())
    })();
    if result.is_err() {
        let _ = std::fs::remove_dir_all(&tmp);
    }
    result?;
    refresh();
    Ok(dst)
}

fn copy_into_installed(src: &Path, id: &str) -> Result<PathBuf, String> {
    let dir = install_dir();
    std::fs::create_dir_all(&dir).map_err(|e| format!("无法创建插件目录: {e}"))?;
    let dst = dir.join(format!("{id}.jpack"));
    let tmp = dir.join(format!("{id}.jpack.tmp"));
    let _ = std::fs::remove_file(&tmp);
    if let Err(e) = std::fs::copy(src, &tmp) {
        let _ = std::fs::remove_file(&tmp);
        return Err(format!("复制失败: {e}"));
    }
    // Windows `rename` refuses to overwrite an existing file, so re-installing
    // or updating a pack must drop the previous copy first.
    if dst.exists() {
        if let Err(e) = std::fs::remove_file(&dst) {
            let _ = std::fs::remove_file(&tmp);
            return Err(format!("替换旧插件失败: {e}"));
        }
    }
    if let Err(e) = std::fs::rename(&tmp, &dst) {
        let _ = std::fs::remove_file(&tmp);
        return Err(format!("安装失败: {e}"));
    }
    refresh();
    Ok(dst)
}

/// 安装本地统一目录里的插件包。
pub fn install_local(id: &str) -> Result<(), String> {
    let src = find_local_file(id).ok_or_else(|| format!("本地目录中没有找到 {id}.jpack"))?;
    let real_id = read_pack_id(&src)?;
    if real_id == "stage-folia" || is_component_archive(&src) {
        extract_component_archive(&src, &real_id)?;
    } else {
        copy_into_installed(&src, &real_id)?;
    }
    Ok(())
}

/// 从任意本地文件导入插件包，返回其 id。
#[allow(dead_code)] // 从文件导入安装，待“从文件安装”入口接入
pub fn install_file(path: &Path) -> Result<String, String> {
    let id = read_pack_id(path)?;
    if id == "stage-folia" || is_component_archive(path) {
        extract_component_archive(path, &id)?;
    } else {
        copy_into_installed(path, &id)?;
    }
    Ok(id)
}

/// 安装本地目录中全部插件包，返回安装数量。重型舞台组件必须显式安装，
/// 不随首次启动自动装入。
pub fn install_all_local() -> usize {
    let mut done = 0;
    for pack in CATALOG {
        if pack.id == "stage-folia" {
            continue;
        }
        if !is_installed(pack.id) && find_local_file(pack.id).is_some() {
            if install_local(pack.id).is_ok() {
                done += 1;
            }
        }
    }
    done
}

pub fn remove(id: &str) -> Result<(), String> {
    let dir = install_dir();
    let file = dir.join(format!("{id}.jpack"));
    if file.is_file() {
        std::fs::remove_file(&file).map_err(|e| format!("卸载失败: {e}"))?;
    }
    let folder = dir.join(id);
    if folder.is_dir() {
        std::fs::remove_dir_all(&folder).map_err(|e| format!("卸载失败: {e}"))?;
    }
    refresh();
    Ok(())
}

/// 在线下载地址：source 为空用默认地址；`{id}` 占位符会被替换。
pub fn download_url(source: &str, id: &str) -> String {
    let base = if source.trim().is_empty() { DEFAULT_SOURCE } else { source.trim() };
    if base.contains("{id}") {
        return base.replace("{id}", id);
    }
    let clean = base.trim_end_matches('/');
    if clean.ends_with(".jpack") || clean.ends_with(".zip") {
        return clean.to_string();
    }
    let clean = if let Some(dir) = clean.strip_suffix("index.json") {
        dir.trim_end_matches('/')
    } else {
        clean
    };
    format!("{clean}/{id}.jpack")
}

/// Online download and install (blocking; call from a background thread).
/// `source` empty uses the default CDN, with a GitHub raw + mirror fallback so
/// one stale/unreachable CDN never blocks pack installation.
pub fn download_and_install(source: &str, id: &str) -> Result<String, String> {
    let url = download_url(source, id);
    let dir = install_dir();
    std::fs::create_dir_all(&dir).map_err(|e| format!("无法创建插件目录: {e}"))?;
    let tmp = dir.join(format!("{id}.download.tmp"));
    const MAX_PACK_DOWNLOAD: u64 = 160 * 1024 * 1024;
    let timeout = std::time::Duration::from_secs(120);
    let mut result = jiyin_net::download_to_file(&url, &tmp, timeout, MAX_PACK_DOWNLOAD);
    if result.is_err() && uses_default_source(source) {
        let fallback = format!(
            "https://raw.githubusercontent.com/mc2100/hongchen-zhiyin/HEAD/style-packs/{id}.jpack"
        );
        result = jiyin_net::download_to_file(&fallback, &tmp, timeout, MAX_PACK_DOWNLOAD);
    }
    result.map_err(|e| format!("下载失败（{url}）: {e}"))?;
    let real = match read_pack_id(&tmp) {
        Ok(real) => real,
        Err(e) => {
            let _ = std::fs::remove_file(&tmp);
            return Err(e);
        }
    };
    let result = if real == "stage-folia" || is_component_archive(&tmp) {
        extract_component_archive(&tmp, &real).map(|_| real.clone())
    } else {
        copy_into_installed(&tmp, &real).map(|_| real.clone())
    };
    let _ = std::fs::remove_file(&tmp);
    result?;
    Ok(real)
}

/// 进度条 / 音量条样式对应的插件包 id；内置的极简圆角 / 极简方条返回 None。
pub fn bar_pack_id(style: crate::settings::FloatingBarStyle) -> Option<&'static str> {
    use crate::settings::FloatingBarStyle as S;
    match style {
        S::Solid | S::Square => None,
        S::Jelly => Some("bar-jelly"),
        S::Wave => Some("bar-wave"),
        S::WaveM2 => Some("bar-wavem2"),
        S::Mosaic => Some("bar-mosaic"),
        S::Segments => Some("bar-segments"),
        S::Glow => Some("bar-glow"),
        S::Bubbles => Some("bar-bubbles"),
        S::Aurora => Some("bar-aurora"),
    }
}

pub fn bar_style_available(style: crate::settings::FloatingBarStyle) -> bool {
    match bar_pack_id(style) {
        None => true,
        Some(id) => is_enabled(id),
    }
}

/// 律动样式对应的插件包 id（全部律动样式都是插件）。
pub fn rhythm_pack_id(style: crate::settings::FloatingRhythmStyle) -> &'static str {
    use crate::settings::FloatingRhythmStyle as S;
    match style {
        S::Bars => "rhythm-bars",
        S::Wave => "rhythm-wave",
        S::Dots => "rhythm-dots",
        S::Pulse => "rhythm-pulse",
    }
}

pub fn rhythm_style_available(style: crate::settings::FloatingRhythmStyle) -> bool {
    is_enabled(rhythm_pack_id(style))
}

/// Installed WebView2 component directory (extracted layout) for `id`.
pub fn component_dir(id: &str) -> Option<PathBuf> {
    let dir = install_dir().join(id);
    if dir.join("manifest.json").is_file() { Some(dir) } else { None }
}

/// Whether a real WebView2 runtime component is installed and usable.
pub fn component_available(id: &str) -> bool {
    if id == "stage-folia" {
        component_dir(id).is_some_and(|d| d.join("WebView2Loader.dll").is_file() && d.join("folia").join("index.html").is_file())
    } else {
        component_dir(id).is_some()
    }
}

/// 舞台演出（重型舞台）插件包：需要真实 WebView2 组件已安装并启用。
pub fn stage_available() -> bool {
    is_enabled("stage-folia") && component_available("stage-folia")
}

/// 默认安装来源：设置里的自定义地址，为空则用默认地址。
pub fn effective_source(custom: &str) -> String {
    if custom.trim().is_empty() {
        DEFAULT_SOURCE.to_string()
    } else {
        custom.trim().to_string()
    }
}

/// True when the caller did not configure a custom source, i.e. the built-in
/// jsDelivr catalog is in use and the GitHub raw mirror is a valid fallback.
fn uses_default_source(source: &str) -> bool {
    let trimmed = source.trim().trim_end_matches('/');
    trimmed.is_empty() || trimmed == DEFAULT_SOURCE.trim_end_matches('/')
}

/// GitHub raw fallback for the built-in beautify catalog, served through the
/// shared mirror channel.
fn default_github_index_url() -> String {
    "https://raw.githubusercontent.com/mc2100/hongchen-zhiyin/HEAD/style-packs/index.json".to_string()
}

/// Peel a mirror proxy prefix off a URL, recovering the nested original address.
/// Pure string parsing; never touches the network.
///
/// Mirrors commonly wrap GitHub as `<mirror>/<original>` (e.g.
/// `https://gh-proxy.org/https://github.com/owner/repo/raw/main/x.jpack`), or
/// omit the prefix scheme (`gh-proxy.org/https://...`). If the trimmed string
/// itself starts with an http/https scheme, the nested original is the second
/// scheme occurrence; otherwise the first scheme occurrence is the nested one.
/// Anything that does not resolve to an http/https address returns `None`.
fn underlying_url(url: &str) -> Option<&str> {
    let s = url.trim();
    if s.is_empty() {
        return None;
    }
    if jiyin_net::is_github_url(s) {
        return Some(s);
    }
    let starts_scheme = (s.len() >= 8 && s[..8].eq_ignore_ascii_case("https://"))
        || (s.len() >= 7 && s[..7].eq_ignore_ascii_case("http://"));
    let lower = s.to_ascii_lowercase();
    let bytes = lower.as_bytes();
    let mut occ: Vec<usize> = Vec::new();
    let mut i = 0;
    while i + 7 <= bytes.len() {
        if i + 8 <= bytes.len() && &bytes[i..i + 8] == b"https://" {
            occ.push(i);
            i += 8;
        } else if &bytes[i..i + 7] == b"http://" {
            occ.push(i);
            i += 7;
        } else {
            i += 1;
        }
    }
    if occ.is_empty() {
        return None;
    }
    let idx = if starts_scheme { *occ.get(1)? } else { occ[0] };
    // The prefix before the nested scheme must be an origin/path proxy head,
    // not a query/fragment that merely mentions another URL.
    let scheme_len = if s.len() >= 8 && s[..8].eq_ignore_ascii_case("https://") { 8 } else { 7 };
    let head = if starts_scheme { &s[scheme_len..idx] } else { &s[..idx] };
    if head.contains('?') || head.contains('#') {
        return None;
    }
    let nested = &s[idx..];
    let looks_http = nested.len() >= 8 && nested[..8].eq_ignore_ascii_case("https://")
        || nested.len() >= 7 && nested[..7].eq_ignore_ascii_case("http://");
    if looks_http { Some(nested) } else { None }
}

/// The nested original address when the resource (possibly wrapped in a mirror
/// proxy prefix) ultimately points at a GitHub-owned host; otherwise `None`.
pub(crate) fn underlying_github_url(url: &str) -> Option<&str> {
    underlying_url(url).filter(|nested| jiyin_net::is_github_url(nested))
}

/// Whether the resource (possibly wrapped in a mirror proxy prefix) ultimately
/// points at a GitHub-owned host. The tight `is_github_url` only sees the outer
/// mirror host, so proxy-wrapped GitHub links would otherwise fall back to a
/// plain direct GET and lose the mirror race/fallback channel.
pub(crate) fn is_github_resource(url: &str) -> bool {
    underlying_github_url(url).is_some()
}

/// Fetch a catalog/text resource through the channel matching its real target.
///
/// - Plain GitHub URL: shared GitHub channel (mirror race + direct fallback).
/// - Mirror-prefixed GitHub URL: keep the configured mirror first, then retry
///   the underlying raw address through the shared GitHub channel. The net
///   layer's `github_download_urls` never adds another mirror prefix to an
///   already-prefixed URL (its strict check rejects the outer mirror host), so
///   no double-prefixing can occur.
/// - Everything else: plain direct GET.
pub(crate) fn fetch_text_channel(
    url: &str,
    timeout: Duration,
    max_bytes: u64,
) -> Result<String, jiyin_net::NetError> {
    if jiyin_net::is_github_url(url) {
        return jiyin_net::get_github_text(url, timeout, max_bytes);
    }
    if let Some(nested) = underlying_github_url(url) {
        match jiyin_net::get_text(url, timeout, max_bytes) {
            Ok(text) => return Ok(text),
            Err(_) => return jiyin_net::get_github_text(nested, timeout, max_bytes),
        }
    }
    jiyin_net::get_text(url, timeout, max_bytes)
}

/// 美化插件索引（在线列表）里的一项。
#[derive(Clone, Debug)]
pub struct RemotePack {
    pub id: String,
    pub name: String,
    pub name_zh: String,
    pub kind: String,
    pub version: String,
    pub author: String,
    pub desc: String,
    pub desc_zh: String,
    pub cover: String,
    pub link: String,
}

impl RemotePack {
    /// 已知目录项按目录补齐展示信息。
    fn from_id(id: String, value: &serde_json::Value) -> Option<RemotePack> {
        let known = CATALOG.iter().find(|p| p.id == id);
        known?;
        let k = known?;
        let pick = |key: &str| value.get(key).and_then(|v| v.as_str()).map(|s| s.trim().to_string());
        Some(RemotePack {
            id: id.clone(),
            name: pick("name").or_else(|| pick("name_en")).unwrap_or_else(|| k.name_en.to_string()),
            name_zh: pick("name_zh").unwrap_or_else(|| k.name_zh.to_string()),
            kind: pick("kind").unwrap_or_else(|| k.kind.to_string()),
            version: pick("version").unwrap_or_else(|| k.version.to_string()),
            author: pick("author").unwrap_or_else(|| k.author.to_string()),
            desc: pick("description").or_else(|| pick("desc")).or_else(|| pick("desc_en")).unwrap_or_else(|| k.desc_en.to_string()),
            desc_zh: pick("description_zh").or_else(|| pick("desc_zh")).unwrap_or_else(|| k.desc_zh.to_string()),
            cover: pick("cover").or_else(|| pick("preview")).or_else(|| pick("image")).or_else(|| pick("icon")).unwrap_or_default(),
            link: pick("url").or_else(|| pick("homepage")).or_else(|| pick("repo")).or_else(|| pick("site")).unwrap_or_default(),
        })
    }
}

/// 美化插件在线索引地址：source 为空用默认地址；`{id}` 不适用索引，直接以 `/index.json` 结尾。
pub fn index_url(source: &str) -> String {
    let base = effective_source(source);
    let clean = base.trim_end_matches('/');
    if clean.ends_with(".json") {
        clean.to_string()
    } else if clean.ends_with(".jpack") || clean.ends_with(".zip") {
        // 单项直链：取同目录的 index.json。
        match clean.rfind('/') {
            Some(pos) => format!("{}/index.json", &clean[..pos]),
            None => clean.to_string(),
        }
    } else {
        format!("{clean}/index.json")
    }
}

/// 拉取美化插件索引（阻塞调用，请放到后台线程）。远端为空或没有已知条目时返回空列表。
/// Fetches several beautify community indexes concurrently while preserving
/// source order (built-in source first) and de-duplicating packs by id.
pub fn fetch_indices(sources: &[String]) -> (Vec<(RemotePack, String)>, Vec<String>) {
    if sources.is_empty() {
        return (Vec::new(), Vec::new());
    }
    let results: Vec<Result<Vec<RemotePack>, String>> = std::thread::scope(|scope| {
        let handles: Vec<_> = sources
            .iter()
            .map(|source| {
                let source = source.clone();
                scope.spawn(move || fetch_index(&source))
            })
            .collect();
        handles
            .into_iter()
            .map(|handle| handle.join().unwrap_or_else(|_| Err("美化社区源加载线程异常退出".into())))
            .collect()
    });
    let mut merged: Vec<(RemotePack, String)> = Vec::new();
    let mut seen = std::collections::HashSet::new();
    let mut warnings = Vec::new();
    for (source, result) in sources.iter().zip(results) {
        match result {
            Ok(list) => {
                for pack in list {
                    if seen.insert(pack.id.clone()) {
                        merged.push((pack, source.clone()));
                    }
                }
            }
            Err(err) => warnings.push(err),
        }
    }
    (merged, warnings)
}

pub fn fetch_index(source: &str) -> Result<Vec<RemotePack>, String> {
    let url = index_url(source);
    let timeout = std::time::Duration::from_secs(15);
    let fetch = |target: &str| fetch_text_channel(target, timeout, 4 << 20);
    let mut fetched = fetch(&url);
    if fetched.is_err() && uses_default_source(source) {
        fetched = fetch(&default_github_index_url());
    }
    let body = fetched.map_err(|e| format!("无法访问 {url}: {e}"))?;
    let value: serde_json::Value = serde_json::from_str(&body).map_err(|e| format!("索引格式无效: {e}"))?;
    let items = value
        .get("packs")
        .and_then(|v| v.as_array())
        .cloned()
        .or_else(|| value.as_array().cloned())
        .unwrap_or_default();
    let mut out = Vec::new();
    for item in items {
        let id = item
            .as_str()
            .map(|s| s.to_string())
            .or_else(|| item.get("id").and_then(|v| v.as_str()).map(|s| s.to_string()))
            .unwrap_or_default();
        let id = id.trim().to_string();
        if let Some(pack) = RemotePack::from_id(id, &item) {
            if !out.iter().any(|p: &RemotePack| p.id == pack.id) {
                out.push(pack);
            }
        }
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn download_urls_cover_index_and_direct_files() {
        assert_eq!(download_url("", "bar-jelly"), format!("{DEFAULT_SOURCE}/bar-jelly.jpack"));
        assert_eq!(download_url("https://example.com/p/", "bar-jelly"), "https://example.com/p/bar-jelly.jpack");
        assert_eq!(download_url("https://example.com/{id}.zip", "bar-wave"), "https://example.com/bar-wave.zip");
        assert_eq!(download_url("https://example.com/a.zip", "bar-wave"), "https://example.com/a.zip");
    }

    #[test]
    fn catalog_ids_are_unique_and_safe() {
        let mut seen = HashSet::new();
        for p in CATALOG {
            assert!(seen.insert(p.id), "duplicate {}", p.id);
            assert!(p
                .id
                .chars()
                .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-'));
        }
    }

    #[test]
    fn github_resource_recognizes_plain_and_proxy_wrapped() {
        assert!(is_github_resource("https://github.com/owner/repo/raw/main/x.jpack"));
        assert!(is_github_resource("https://raw.githubusercontent.com/owner/repo/main/x"));
        assert!(is_github_resource("https://gh-proxy.org/https://github.com/a/b/raw/main/x.jpack"));
        assert!(is_github_resource("https://mirror.example/https://raw.githubusercontent.com/a/b/main/x"));
        assert!(is_github_resource("gh-proxy.org/https://github.com/a/b/raw/main/x.jpack"));
        assert!(is_github_resource("https://gh-proxy.com//https://gist.githubusercontent.com/a/b/main/x"));
        assert!(is_github_resource("HTTPS://gh-proxy.org/HTTPS://github.com/a/b/raw/main/x.jpack"));
    }

    #[test]
    fn github_resource_rejects_disguised_and_non_github() {
        assert!(!is_github_resource("https://evil.example/github.com/x"));
        assert!(!is_github_resource("https://example.com/a.zip"));
        assert!(!is_github_resource("ftp://github.com/x"));
        assert!(!is_github_resource(""));
        assert!(!is_github_resource("not a url"));
        assert!(!is_github_resource("https://github.com.evil.com/"));
        assert!(!is_github_resource("https://evil-githubusercontent.com/"));
        assert!(!is_github_resource("https://github.com@evil.com/"));
        assert!(!is_github_resource("https://example.com/?next=https://github.com/x"));
    }

    #[test]
    fn underlying_github_url_peels_proxy_prefix() {
        assert_eq!(
            underlying_github_url("https://gh-proxy.org/https://github.com/a/b/raw/main/x.jpack"),
            Some("https://github.com/a/b/raw/main/x.jpack")
        );
        assert_eq!(
            underlying_github_url("https://mirror.example/https://raw.githubusercontent.com/a/b/main/x"),
            Some("https://raw.githubusercontent.com/a/b/main/x")
        );
        assert_eq!(underlying_github_url("https://example.com/a.zip"), None);
        assert_eq!(underlying_github_url("https://evil.example/github.com/x"), None);
    }
}
