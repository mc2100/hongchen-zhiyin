//! Looking for a newer version of the app in Hongchen Zhiyin's GitHub releases,
//! which is the repository `mygo.config.ts` configures for updates. The
//! updater plugin MyGo Music uses checks it once a day; this does the same.

use serde::{Deserialize, Serialize};
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Duration;

/// The repository releases are looked for in, from `mygo.config.ts`.
pub const REPO: &str = "mc2100/hongchen-zhiyin";

/// The version this build carries, as `mygo.App.Version()` is the app's.
pub fn current_version() -> &'static str {
    env!("CARGO_PKG_VERSION")
}

/// The newer version a check found, and where its release and Windows
/// installer are.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Release {
    pub version: String,
    pub url: String,
    pub installer: Option<String>,
    /// The `SHA256SUMS.txt` asset's download URL, so the installer can be
    /// verified against the checksum before it is run.
    pub(crate) sums: Option<String>,
}

#[derive(Deserialize)]
struct ApiRelease {
    tag_name: String,
    #[serde(default)]
    html_url: String,
    #[serde(default)]
    assets: Vec<ApiAsset>,
}

#[derive(Deserialize)]
struct ApiAsset {
    name: String,
    browser_download_url: String,
}

/// Looks for a newer version than `current`, answering it when there is one.
/// No newer release answers none; what went wrong says why.
pub(crate) fn check(current: &str) -> Result<Option<Release>, String> {
    let url = format!("https://api.github.com/repos/{REPO}/releases/latest");
    let release: ApiRelease =
        jiyin_net::github_api_json(&url, Duration::from_secs(20)).map_err(|e| format!("GitHub: {e}"))?;
    let version = release
        .tag_name
        .trim()
        .trim_start_matches(['v', 'V'])
        .to_string();
    if !jiyin_plugin::is_newer(&version, current) {
        return Ok(None);
    }
    let assets: Vec<(String, String)> = release
        .assets
        .into_iter()
        .map(|asset| (asset.name, asset.browser_download_url))
        .collect();
    let installer = windows_installer(&assets);
    let sums = assets
        .iter()
        .find(|(name, _)| name.eq_ignore_ascii_case("SHA256SUMS.txt"))
        .map(|(_, url)| url.clone());
    Ok(Some(Release {
        version,
        url: release.html_url,
        installer,
        sums,
    }))
}

/// Picks the Windows x64 installer from a release's assets: the setup `.exe`
/// made for amd64, rather than one for another machine or a bare archive.
pub(crate) fn windows_installer(assets: &[(String, String)]) -> Option<String> {
    let setup = |arch: &str| {
        assets.iter().find(|(name, _)| {
            let lower = name.to_ascii_lowercase();
            lower.ends_with(".exe") && lower.contains("setup") && lower.contains(arch)
        })
    };
    setup("amd64")
        .or_else(|| setup("x64"))
        .map(|(_, url)| url.clone())
}

/// Byte cap for the `SHA256SUMS.txt` manifest: a few lines, never more.
const SUMS_LIMIT: u64 = 256 * 1024;
/// Hard byte cap for the installer download, whatever the release lists.
const DOWNLOAD_LIMIT: u64 = 512 * 1024 * 1024;
const SUMS_TIMEOUT: Duration = Duration::from_secs(30);
const DOWNLOAD_TIMEOUT: Duration = Duration::from_secs(600);

/// The installer file name cleaned from its download URL: letters, digits,
/// `.`, `-`, `_` survive; anything else becomes `_`; an empty result falls
/// back to `setup.exe`.
fn installer_file_name(url: &str) -> String {
    let raw = url
        .rsplit('/')
        .next()
        .unwrap_or("setup.exe")
        .split(['?', '#'])
        .next()
        .unwrap_or("setup.exe");
    let cleaned: String = raw
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || matches!(c, '.' | '-' | '_') {
                c
            } else {
                '_'
            }
        })
        .collect();
    if cleaned.is_empty() {
        "setup.exe".to_string()
    } else {
        cleaned
    }
}

