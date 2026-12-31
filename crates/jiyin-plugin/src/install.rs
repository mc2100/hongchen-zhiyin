//! Installing plugins: from this machine, from a zip of one, or from GitHub,
//! where a repository's latest release or its source is the plugin. A plugin's
//! `plugin.json` is at the root of what an archive holds, or of its one folder,
//! as GitHub's own archives have it.
//!
//! This mirrors MyGo Music's `internal/plugin/install.go` where it matters to
//! compatibility: the same repository forms, the same origin file and the same
//! limits; updating and release-asset preference are still to come.

use crate::manifest::{plugin_id_ok, Manifest};
use serde::{Deserialize, Serialize};
use std::fs;
use std::io::{Read, Write};
use std::path::{Component, Path, PathBuf};
use std::time::Duration;

const ORIGIN_FILE: &str = ".origin.json";
const MAX_ARCHIVE: u64 = 1 << 30;
const MAX_UNPACKED: u64 = 2 << 30;
const MAX_FILES: usize = 50_000;

#[derive(Debug, thiserror::Error)]
pub enum InstallError {
    #[error("{0}")]
    Message(String),
    #[error(transparent)]
    Io(#[from] std::io::Error),
    #[error(transparent)]
    Zip(#[from] zip::result::ZipError),
}

impl From<String> for InstallError {
    fn from(value: String) -> Self {
        Self::Message(value)
    }
}

/// Where a plugin was installed from.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Origin {
    /// `owner/repo`.
    pub repo: String,
    pub version: String,
}

/// A plugin found and checked, waiting for the listener to say whether to
/// install it.
#[derive(Debug, Clone)]
pub struct Pending {
    /// The folder or zip it came from, when it came from this machine.
    pub path: PathBuf,
    pub manifest: Manifest,
    /// `owner/repo` it was downloaded from, when it came from GitHub; empty
    /// from this machine.
    pub repo: String,
    /// The release's tag or the default branch it was downloaded from, when it
    /// came from GitHub; empty from this machine.
    pub version: String,
    /// Where it is now; a zip is unpacked under `tmp`.
    root: PathBuf,
    tmp: Option<PathBuf>,
}

impl Pending {
    pub fn root(&self) -> &Path {
        &self.root
    }

    /// Where it came from, as `Tf("From %s", from)` names it: its repository
    /// on GitHub, or the folder or zip on this computer.
    pub fn from(&self) -> String {
        if !self.repo.is_empty() {
            return self.repo.clone();
        }
        self.path.display().to_string()
    }
}

impl Drop for Pending {
    fn drop(&mut self) {
        if let Some(tmp) = &self.tmp {
            let _ = fs::remove_dir_all(tmp);
        }
    }
}

/// What an install put where.
#[derive(Debug, Clone)]
pub struct Installed {
    pub dir: PathBuf,
    pub manifest: Manifest,
}

/// The scheme of the app's links, as `linkScheme` in `plugin_install.go` is
/// `mygo-music`.
pub const LINK_SCHEME: &str = "mygo-music";

/// Reads a link that installs a plugin, as `openLink` in `plugin_install.go`
/// does: `mygo-music://install-plugin?repo=owner/repo`, also spelled
/// `mygo-music:install-plugin?repo=owner/repo`. Answers the repository the
/// link names, trimmed (possibly empty), and `None` for any other link.
pub fn parse_install_link(raw: &str) -> Option<String> {
    let url = url::Url::parse(raw.trim()).ok()?;
    if !url.scheme().eq_ignore_ascii_case(LINK_SCHEME) {
        return None;
    }
    // mygo-music://install-plugin, or mygo-music:install-plugin.
    let action = match url.host_str() {
        Some(host) if !host.is_empty() => host.to_string(),
        _ => url.path().to_string(),
    };
    if action.trim_matches('/') != "install-plugin" {
        return None;
    }
    let repo = url
        .query_pairs()
        .find(|(key, _)| key == "repo")
        .map(|(_, value)| value.trim().to_string())
        .unwrap_or_default();
    Some(repo)
}

/// Reads `owner/repo` as the listener may write it, or its address on GitHub.
pub fn parse_repo(input: &str) -> Result<String, String> {
    let mut s = input.trim().to_string();
    for prefix in ["git@github.com:", "https://", "http://"] {
        if s.len() >= prefix.len() && s[..prefix.len()].eq_ignore_ascii_case(prefix) {
            s = s[prefix.len()..].to_string();
            break;
        }
    }
    if s.len() >= 4 && s[..4].eq_ignore_ascii_case("www.") {
        s = s[4..].to_string();
    }
    if s.len() >= 11 && s[..11].eq_ignore_ascii_case("github.com/") {
        s = s[11..].to_string();
        s = s.split(['#', '?']).next().unwrap_or("").to_string();
        let parts: Vec<&str> = s.splitn(3, '/').collect();
        if parts.len() == 3 {
            s = format!("{}/{}", parts[0], parts[1]);
        }
    }
    s = s.trim_end_matches('/').trim_end_matches(".git").to_string();
    let ok = s.split_once('/').is_some_and(|(owner, repo)| {
        !owner.is_empty()
            && !repo.is_empty()
            && repo.split('/').count() == 1
            && owner
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '.' || c == '-')
            && repo
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '.' || c == '-')
    });
    if !ok || s.contains("..") {
        return Err(format!("not a GitHub repository: {}", input.trim()));
    }
    Ok(s)
}

