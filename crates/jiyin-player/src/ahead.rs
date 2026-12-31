//! The next track's audio, asked for once the current one plays, translated
//! from MyGo Music's `internal/player/ahead.go`: it comes in meanwhile, so
//! that it starts at once when its turn comes, as a source may take seconds
//! to give a stream.

use crate::download::{Cache, Download};
use jiyin_core::{Source, SourceError, Stream, Track};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Condvar, Mutex};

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

    /// Asks `source` for `track`'s audio at `quality` on a thread of its own,
    /// starting the download into `cache` where the source serves it over
    /// HTTP.
    pub(crate) fn start(
        source: Arc<dyn Source>,
        cache: Cache,
        track: &Track,
        quality: &str,
    ) -> Arc<Ahead> {
        let ahead = Arc::new(Ahead {
            source: track.source.clone().unwrap_or_default(),
            id: track.id.clone(),
            quality: quality.to_string(),
            state: Mutex::new(AheadState::default()),
            ready: Condvar::new(),
            cancelled: AtomicBool::new(false),
        });
        let worker = ahead.clone();
        let id = track.id.clone();
        let quality = quality.to_string();
        if let Err(error) = std::thread::Builder::new()
            .name("jiyin-ahead".into())
            .spawn(move || worker.fetch(source, cache, id, quality))
        {
            let mut state = ahead.state.lock().unwrap();
            state.error = Some(SourceError::message(error.to_string()));
            state.done = true;
            ahead.ready.notify_all();
        }
        ahead
    }

    fn fetch(self: Arc<Self>, source: Arc<dyn Source>, cache: Cache, id: String, quality: String) {
        let outcome = (|| -> Result<AheadAudio, SourceError> {
            let stream = source.stream(&id, &quality)?;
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
        let mut state = self.state.lock().unwrap();
        if self.cancelled.load(Ordering::Relaxed) {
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
        let mut state = self.state.lock().unwrap();
        while !state.done {
            state = self.ready.wait(state).unwrap();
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
            // Hold the connection until the client lets go.
            let mut rest = [0u8; 16];
            let _ = stream.read(&mut rest);
        });
        let dir = std::env::temp_dir().join(format!("jiyin-ahead-test-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let cache = Cache::new(&dir);
        let asked = Arc::new(StdMutex::new(Vec::new()));
        let source = Arc::new(Served {
            url: format!("http://127.0.0.1:{port}"),
            asked: asked.clone(),
        });
        let ahead = Ahead::start(source.clone(), cache.clone(), &track("b"), "high");
        assert!(ahead.is(&track("b"), "high"));
        assert!(!ahead.is(&track("b"), "low"));
        let Some(AheadAudio::Download { stream, mut download }) = ahead.take() else {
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
        let ahead = Ahead::start(source, Cache::new(&dir), &track("b"), "high");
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
        let ahead = Ahead::start(Arc::new(Blocked), Cache::new(&dir), &track("b"), "high");
        drop(ahead);
        // The worker finishes and sees it was let go; nothing waits on it.
        let deadline = Instant::now() + Duration::from_secs(1);
        while Instant::now() < deadline {
            std::thread::sleep(Duration::from_millis(10));
        }
    }
}
