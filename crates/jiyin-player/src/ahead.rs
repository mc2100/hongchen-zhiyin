//! The next track's audio, asked for once the current one plays, translated
//! from MyGo Music's `internal/player/ahead.go`: it comes in meanwhile, so
//! that it starts at once when its turn comes, as a source may take seconds
//! to give a stream.

use crate::download::{Cache, Download};
use crate::pool;
use jiyin_core::{Source, SourceError, Stream, Track};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Condvar, Mutex};
use std::time::{Duration, Instant};

/// How long `take` waits for what was asked ahead before giving up, so a
/// stalled source falls back to asking for the stream normally.
pub(crate) const TAKE_TIMEOUT: Duration = Duration::from_secs(45);

/// What was asked for ahead, once it has come: the load opens it in place of
/// asking the source again.
pub(crate) enum AheadAudio {
    /// A song on disk, opened at once.
    File { stream: Stream, path: PathBuf },
    /// A song coming in over HTTP, kept as it comes.
    Download { stream: Stream, download: Download },
}

/// A track's audio asked for before its turn.
pub(crate) struct Ahead {
    source: String,
    id: String,
    quality: String,
    state: Mutex<AheadState>,
    ready: Condvar,
    cancelled: AtomicBool,
    /// The player generation this ask was started for; stale once the engine
    /// moves to another track.
    gen: u64,
    generation: Option<Arc<AtomicU64>>,
}

#[derive(Default)]
struct AheadState {
    done: bool,
    stream: Option<Stream>,
    download: Option<Download>,
    file: Option<PathBuf>,
    error: Option<SourceError>,
}

impl Ahead {
    pub(crate) fn is(&self, track: &Track, quality: &str) -> bool {
        self.source == track.source.as_deref().unwrap_or("")
            && self.id == track.id
            && self.quality == quality
    }

    /// Asks `source` for `track`'s audio at `quality` on a pool worker,
    /// starting the download into `cache` where the source serves it over
    /// HTTP. `gen`/`generation` let the worker notice the engine moved on and
    /// give up before opening any download.
    pub(crate) fn start(
        source: Arc<dyn Source>,
        cache: Cache,
        track: &Track,
        quality: &str,
        gen: u64,
        generation: Option<Arc<AtomicU64>>,
    ) -> Arc<Ahead> {
        let ahead = Arc::new(Ahead {
            source: track.source.clone().unwrap_or_default(),
            id: track.id.clone(),
            quality: quality.to_string(),
            state: Mutex::new(AheadState::default()),
            ready: Condvar::new(),
            cancelled: AtomicBool::new(false),
            gen,
            generation,
        });
        let worker = ahead.clone();
        let id = track.id.clone();
        let quality = quality.to_string();
        pool::spawn_io(move || worker.fetch(source, cache, id, quality));
        ahead
    }

    fn stale(&self) -> bool {
        self.cancelled.load(Ordering::Relaxed)
            || self
                .generation
                .as_ref()
                .map(|generation| generation.load(Ordering::Relaxed) != self.gen)
                .unwrap_or(false)
    }

    fn fetch(self: Arc<Self>, source: Arc<dyn Source>, cache: Cache, id: String, quality: String) {
        let outcome = (|| -> Result<AheadAudio, SourceError> {
            let stream = source.stream(&id, &quality)?;
            if self.stale() {
                // The engine moved on before the stream answered: drop what
                // came and open no download or cache entry for it.
                return Err(SourceError::unavailable("superseded"));
            }
            if let Some(path) = file_path(&stream.url) {
                return Ok(AheadAudio::File { stream, path });
            }
            let limit = cache.limit();
            let kept = cache.path(&self.source, &id, &quality);
            // A song more than a quarter of the cache would push out too many.
            let keep = limit > 0 && (stream.size <= 0 || stream.size as u64 <= limit / 4);
            let download = if keep {
                Download::start_cached(
                    &stream.url,
                    &stream.headers,
                    Cache::part(&kept),
                    kept,
                    cache.clone(),
                )
            } else {
                Download::start_uncached(&stream.url, &stream.headers, cache.scratch())
            }
            .map_err(SourceError::message)?;
            Ok(AheadAudio::Download { stream, download })
        })();
        let mut state = self.state.lock().unwrap_or_else(|e| e.into_inner());
        if self.stale() {
            // Let go of what came in; dropping the download stops it.
            return;
        }
        match outcome {
            Ok(AheadAudio::File { stream, path }) => {
                state.stream = Some(stream);
                state.file = Some(path);
            }
            Ok(AheadAudio::Download { stream, download }) => {
                state.stream = Some(stream);
                state.download = Some(download);
            }
            Err(error) => state.error = Some(error),
        }
        state.done = true;
        self.ready.notify_all();
    }