/// Reads what a folder or zip holds, without installing it.
pub fn inspect(path: &Path) -> Result<Pending, InstallError> {
    if path.is_dir() {
        let root = find_root(path)
            .ok_or_else(|| InstallError::Message(format!("{} has no plugin.json", path.display())))?;
        let manifest = read_manifest(&root)?;
        return Ok(Pending {
            path: path.to_path_buf(),
            manifest,
            repo: String::new(),
            version: String::new(),
            root,
            tmp: None,
        });
    }
    let tmp = temp_dir(path.parent().unwrap_or(Path::new(".")));
    fs::create_dir_all(&tmp)?;
    extract_zip(path, &tmp)?;
    let root = find_root(&tmp)
        .ok_or_else(|| InstallError::Message(format!("{} has no plugin.json", path.display())))?;
    let manifest = read_manifest(&root)?;
    Ok(Pending {
        path: path.to_path_buf(),
        manifest,
        repo: String::new(),
        version: String::new(),
        root,
        tmp: Some(tmp),
    })
}

/// Downloads a plugin's GitHub repository to a folder of its own beside the
/// installed plugins, and reads what it holds, without installing it: what
/// `fetchPlugin` in `plugin_install.go` answers, for the listener to allow the
/// plugin and what it asks for first. Dropping what comes back throws the
/// download away.
pub fn fetch_repo(repo: &str, plugins_dir: &Path) -> Result<Pending, InstallError> {
    let repo = parse_repo(repo)?;
    let (archive, version) = download_repo(&repo)?;
    // Every download unpacks into a folder of its own: one left behind by an
    // earlier one would sit beside the new plugin and hide its root.
    let tmp = temp_dir(plugins_dir);
    let result = (|| {
        fs::create_dir_all(&tmp)?;
        let zip_path = tmp.join("plugin.zip");
        fs::write(&zip_path, &archive)?;
        // GitHub hands the repository over as a zip archive: unpack it before
        // looking for plugin.json, as Go's Fetch does (`unzip(archive, unpacked)`).
        extract_zip(&zip_path, &tmp)?;
        let _ = fs::remove_file(&zip_path);
        let root = find_root(&tmp)
            .ok_or_else(|| InstallError::Message("the plugin has no plugin.json".into()))?;
        let manifest = read_manifest(&root)?;
        Ok(Pending {
            path: PathBuf::new(),
            manifest,
            repo: repo.clone(),
            version: version.clone(),
            root,
            tmp: Some(tmp.clone()),
        })
    })();
    if result.is_err() {
        let _ = fs::remove_dir_all(&tmp);
    }
    result
}

/// Installs a plugin that was checked and allowed, recording where it came
/// from when it came from GitHub, as `Pending.Install` in
/// `plugin_install.go` does.
pub fn confirm(pending: &Pending, plugins_dir: &Path) -> Result<Installed, InstallError> {
    let installed = install_pending(pending, plugins_dir)?;
    if !pending.repo.is_empty() {
        write_origin(
            &installed.dir,
            &Origin {
                repo: pending.repo.clone(),
                version: pending.version.clone(),
            },
        )?;
    }
    Ok(installed)
}

