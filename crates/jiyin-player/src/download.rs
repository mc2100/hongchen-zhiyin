//! A song coming over HTTP while it plays, translated from MyGo Music's
//! `internal/player/download.go` and `stream.go`: the file grows as the bytes
//! come in, reads wait for what they need, and a whole song is kept for next
//! time.

use jiyin_core::{Source, SourceError, Track};
use std::collections::HashMap;
use std::fs::{self, File};
use std::io::{self, Read, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Condvar, Mutex};
use std::time::{Duration, SystemTime};

#[derive(Default)]
struct Progress {
    downloaded: u64,
    total: Option<u64>,
    done: bool,
    error: Option<String>,
}

struct Shared {
    progress: Mutex<Progress>,
    ready: Condvar,
    cancel: AtomicBool,
}

/// Where a finished download goes: renamed to `kept`, with the cache kept
/// within its limit after it.
struct Keeping {
    kept: PathBuf,
    cache: Option<Cache>,
}

/// A song's bytes, coming in: a reader that waits at the edge of what has
/// arrived, as a decoder reads it.
pub struct Download {
    shared: Arc<Shared>,
    file: Option<File>,
    pos: u64,
    /// A file of a song the cache keeps none of, removed once let go.
    cleanup: Option<PathBuf>,
}

impl Download {
    /// Asks for the song at `url`, and comes back once the source has answered
    /// with its size. The body comes in on a thread of its own into `part`,
    /// which is renamed to `kept` once it has all come in.
    #[cfg(test)]
    pub fn start(
        url: &str,
        headers: &HashMap<String, String>,
        part: PathBuf,
        kept: PathBuf,
    ) -> Result<Download, String> {
        Self::start_with(url, headers, part, Some(Keeping { kept, cache: None }), None)
    }

    /// Asks for a song to keep, pruned against its limit once it has all
    /// come in.
    pub(crate) fn start_cached(
        url: &str,
        headers: &HashMap<String, String>,
        part: PathBuf,
        kept: PathBuf,
        cache: Cache,
    ) -> Result<Download, String> {
        Self::start_with(
            url,
            headers,
            part,
            Some(Keeping {
                kept,
                cache: Some(cache),
            }),
            None,
        )
    }

    /// Asks for a song the cache keeps none of: it streams from `part`, which
    /// is removed once the download is let go.
    pub(crate) fn start_uncached(
        url: &str,
        headers: &HashMap<String, String>,
        part: PathBuf,
    ) -> Result<Download, String> {
        Self::start_with(url, headers, part.clone(), None, Some(part))
    }

    fn start_with(
        url: &str,
        headers: &HashMap<String, String>,
        part: PathBuf,
        keeping: Option<Keeping>,
        cleanup: Option<PathBuf>,
    ) -> Result<Download, String> {
        if let Some(dir) = part.parent() {
            fs::create_dir_all(dir).map_err(|e| e.to_string())?;
        }
        let response = request(url, headers)?;
        let total = response
            .header("Content-Length")
            .and_then(|value| value.parse::<u64>().ok());
        let write = File::create(&part).map_err(|e| e.to_string())?;
        let file = File::open(&part).map_err(|e| e.to_string())?;
        let shared = Arc::new(Shared {
            progress: Mutex::new(Progress {
                total,
                ..Progress::default()
            }),
            ready: Condvar::new(),
            cancel: AtomicBool::new(false),
        });
        let shared_body = shared.clone();
        let part_body = part.clone();
        crate::pool::spawn_io(move || fetch(response, write, shared_body, part_body, keeping));
        Ok(Download {
            shared,
            file: Some(file),
            pos: 0,
            cleanup,
        })
    }

    /// The song's size, if the source said it.
    pub fn total(&self) -> Option<u64> {
        self.shared.progress.lock().unwrap_or_else(|e| e.into_inner()).total
    }

    /// Where the bytes coming in have got to, which the progress bar shows
    /// while they come, as `Progress` in `download.go` tells it.
    pub(crate) fn status(&self) -> DownloadStatus {
        DownloadStatus {
            shared: self.shared.clone(),
        }
    }
}

/// How far a song's download has come, kept beside the output to draw what
/// has arrived behind the progress bar.
#[derive(Clone)]
pub(crate) struct DownloadStatus {
    shared: Arc<Shared>,
}

impl DownloadStatus {
    /// The share that has come in, from 0 to 1, if the source said how big
    /// the song is.
    pub(crate) fn progress(&self) -> Option<f32> {
        let progress = self.shared.progress.lock().ok()?;
        let total = progress.total?;
        if total == 0 {
            return None;
        }
        Some((progress.downloaded as f32 / total as f32).clamp(0., 1.))
    }
}