/// File name compared against a sums entry: drop a leading `./` and any
/// directory prefix, keeping only the basename.
fn sums_basename(name: &str) -> &str {
    let stripped = name.strip_prefix("./").unwrap_or(name);
    stripped.rsplit(['/', '\\']).next().unwrap_or(stripped)
}

/// Reads the expected SHA-256 (lowercase hex) for `file_name` out of a
/// `sha256sum`-style manifest. Lines are `<64 hex>  <name>`,
/// `<64 hex> *<name>` (binary marker), CRLF, surrounding whitespace, or a
/// `./`/directory prefix in the entry name. An unknown or malformed entry
/// answers none.
pub(crate) fn expected_sha256(sums_text: &str, file_name: &str) -> Option<String> {
    let target = sums_basename(file_name);
    for line in sums_text.lines() {
        let line = line.trim();
        if line.is_empty() {
            continue;
        }
        let hex_len = line.chars().take_while(|c| c.is_ascii_hexdigit()).count();
        if hex_len != 64 {
            continue;
        }
        let hex = &line[..hex_len];
        let rest = line[hex_len..]
            .trim_start_matches(|c| c == ' ' || c == '*' || c == '\t')
            .trim_start_matches('*');
        if sums_basename(rest.trim()) == target {
            return Some(hex.to_ascii_lowercase());
        }
    }
    None
}

/// Fetches a URL straight through the shared direct agent, with a hard byte
/// cap. The update manifest and installer never go through a GitHub mirror.
fn direct_get_bytes(url: &str, timeout: Duration, max_bytes: u64) -> Result<Vec<u8>, String> {
    let response = jiyin_net::agent().get(url).timeout(timeout).call().map_err(|error| error.to_string())?;
    if let Some(length) = response
        .header("Content-Length")
        .and_then(|value| value.trim().parse::<u64>().ok())
    {
        if length > max_bytes {
            return Err(format!("response is too large ({length} > {max_bytes} bytes)"));
        }
    }
    let mut reader = response.into_reader().take(max_bytes.saturating_add(1));
    let mut bytes = Vec::with_capacity(16 * 1024);
    let mut buf = [0u8; 64 * 1024];
    loop {
        match reader.read(&mut buf) {
            Ok(0) => break,
            Ok(n) => {
                bytes.extend_from_slice(&buf[..n]);
                if bytes.len() as u64 > max_bytes {
                    return Err(format!("response exceeded the {max_bytes} byte limit"));
                }
            }
            Err(error) => return Err(format!("read failed: {error}")),
        }
    }
    Ok(bytes)
}

/// Streams a URL to `part` (the sibling `.part` file of the future target),
/// hashing it as bytes arrive. Answers the byte count and the lowercase hex
/// digest; any failure, over-limit read or empty body removes `.part`.
fn direct_download_hashed(
    url: &str,
    part: &Path,
    timeout: Duration,
    max_bytes: u64,
) -> Result<(u64, String), String> {
    use sha2::{Digest, Sha256};
    let response = jiyin_net::agent().get(url).timeout(timeout).call().map_err(|error| error.to_string())?;
    if let Some(length) = response
        .header("Content-Length")
        .and_then(|value| value.trim().parse::<u64>().ok())
    {
        if length > max_bytes {
            return Err(format!("response is too large ({length} > {max_bytes} bytes)"));
        }
    }
    let mut file = std::fs::File::create(part)
        .map_err(|error| format!("writing {}: {error}", part.display()))?;
    let mut reader = response.into_reader().take(max_bytes.saturating_add(1));
    let mut buf = [0u8; 64 * 1024];
    let mut hasher = Sha256::new();
    let mut written: u64 = 0;
    let copied = (|| -> Result<(), String> {
        loop {
            match reader.read(&mut buf) {
                Ok(0) => break,
                Ok(n) => {
                    written += n as u64;
                    if written > max_bytes {
                        return Err(format!("response exceeded the {max_bytes} byte limit"));
                    }
                    hasher.update(&buf[..n]);
                    std::io::Write::write_all(&mut file, &buf[..n])
                        .map_err(|error| format!("write failed: {error}"))?;
                }
                Err(error) => return Err(format!("read failed: {error}")),
            }
        }
        Ok(())
    })();
    let flushed = file.flush();
    drop(file);
    if let Err(error) = copied {
        let _ = std::fs::remove_file(part);
        return Err(error);
    }
    if let Err(error) = flushed {
        let _ = std::fs::remove_file(part);
        return Err(format!("write failed: {error}"));
    }
    if written == 0 {
        let _ = std::fs::remove_file(part);
        return Err("the download was empty".to_string());
    }
    Ok((written, format!("{:x}", hasher.finalize())))
}