/// Installs a plugin from a folder, replacing one of the same ID.
pub fn install_dir(from: &Path, plugins_dir: &Path) -> Result<Installed, InstallError> {
    let pending = inspect(from)?;
    install_pending(&pending, plugins_dir)
}

/// Installs a plugin from a zip, replacing one of the same ID.
pub fn install_zip(zip: &Path, plugins_dir: &Path) -> Result<Installed, InstallError> {
    let pending = inspect(zip)?;
    install_pending(&pending, plugins_dir)
}

/// The version of the latest release of a plugin's GitHub repository, or its
/// default branch when it has no release, as `install_repo` would install it.
pub fn latest_version(repo: &str) -> Result<String, InstallError> {
    let repo = parse_repo(repo)?;
    let agent = ureq::AgentBuilder::new()
        .timeout(Duration::from_secs(20))
        .user_agent("jiyin")
        .build();
    let token = crate::community::github_token();
    let mut request = agent
        .get(&format!("https://api.github.com/repos/{repo}/releases/latest"))
        .set("Accept", "application/vnd.github+json");
    if let Some(token) = &token {
        request = request.set("Authorization", &format!("Bearer {token}"));
    }
    match request.call() {
        Ok(release) => {
            #[derive(Deserialize)]
            struct Release {
                tag_name: String,
            }
            let release: Release = release
                .into_json()
                .map_err(|e| InstallError::Message(format!("GitHub's answer: {e}")))?;
            Ok(release.tag_name)
        }
        Err(ureq::Error::Status(404, _)) => {
            let mut request = agent
                .get(&format!("https://api.github.com/repos/{repo}"))
                .set("Accept", "application/vnd.github+json");
            if let Some(token) = &token {
                request = request.set("Authorization", &format!("Bearer {token}"));
            }
            let body = request
                .call()
                .map_err(|_| InstallError::Message("no such public repository on GitHub".into()))?;
            #[derive(Deserialize)]
            struct Repo {
                default_branch: String,
            }
            let repo_info: Repo = body
                .into_json()
                .map_err(|e| InstallError::Message(format!("GitHub's answer: {e}")))?;
            Ok(repo_info.default_branch)
        }
        Err(ureq::Error::Status(status, _)) => {
            Err(InstallError::Message(format!("GitHub answered {status}")))
        }
        Err(err) => Err(InstallError::Message(format!("GitHub is unreachable: {err}"))),
    }
}

/// Installs the latest of a plugin's GitHub repository, by `owner/repo`,
/// without asking first.
pub fn install_repo(repo: &str, plugins_dir: &Path) -> Result<Installed, InstallError> {
    let pending = fetch_repo(repo, plugins_dir)?;
    confirm(&pending, plugins_dir)
}

fn install_pending(pending: &Pending, plugins_dir: &Path) -> Result<Installed, InstallError> {
    let id = &pending.manifest.info.id;
    if !plugin_id_ok(id) {
        return Err(InstallError::Message(format!(
            "a plugin can't be called {id:?}"
        )));
    }
    fs::create_dir_all(plugins_dir)?;
    let temp = plugins_dir.join(format!(".{id}.{}.part", std::process::id()));
    let _ = fs::remove_dir_all(&temp);
    copy_dir(&pending.root, &temp)?;
    let target = plugins_dir.join(id);
    if target.exists() {
        fs::remove_dir_all(&target)?;
    }
    fs::rename(&temp, &target)?;
    let manifest = read_manifest(&target)?;
    Ok(Installed {
        dir: target,
        manifest,
    })
}

/// Reads `.origin.json` in a plugin's folder, if it was installed from GitHub.
pub fn read_origin(dir: &Path) -> Option<Origin> {
    let text = fs::read(dir.join(ORIGIN_FILE)).ok()?;
    serde_json::from_slice(&text).ok()
}

/// Records where a plugin was installed from.
pub fn write_origin(dir: &Path, origin: &Origin) -> Result<(), InstallError> {
    let text = serde_json::to_vec(origin).map_err(|e| InstallError::Message(e.to_string()))?;
    fs::write(dir.join(ORIGIN_FILE), text)?;
    Ok(())
}

