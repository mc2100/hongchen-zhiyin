//! Looking for a newer version of the app in Hongchen Zhiyin's GitHub releases,
//! which is the repository `mygo.config.ts` configures for updates. The
//! updater plugin MyGo Music uses checks it once a day; this does the same.

use serde::{Deserialize, Serialize};
use std::io::Write;
use std::path::{Path, PathBuf};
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
    let agent = ureq::AgentBuilder::new()
        .timeout(Duration::from_secs(20))
        .user_agent("jiyin")
        .build();
    let response = agent
        .get(&format!("https://api.github.com/repos/{REPO}/releases/latest"))
        .set("Accept", "application/vnd.github+json")
        .call()
        .map_err(|error| format!("GitHub: {error}"))?;
    let release: ApiRelease = response
        .into_json()
        .map_err(|error| format!("GitHub: {error}"))?;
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
    Ok(Some(Release {
        version,
        url: release.html_url,
        installer: windows_installer(&assets),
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

/// Downloads `release`'s Windows installer into `dir`, answering where it
/// landed, as automatic downloads do in the background.
pub(crate) fn download(release: &Release, dir: &Path) -> Result<PathBuf, String> {
    let url = release
        .installer
        .as_deref()
        .ok_or_else(|| "the release has no Windows installer".to_string())?;
    std::fs::create_dir_all(dir).map_err(|error| error.to_string())?;
    let name = url
        .rsplit('/')
        .next()
        .unwrap_or("setup.exe")
        .split(['?', '#'])
        .next()
        .unwrap_or("setup.exe");
    let name: String = name
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || matches!(c, '.' | '-' | '_') {
                c
            } else {
                '_'
            }
        })
        .collect();
    let part = dir.join(format!("{name}.part"));
    let target = dir.join(&name);
    let agent = ureq::AgentBuilder::new()
        .timeout_connect(Duration::from_secs(15))
        .timeout(Duration::from_secs(600))
        .user_agent("jiyin")
        .build();
    let mut failure = String::new();
    for candidate in jiyin_plugin::github_download_urls(url) {
        let response = match agent.get(&candidate).call() {
            Ok(response) => response,
            Err(ureq::Error::Status(status, _)) => {
                failure = format!("the download failed: GitHub answered {status}");
                continue;
            }
            Err(error) => {
                failure = format!("the download failed: {error}");
                continue;
            }
        };
        let mut file = match std::fs::File::create(&part) {
            Ok(file) => file,
            Err(error) => return Err(error.to_string()),
        };
        let copied = std::io::copy(&mut response.into_reader(), &mut file);
        drop(file);
        match copied {
            Ok(0) => {
                failure = "the download was empty".to_string();
                let _ = std::fs::remove_file(&part);
            }
            Ok(_) => {
                let flush = std::fs::OpenOptions::new().write(true).open(&part).and_then(|mut f| f.flush());
                if let Err(error) = flush {
                    return Err(error.to_string());
                }
                return std::fs::rename(&part, &target).map(|_| target).map_err(|error| error.to_string());
            }
            Err(error) => {
                failure = format!("the download failed: {error}");
                let _ = std::fs::remove_file(&part);
            }
        }
    }
    Err(if failure.is_empty() {
        "the download failed".into()
    } else {
        failure
    })
}

/// What a downloaded update waiting to take effect is: its version and where
/// its installer landed.
#[derive(Serialize, Deserialize)]
struct PendingUpdate {
    version: String,
    path: String,
}

/// Remembers a downloaded installer for the next time the app opens, as
/// automatic downloads take effect then.
pub(crate) fn stage_update(release: &Release, path: &Path, dir: &Path) -> Result<(), String> {
    std::fs::create_dir_all(dir).map_err(|error| error.to_string())?;
    let pending = PendingUpdate {
        version: release.version.clone(),
        path: path.to_string_lossy().into_owned(),
    };
    let json = serde_json::to_vec(&pending).map_err(|error| error.to_string())?;
    std::fs::write(dir.join("pending.json"), json).map_err(|error| error.to_string())?;
    Ok(())
}

/// The installer kept from a run before, when it is newer than this build,
/// to take effect as the app opens; none when there is nothing waiting.
pub fn take_pending_update(dir: &Path) -> Option<PathBuf> {
    let text = std::fs::read(dir.join("pending.json")).ok()?;
    let pending: PendingUpdate = serde_json::from_slice(&text).ok()?;
    if !jiyin_plugin::is_newer(&pending.version, current_version()) {
        return None;
    }
    let path = PathBuf::from(&pending.path);
    if !path.is_file() {
        return None;
    }
    // Taken once, so a run that fails to start it doesn't try forever.
    let _ = std::fs::remove_file(dir.join("pending.json"));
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
        let release = Release {
            version: "999.0.0".into(),
            url: "https://example.com".into(),
            installer: Some("https://example.com/setup.exe".into()),
        };
        stage_update(&release, &installer, &dir).unwrap();
        assert_eq!(take_pending_update(&dir).as_deref(), Some(installer.as_path()));
        // Taken once.
        assert!(take_pending_update(&dir).is_none());
        // A version this build already carries is not taken.
        let old = Release {
            version: "0.0.1".into(),
            ..release
        };
        stage_update(&old, &installer, &dir).unwrap();
        assert!(take_pending_update(&dir).is_none());
        let _ = std::fs::remove_dir_all(&dir);
    }
}