/// Downloads `release`'s Windows installer into `dir`, verifying it against
/// the release's `SHA256SUMS.txt` before it lands, answering where it
/// landed, as automatic downloads do in the background.
pub(crate) fn download(release: &Release, dir: &Path) -> Result<PathBuf, String> {
    let installer_url = release
        .installer
        .as_deref()
        .ok_or_else(|| "the release has no Windows installer".to_string())?;
    let sums_url = release
        .sums
        .as_deref()
        .ok_or_else(|| "the release has no SHA256SUMS.txt".to_string())?;
    std::fs::create_dir_all(dir).map_err(|error| error.to_string())?;

    let sums_text = String::from_utf8(
        direct_get_bytes(sums_url, SUMS_TIMEOUT, SUMS_LIMIT)
            .map_err(|error| format!("failed to download SHA256SUMS.txt: {error}"))?,
    )
    .map_err(|error| format!("SHA256SUMS.txt is not UTF-8: {error}"))?;

    let name = installer_file_name(installer_url);
    let expected = expected_sha256(&sums_text, &name)
        .ok_or_else(|| "SHA256SUMS.txt has no checksum for the installer".to_string())?;

    let target = dir.join(&name);
    let part = dir.join(format!("{name}.part"));
    let (_written, actual) = direct_download_hashed(installer_url, &part, DOWNLOAD_TIMEOUT, DOWNLOAD_LIMIT)
        .map_err(|error| format!("the download failed: {error}"))?;
    if actual != expected {
        let _ = std::fs::remove_file(&part);
        return Err("the installer's SHA-256 doesn't match SHA256SUMS.txt".into());
    }
    std::fs::rename(&part, &target).map_err(|error| {
        let _ = std::fs::remove_file(&part);
        format!("writing {}: {error}", target.display())
    })?;
    Ok(target)
}

/// What a downloaded update waiting to take effect is: its version and where
/// its installer landed.
#[derive(Serialize, Deserialize)]
struct PendingUpdate {
    version: String,
    path: String,
}

/// Sequence for atomic pending-file names, so two staged writes in one run
/// never share a temporary name.
static PENDING_SEQ: AtomicU64 = AtomicU64::new(0);

/// Remembers a downloaded installer for the next time the app opens, as
/// automatic downloads take effect then. The pending JSON is written to a
/// temporary file and renamed into place, so a crash mid-write cannot leave a
/// half-written `pending.json`.
pub(crate) fn stage_update(release: &Release, path: &Path, dir: &Path) -> Result<(), String> {
    std::fs::create_dir_all(dir).map_err(|error| error.to_string())?;
    let pending = PendingUpdate {
        version: release.version.clone(),
        path: path.to_string_lossy().into_owned(),
    };
    let json = serde_json::to_vec(&pending).map_err(|error| error.to_string())?;
    let seq = PENDING_SEQ.fetch_add(1, Ordering::Relaxed);
    let tmp = dir.join(format!("pending.json.{}.{seq}.tmp", std::process::id()));
    let write = (|| -> Result<(), String> {
        let mut file = std::fs::File::create(&tmp).map_err(|error| error.to_string())?;
        std::io::Write::write_all(&mut file, &json).map_err(|error| error.to_string())?;
        file.sync_all().map_err(|error| error.to_string())?;
        Ok(())
    })();
    if let Err(error) = write {
        let _ = std::fs::remove_file(&tmp);
        return Err(error);
    }
    std::fs::rename(&tmp, dir.join("pending.json")).map_err(|error| {
        let _ = std::fs::remove_file(&tmp);
        format!("writing pending.json: {error}")
    })?;
    Ok(())
}