fn read_manifest(root: &Path) -> Result<Manifest, InstallError> {
    let text = fs::read(root.join("plugin.json"))
        .map_err(|e| InstallError::Message(format!("{}: {e}", root.display())))?;
    let mut manifest: Manifest = serde_json::from_slice(&text)
        .map_err(|e| InstallError::Message(format!("{}: {e}", root.display())))?;
    manifest
        .normalize(root, &crate::plugin::app_version())
        .map_err(InstallError::Message)?;
    if !root.join(&manifest.main).is_file() {
        return Err(InstallError::Message(format!(
            "{}: {} is missing",
            root.display(),
            manifest.main
        )));
    }
    Ok(manifest)
}

fn find_root(dir: &Path) -> Option<PathBuf> {
    if dir.join("plugin.json").is_file() {
        return Some(dir.to_path_buf());
    }
    let mut folders = fs::read_dir(dir)
        .ok()?
        .filter_map(Result::ok)
        .filter(|e| e.file_type().map(|t| t.is_dir()).unwrap_or(false))
        .filter(|e| !e.file_name().to_string_lossy().starts_with('.'))
        .map(|e| e.path())
        .collect::<Vec<_>>();
    if folders.len() == 1 && folders[0].join("plugin.json").is_file() {
        return folders.pop();
    }
    None
}

fn copy_dir(from: &Path, to: &Path) -> Result<(), InstallError> {
    fs::create_dir_all(to)?;
    for entry in fs::read_dir(from)? {
        let entry = entry?;
        let name = entry.file_name();
        if name == ".git" {
            continue;
        }
        let kind = entry.file_type()?;
        let target = to.join(&name);
        if kind.is_symlink() {
            continue;
        }
        if kind.is_dir() {
            copy_dir(&entry.path(), &target)?;
        } else {
            fs::copy(entry.path(), &target)?;
        }
    }
    Ok(())
}

fn extract_zip(zip: &Path, into: &Path) -> Result<PathBuf, InstallError> {
    extract_into(zip, into)
}

/// Extracts a zip under `into`.
fn extract_into(zip: &Path, into: &Path) -> Result<PathBuf, InstallError> {
    let metadata = fs::metadata(zip)?;
    if metadata.len() > MAX_ARCHIVE {
        return Err(InstallError::Message("the archive is too large".into()));
    }
    let file = fs::File::open(zip)?;
    let mut archive = zip::ZipArchive::new(file)?;
    if archive.len() > MAX_FILES {
        return Err(InstallError::Message("the archive holds too many files".into()));
    }
    let mut total = 0u64;
    for i in 0..archive.len() {
        let mut entry = archive.by_index(i)?;
        let Some(name) = entry.enclosed_name() else {
            continue;
        };
        if name.components().any(|c| matches!(c, Component::ParentDir)) {
            continue;
        }
        let out = into.join(&name);
        if entry.is_dir() {
            fs::create_dir_all(&out)?;
            continue;
        }
        total += entry.size();
        if total > MAX_UNPACKED {
            return Err(InstallError::Message("the archive unpacks too large".into()));
        }
        if let Some(parent) = out.parent() {
            fs::create_dir_all(parent)?;
        }
        let mut file = fs::File::create(&out)?;
        std::io::copy(&mut entry.by_ref().take(MAX_UNPACKED), &mut file)?;
        file.flush()?;
    }
    Ok(into.to_path_buf())
}

fn temp_dir(base: &Path) -> PathBuf {
    use std::sync::atomic::{AtomicU64, Ordering};
    static NEXT: AtomicU64 = AtomicU64::new(0);
    let n = NEXT.fetch_add(1, Ordering::Relaxed);
    base.join(format!(".jiyin-install-{}-{n}", std::process::id()))
}

