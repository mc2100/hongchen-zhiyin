//! One HTTP layer for the whole application.
//!
//! Before this crate each feature built its own `ureq::Agent` and each GitHub
//! consumer had a slightly different mirror/fallback rule. Here the connection
//! pool, user agent, timeouts, byte caps and GitHub channel routing live in one
//! place so catalog fetches, plugin installs, style packs, Folia mods and
//! update checks all take the same direct-or-mirror line.

use serde::de::DeserializeOwned;
use std::fmt;
use std::io::{Read, Write};
use std::path::Path;
use std::sync::{mpsc, OnceLock, RwLock};
use std::time::Duration;

pub const USER_AGENT: &str = "HongchenZhiyin/0.1";
const CONNECT_TIMEOUT: Duration = Duration::from_secs(8);

static AGENT: OnceLock<ureq::Agent> = OnceLock::new();
static GITHUB_MIRROR: OnceLock<RwLock<String>> = OnceLock::new();

/// Shared keep-alive agent used by every bounded request helper.
pub fn agent() -> &'static ureq::Agent {
    AGENT.get_or_init(|| {
        ureq::AgentBuilder::new()
            .timeout_connect(CONNECT_TIMEOUT)
            .user_agent(USER_AGENT)
            .build()
    })
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NetError {
    pub status: Option<u16>,
    pub message: String,
}

impl NetError {
    pub fn new(status: Option<u16>, message: impl Into<String>) -> Self {
        Self { status, message: message.into() }
    }

    pub fn is_not_found(&self) -> bool {
        self.status == Some(404)
    }
}

impl fmt::Display for NetError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.message)
    }
}

impl std::error::Error for NetError {}

/// Sets the GitHub download channel: empty = automatic mirrors first, `direct`
/// = GitHub only, anything else = a custom mirror prefix.
pub fn set_github_mirror(mode: String) {
    let lock = GITHUB_MIRROR.get_or_init(|| RwLock::new(String::new()));
    match lock.write() {
        Ok(mut current) => *current = mode.trim().to_string(),
        Err(poisoned) => *poisoned.into_inner() = mode.trim().to_string(),
    }
}

pub fn github_mirror() -> String {
    GITHUB_MIRROR
        .get()
        .map(|lock| match lock.read() {
            Ok(value) => value.clone(),
            Err(poisoned) => poisoned.into_inner().clone(),
        })
        .unwrap_or_default()
}

/// Mirrors tried before GitHub itself in automatic mode. They proxy GitHub's
/// own addresses, so credentials are never sent to them.
const BUILTIN_MIRRORS: [&str; 3] = [
    "https://gh-proxy.org/",
    "https://gh-proxy.com/",
    "https://ghproxy.net/",
];

pub fn is_github_url(url: &str) -> bool {
    url.contains("github.com/") || url.contains("githubusercontent.com/")
}

/// Percent-encodes a query/form component using a pre-sized buffer and a hex
/// lookup table instead of allocating a `format!` string per byte.
pub fn urlencode(text: &str) -> String {
    const HEX: &[u8; 16] = b"0123456789ABCDEF";
    let mut out = String::with_capacity(text.len() + text.len() / 4);
    for byte in text.bytes() {
        match byte {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => {
                out.push(byte as char)
            }
            _ => {
                out.push('%');
                out.push(HEX[(byte >> 4) as usize] as char);
                out.push(HEX[(byte & 0x0f) as usize] as char);
            }
        }
    }
    out
}

/// Candidate URLs for a GitHub-hosted resource, in preference order.
pub fn github_download_urls(url: &str) -> Vec<String> {
    if !is_github_url(url) {
        return vec![url.to_string()];
    }
    let mode = github_mirror();
    let mut urls = Vec::new();
    let mut push = |candidate: String| {
        if !urls.contains(&candidate) {
            urls.push(candidate);
        }
    };
    match mode.as_str() {
        "direct" => push(url.to_string()),
        "" => {
            for mirror in BUILTIN_MIRRORS {
                push(format!("{mirror}{url}"));
            }
            push(url.to_string());
        }
        prefix => {
            let prefix = prefix.trim_end_matches('/');
            push(format!("{prefix}/{url}"));
            push(url.to_string());
        }
    }
    urls
}

