//! Integration tests for the GitHub URL routing, mirror fallback and resilient
//! downloads in `jiyin-net`.
//!
//! Every test uses an isolated temp directory, and each local HTTP server is
//! bound to loopback with a fixed connection count; its thread is joined at the
//! end so a hung request can never leak. Tests that mutate the process-wide
//! GitHub mirror mode share a mutex to avoid parallel state races.

use jiyin_net::{
    download_to_file, get_bytes, get_github_bytes, github_download_urls, is_github_url,
    set_github_mirror,
};
use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream};
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::Duration;

/// Serializes tests touching the global GitHub mirror mode.
static MIRROR_LOCK: Mutex<()> = Mutex::new(());

/// Fresh temp directory under `CARGO_TARGET_TMPDIR`, unique per test pid/name.
fn temp_dir(tag: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!(
        "jiyin-net-{}-{}-{}",
        tag,
        std::process::id(),
        std::thread::current()
            .name()
            .unwrap_or("test")
            .replace(|c: char| !c.is_alphanumeric(), "_")
    ));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).expect("create isolated temp dir");
    dir
}

/// The sibling `.part` path used by `download_to_file` (`<dest>.part`).
fn part_path(dest: &std::path::Path) -> PathBuf {
    PathBuf::from(format!("{}.part", dest.display()))
}

/// Drain the incoming request headers so the server can answer cleanly.
fn read_request(stream: &mut TcpStream) {
    let _ = stream.set_read_timeout(Some(Duration::from_secs(2)));
    let mut buf = [0u8; 4096];
    let _ = stream.read(&mut buf);
}

/// 1. Real GitHub hosts are recognised; path/host/scheme spoofs are rejected.
///    Mirror candidate ordering for direct / custom / automatic modes, and the
///    non-GitHub passthrough case, are checked in the same function so the
///    shared mirror state never races another test.
#[test]
fn github_hosts_are_recognised_and_spoofs_rejected() {
    let _guard = MIRROR_LOCK.lock().unwrap();

    let positives = [
        "https://github.com/a/b",
        "https://raw.githubusercontent.com/a/b/c",
        "https://objects.githubusercontent.com/x",
        "https://api.github.com/repos/x",
    ];
    for url in positives {
        assert!(is_github_url(url), "positive should be recognised: {url}");
    }

    let negatives = [
        "https://evil.example/github.com/x",
        "https://github.com.evil.com/x",
        "https://evil-githubusercontent.com/x",
        "ftp://github.com/x",
        "",
        "not a url",
    ];
    for url in negatives {
        assert!(!is_github_url(url), "spoof should be rejected: {url:?}");
    }

    let github = "https://github.com/a/b/releases/download/v1.0/pack.zip";
    let other = "https://example.com/files/pack.zip";

    // direct mode: origin only.
    set_github_mirror("direct".into());
    assert_eq!(
        github_download_urls(github),
        vec![github.to_string()],
        "direct mode must return only the origin URL"
    );

    // custom mirror prefix: mirror first, origin as fallback.
    set_github_mirror("https://mirror.example/".into());
    assert_eq!(
        github_download_urls(github),
        vec![
            format!("https://mirror.example/{github}"),
            github.to_string()
        ],
        "custom mirror must prefix the URL and keep the origin"
    );

    // automatic mode: three builtin mirrors first, origin last.
    set_github_mirror(String::new());
    let auto = github_download_urls(github);
    assert_eq!(
        auto.len(),
        4,
        "automatic mode: 3 builtin mirrors + origin: {auto:?}"
    );
    assert_eq!(auto.last().map(String::as_str), Some(github));

    // non-GitHub URL: passthrough, single candidate.
    assert_eq!(
        github_download_urls(other),
        vec![other.to_string()],
        "non-GitHub URL must stay a single candidate"
    );

    set_github_mirror(String::new());
}

