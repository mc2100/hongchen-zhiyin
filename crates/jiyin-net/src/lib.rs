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
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{mpsc, OnceLock, RwLock};
use std::time::Duration;

pub const USER_AGENT: &str = "HongchenZhiyin/0.1";
const CONNECT_TIMEOUT: Duration = Duration::from_secs(8);

static AGENT: OnceLock<ureq::Agent> = OnceLock::new();
static PROXY_AGENT: OnceLock<Option<ureq::Agent>> = OnceLock::new();
static IMAGE_AGENT: OnceLock<ureq::Agent> = OnceLock::new();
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

/// Shared keep-alive agent for media/audio streams: honours the standard
/// `HTTPS_PROXY`/`HTTP_PROXY` environment for remote hosts while never
/// proxying loopback addresses, and is built once instead of per song.
pub fn agent_for_url(url: &str) -> &'static ureq::Agent {
    let local = url::Url::parse(url)
        .ok()
        .and_then(|parsed| parsed.host_str().map(str::to_string))
        .is_some_and(|host| matches!(host.as_str(), "127.0.0.1" | "localhost" | "::1"));
    if local {
        return agent();
    }
    let proxy = std::env::var("HTTPS_PROXY")
        .or_else(|_| std::env::var("https_proxy"))
        .or_else(|_| std::env::var("HTTP_PROXY"))
        .or_else(|_| std::env::var("http_proxy"));
    PROXY_AGENT
        .get_or_init(|| {
            let proxy = proxy.ok()?;
            let proxy = ureq::Proxy::new(&proxy).ok()?;
            Some(
                ureq::AgentBuilder::new()
                    .timeout_connect(Duration::from_secs(20))
                    .user_agent(USER_AGENT)
                    .proxy(proxy)
                    .build(),
            )
        })
        .as_ref()
        .unwrap_or_else(|| agent())
}