/// The installer kept from a run before, when it is newer than this build,
/// to take effect as the app opens; none when there is nothing waiting. The
/// staged path must live inside the updates directory: anything pointing
/// outside it (or that cannot be resolved) is dropped instead of run.
pub fn take_pending_update(dir: &Path) -> Option<PathBuf> {
    let text = std::fs::read(dir.join("pending.json")).ok()?;
    let pending: PendingUpdate = serde_json::from_slice(&text).ok()?;
    let remove_pending = |dir: &Path| {
        let _ = std::fs::remove_file(dir.join("pending.json"));
    };
    if !jiyin_plugin::is_newer(&pending.version, current_version()) {
        remove_pending(dir);
        return None;
    }
    let path = PathBuf::from(&pending.path);
    let canonical_dir = std::fs::canonicalize(dir).ok();
    let canonical_path = std::fs::canonicalize(&path).ok();
    let accepted = match (&canonical_dir, &canonical_path) {
        (Some(canonical_dir), Some(canonical_path)) => {
            canonical_path.starts_with(canonical_dir)
                && canonical_path != canonical_dir
                && path.is_file()
        }
        _ => false,
    };
    if !accepted {
        remove_pending(dir);
        return None;
    }
    // Taken once, so a run that fails to start it doesn't try forever.
    remove_pending(dir);
    Some(path)
}

/// Where looking for an update stands, as the settings and the tray show it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum UpdateState {
    /// Nothing looked for yet.
    Idle,
    Checking,
    UpToDate,
    Available(Release),
    Downloading(Release),
    Ready(Release, PathBuf),
    DownloadFailed(Release, String),
    Failed(String),
}

#[cfg(test)]
mod tests {
    use super::*;
    use sha2::{Digest, Sha256};
    use std::io::{Read, Write};
    use std::net::TcpListener;

    fn release(installer: Option<String>, sums: Option<String>) -> Release {
        Release {
            version: "999.0.0".into(),
            url: "https://example.com".into(),
            installer,
            sums,
        }
    }

    #[test]
    fn expected_sha256_parses_sha256sum_lines() {
        let hex = "9f86d081884c7d659a2feaa0c55ad015a3bf4f1b2b0b822cd15d6c15b0f00a08";
        let cases: Vec<(String, String, Option<String>)> = vec![
            // Normal two-space line.
            (format!("{hex}  jiyin-setup.exe"), "jiyin-setup.exe".into(), Some(hex.into())),
            // CRLF line ending.
            (format!("{hex}\r  jiyin-setup.exe\r\n"), "jiyin-setup.exe".into(), Some(hex.into())),
            // Binary marker `*`.
            (format!("{hex} *jiyin-setup.exe"), "jiyin-setup.exe".into(), Some(hex.into())),
            // `./` prefix on the entry name.
            (format!("{hex}  ./jiyin-setup.exe"), "jiyin-setup.exe".into(), Some(hex.into())),
            // Directory prefix on the entry name.
            (format!("{hex}  dist/jiyin-setup.exe"), "jiyin-setup.exe".into(), Some(hex.into())),
            // Uppercase hex is accepted and lowercased in the answer.
            (
                format!("{}  jiyin-setup.exe", hex.to_uppercase()),
                "jiyin-setup.exe".into(),
                Some(hex.into()),
            ),
            // Short hash.
            ("abcdef  jiyin-setup.exe".into(), "jiyin-setup.exe".into(), None),
            // Non-hex hash character.
            (
                "g086d081884c7d659a2feaa0c55ad015a3bf4f1b2b0b822cd15d6c15b0f00a08  jiyin-setup.exe".into(),
                "jiyin-setup.exe".into(),
                None,
            ),
            // File name does not match.
            (format!("{hex}  other.exe"), "jiyin-setup.exe".into(), None),
            // Empty text.
            ("".into(), "jiyin-setup.exe".into(), None),
        ];
        for (line, file, expected) in cases {
            assert_eq!(
                expected_sha256(&line, &file).as_deref(),
                expected.as_deref(),
                "line: {line:?}"
            );
        }
    }

