//! Looking for a newer version of the app in MyGo Music's GitHub releases,
//! which is the repository `mygo.config.ts` configures for updates. The
//! updater plugin MyGo Music uses checks it once a day; this does the same.

use serde::Deserialize;
use std::time::Duration;

/// The repository releases are looked for in, from `mygo.config.ts`.
pub const REPO: &str = "egoist/mygo-music";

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

/// Where looking for an update stands, as the settings and the tray show it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum UpdateState {
    /// Nothing looked for yet.
    Idle,
    Checking,
    UpToDate,
    Available(Release),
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
}