/// Shared agent for cover art: redirects are handled by the caller so
/// credentials never cross hosts, with short connect/overall timeouts.
pub fn image_agent() -> &'static ureq::Agent {
    IMAGE_AGENT.get_or_init(|| {
        ureq::AgentBuilder::new()
            .redirects(0)
            .timeout_connect(Duration::from_secs(3))
            .timeout(Duration::from_secs(5))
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

/// 直连 GitHub 域名白名单（小写比较）。镜像前缀地址（如 `https://gh-proxy.org/...`）
/// 的 host 不是这些域名，因此不会被判定为 GitHub 直链。
const GITHUB_HOST_ALLOWLIST: [&str; 8] = [
    "github.com",
    "www.github.com",
    "api.github.com",
    "codeload.github.com",
    "objects.githubusercontent.com",
    "raw.githubusercontent.com",
    "gist.githubusercontent.com",
    "release-assets.githubusercontent.com",
];

/// 严格校验该 URL 是否指向 GitHub 自有域名。
///
/// 必须能被 `url::Url` 成功解析、scheme 为 http/https、host 落在白名单或
/// `*.githubusercontent.com` 名下；单纯子串包含（`evil.example/github.com`、
/// `github.com.evil.com`、`evil-githubusercontent.com`）以及非 URL 字符串一律
/// 返回 false，且任何非法输入都不会 panic。
pub fn is_github_url(url: &str) -> bool {
    let parsed = match url::Url::parse(url) {
        Ok(parsed) => parsed,
        Err(_) => return false,
    };
    match parsed.scheme() {
        "http" | "https" => {}
        _ => return false,
    }
    let Some(host) = parsed.host_str() else {
        return false;
    };
    let host = host.to_ascii_lowercase();
    GITHUB_HOST_ALLOWLIST.contains(&host.as_str())
        || host == "githubusercontent.com"
        || host.ends_with(".githubusercontent.com")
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
    get_bytes_inner(url, timeout, max_bytes, accept, bearer, None)
}

fn get_bytes_inner(
    url: &str,
    timeout: Duration,
    max_bytes: u64,
    accept: Option<&str>,
    bearer: Option<&str>,
    cancel: Option<&AtomicBool>,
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
    // 进入读取循环前再查一次取消标志：header 检查期间若已有别的通道拿到完整
    // 内容（竞速场景），这里直接收手，避免再持有 reader/连接。
    if cancel.is_some_and(|flag| flag.load(Ordering::Relaxed)) {
        return Err(NetError::new(None, "request cancelled"));
    }
    let mut reader = response.into_reader().take(max_bytes.saturating_add(1));
    let mut bytes = Vec::with_capacity(16 * 1024);
    let mut buf = [0u8; 64 * 1024];
    loop {
        if cancel.is_some_and(|flag| flag.load(Ordering::Relaxed)) {
            return Err(NetError::new(None, "request cancelled"));
        }
        match reader.read(&mut buf) {
            Ok(0) => break,
            Ok(n) => {
                bytes.extend_from_slice(&buf[..n]);
                if bytes.len() as u64 > max_bytes {
                    return Err(NetError::new(
                        None,
                        format!("response exceeded the {max_bytes} byte limit"),
                    ));
                }
            }
            Err(err) => return Err(NetError::new(None, format!("read failed: {err}"))),
        }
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
        let cancel = std::sync::Arc::new(AtomicBool::new(false));
        let total_candidates = candidates.len();
        for candidate in candidates {
            let tx = tx.clone();
            let cancel = cancel.clone();
            let per_try = timeout.min(Duration::from_secs(7));
            std::thread::spawn(move || {
                let result =
                    get_bytes_inner(&candidate, per_try, max_bytes, None, None, Some(&cancel));
                if result.is_ok() {
                    // 一个通道已拿到完整内容，立即通知仍在读的镜像线程收手，
                    // 不再把剩余数据读完占据连接和带宽。
                    cancel.store(true, Ordering::Relaxed);
                }
                let _ = tx.send(result);
            });
        }
        drop(tx);
        let mut last_error = None;
        let mut received = 0usize;
        while let Ok(result) = rx.recv() {
            received += 1;
            match result {
                Ok(bytes) => return Ok(bytes),
                Err(err) => last_error = Some(err),
            }
            if received >= total_candidates {
                break;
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

/// 流式写入同级 `.part` 文件，下载完整后再原子 rename 覆盖 `dest`。
///
/// 失败回退路径的不变量（基线已实现，此处固化说明）：
/// - 读取/写入/flush/空文件/rename 任一阶段失败，只清理本次产生的 `.part`，
///   绝不提前删除已存在的旧目标文件，避免旧安装包/压缩包被删出空窗；
/// - HTTP 状态码（404 等）原样保留在返回的 `NetError.status` 中，本层不改写；
/// - rename 失败时清掉 `.part` 后返回错误，由上层在其它镜像候选上重试。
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
    // 64 KiB 分块复制（std::io::copy 默认 8 KiB），仍严格受 max_bytes 限制。
    let mut reader = response.into_reader().take(max_bytes.saturating_add(1));
    let mut buf = [0u8; 64 * 1024];
    let mut written: u64 = 0;
    let copied: Result<(), NetError> = loop {
        match reader.read(&mut buf) {
            Ok(0) => break Ok(()),
            Ok(n) => {
                written += n as u64;
                if written > max_bytes {
                    break Err(NetError::new(
                        None,
                        format!("response exceeded the {max_bytes} byte limit"),
                    ));
                }
                if let Err(err) = file.write_all(&buf[..n]) {
                    break Err(NetError::new(None, format!("write failed: {err}")));
                }
            }
            Err(err) => break Err(NetError::new(None, format!("read failed: {err}"))),
        }
    };
    let flushed = file.flush();
    drop(file);
    if let Err(err) = copied {
        let _ = std::fs::remove_file(&part);
        return Err(err);
    }
    if let Err(err) = flushed {
        let _ = std::fs::remove_file(&part);
        return Err(NetError::new(None, format!("write failed: {err}")));
    }
    if written == 0 {
        let _ = std::fs::remove_file(&part);
        return Err(NetError::new(None, "the download was empty"));
    }
    // Windows 的 rename 本身会原子替换已存在目标；不再先删旧文件，避免
    // 中途失败时旧安装包/压缩包被提前删掉留下空窗。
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

    #[test]
    fn github_url_check_requires_real_github_host() {
        let positives = [
            "https://github.com/a/b",
            "https://www.github.com/a/b",
            "https://raw.githubusercontent.com/a/b/c",
            "https://objects.githubusercontent.com/x",
            "https://api.github.com/repos/x",
            "https://codeload.github.com/a/b/zip/refs/heads/main",
            "https://gist.githubusercontent.com/u/gist/raw/file",
            "https://release-assets.githubusercontent.com/x",
            "https://sub.domain.githubusercontent.com/x",
            "http://github.com/a/b",
        ];
        for u in positives {
            assert!(is_github_url(u), "should accept: {u}");
        }
        let negatives = [
            // 镜像前缀地址：host 是代理站，不是 GitHub 域名
            "https://gh-proxy.org/https://github.com/a",
            "https://gh-proxy.com/https://raw.githubusercontent.com/a/b/c",
            // 子串伪装：路径里含 github.com，host 是别的站
            "https://evil.example/github.com/x",
            // 域名伪装：github.com 作为前缀被拼到别的域上
            "https://github.com.evil.com/x",
            // 连字符/无点伪装：不是 .githubusercontent.com 子域
            "https://evil-githubusercontent.com/x",
            "https://evilgithubusercontent.com/x",
            // scheme 非法
            "ftp://github.com/x",
            "file:///github.com/x",
            // 非 URL / 空串 / 无 scheme
            "",
            "hello",
            "github.com/a/b",
        ];
        for u in negatives {
            assert!(!is_github_url(u), "should reject: {u}");
        }
    }

    #[test]
    fn cancelled_read_stops_early() {
        // 取消标志在发起前即为 true：header 检查之后、读取循环之前即应命中收手。
        // 每轮用新 listener 重试最多 3 次，规避本地环回偶发的连接抖动。
        let mut last_message = String::new();
        for _ in 0..3 {
            let listener = std::net::TcpListener::bind("127.0.0.1:0").expect("bind loopback");
            let addr = listener.local_addr().expect("local addr");
            let handle = std::thread::spawn(move || {
                if let Ok((mut stream, _)) = listener.accept() {
                    let head = "HTTP/1.1 200 OK\r\nContent-Length: 64\r\nConnection: close\r\n\r\n";
                    let body = vec![b'a'; 64];
                    let _ = std::io::Write::write_all(&mut stream, head.as_bytes());
                    let _ = std::io::Write::write_all(&mut stream, &body);
                    // 不要立刻 shutdown/关闭：客户端还没读到 status line 前若服务端
                    // 先关连接，Windows 上会回 RST（10054），客户端会在取消检查
                    // 之前就报网络错。保持连接打开一小段时间再随线程结束 drop。
                    std::thread::sleep(Duration::from_millis(300));
                }
            });
            let url = format!("http://{addr}/x");
            let cancel = AtomicBool::new(true);
            let result = get_bytes_inner(&url, Duration::from_secs(5), 64, None, None, Some(&cancel));
            handle.join().expect("listener thread");
            match result {
                Ok(_) => panic!("cancelled request must fail"),
                Err(err) if err.message.contains("cancelled") => return,
                Err(err) => last_message = err.message,
            }
        }
        panic!("still not cancelled after retries: {last_message}");
    }
}