/// 2. A failed retry must never destroy the already-downloaded target: the
///    first 200 lands atomically, the second 500 leaves the old bytes intact
///    and removes any `.part` scratch file.
#[test]
fn download_to_file_keeps_existing_target_when_retry_fails() {
    let dir = temp_dir("retry");
    let dest = dir.join("file.bin");

    let listener = TcpListener::bind("127.0.0.1:0").expect("bind loopback port");
    let port = listener.local_addr().expect("local addr").port();

    let connection = Arc::new(Mutex::new(0usize));
    let connection_for_thread = connection.clone();
    let handle = std::thread::spawn(move || {
        for mut stream in listener.incoming().take(2).flatten() {
            read_request(&mut stream);
            let _ = stream.set_write_timeout(Some(Duration::from_secs(2)));
            let index = {
                let mut guard = connection_for_thread.lock().unwrap();
                let current = *guard;
                *guard += 1;
                current
            };
            let response = if index == 0 {
                "HTTP/1.1 200 OK\r\nContent-Length: 4\r\nConnection: close\r\n\r\nabcd"
                    .to_string()
            } else {
                "HTTP/1.1 500 Internal Server Error\r\nContent-Length: 0\r\nConnection: close\r\n\r\n"
                    .to_string()
            };
            let _ = stream.write_all(response.as_bytes());
            let _ = stream.shutdown(std::net::Shutdown::Both);
        }
    });

    let url = format!("http://127.0.0.1:{port}/file.bin");

    let size = download_to_file(&url, &dest, Duration::from_secs(5), 1024)
        .expect("first download against 200 must succeed");
    assert_eq!(size, 4, "first download must report 4 written bytes");
    let body = std::fs::read(&dest).expect("target must be readable after success");
    assert_eq!(body, b"abcd", "first download body mismatch");
    assert!(
        !part_path(&dest).exists(),
        "no .part scratch file left after a successful download"
    );

    let retry = download_to_file(&url, &dest, Duration::from_secs(5), 1024);
    assert!(retry.is_err(), "second request against 500 must fail: {retry:?}");
    let retained = std::fs::read(&dest).expect("target must still be readable after retry");
    assert_eq!(retained, b"abcd", "old target must survive a failed retry untouched");
    assert!(
        !part_path(&dest).exists(),
        "no .part scratch file left after a failed retry"
    );

    handle.join().expect("server thread joined");
    let _ = std::fs::remove_dir_all(&dir);
}

/// 3. Optional mirror-race smoke test: with a custom local mirror prefix,
///    `get_github_bytes` must be able to take the mirror candidate in the
///    parallel race path instead of stalling on the unreachable origin.
#[test]
fn get_github_bytes_local_mirror_race() {
    let _guard = MIRROR_LOCK.lock().unwrap();

    let listener = TcpListener::bind("127.0.0.1:0").expect("bind loopback port");
    let port = listener.local_addr().expect("local addr").port();
    let body = b"mirror-body";

    let handle = std::thread::spawn(move || {
        for mut stream in listener.incoming().take(2).flatten() {
            read_request(&mut stream);
            let _ = stream.set_write_timeout(Some(Duration::from_secs(2)));
            let head = format!(
                "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                body.len()
            );
            let _ = stream.write_all(head.as_bytes());
            let _ = stream.write_all(body);
            let _ = stream.shutdown(std::net::Shutdown::Both);
        }
    });

    set_github_mirror(format!("http://127.0.0.1:{port}/"));
    let mirror_url = github_download_urls("https://github.com/x/y")[0].clone();

    // Warm the shared ureq agent from the test thread first; then exercise the
    // parallel mirror/origin race path below.
    let direct = get_bytes(&mirror_url, Duration::from_secs(2), 1024, None, None);
    assert_eq!(direct.expect("direct local fetch").as_slice(), body);

    let result = get_github_bytes("https://github.com/x/y", Duration::from_secs(2), 1024);
    set_github_mirror(String::new());

    let bytes = result.expect("local mirror should win the mirror/origin race");
    assert_eq!(bytes, body, "response bytes should come from the local mirror");

    handle.join().expect("server thread joined");
}