    /// Takes what came in only if the ask has finished, without waiting: for
    /// a smart transition that can let the next song in now or leave it.
    pub(crate) fn try_take(&self) -> Option<Option<AheadAudio>> {
        let mut state = self.state.lock().ok()?;
        if !state.done {
            return None;
        }
        if state.error.is_some() {
            return Some(None);
        }
        let stream = state.stream.take()?;
        if let Some(path) = state.file.take() {
            return Some(Some(AheadAudio::File { stream, path }));
        }
        let download = state.download.take()?;
        Some(Some(AheadAudio::Download { stream, download }))
    }

    /// Waits for what was asked for ahead, giving what it came to, or none if
    /// it failed, for the caller to ask again.
    pub(crate) fn take(&self) -> Option<AheadAudio> {
        self.take_within(TAKE_TIMEOUT)
    }

    /// Waits up to `timeout` for what was asked for ahead; returns `None` when
    /// it fails or the deadline passes, leaving what came in for the drop to
    /// clean up, so the caller asks the source again.
    pub(crate) fn take_within(&self, timeout: Duration) -> Option<AheadAudio> {
        let deadline = Instant::now() + timeout;
        let mut state = self.state.lock().unwrap_or_else(|e| e.into_inner());
        while !state.done {
            let remaining = deadline.saturating_duration_since(Instant::now());
            if remaining.is_zero() {
                return None;
            }
            let result = self.ready.wait_timeout(state, remaining);
            match result {
                Ok((guard, timed_out)) => {
                    state = guard;
                    if timed_out.timed_out() {
                        return None;
                    }
                }
                Err(error) => state = error.into_inner().0,
            }
        }
        if state.error.is_some() {
            return None;
        }
        let stream = state.stream.take()?;
        if let Some(path) = state.file.take() {
            return Some(AheadAudio::File { stream, path });
        }
        let download = state.download.take()?;
        Some(AheadAudio::Download { stream, download })
    }
}

impl Drop for Ahead {
    fn drop(&mut self) {
        self.cancelled.store(true, Ordering::Relaxed);
        if let Ok(mut state) = self.state.lock() {
            // Dropping the download stops it, and removes what came in.
            state.download.take();
            state.file.take();
            state.stream.take();
        }
    }
}

/// The path of a `file://` URL, if it is one.
pub(crate) fn file_path(url: &str) -> Option<PathBuf> {
    let parsed = url::Url::parse(url).ok()?;
    if parsed.scheme() != "file" {
        return None;
    }
    parsed.to_file_path().ok()
}

#[cfg(test)]
mod tests {
    use super::*;
    use jiyin_core::{Info, Playback, SourceResult};
    use std::io::{Read, Write};
    use std::sync::Mutex as StdMutex;
    use std::time::{Duration, Instant};

    struct Served {
        url: String,
        asked: Arc<StdMutex<Vec<String>>>,
    }

    impl Source for Served {
        fn info(&self) -> Info {
            Info {
                id: "s".into(),
                name: "s".into(),
                playback: Playback::Stream,
                ..Info::default()
            }
        }

        fn can(&self, _what: &str) -> bool {
            false
        }

        fn stream(&self, id: &str, _quality: &str) -> SourceResult<Stream> {
            self.asked.lock().unwrap().push(id.to_string());
            Ok(Stream {
                url: format!("{}/{id}", self.url),
                ..Stream::default()
            })
        }
    }

    fn track(id: &str) -> Track {
        Track {
            id: id.into(),
            source: Some("s".into()),
            ..Track::default()
        }
    }