impl Drop for Download {
    fn drop(&mut self) {
        self.shared.cancel.store(true, Ordering::Relaxed);
        // Let go of the file before removing it, as Windows asks.
        self.file.take();
        if let Some(path) = self.cleanup.take() {
            let _ = fs::remove_file(path);
        }
    }
}

impl Read for Download {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        if buf.is_empty() {
            return Ok(0);
        }
        let mut progress = self.shared.progress.lock().unwrap_or_else(|e| e.into_inner());
        loop {
            if let Some(error) = &progress.error {
                return Err(io::Error::new(io::ErrorKind::Other, error.clone()));
            }
            if self.pos < progress.downloaded {
                let want = ((progress.downloaded - self.pos) as usize).min(buf.len());
                drop(progress);
                let file = self
                    .file
                    .as_mut()
                    .ok_or_else(|| io::Error::new(io::ErrorKind::Other, "closed"))?;
                file.seek(SeekFrom::Start(self.pos))?;
                let read = file.read(&mut buf[..want])?;
                self.pos += read as u64;
                return Ok(read);
            }
            if progress.done {
                return Ok(0);
            }
            progress = self.shared.ready.wait(progress).unwrap_or_else(|e| e.into_inner());
        }
    }
}

impl Seek for Download {
    fn seek(&mut self, from: SeekFrom) -> io::Result<u64> {
        let mut progress = self.shared.progress.lock().unwrap_or_else(|e| e.into_inner());
        // The end is the song's size, before it has all come in.
        if matches!(from, SeekFrom::End(_)) && progress.total.is_none() {
            while !progress.done && progress.error.is_none() {
                progress = self.shared.ready.wait(progress).unwrap_or_else(|e| e.into_inner());
            }
        }
        if let Some(error) = &progress.error {
            return Err(io::Error::new(io::ErrorKind::Other, error.clone()));
        }
        let end = progress.total.unwrap_or(progress.downloaded);
        let next = match from {
            SeekFrom::Start(at) => at,
            SeekFrom::Current(by) => self.pos.saturating_add_signed(by),
            SeekFrom::End(by) => end.saturating_add_signed(by),
        };
        self.pos = next.min(end);
        Ok(self.pos)
    }
}

fn request(url: &str, headers: &HashMap<String, String>) -> Result<ureq::Response, String> {
    let mut request = jiyin_net::agent_for_url(url).get(url);
    for (key, value) in headers {
        request = request.set(key, value);
    }
    match request.call() {
        Ok(response) if (200..300).contains(&response.status()) => Ok(response),
        Ok(response) => Err(format!("HTTP {}", response.status())),
        Err(error) => Err(error.to_string()),
    }
}

fn fetch(
    response: ureq::Response,
    mut write: File,
    shared: Arc<Shared>,
    part: PathBuf,
    keeping: Option<Keeping>,
) {
    let mut reader = response.into_reader();
    let mut buf = vec![0u8; 64 * 1024];
    let mut failed = None;
    loop {
        if shared.cancel.load(Ordering::Relaxed) {
            break;
        }
        match reader.read(&mut buf) {
            Ok(0) => break,
            Ok(read) => {
                if let Err(error) = write.write_all(&buf[..read]) {
                    failed = Some(error.to_string());
                    break;
                }
                let mut progress = shared.progress.lock().unwrap_or_else(|e| e.into_inner());
                progress.downloaded += read as u64;
                shared.ready.notify_all();
            }
            Err(error) => {
                failed = Some(error.to_string());
                break;
            }
        }
    }
    drop(write);
    let cancelled = shared.cancel.load(Ordering::Relaxed);
    if cancelled {
        let _ = fs::remove_file(&part);
    } else if failed.is_none() {
        if let Some(Keeping { kept, cache }) = keeping {
            if let Err(error) = fs::rename(&part, &kept) {
                failed = Some(error.to_string());
            } else if let Some(cache) = cache {
                cache.prune(Some(&kept));
            }
        }
    }
    {
        let mut progress = shared.progress.lock().unwrap_or_else(|e| e.into_inner());
        if cancelled {
            progress.error = Some("cancelled".into());
        } else if let Some(error) = failed {
            progress.error = Some(error);
        } else {
            progress.done = true;
        }
    }
    shared.ready.notify_all();
}