/// Fetches a URL with a hard byte cap. Status errors keep their HTTP code so
/// callers such as the plugin installer can branch on 404.
pub fn get_bytes(
    url: &str,
    timeout: Duration,
    max_bytes: u64,
    accept: Option<&str>,
    bearer: Option<&str>,
) -> Result<Vec<u8>, NetError> {
    let mut request = agent().get(url).timeout(timeout);
    if let Some(accept) = accept {
        request = request.set("Accept", accept);
    }
    if let Some(token) = bearer {
        request = request.set("Authorization", &format!("Bearer {token}"));
    }
    let response = match request.call() {
        Ok(response) => response,
        Err(ureq::Error::Status(status, response)) => {
            return Err(NetError::new(
                Some(status),
                format!("HTTP {status}: {}", response.status_text()),
            ));
        }
        Err(err) => return Err(NetError::new(None, err.to_string())),
    };
    if let Some(length) = response
        .header("Content-Length")
        .and_then(|value| value.trim().parse::<u64>().ok())
    {
        if length > max_bytes {
            return Err(NetError::new(
                None,
                format!("response is too large ({length} > {max_bytes} bytes)"),
            ));
        }
    }
    let mut bytes = Vec::new();
    response
        .into_reader()
        .take(max_bytes.saturating_add(1))
        .read_to_end(&mut bytes)
        .map_err(|err| NetError::new(None, format!("read failed: {err}")))?;
    if bytes.len() as u64 > max_bytes {
        return Err(NetError::new(
            None,
            format!("response exceeded the {max_bytes} byte limit"),
        ));
    }
    Ok(bytes)
}

pub fn get_text(url: &str, timeout: Duration, max_bytes: u64) -> Result<String, NetError> {
    let bytes = get_bytes(url, timeout, max_bytes, None, None)?;
    String::from_utf8(bytes).map_err(|err| NetError::new(None, format!("invalid UTF-8: {err}")))
}

/// Fetches a GitHub resource, trying mirrors according to the channel.
///
/// Small metadata/catalog files race the mirrors in parallel and take the
/// first answer, so a dead mirror cannot add seconds to a page load. Large
/// downloads stay sequential to avoid downloading the same archive several
/// times.
pub fn get_github_bytes(
    url: &str,
    timeout: Duration,
    max_bytes: u64,
) -> Result<Vec<u8>, NetError> {
    let candidates = github_download_urls(url);
    if candidates.len() == 1 {
        return get_bytes(&candidates[0], timeout, max_bytes, None, None);
    }
    if max_bytes <= 4 * 1024 * 1024 {
        let (tx, rx) = mpsc::channel();
        for candidate in candidates {
            let tx = tx.clone();
            let per_try = timeout.min(Duration::from_secs(7));
            std::thread::spawn(move || {
                let result = get_bytes(&candidate, per_try, max_bytes, None, None);
                let _ = tx.send(result);
            });
        }
        drop(tx);
        let mut last_error = None;
        while let Ok(result) = rx.recv() {
            match result {
                Ok(bytes) => return Ok(bytes),
                Err(err) => last_error = Some(err),
            }
        }
        return Err(last_error.unwrap_or_else(|| NetError::new(None, "all mirrors failed")));
    }
    let mut last_error = None;
    for candidate in candidates {
        match get_bytes(&candidate, timeout.min(Duration::from_secs(45)), max_bytes, None, None) {
            Ok(bytes) => return Ok(bytes),
            Err(err) => last_error = Some(err),
        }
    }
    Err(last_error.unwrap_or_else(|| NetError::new(None, "all GitHub channels failed")))
}

pub fn get_github_text(
    url: &str,
    timeout: Duration,
    max_bytes: u64,
) -> Result<String, NetError> {
    let bytes = get_github_bytes(url, timeout, max_bytes)?;
    String::from_utf8(bytes).map_err(|err| NetError::new(None, format!("invalid UTF-8: {err}")))
}

/// Streams a download to `dest` through the shared GitHub channel (or direct
/// for non-GitHub URLs), reusing one keep-alive agent and enforcing a hard byte
/// limit without ever holding the whole file in memory. Writes a sibling
/// `.part` file and atomically replaces `dest` only after a complete download,
/// so an interrupted update never corrupts an existing installer/archive.
pub fn download_to_file(
    url: &str,
    dest: &Path,
    timeout: Duration,
    max_bytes: u64,
) -> Result<u64, NetError> {
    let candidates = github_download_urls(url);
    let mut last_error = None;
    for candidate in candidates {
        match download_candidate_to_file(&candidate, dest, timeout, max_bytes) {
            Ok(size) => return Ok(size),
            Err(err) => {
                if err.is_not_found() {
                    return Err(err);
                }
                last_error = Some(err);
            }
        }
    }
    Err(last_error.unwrap_or_else(|| NetError::new(None, "all GitHub channels failed")))
}