    /// Serves `body` for the installer and `sums_body` for the manifest on a
    /// loopback port; answers the port.
    fn spawn_server(sums_body: String) -> u16 {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        let installer_body = b"setup-bytes".to_vec();
        std::thread::spawn(move || {
            for stream in listener.incoming().take(2).flatten() {
                let mut stream = stream;
                let _ = stream.set_read_timeout(Some(Duration::from_secs(2)));
                let mut head = Vec::new();
                let mut buf = [0u8; 1024];
                while !head.windows(4).any(|window| window == b"\r\n\r\n") {
                    match stream.read(&mut buf) {
                        Ok(0) | Err(_) => break,
                        Ok(n) => head.extend_from_slice(&buf[..n]),
                    }
                }
                let request = String::from_utf8_lossy(&head);
                let target = request
                    .lines()
                    .next()
                    .and_then(|line| line.split_whitespace().nth(1))
                    .unwrap_or("/");
                let body: Vec<u8> = if target.starts_with("/SHA256SUMS.txt") {
                    sums_body.clone().into_bytes()
                } else {
                    installer_body.clone()
                };
                let response = format!(
                    "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                    body.len()
                );
                let _ = stream.write_all(response.as_bytes());
                let _ = stream.write_all(&body);
            }
        });
        port
    }

    static DL_SEQ: AtomicU64 = AtomicU64::new(0);