/// Where whole songs are kept, by source, ID and quality, up to a limit in
/// bytes: 0 keeps none, and the songs played longest ago go first.
#[derive(Clone, Debug)]
pub struct Cache {
    dir: PathBuf,
    limit: Arc<AtomicU64>,
    counter: Arc<AtomicU64>,
    /// How many songs the most-played cache keeps, or 0 to keep the plain
    /// byte-budget cache only.
    play_limit: Arc<AtomicU64>,
    /// How many times each song has been played, by kept file name, so the
    /// least played are pushed out when the count limit is reached.
    plays: Arc<Mutex<HashMap<String, u64>>>,
}

/// The limit in bytes an app's song cache starts with, as `CacheMB` in
/// `settings.go` defaults to.
pub const CACHE_DEFAULT_LIMIT: u64 = 2048 << 20;

impl Cache {
    pub fn new(dir: impl Into<PathBuf>) -> Self {
        let dir = dir.into();
        let plays = std::fs::read_to_string(dir.join("play_counts.json"))
            .ok()
            .and_then(|text| serde_json::from_str::<HashMap<String, u64>>(&text).ok())
            .unwrap_or_default();
        // No download is running yet at startup: anything left as `.part` by
        // a quit or crash cannot resume, so it is removed rather than left
        // taking disk space until the next prune.
        if let Ok(entries) = fs::read_dir(&dir) {
            for entry in entries.flatten() {
                let path = entry.path();
                if path.extension().and_then(|ext| ext.to_str()) == Some("part") {
                    let _ = fs::remove_file(path);
                }
            }
        }
        Self {
            dir,
            limit: Arc::new(AtomicU64::new(CACHE_DEFAULT_LIMIT)),
            counter: Arc::new(AtomicU64::new(0)),
            play_limit: Arc::new(AtomicU64::new(0)),
            plays: Arc::new(Mutex::new(plays)),
        }
    }

    /// Changes how many most-played songs are kept; 0 turns the count cap
    /// off, leaving only the byte budget.
    pub fn set_play_limit(&self, songs: u64) {
        self.play_limit.store(songs, Ordering::Relaxed);
        self.prune(None);
    }

    /// The number of most-played songs kept, 0 when there is no count cap.
    pub fn play_limit(&self) -> u64 {
        self.play_limit.load(Ordering::Relaxed)
    }

    /// Counts one play of a song, keeping a kept copy as one of the most
    /// played and pushing out the least played when the cap is reached.
    pub fn played(&self, source: &str, id: &str, quality: &str) {
        let path = self.path(source, id, quality);
        let Some(name) = path.file_name().map(|name| name.to_string_lossy().to_string()) else {
            return;
        };
        {
            let Ok(mut plays) = self.plays.lock() else {
                return;
            };
            *plays.entry(name).or_insert(0) += 1;
            let _ = std::fs::create_dir_all(&self.dir);
            if let Ok(text) = serde_json::to_string(&*plays) {
                let _ = std::fs::write(self.dir.join("play_counts.json"), text);
            }
        }
        if path.is_file() || self.play_limit() > 0 {
            self.prune(None);
        }
    }

    /// The file a song is kept in, once it has all come in.
    pub fn path(&self, source: &str, id: &str, quality: &str) -> PathBuf {
        use md5::{Digest, Md5};
        let key = format!("{source}\u{0}{id}\u{0}{quality}");
        let digest = hex::encode(Md5::digest(key.as_bytes()));
        self.dir.join(format!("{digest}.audio"))
    }

    /// Where a song is written while it comes in: beside its kept file, for
    /// the rename to be of the same disk.
    pub fn part(path: &Path) -> PathBuf {
        let name = path
            .file_name()
            .map(|name| name.to_string_lossy().to_string())
            .unwrap_or_default();
        path.with_file_name(format!("{name}.part"))
    }

    /// A file of its own for a song the cache keeps none of, removed once the
    /// download is let go.
    pub(crate) fn scratch(&self) -> PathBuf {
        let n = self.counter.fetch_add(1, Ordering::Relaxed);
        let nanos = SystemTime::now()
            .duration_since(SystemTime::UNIX_EPOCH)
            .map(|d| d.as_nanos())
            .unwrap_or(0);
        self.dir
            .join(format!("stream-{}-{nanos}-{n}.part", std::process::id()))
    }

    /// How many bytes the cache may take; 0 keeps none.
    pub fn limit(&self) -> u64 {
        self.limit.load(Ordering::Relaxed)
    }