/// Downloads a repository's newest archive and answers it with the version
/// it is for: the latest release's tag, or the default branch's name.
fn download_repo(repo: &str) -> Result<(Vec<u8>, String), InstallError> {
    let agent = ureq::AgentBuilder::new()
        // Per candidate: a mirror that accepts the connection then stalls
        // must not hold the next, faster one back for ten minutes.
        .timeout(Duration::from_secs(90))
        .user_agent("jiyin")
        .build();
    let token = crate::community::github_token();
    let mut request = agent
        .get(&format!("https://api.github.com/repos/{repo}/releases/latest"))
        .set("Accept", "application/vnd.github+json");
    if let Some(token) = &token {
        request = request.set("Authorization", &format!("Bearer {token}"));
    }
    let (version, kind) = match request.call() {
        Ok(release) => {
            #[derive(Deserialize)]
            struct Release {
                tag_name: String,
            }
            let release: Release = release
                .into_json()
                .map_err(|e| InstallError::Message(format!("GitHub's answer: {e}")))?;
            (release.tag_name, "tags")
        }
        Err(ureq::Error::Status(404, _)) => {
            // No release: the latest commit of the default branch.
            let mut request = agent
                .get(&format!("https://api.github.com/repos/{repo}"))
                .set("Accept", "application/vnd.github+json");
            if let Some(token) = &token {
                request = request.set("Authorization", &format!("Bearer {token}"));
            }
            let body = request
                .call()
                .map_err(|_| InstallError::Message("no such public repository on GitHub".into()))?;
            #[derive(Deserialize)]
            struct Repo {
                default_branch: String,
            }
            let repo_info: Repo = body
                .into_json()
                .map_err(|e| InstallError::Message(format!("GitHub's answer: {e}")))?;
            (repo_info.default_branch, "heads")
        }
        Err(ureq::Error::Status(status, _)) => {
            return Err(InstallError::Message(format!("GitHub answered {status}")))
        }
        Err(err) => return Err(InstallError::Message(format!("GitHub is unreachable: {err}"))),
    };
    // GitHub's own archive address, which mirrors can proxy as well as GitHub
    // can serve; each address in the chosen channel is tried in turn, so a
    // slow or unreachable mirror falls through to the next and then GitHub.
    let archive_url = format!("https://github.com/{repo}/archive/refs/{kind}/{version}.zip");
    let candidates = crate::community::github_download_urls(&archive_url);
    let mut last_error = String::new();
    for candidate in candidates {
        let response = match agent.get(&candidate).call() {
            Ok(response) => response,
            Err(ureq::Error::Status(status, response)) => {
                last_error = format!("GitHub answered {status}");
                let _ = status;
                let _ = response;
                continue;
            }
            Err(err) => {
                last_error = format!("the download failed: {err}");
                continue;
            }
        };
        let mut out = Vec::new();
        match response.into_reader().take(MAX_ARCHIVE).read_to_end(&mut out) {
            Ok(_) if !out.is_empty() => return Ok((out, version)),
            Ok(_) => last_error = "the download was empty".to_string(),
            Err(err) => last_error = format!("the download failed: {err}"),
        }
    }
    Err(InstallError::Message(if last_error.is_empty() {
        "the download failed".into()
    } else {
        last_error
    }))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_repositories_as_the_listener_writes_them() {
        assert_eq!(parse_repo("egoist/mygo-music").unwrap(), "egoist/mygo-music");
        assert_eq!(
            parse_repo("https://github.com/egoist/mygo-music/tree/main").unwrap(),
            "egoist/mygo-music"
        );
        assert_eq!(
            parse_repo("git@github.com:egoist/mygo-music.git").unwrap(),
            "egoist/mygo-music"
        );
        assert!(parse_repo("not a repo").is_err());
    }

    #[test]
    fn reads_links_to_install_a_plugin() {
        assert_eq!(
            parse_install_link("mygo-music://install-plugin?repo=owner/repo").as_deref(),
            Some("owner/repo")
        );
        assert_eq!(
            parse_install_link(
                "mygo-music:install-plugin?repo=https%3A%2F%2Fgithub.com%2Fowner%2Frepo%2Ftree%2Fmain"
            )
            .as_deref(),
            Some("https://github.com/owner/repo/tree/main")
        );
        assert_eq!(
            parse_install_link("mygo-music://install-plugin").as_deref(),
            Some("")
        );
        assert!(parse_install_link("mygo-music://settings").is_none());
        assert!(parse_install_link("https://example.com/install-plugin?repo=owner/repo").is_none());
    }

    #[test]
    fn writes_and_reads_an_origin() {
        let dir = std::env::temp_dir().join(format!("jiyin-origin-{}", std::process::id()));
        fs::create_dir_all(&dir).unwrap();
        let origin = Origin {
            repo: "owner/repo".into(),
            version: "v1".into(),
        };
        write_origin(&dir, &origin).unwrap();
        assert_eq!(read_origin(&dir).unwrap(), origin);
        fs::remove_dir_all(&dir).unwrap();
    }
}
