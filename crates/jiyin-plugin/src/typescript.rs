//! TypeScript plugins, made JavaScript at load time.
//!
//! The community writes MyGo plugins in both languages, and MyGo itself
//! accepts either. The sandbox only runs JavaScript, so a `.ts` entry module is
//! translated to JavaScript before QuickJS ever sees it.
//!
//! The TypeScript compiler is no longer linked into the app: it lives in the
//! external component `packs/ts-compiler/jiyin-tsc.exe` (in the app's folder
//! or `%APPDATA%\jiyin\packs\ts-compiler\`). Each result is cached by source
//! hash, so the compiler is only started when a plugin changes; JavaScript
//! plugins and cached TypeScript plugins never touch it.

use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

/// Folder (under `<exe dir>/packs` or `%APPDATA%\jiyin\packs`) that holds the
/// external TypeScript compiler component.
pub(crate) const TS_COMPILER_PACK: &str = "ts-compiler";
const TS_COMPILER_EXE: &str = "jiyin-tsc.exe";

/// `true` when `file` names a TypeScript module the sandbox can run.
pub(crate) fn is_typescript(file: &Path) -> bool {
    matches!(
        file.extension()
            .and_then(|extension| extension.to_str())
            .map(|extension| extension.to_ascii_lowercase())
            .as_deref(),
        Some("ts" | "mts" | "cts")
    )
}

fn extension_of(file: &Path) -> String {
    file.extension()
        .and_then(|extension| extension.to_str())
        .map(|extension| extension.to_ascii_lowercase())
        .unwrap_or_else(|| "ts".to_string())
}

/// Every place the external TypeScript compiler may live, in priority order.
fn compiler_candidates() -> Vec<PathBuf> {
    let mut out: Vec<PathBuf> = Vec::new();
    if let Some(path) = std::env::var_os("JIYIN_TSC") {
        out.push(PathBuf::from(path));
    }
    if let Ok(exe) = std::env::current_exe() {
        if let Some(dir) = exe.parent() {
            out.push(dir.join("packs").join(TS_COMPILER_PACK).join(TS_COMPILER_EXE));
            out.push(dir.join("packs").join(TS_COMPILER_EXE));
        }
    }
    if let Some(appdata) = std::env::var_os("APPDATA") {
        out.push(
            PathBuf::from(&appdata)
                .join("jiyin")
                .join("packs")
                .join(TS_COMPILER_PACK)
                .join(TS_COMPILER_EXE),
        );
    }
    if let Some(local) = std::env::var_os("LOCALAPPDATA") {
        out.push(
            PathBuf::from(&local)
                .join("jiyin")
                .join("packs")
                .join(TS_COMPILER_PACK)
                .join(TS_COMPILER_EXE),
        );
    }
    out
}

/// The external TypeScript compiler component, when it is installed.
pub fn ts_compiler_path() -> Option<PathBuf> {
    compiler_candidates().into_iter().find(|path| path.is_file())
}

/// Whether the external TypeScript compiler component is present.
pub fn ts_compiler_available() -> bool {
    ts_compiler_path().is_some()
}

fn cache_dir() -> PathBuf {
    if let Some(dir) = std::env::var_os("JIYIN_TS_CACHE") {
        return PathBuf::from(dir);
    }
    if let Some(appdata) = std::env::var_os("APPDATA") {
        return PathBuf::from(appdata).join("jiyin").join("cache").join("ts");
    }
    std::env::temp_dir().join("jiyin-ts-cache")
}

fn cache_key(extension: &str, source: &str, compiler: Option<&Path>) -> String {
    use md5::{Digest, Md5};
    let mut hasher = Md5::new();
    hasher.update(extension.as_bytes());
    hasher.update(b"\0");
    hasher.update(source.as_bytes());
    hasher.update(b"\0");
    if let Some(path) = compiler {
        if let Ok(meta) = std::fs::metadata(path) {
            hasher.update(meta.len().to_le_bytes());
            if let Ok(modified) = meta.modified() {
                if let Ok(since) = modified.duration_since(std::time::UNIX_EPOCH) {
                    hasher.update(since.as_nanos().to_le_bytes());
                }
            }
        }
    }
    hex::encode(hasher.finalize())
}

fn run_compiler(compiler: &Path, extension: &str, source: &str) -> Result<String, String> {
    let mut child = Command::new(compiler)
        .arg(extension)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|error| format!("TypeScript: can't start {}: {error}", compiler.display()))?;
    if let Some(mut stdin) = child.stdin.take() {
        let _ = stdin.write_all(source.as_bytes());
    }
    let output = child
        .wait_with_output()
        .map_err(|error| format!("TypeScript: compiler failed: {error}"))?;
    if !output.status.success() {
        let stderr = String::from_utf8_lossy(&output.stderr);
        let message = stderr.trim();
        if message.is_empty() {
            return Err(format!(
                "TypeScript: compiler exited with {}",
                output.status
            ));
        }
        return Err(message.to_string());
    }
    let js = String::from_utf8(output.stdout)
        .map_err(|_| "TypeScript: compiler answered text that isn't UTF-8".to_string())?;
    if js.trim().is_empty() && !source.trim().is_empty() {
        return Err("TypeScript: compiler answered empty JavaScript".to_string());
    }
    Ok(js)
}

/// The JavaScript for `source`, which is answered as it is for JavaScript.
pub(crate) fn to_javascript(file: &Path, source: &str) -> Result<String, String> {
    if !is_typescript(file) {
        return Ok(source.to_string());
    }
    let extension = extension_of(file);
    let compiler = ts_compiler_path();
    let key = cache_key(&extension, source, compiler.as_deref());
    let cache = cache_dir().join(format!("{key}.js"));
    if let Ok(cached) = std::fs::read_to_string(&cache) {
        return Ok(cached);
    }
    let Some(compiler) = compiler else {
        let exe_dir = std::env::current_exe()
            .ok()
            .and_then(|exe| exe.parent().map(|dir| dir.to_path_buf()))
            .map(|dir| dir.join("packs").join(TS_COMPILER_PACK).join(TS_COMPILER_EXE))
            .map(|path| path.display().to_string())
            .unwrap_or_else(|| "packs\\ts-compiler\\jiyin-tsc.exe".to_string());
        return Err(format!(
            "TypeScript 插件需要外挂组件 ts-compiler（{TS_COMPILER_EXE}）：请把它放到 {exe_dir} 或 %APPDATA%\\jiyin\\packs\\{TS_COMPILER_PACK}\\{TS_COMPILER_EXE}"
        ));
    };
    let js = run_compiler(&compiler, &extension, source)?;
    let dir = cache_dir();
    if std::fs::create_dir_all(&dir).is_ok() {
        let _ = std::fs::write(&cache, &js);
    }
    Ok(js)
}