    /// Changes how much the cache may take, and drops what is over.
    pub fn set_limit(&self, bytes: u64) {
        self.limit.store(bytes, Ordering::Relaxed);
        self.prune(None);
    }

    /// Whether a whole song at this quality is kept already.
    pub fn has(&self, source: &str, id: &str, quality: &str) -> bool {
        self.limit() > 0 && self.path(source, id, quality).is_file()
    }

    /// How many bytes the songs kept take.
    pub fn size(&self) -> u64 {
        self.songs().iter().map(|song| song.size).sum()
    }

    /// Drops every song kept.
    pub fn clear(&self) {
        for song in self.songs() {
            let _ = fs::remove_file(song.path);
        }
    }

    /// Drops the songs played longest ago until the rest fit the limit,
    /// keeping `keep`, the song just kept.
    pub(crate) fn prune(&self, keep: Option<&Path>) {
        self.drop_parts();
        let limit = self.limit();
        let play_limit = self.play_limit();
        let plays = self.plays.lock().ok();
        let mut songs = self.songs();
        // Least played first; among songs played alike, the one left longest
        // ago goes first, so recently played favourites stay.
        songs.sort_by_key(|song| {
            let count = plays
                .as_ref()
                .and_then(|plays| {
                    song.path
                        .file_name()
                        .and_then(|name| plays.get(name.to_string_lossy().as_ref()).copied())
                })
                .unwrap_or(0);
            (count, song.used)
        });
        let mut total: u64 = songs.iter().map(|song| song.size).sum();
        let mut count = songs.len();
        for song in songs {
            let over_bytes = total > limit;
            let over_count = play_limit > 0 && count as u64 > play_limit;
            if !over_bytes && !over_count {
                break;
            }
            if keep != Some(song.path.as_path()) {
                let _ = fs::remove_file(&song.path);
                total -= song.size;
                count -= 1;
            }
        }
    }

    /// Removes the files of songs that never all came in, left by an app
    /// that quit as they came.
    fn drop_parts(&self) {
        let Ok(entries) = fs::read_dir(&self.dir) else {
            return;
        };
        for entry in entries.flatten() {
            let path = entry.path();
            if path.extension().and_then(|ext| ext.to_str()) != Some("part") {
                continue;
            }
            let old = entry
                .metadata()
                .and_then(|meta| meta.modified())
                .ok()
                .and_then(|at| SystemTime::now().duration_since(at).ok())
                .is_some_and(|age| age > Duration::from_secs(3600));
            if old {
                let _ = fs::remove_file(path);
            }
        }
    }

    /// The songs kept, each with its size and when it was last played.
    fn songs(&self) -> Vec<CachedSong> {
        let Ok(entries) = fs::read_dir(&self.dir) else {
            return Vec::new();
        };
        let mut songs = Vec::new();
        for entry in entries.flatten() {
            let path = entry.path();
            if path.extension().and_then(|ext| ext.to_str()) != Some("audio") {
                continue;
            }
            let Ok(meta) = entry.metadata() else {
                continue;
            };
            if !meta.is_file() {
                continue;
            }
            songs.push(CachedSong {
                path,
                size: meta.len(),
                used: meta.modified().unwrap_or(SystemTime::UNIX_EPOCH),
            });
        }
        songs
    }
}

struct CachedSong {
    path: PathBuf,
    size: u64,
    used: SystemTime,
}