fn download_candidate_to_file(
    url: &str,
    dest: &Path,
    timeout: Duration,
    max_bytes: u64,
) -> Result<u64, NetError> {
    let response = match agent()
        .get(url)
        .timeout(timeout.min(Duration::from_secs(180)))
        .call()
    {
        Ok(response) => response,
        Err(ureq::Error::Status(status, response)) => {
            return Err(NetError::new(
                Some(status),
                format!("HTTP {status}: {}", response.status_text()),
            ));
        }
        Err(err) => return Err(NetError::new(None, err.to_string())),
    };
    if let Some(length) = response
        .header("Content-Length")
        .and_then(|value| value.trim().parse::<u64>().ok())
    {
        if length > max_bytes {
            return Err(NetError::new(
                None,
                format!("response is too large ({length} > {max_bytes} bytes)"),
            ));
        }
    }
    let mut part_name = dest.as_os_str().to_os_string();
    part_name.push(".part");
    let part = std::path::PathBuf::from(part_name);
    let mut file = std::fs::File::create(&part)
        .map_err(|err| NetError::new(None, format!("writing {}: {err}", part.display())))?;
    let copied = std::io::copy(
        &mut response.into_reader().take(max_bytes.saturating_add(1)),
        &mut file,
    );
    let flushed = file.flush();
    drop(file);
    let written = match copied {
        Ok(n) => n,
        Err(err) => {
            let _ = std::fs::remove_file(&part);
            return Err(NetError::new(None, format!("read failed: {err}")));
        }
    };
    if let Err(err) = flushed {
        let _ = std::fs::remove_file(&part);
        return Err(NetError::new(None, format!("write failed: {err}")));
    }
    if written == 0 {
        let _ = std::fs::remove_file(&part);
        return Err(NetError::new(None, "the download was empty"));
    }
    if written > max_bytes {
        let _ = std::fs::remove_file(&part);
        return Err(NetError::new(
            None,
            format!("response exceeded the {max_bytes} byte limit"),
        ));
    }
    if dest.exists() {
        let _ = std::fs::remove_file(dest);
    }
    if let Err(err) = std::fs::rename(&part, dest) {
        let _ = std::fs::remove_file(&part);
        return Err(NetError::new(None, format!("writing {}: {err}", dest.display())));
    }
    Ok(written)
}

pub fn github_token() -> Option<String> {
    let token = std::env::var("GITHUB_TOKEN")
        .or_else(|_| std::env::var("GH_TOKEN"))
        .unwrap_or_default();
    let token = token.trim();
    if token.is_empty() {
        None
    } else {
        Some(token.to_string())
    }
}

/// Calls a GitHub REST API URL with the standard headers and optional token.
pub fn github_api_json<T: DeserializeOwned>(url: &str, timeout: Duration) -> Result<T, NetError> {
    let token = github_token();
    let mut candidates = vec![(url.to_string(), token.clone())];
    for candidate in github_download_urls(url) {
        if candidate != url {
            candidates.push((candidate, None));
        }
    }
    let mut first_error = None;
    for (candidate, bearer) in candidates {
        let result = get_bytes(
            &candidate,
            timeout,
            8 * 1024 * 1024,
            Some("application/vnd.github+json"),
            bearer.as_deref(),
        )
        .and_then(|bytes| {
            serde_json::from_slice(&bytes)
                .map_err(|err| NetError::new(None, format!("GitHub's answer isn't what it should be: {err}")))
        });
        match result {
            Ok(value) => return Ok(value),
            Err(err) => {
                if err.is_not_found() {
                    return Err(err);
                }
                if first_error.is_none() {
                    first_error = Some(err);
                }
            }
        }
    }
    Err(first_error.unwrap_or_else(|| NetError::new(None, "all GitHub channels failed")))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn github_urls_follow_the_channel_mode() {
        let url = "https://raw.githubusercontent.com/a/b/HEAD/catalog.json";
        set_github_mirror("direct".into());
        assert_eq!(github_download_urls(url), vec![url.to_string()]);
        set_github_mirror("https://mirror.example/".into());
        assert_eq!(
            github_download_urls(url),
            vec![
                format!("https://mirror.example/{url}"),
                url.to_string()
            ]
        );
        set_github_mirror(String::new());
        let auto = github_download_urls(url);
        assert_eq!(auto.len(), BUILTIN_MIRRORS.len() + 1);
        assert_eq!(auto.last().map(String::as_str), Some(url));
        assert!(github_download_urls("https://example.com/a").len() == 1);
    }

    #[test]
    fn urlencode_matches_standard_component_encoding() {
        assert_eq!(urlencode("林俊杰 江南&a=b"), "%E6%9E%97%E4%BF%8A%E6%9D%B0%20%E6%B1%9F%E5%8D%97%26a%3Db");
        assert_eq!(urlencode("A-z_0.~"), "A-z_0.~");
    }
}