    fn temp_dir(tag: &str) -> PathBuf {
        let seq = DL_SEQ.fetch_add(1, Ordering::Relaxed);
        let dir = std::env::temp_dir().join(format!("jiyin-updates-dl-{}-{seq}-{tag}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn download_verifies_sha256_and_rejects_mismatch() {
        let installer_body = b"setup-bytes";
        let digest = Sha256::digest(installer_body);
        let hex = format!("{:x}", digest);
        let mut dirs = Vec::new();

        // a) Correct checksum: the download lands with the expected bytes,
        //    and no `.part` file is left behind.
        let good_sums = format!("{hex}  jiyin-setup.exe\n");
        let port = spawn_server(good_sums);
        let dir = temp_dir("good");
        dirs.push(dir.clone());
        let rel = release(
            Some(format!("http://127.0.0.1:{port}/jiyin-setup.exe")),
            Some(format!("http://127.0.0.1:{port}/SHA256SUMS.txt")),
        );
        let target = download(&rel, &dir).unwrap();
        assert!(target.exists());
        assert_eq!(std::fs::read(&target).unwrap().as_slice(), installer_body.as_slice());
        assert!(!dir.join("jiyin-setup.exe.part").exists());

        // b) Wrong checksum: rejected, target absent, no `.part` residue.
        let bad_sums = format!("{}  jiyin-setup.exe\n", "0".repeat(64));
        let port = spawn_server(bad_sums);
        let dir = temp_dir("bad");
        dirs.push(dir.clone());
        let rel = release(
            Some(format!("http://127.0.0.1:{port}/jiyin-setup.exe")),
            Some(format!("http://127.0.0.1:{port}/SHA256SUMS.txt")),
        );
        assert!(download(&rel, &dir).is_err());
        assert!(!dir.join("jiyin-setup.exe").exists());
        assert!(!dir.join("jiyin-setup.exe.part").exists());

        // c) Release carries no manifest at all.
        let dir = temp_dir("nosums");
        dirs.push(dir.clone());
        let rel = release(Some("https://example.com/jiyin-setup.exe".into()), None);
        assert!(download(&rel, &dir).is_err());

        for dir in dirs {
            let _ = std::fs::remove_dir_all(dir);
        }
    }

    #[test]
    fn staged_update_rejects_path_outside_updates_dir() {
        let base = std::env::temp_dir().join(format!("jiyin-updates-evil-{}", std::process::id()));
        let dir = base.join("updates");
        let outside = base.join("outside");
        let _ = std::fs::remove_dir_all(&base);
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::create_dir_all(&outside).unwrap();

        // A pending file pointing at an installer outside the updates dir.
        let evil = outside.join("evil.exe");
        std::fs::write(&evil, b"evil").unwrap();
        let pending = PendingUpdate {
            version: "999.0.0".into(),
            path: evil.to_string_lossy().into_owned(),
        };
        let json = serde_json::to_vec(&pending).unwrap();
        std::fs::write(dir.join("pending.json"), json).unwrap();

        assert!(take_pending_update(&dir).is_none());
        assert!(!dir.join("pending.json").exists());
        // The outside installer was neither touched nor started.
        assert!(evil.exists());

        // A staged installer inside the updates dir is accepted, and staging
        // leaves only `pending.json` behind, no `.tmp` residue.
        let installer = dir.join("setup.exe");
        std::fs::write(&installer, b"setup").unwrap();
        let rel = release(Some("https://example.com/setup.exe".into()), None);
        stage_update(&rel, &installer, &dir).unwrap();
        let entries: Vec<String> = std::fs::read_dir(&dir)
            .unwrap()
            .map(|entry| entry.unwrap().file_name().to_string_lossy().into_owned())
            .collect();
        assert!(entries.iter().any(|name| name == "pending.json"));
        assert!(entries.iter().all(|name| !name.ends_with(".tmp")));
        assert_eq!(take_pending_update(&dir).as_deref(), Some(installer.as_path()));

        let _ = std::fs::remove_dir_all(&base);
    }

    #[test]
    fn picks_the_windows_installer_of_a_release() {
        let assets = vec![
            ("mygo-music-0.1.27-windows-arm64.tar.gz".to_string(), "arm".to_string()),
            (
                "mygo-music-setup-0.1.27-arm64.exe".to_string(),
                "setup-arm".to_string(),
            ),
            (
                "mygo-music-setup-0.1.27-amd64.exe".to_string(),
                "setup-amd64".to_string(),
            ),
            (
                "mygo-music-0.1.27-windows-amd64.tar.gz".to_string(),
                "tar".to_string(),
            ),
        ];
        assert_eq!(
            windows_installer(&assets).as_deref(),
            Some("setup-amd64")
        );
        assert!(windows_installer(&assets[..2]).is_none());
    }

    #[test]
    fn reads_the_version_this_build_carries() {
        assert!(!current_version().is_empty());
    }

    #[test]
    fn keeps_a_staged_update_until_it_is_newer() {
        let dir = std::env::temp_dir().join(format!("jiyin-updates-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let installer = dir.join("setup.exe");
        std::fs::write(&installer, b"setup").unwrap();
        let rel = release(Some("https://example.com/setup.exe".into()), None);
        stage_update(&rel, &installer, &dir).unwrap();
        assert_eq!(take_pending_update(&dir).as_deref(), Some(installer.as_path()));
        // Taken once.
        assert!(take_pending_update(&dir).is_none());
        // A version this build already carries is not taken.
        let old = Release {
            version: "0.0.1".into(),
            ..rel
        };
        stage_update(&old, &installer, &dir).unwrap();
        assert!(take_pending_update(&dir).is_none());
        let _ = std::fs::remove_dir_all(&dir);
    }
}