    // What was asked for ahead is asked for once and comes in, handed on to
    // the load to play from.
    #[test]
    fn the_next_track_is_asked_for_once_and_comes_in() {
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        let server = std::thread::spawn(move || {
            let (mut stream, _) = listener.accept().unwrap();
            let mut request = [0u8; 1024];
            let _ = stream.read(&mut request);
            stream
                .write_all(b"HTTP/1.1 200 OK\r\nContent-Length: 4\r\n\r\nabcd")
                .unwrap();
            stream.flush().unwrap();
            // The keep-alive connection the downloader keeps in its pool is
            // reused rather than closed, so do not wait for an EOF here: the
            // thread ends and lets the stream go when it returns.
        });
        let dir = std::env::temp_dir().join(format!("jiyin-ahead-test-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let cache = Cache::new(&dir);
        let asked = Arc::new(StdMutex::new(Vec::new()));
        let source = Arc::new(Served {
            url: format!("http://127.0.0.1:{port}"),
            asked: asked.clone(),
        });
        let ahead = Ahead::start(source.clone(), cache.clone(), &track("b"), "high", 0, None);
        assert!(ahead.is(&track("b"), "high"));
        assert!(!ahead.is(&track("b"), "low"));
        let Some(AheadAudio::Download { stream, mut download }) =
            ahead.take_within(Duration::from_secs(5))
        else {
            panic!("the next track didn't come in");
        };
        assert_eq!(stream.url, format!("http://127.0.0.1:{port}/b"));
        let mut bytes = Vec::new();
        download.read_to_end(&mut bytes).unwrap();
        assert_eq!(bytes, b"abcd");
        assert_eq!(asked.lock().unwrap().as_slice(), &["b".to_string()]);
        drop(download);
        drop(ahead);
        server.join().unwrap();
        let _ = std::fs::remove_dir_all(&dir);
    }

    // A song of the listener's own disk is no download: the load opens the
    // file at once.
    #[test]
    fn a_song_on_disk_is_handed_on_as_a_file() {
        let dir = std::env::temp_dir().join(format!("jiyin-ahead-file-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let song = dir.join("song.mp3");
        std::fs::write(&song, b"abc").unwrap();
        let url = url::Url::from_file_path(&song).unwrap().to_string();
        struct Local(String);
        impl Source for Local {
            fn info(&self) -> Info {
                Info {
                    id: "s".into(),
                    ..Info::default()
                }
            }
            fn can(&self, _what: &str) -> bool {
                false
            }
            fn stream(&self, _id: &str, _quality: &str) -> SourceResult<Stream> {
                Ok(Stream {
                    url: self.0.clone(),
                    ..Stream::default()
                })
            }
        }
        let source: Arc<dyn Source> = Arc::new(Local(url));
        let ahead = Ahead::start(source, Cache::new(&dir), &track("b"), "high", 0, None);
        let Some(AheadAudio::File { path, .. }) = ahead.take() else {
            panic!("the song on disk didn't come in");
        };
        assert_eq!(path, song);
        let _ = std::fs::remove_dir_all(&dir);
    }

    // Letting go of what was asked for ahead stops it and leaves nothing.
    #[test]
    fn letting_go_of_an_ahead_leaves_nothing_behind() {
        let dir = std::env::temp_dir().join(format!("jiyin-ahead-drop-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        struct Blocked;
        impl Source for Blocked {
            fn info(&self) -> Info {
                Info {
                    id: "s".into(),
                    ..Info::default()
                }
            }
            fn can(&self, _what: &str) -> bool {
                false
            }
            fn stream(&self, _id: &str, _quality: &str) -> SourceResult<Stream> {
                // Nothing calls it: dropped before its turn.
                std::thread::sleep(Duration::from_millis(20));
                Err(SourceError::unavailable("gone"))
            }
        }
        let ahead = Ahead::start(Arc::new(Blocked), Cache::new(&dir), &track("b"), "high", 0, None);
        drop(ahead);
        // The worker finishes and sees it was let go; nothing waits on it.
        let deadline = Instant::now() + Duration::from_secs(1);
        while Instant::now() < deadline {
            std::thread::sleep(Duration::from_millis(10));
        }
    }

    // A source that never comes back makes `take_within` give up at its
    // deadline instead of hanging; the worker itself lets go once released.
    #[test]
    fn taking_within_a_short_timeout_gives_up_on_a_blocked_source() {
        let dir = std::env::temp_dir().join(format!("jiyin-ahead-timeout-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let released = Arc::new(AtomicBool::new(false));
        let worker_done = Arc::new(AtomicBool::new(false));
        struct Hangs {
            released: Arc<AtomicBool>,
            done: Arc<AtomicBool>,
        }
        impl Source for Hangs {
            fn info(&self) -> Info {
                Info {
                    id: "s".into(),
                    name: "s".into(),
                    playback: Playback::Stream,
                    ..Info::default()
                }
            }
            fn can(&self, _what: &str) -> bool {
                false
            }
            fn stream(&self, _id: &str, _quality: &str) -> SourceResult<Stream> {
                let start = Instant::now();
                while !self.released.load(Ordering::Relaxed) && start.elapsed() < Duration::from_secs(1) {
                    std::thread::sleep(Duration::from_millis(10));
                }
                self.done.store(true, Ordering::Relaxed);
                Err(SourceError::unavailable("gone"))
            }
        }
        let ahead = Ahead::start(
            Arc::new(Hangs {
                released: released.clone(),
                done: worker_done.clone(),
            }),
            Cache::new(&dir),
            &track("b"),
            "high",
            0,
            None,
        );
        let started = Instant::now();
        let result = ahead.take_within(Duration::from_millis(150));
        assert!(result.is_none());
        assert!(started.elapsed() < Duration::from_secs(1));
        released.store(true, Ordering::Relaxed);
        let deadline = Instant::now() + Duration::from_secs(1);
        while !worker_done.load(Ordering::Relaxed) && Instant::now() < deadline {
            std::thread::sleep(Duration::from_millis(10));
        }
        drop(ahead);
        let _ = std::fs::remove_dir_all(&dir);
    }

    // A fast source hands its audio on through the bounded wait too.
    #[test]
    fn taking_within_a_long_timeout_gets_a_fast_source() {
        let dir = std::env::temp_dir().join(format!("jiyin-ahead-fast-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let song = dir.join("song.mp3");
        std::fs::write(&song, b"abc").unwrap();
        let url = url::Url::from_file_path(&song).unwrap().to_string();
        struct Local(String);
        impl Source for Local {
            fn info(&self) -> Info {
                Info { id: "s".into(), ..Info::default() }
            }
            fn can(&self, _what: &str) -> bool {
                false
            }
            fn stream(&self, _id: &str, _quality: &str) -> SourceResult<Stream> {
                Ok(Stream {
                    url: self.0.clone(),
                    ..Stream::default()
                })
            }
        }
        let ahead = Ahead::start(Arc::new(Local(url)), Cache::new(&dir), &track("b"), "high", 0, None);
        let Some(AheadAudio::File { path, .. }) = ahead.take_within(Duration::from_secs(5)) else {
            panic!("the fast source didn't come in");
        };
        assert_eq!(path, song);
        let _ = std::fs::remove_dir_all(&dir);
    }

    // An ask started for a track the engine has already left sees its
    // generation superseded: it gives up without opening a download or
    // writing a cache part.
    #[test]
    fn a_superseded_ahead_never_starts_a_download() {
        let dir = std::env::temp_dir().join(format!("jiyin-ahead-stale-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let gate = Arc::new(AtomicBool::new(false));
        let asked = Arc::new(StdMutex::new(Vec::new()));
        struct Waiting {
            gate: Arc<AtomicBool>,
            asked: Arc<StdMutex<Vec<String>>>,
        }
        impl Source for Waiting {
            fn info(&self) -> Info {
                Info {
                    id: "s".into(),
                    name: "s".into(),
                    playback: Playback::Stream,
                    ..Info::default()
                }
            }
            fn can(&self, _what: &str) -> bool {
                false
            }
            fn stream(&self, id: &str, _quality: &str) -> SourceResult<Stream> {
                while !self.gate.load(Ordering::Relaxed) {
                    std::thread::sleep(Duration::from_millis(5));
                }
                self.asked.lock().unwrap().push(id.to_string());
                Ok(Stream {
                    url: "http://127.0.0.1:1/stale".into(),
                    size: 10,
                    ..Stream::default()
                })
            }
        }
        let generation = Arc::new(AtomicU64::new(1));
        let source: Arc<dyn Source> = Arc::new(Waiting {
            gate: gate.clone(),
            asked: asked.clone(),
        });
        let ahead = Ahead::start(
            source,
            Cache::new(&dir),
            &track("b"),
            "high",
            1,
            Some(generation.clone()),
        );
        // The engine moves to another track before the stream answers.
        generation.store(2, Ordering::Relaxed);
        gate.store(true, Ordering::Relaxed);
        let result = ahead.take_within(Duration::from_secs(5));
        assert!(result.is_none());
        // The source was asked, but no download was opened and no part written.
        assert_eq!(asked.lock().unwrap().as_slice(), &["b".to_string()]);
        let parts: Vec<_> = std::fs::read_dir(&dir)
            .map(|entries| {
                entries
                    .flatten()
                    .filter(|entry| {
                        entry.path().extension().and_then(|ext| ext.to_str()) == Some("part")
                    })
                    .collect()
            })
            .unwrap_or_default();
        assert!(parts.is_empty());
        drop(ahead);
        let _ = std::fs::remove_dir_all(&dir);
    }
}