/// Saves a copy of `track`, streamed from `source` at `quality`, into `dest`,
/// from the cache when it is kept there, as `download` in `download.go` does.
pub fn download_song(
    source: &dyn Source,
    track: &Track,
    quality: &str,
    cache: &Cache,
    dest: &Path,
) -> Result<(), SourceError> {
    let stream = source.stream(&track.id, quality)?;
    if let Ok(parsed) = url::Url::parse(&stream.url) {
        if parsed.scheme() == "file" {
            if let Ok(path) = parsed.to_file_path() {
                fs::copy(&path, dest).map_err(|error| SourceError::message(error.to_string()))?;
                return Ok(());
            }
        }
    }
    let kept = cache.path(track.source.as_deref().unwrap_or(""), &track.id, quality);
    if let Ok(bytes) = fs::read(&kept) {
        if !bytes.is_empty() {
            fs::write(dest, bytes).map_err(|error| SourceError::message(error.to_string()))?;
            return Ok(());
        }
    }
    let mut download = Download::start_cached(
        &stream.url,
        &stream.headers,
        Cache::part(&kept),
        kept,
        cache.clone(),
    )
    .map_err(SourceError::message)?;
    let mut file = File::create(dest).map_err(|error| SourceError::message(error.to_string()))?;
    if let Err(error) = io::copy(&mut download, &mut file) {
        let _ = fs::remove_file(dest);
        return Err(SourceError::message(error.to_string()));
    }
    if let Err(error) = file.flush() {
        let _ = fs::remove_file(dest);
        return Err(SourceError::message(error.to_string()));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_status_tells_how_much_of_a_known_size_has_come_in() {
        let shared = Arc::new(Shared {
            progress: Mutex::new(Progress {
                downloaded: 25,
                total: Some(100),
                done: false,
                error: None,
            }),
            ready: Condvar::new(),
            cancel: AtomicBool::new(false),
        });
        let status = DownloadStatus { shared };
        assert_eq!(status.progress(), Some(0.25));
        status.shared.progress.lock().unwrap().downloaded = 150;
        assert_eq!(status.progress(), Some(1.));
        {
            let mut progress = status.shared.progress.lock().unwrap();
            progress.total = None;
        }
        assert_eq!(status.progress(), None);
    }

    #[test]
    fn reads_wait_for_bytes_and_a_whole_song_is_kept() {
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        let server = std::thread::spawn(move || {
            use std::io::Write;
            let (mut stream, _) = listener.accept().unwrap();
            let mut request = [0u8; 1024];
            let _ = stream.read(&mut request);
            stream
                .write_all(b"HTTP/1.1 200 OK\r\nContent-Length: 10\r\n\r\n01234")
                .unwrap();
            stream.flush().unwrap();
            std::thread::sleep(Duration::from_millis(150));
            stream.write_all(b"56789").unwrap();
        });
        let dir = std::env::temp_dir().join(format!("jiyin-download-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        let kept = dir.join("song.audio");
        let mut download = Download::start(
            &format!("http://127.0.0.1:{port}/song"),
            &HashMap::new(),
            Cache::part(&kept),
            kept.clone(),
        )
        .unwrap();
        assert_eq!(download.total(), Some(10));
        let mut bytes = Vec::new();
        download.read_to_end(&mut bytes).unwrap();
        assert_eq!(bytes, b"0123456789");
        download.seek(SeekFrom::Start(6)).unwrap();
        let mut rest = Vec::new();
        download.read_to_end(&mut rest).unwrap();
        assert_eq!(rest, b"6789");
        drop(download);
        server.join().unwrap();
        for _ in 0..50 {
            if kept.is_file() {
                break;
            }
            std::thread::sleep(Duration::from_millis(20));
        }
        assert_eq!(fs::read(&kept).unwrap(), b"0123456789");
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn the_cache_drops_what_it_kept_longest_ago_over_its_limit() {
        let dir = std::env::temp_dir().join(format!("jiyin-cache-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        let cache = Cache::new(&dir);
        let old = cache.path("fake", "1", "high");
        let new = cache.path("fake", "2", "high");
        fs::write(&old, vec![1u8; 8]).unwrap();
        fs::write(&new, vec![2u8; 8]).unwrap();
        let earlier = SystemTime::now() - Duration::from_secs(100);
        fs::File::options()
            .write(true)
            .open(&old)
            .unwrap()
            .set_modified(earlier)
            .unwrap();
        assert_eq!(cache.size(), 16);
        // Room for one song: the one played longest ago goes.
        cache.set_limit(8);
        assert_eq!(cache.size(), 8);
        assert!(!old.exists());
        assert!(new.exists());
        cache.set_limit(0);
        assert_eq!(cache.size(), 0);
        fs::write(&new, vec![2u8; 8]).unwrap();
        cache.clear();
        assert_eq!(cache.size(), 0);
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn the_cache_prunes_the_least_played_first_under_the_count_cap() {
        let dir = std::env::temp_dir().join(format!("jiyin-cache-plays-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        let cache = Cache::new(&dir);
        let old = cache.path("fake", "1", "high");
        let loved = cache.path("fake", "2", "high");
        fs::write(&old, vec![1u8; 8]).unwrap();
        fs::write(&loved, vec![2u8; 8]).unwrap();
        // The loved one has been played several times; the other never.
        cache.played("fake", "2", "high");
        cache.played("fake", "2", "high");
        cache.played("fake", "2", "high");
        // Keep a single most-played song: the never-played one drops out.
        cache.set_play_limit(1);
        assert_eq!(cache.size(), 8);
        assert!(!old.exists());
        assert!(loved.exists());
        cache.set_play_limit(0);
        let _ = fs::remove_dir_all(&dir);
    }
}
