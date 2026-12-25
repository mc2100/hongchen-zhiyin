//! The playback engine: a thread of its own owns the audio output and the
//! queue, so the views never wait on a device or a download. It is a
//! translation of MyGo Music's `internal/player/player.go`, without the
//! crossfades, which come with the audio effects in M6.

use crate::ahead::{file_path, Ahead, AheadAudio};
use crate::download::{Cache, Download, DownloadStatus};
use crate::fade::{Fader, FADE_IN, FADE_OUT};
use crate::queue::{Queue, Repeat};
use crate::spectrum::{Metered, Spectrum};
use crate::{Feed, PlaybackFailure, Snapshot, Sources};
use jiyin_core::{
    Playback, RemoteState, Source, SourceError, SourceErrorKind, SourceResult, Stream, Track,
};
use jiyin_lyrics::{from_source, Line};
use rodio::Source as _;
use std::fs::File;
use std::io::{self, Read, Seek, SeekFrom};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::mpsc::{self, Receiver, Sender};
use std::sync::{Arc, Mutex, RwLock};
use std::time::{Duration, Instant};

/// How long a seek waits for what plays to pause before landing, which the
/// output fades over a few milliseconds, rather than clicking.
const SEEK_GAP: Duration = Duration::from_millis(30);

/// How long the stream playing may wait for its download before the player
/// says it's buffering: decoding takes milliseconds, and it's asked for more
/// only as there's room for it, so a call this long waits on bytes that
/// haven't come in, after a seek past them, or from a network slower than
/// the song.
const STARVED_AFTER: Duration = Duration::from_millis(250);

/// What the views ask of the engine.
pub(crate) enum Command {
    Play {
        tracks: Vec<Track>,
        start: Option<i32>,
        dir: i32,
        shuffled: bool,
    },
    PlayRadio {
        name: String,
        tracks: Vec<Track>,
        feed: Feed,
    },
    AttachRadio {
        name: String,
        feed: Feed,
    },
    EndRadio,
    Restore(crate::Session),
    PlayNext(Vec<Track>),
    Enqueue(Vec<Track>),
    Next,
    Prev,
    Jump(usize),
    /// Takes the tracks at places in the play order out of the queue.
    Remove(Vec<usize>),
    /// Takes out every track after the one playing.
    ClearUpcoming,
    Toggle,
    Seek(Duration),
    SeekLanded {
        gen: u64,
    },
    /// Something waited on the stream long enough to say it's buffering.
    Wake,
    SetVolume(f32),
    SetQuality(String),
    SetNormalize(bool),
    ToggleShuffle,
    CycleRepeat,
    Loaded {
        gen: u64,
        result: Result<Loaded, SourceError>,
        skipped: usize,
        dir: i32,
    },
    Lyrics {
        gen: u64,
        lines: Vec<Line>,
    },
    Feed {
        gen: u64,
        tracks: Vec<Track>,
    },
    RemotePlayed {
        gen: u64,
        position: Duration,
    },
    RemoteFailed {
        gen: u64,
        problem: RemoteProblem,
    },
    RemoteState {
        gen: u64,
        result: Result<Option<RemoteState>, RemoteProblem>,
    },
}

/// Why a remote source didn't do what it was told, and what it asks of the
/// listener, if anything.
pub(crate) struct RemoteProblem {
    message: String,
    source: String,
    failure: Option<(SourceErrorKind, String)>,
}

/// A track's audio, open and ready to append to the output.
pub(crate) struct Loaded {
    decoder: Metered<rodio::Decoder<Watched>>,
    spectrum: Arc<Spectrum>,
    download: Option<DownloadStatus>,
    stream: Stream,
    watch: Arc<WatchState>,
}

/// The stream that plays, timing what it's asked, for what said it's
/// buffering to say so no more once the wait is over.
pub(crate) struct WatchState {
    epoch: Instant,
    /// When the call on its way began, in nanoseconds since `epoch`, or 0.
    since: AtomicU64,
    tx: Sender<Command>,
}

impl WatchState {
    fn new(tx: Sender<Command>) -> Self {
        Self {
            epoch: Instant::now(),
            since: AtomicU64::new(0),
            tx,
        }
    }

    fn begin(&self) -> u64 {
        let at = self.epoch.elapsed().as_nanos() as u64;
        let at = at.max(1);
        self.since.store(at, Ordering::Relaxed);
        at
    }

    fn end(&self, started: u64) {
        self.since.store(0, Ordering::Relaxed);
        if self.epoch.elapsed().as_nanos() as u64 - started >= STARVED_AFTER.as_nanos() as u64 {
            let _ = self.tx.send(Command::Wake);
        }
    }

    fn starved(&self) -> bool {
        let since = self.since.load(Ordering::Relaxed);
        since != 0
            && self.epoch.elapsed().as_nanos() as u64 - since >= STARVED_AFTER.as_nanos() as u64
    }
}

/// A stream as it plays, timed for how long its calls wait on bytes that
/// haven't come in.
pub(crate) struct Watched {
    inner: Audio,
    watch: Arc<WatchState>,
}

impl Read for Watched {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        let started = self.watch.begin();
        let result = self.inner.read(buf);
        self.watch.end(started);
        result
    }
}

impl Seek for Watched {
    fn seek(&mut self, from: SeekFrom) -> io::Result<u64> {
        let started = self.watch.begin();
        let result = self.inner.seek(from);
        self.watch.end(started);
        result
    }
}

/// The sound of a song: a file on disk, or bytes still coming in.
pub(crate) enum Audio {
    File(File),
    Network(Download),
}

impl Audio {
    fn byte_len(&self) -> Option<u64> {
        match self {
            Self::File(file) => file.metadata().ok().map(|meta| meta.len()),
            Self::Network(download) => download.total(),
        }
    }
}

impl Read for Audio {
    fn read(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
        match self {
            Self::File(file) => file.read(buf),
            Self::Network(download) => download.read(buf),
        }
    }
}

impl Seek for Audio {
    fn seek(&mut self, from: SeekFrom) -> std::io::Result<u64> {
        match self {
            Self::File(file) => file.seek(from),
            Self::Network(download) => download.seek(from),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Mode {
    Idle,
    Local,
    Remote,
}

struct Radio {
    name: String,
    feed: Feed,
}

struct Remote {
    source: Arc<dyn Source>,
    started: bool,
    started_at: Instant,
    pos: Duration,
    at: Instant,
    running: bool,
    duration: Duration,
    fails: u8,
}

impl Remote {
    fn position_at(&self, now: Instant) -> Duration {
        let mut pos = self.pos;
        if self.running {
            pos += now.saturating_duration_since(self.at);
        }
        if self.duration > Duration::ZERO {
            pos.min(self.duration)
        } else {
            pos
        }
    }
}

pub(crate) struct Engine {
    shared: Arc<RwLock<Snapshot>>,
    sources: Sources,
    cache: Cache,
    quality: String,
    normalize: bool,
    queue: Queue,
    queue_arc: Arc<Vec<Track>>,
    order_arc: Arc<Vec<usize>>,
    tx: Sender<Command>,
    sink: Option<rodio::MixerDeviceSink>,
    out: Option<Arc<rodio::Player>>,
    watch: Option<Arc<WatchState>>,
    mode: Mode,
    gen: u64,
    playing: bool,
    loading: bool,
    error: String,
    volume: f32,
    gain: f32,
    fade: Fader,
    /// A pause faded out: stop the output once the fade ends.
    fade_stops: bool,
    /// A seek is on its way: position is where it goes.
    seeking: bool,
    seek_to: Duration,
    seek_gen: u64,
    stream: Option<Stream>,
    pending: Duration,
    lyrics: Option<Arc<Vec<Line>>>,
    lyrics_loaded: bool,
    recorded: String,
    radio: Option<Radio>,
    radio_gen: u64,
    feeding: bool,
    awaiting: bool,
    remote: Option<Remote>,
    remote_tx: Sender<Box<dyn FnOnce() + Send>>,
    remote_polling: bool,
    remote_last_poll: Instant,
    ahead: Option<Arc<Ahead>>,
    failures: Arc<Mutex<Vec<PlaybackFailure>>>,
    /// The spectrum of what plays, shared with the player the views read.
    spectrum: Arc<Mutex<Option<Arc<Spectrum>>>>,
    /// Where the bytes of what plays have got to, if they come in over the
    /// network.
    download: Option<DownloadStatus>,
}

impl Engine {
    pub(crate) fn new(
        shared: Arc<RwLock<Snapshot>>,
        sources: Sources,
        cache: Cache,
        tx: Sender<Command>,
        failures: Arc<Mutex<Vec<PlaybackFailure>>>,
        spectrum: Arc<Mutex<Option<Arc<Spectrum>>>>,
    ) -> Self {
        // Remote commands run one after another, off the engine's thread, for
        // a pause and a play not to pass each other on the way to a plugin.
        let (remote_tx, remote_rx) = mpsc::channel::<Box<dyn FnOnce() + Send>>();
        std::thread::Builder::new()
            .name("jiyin-remote".into())
            .spawn(move || {
                while let Ok(job) = remote_rx.recv() {
                    job();
                }
            })
            .ok();
        Self {
            shared,
            sources,
            cache,
            quality: "high".into(),
            normalize: true,
            queue: Queue::default(),
            queue_arc: Arc::new(Vec::new()),
            order_arc: Arc::new(Vec::new()),
            tx,
            sink: None,
            out: None,
            watch: None,
            mode: Mode::Idle,
            gen: 0,
            playing: false,
            loading: false,
            error: String::new(),
            volume: 0.8,
            gain: 1.0,
            fade: Fader::default(),
            fade_stops: false,
            seeking: false,
            seek_to: Duration::ZERO,
            seek_gen: 0,
            stream: None,
            pending: Duration::ZERO,
            lyrics: None,
            lyrics_loaded: false,
            recorded: String::new(),
            radio: None,
            radio_gen: 0,
            feeding: false,
            awaiting: false,
            remote: None,
            remote_tx,
            remote_polling: false,
            remote_last_poll: Instant::now(),
            ahead: None,
            failures,
            spectrum,
            download: None,
        }
    }

    /// Keeps a sign-in or setting the listener was asked of while playing, for
    /// the app to hear of on its next look, as `Failed` in MyGo's player does.
    fn report_failure(&self, source: &str, kind: SourceErrorKind, reason: impl Into<String>) {
        if let Ok(mut failures) = self.failures.lock() {
            failures.push(PlaybackFailure {
                source: source.to_string(),
                kind,
                reason: reason.into(),
            });
        }
    }

    pub(crate) fn run(mut self, rx: Receiver<Command>) {
        self.sync();
        loop {
            let wait = if self.fade.fading() {
                Duration::from_millis(8)
            } else {
                Duration::from_millis(100)
            };
            match rx.recv_timeout(wait) {
                Ok(command) => self.handle(command),
                Err(mpsc::RecvTimeoutError::Timeout) => {}
                Err(mpsc::RecvTimeoutError::Disconnected) => break,
            }
            self.tick();
        }
        self.stop_audio();
    }

    fn handle(&mut self, command: Command) {
        match command {
            Command::Play {
                tracks,
                start,
                dir,
                shuffled,
            } => {
                self.end_radio_now();
                if shuffled {
                    self.queue.set_shuffle(true);
                }
                if !self.queue.replace(tracks, start) {
                    return;
                }
                self.refresh_order();
                let position = self.queue.at().max(0) as usize;
                self.load(position, true, Duration::ZERO, 0, dir);
            }
            Command::PlayRadio { name, tracks, feed } => {
                let shuffle = self.queue.shuffle();
                self.queue.set_shuffle(false);
                self.end_radio_now();
                if !self.queue.replace(tracks, Some(0)) {
                    return;
                }
                self.refresh_order();
                self.queue.set_shuffle(shuffle);
                let position = self.queue.at().max(0) as usize;
                self.load(position, true, Duration::ZERO, 0, 1);
                self.radio = Some(Radio { name, feed });
                self.refill();
                self.sync();
            }
            Command::AttachRadio { name, feed } => {
                self.end_radio_now();
                self.radio = Some(Radio { name, feed });
                self.refill();
                self.sync();
            }
            Command::EndRadio => {
                let awaiting = self.awaiting;
                self.end_radio_now();
                self.queue.truncate_after_current();
                self.refresh_order();
                if awaiting {
                    self.playing = false;
                }
                self.sync();
            }
            Command::Restore(session) => {
                if !self.queue.restore(&session) {
                    return;
                }
                self.refresh_order();
                if !session.radio.is_empty() {
                    // A restored radio is attached by the app, which has the feed.
                }
                let position = self.queue.at().max(0) as usize;
                let from = Duration::from_millis(session.position.max(0) as u64);
                self.load(position, false, from, 0, 0);
            }
            Command::PlayNext(tracks) => self.insert_queue(tracks, true),
            Command::Enqueue(tracks) => self.insert_queue(tracks, false),
            Command::Next => self.next(),
            Command::Prev => self.prev(),
            Command::Jump(index) => {
                if let Some(position) = self.queue.position_of(index) {
                    self.load(position, true, Duration::ZERO, 0, 0);
                }
            }
            Command::Remove(places) => {
                self.queue.remove(&places);
                self.refresh_order();
                self.refill();
                if self.out.is_some() {
                    self.get_ahead();
                }
                self.sync();
            }
            Command::ClearUpcoming => {
                self.queue.clear_upcoming();
                self.refresh_order();
                self.refill();
                if self.out.is_some() {
                    self.get_ahead();
                }
                self.sync();
            }
            Command::Toggle => self.toggle(),
            Command::Seek(position) => self.seek(position),
            Command::SeekLanded { gen } => self.seek_landed(gen),
            Command::Wake => {}
            Command::SetVolume(volume) => self.set_volume(volume),
            Command::SetQuality(quality) => self.quality = quality,
            Command::SetNormalize(on) => {
                self.normalize = on;
                self.apply_gain();
            }
            Command::ToggleShuffle => {
                self.queue.set_shuffle(!self.queue.shuffle());
                self.refresh_order();
                self.sync();
            }
            Command::CycleRepeat => {
                self.queue.cycle_repeat();
                self.sync();
            }
            Command::Loaded {
                gen,
                result,
                skipped,
                dir,
            } => self.loaded(gen, result, skipped, dir),
            Command::Lyrics { gen, lines } => {
                if gen == self.gen {
                    self.lyrics = Some(Arc::new(lines));
                    self.lyrics_loaded = true;
                    self.sync();
                }
            }
            Command::Feed { gen, tracks } => self.fed(gen, tracks),
            Command::RemotePlayed { gen, position } => {
                if gen != self.gen {
                    return;
                }
                self.loading = false;
                if let Some(remote) = &mut self.remote {
                    remote.started = true;
                    remote.started_at = Instant::now();
                    remote.running = self.playing;
                    remote.pos = position;
                    remote.at = Instant::now();
                    remote.fails = 0;
                }
                self.pending = Duration::ZERO;
                if self.playing {
                    self.record();
                } else {
                    // Paused while it was on its way: play, then pause it.
                    self.playing = true;
                    self.remote_toggle();
                }
                self.sync();
            }
            Command::RemoteFailed { gen, problem } => {
                if gen != self.gen {
                    return;
                }
                self.remote_polling = false;
                let RemoteProblem {
                    message,
                    source,
                    failure,
                } = problem;
                self.error = message;
                if let Some((kind, reason)) = failure {
                    self.playing = false;
                    if let Some(remote) = &mut self.remote {
                        remote.running = false;
                    }
                    self.report_failure(&source, kind, reason);
                }
                self.sync();
            }
            Command::RemoteState { gen, result } => self.remote_state(gen, result),
        }
    }

    fn loaded(
        &mut self,
        gen: u64,
        result: Result<Loaded, SourceError>,
        skipped: usize,
        dir: i32,
    ) {
        if gen != self.gen {
            return;
        }
        self.loading = false;
        match result {
            Err(error) => {
                let fatal = matches!(
                    error.kind(),
                    SourceErrorKind::SignIn | SourceErrorKind::Setup
                );
                if fatal {
                    self.playing = false;
                    self.error = error_text(&error);
                    let source = self
                        .queue
                        .current()
                        .and_then(|track| track.source.clone())
                        .unwrap_or_default();
                    self.report_failure(&source, error.kind(), error.reason_text());
                    self.sync();
                } else {
                    self.failed(error_text(&error), skipped, dir);
                }
            }
            Ok(loaded) => {
                if self.out.is_none() && !self.open_sink() {
                    return;
                }
                self.gain = norm_gain(&loaded.stream);
                self.stream = Some(loaded.stream);
                self.watch = Some(loaded.watch);
                self.download = loaded.download.clone();
                if let Ok(mut active) = self.spectrum.lock() {
                    *active = Some(loaded.spectrum.clone());
                }
                self.mode = Mode::Local;
                // From its middle, as a session picked up again, it fades in.
                let from_middle = self.pending > Duration::ZERO;
                self.fade.attach(if from_middle { 0.0 } else { 1.0 });
                self.fade_stops = false;
                if let Some(out) = &self.out {
                    out.append(loaded.decoder);
                }
                self.apply_gain();
                if from_middle {
                    let pending = std::mem::take(&mut self.pending);
                    if let Some(out) = &self.out {
                        let _ = out.try_seek(pending);
                    }
                }
                if self.playing {
                    if let Some(out) = &self.out {
                        out.play();
                    }
                    self.fade.fade(1.0, FADE_IN);
                    self.record();
                } else if let Some(out) = &self.out {
                    out.pause();
                }
                self.sync();
                self.get_ahead();
            }
        }
    }

    fn open_sink(&mut self) -> bool {
        match rodio::DeviceSinkBuilder::open_default_sink() {
            Ok(sink) => {
                self.out = Some(Arc::new(rodio::Player::connect_new(sink.mixer())));
                self.sink = Some(sink);
                true
            }
            Err(error) => {
                self.error = format!("audio output: {error}");
                self.playing = false;
                self.loading = false;
                self.sync();
                false
            }
        }
    }

    fn stop_audio(&mut self) {
        if let Some(out) = self.out.take() {
            out.stop();
        }
        if let Ok(mut active) = self.spectrum.lock() {
            *active = None;
        }
        self.download = None;
        self.watch = None;
        self.mode = Mode::Idle;
        self.fade.attach(1.0);
        self.fade_stops = false;
        self.seeking = false;
        self.seek_gen += 1;
    }

    fn source_of(&self, track: &Track) -> Option<Arc<dyn Source>> {
        let id = track.source.as_deref()?;
        (self.sources)(id)
    }

    /// The track that plays when the current one ends, if one does by itself:
    /// not a radio's next, which its feed may not have given yet.
    fn up_next(&self) -> Option<Track> {
        let at = self.queue.at();
        let len = self.queue.order().len();
        if at < 0 || at as usize >= len || self.queue.repeat() == Repeat::One {
            return None;
        }
        let mut next = at as usize + 1;
        if next >= len {
            if self.queue.repeat() != Repeat::All || self.radio.is_some() {
                return None;
            }
            next = 0;
        }
        if next == at as usize {
            return None;
        }
        let index = *self.queue.order().get(next)?;
        self.queue.tracks().get(index).cloned()
    }

    /// Asks for the next track's audio once the current one plays, unless it's
    /// kept already or its source plays it elsewhere. What was asked for
    /// before that isn't next any more is let go.
    fn get_ahead(&mut self) {
        let quality = self.quality.clone();
        let Some(track) = self.up_next() else {
            self.drop_ahead();
            return;
        };
        if let Some(ahead) = &self.ahead {
            if ahead.is(&track, &quality) {
                return;
            }
            self.drop_ahead();
        }
        let Some(source) = self.source_of(&track) else {
            return;
        };
        if source.info().playback == Playback::Remote {
            return;
        }
        let source_id = track.source.clone().unwrap_or_default();
        if self.cache.has(&source_id, &track.id, &quality) {
            return;
        }
        self.ahead = Some(Ahead::start(
            source,
            self.cache.clone(),
            &track,
            &quality,
        ));
    }

    /// What was asked for ahead of `track` at `quality`, if it was.
    fn take_ahead(&mut self, track: &Track, quality: &str) -> Option<Arc<Ahead>> {
        let ahead = self.ahead.as_ref()?;
        if !ahead.is(track, quality) {
            return None;
        }
        self.ahead.take()
    }

    /// Lets go of what was asked for ahead, stopping it if it's still coming
    /// in. What has all come in stays in the cache.
    fn drop_ahead(&mut self) {
        self.ahead = None;
    }

    /// Loads the track at `position` in the play order, to play or not, from
    /// `from`, skipping what can't play the way `dir` goes.
    fn load(&mut self, position: usize, play: bool, from: Duration, skipped: usize, dir: i32) {
        let Some(index) = self.queue.order().get(position).copied() else {
            return;
        };
        let Some(track) = self.queue.tracks().get(index).cloned() else {
            return;
        };
        self.stop_audio();
        self.gen += 1;
        let gen = self.gen;
        self.queue.set_at(position as i32);
        self.loading = true;
        self.playing = play;
        self.error.clear();
        self.pending = from;
        self.lyrics = None;
        self.lyrics_loaded = false;
        self.stream = None;
        self.recorded.clear();
        self.refresh_order();
        self.sync();

        let Some(source) = self.source_of(&track) else {
            self.failed("The plugin of this song is gone".into(), skipped, dir);
            return;
        };
        self.load_lyrics(gen, source.clone(), track.id.clone());
        self.refill();
        if source.info().playback == Playback::Remote {
            self.load_remote(gen, source, play, from);
            return;
        }
        let quality = self.quality.clone();
        let pre = self.take_ahead(&track, &quality);
        let cache = self.cache.clone();
        let tx = self.tx.clone();
        std::thread::Builder::new()
            .name("jiyin-load".into())
            .spawn(move || {
                let result = open_audio(source.as_ref(), &track, &quality, &cache, pre, tx.clone());
                let _ = tx.send(Command::Loaded {
                    gen,
                    result,
                    skipped,
                    dir,
                });
            })
            .ok();
    }

    fn failed(&mut self, message: String, skipped: usize, dir: i32) {
        self.loading = false;
        self.error = message;
        let len = self.queue.order().len();
        if dir != 0 && skipped + 1 < len {
            let at = self.queue.at();
            let len = len as i32;
            let next = ((at + dir) % len + len) % len;
            let playing = self.playing;
            self.load(next as usize, playing, Duration::ZERO, skipped + 1, dir);
            return;
        }
        self.playing = false;
        self.sync();
    }

    fn load_lyrics(&self, gen: u64, source: Arc<dyn Source>, id: String) {
        let tx = self.tx.clone();
        std::thread::Builder::new()
            .name("jiyin-lyrics".into())
            .spawn(move || {
                let lines = if source.can("lyrics") {
                    source
                        .lyrics(&id)
                        .map(|lyrics| from_source(Some(&lyrics)))
                        .unwrap_or_default()
                } else {
                    Vec::new()
                };
                let _ = tx.send(Command::Lyrics { gen, lines });
            })
            .ok();
    }

    fn load_remote(&mut self, gen: u64, source: Arc<dyn Source>, play: bool, from: Duration) {
        self.mode = Mode::Remote;
        self.remote = Some(Remote {
            source: source.clone(),
            started: false,
            started_at: Instant::now(),
            pos: from,
            at: Instant::now(),
            running: false,
            duration: Duration::ZERO,
            fails: 0,
        });
        self.loading = false;
        self.sync();
        if !play {
            return;
        }
        let source_id = source.info().id;
        let (ids, start) = self.remote_queue(&source_id);
        let position = from;
        let milliseconds = from.as_millis() as i64;
        let tx = self.tx.clone();
        let _ = self.remote_tx.send(Box::new(move || {
            match source.remote_play(&ids, start, milliseconds) {
                Ok(()) => {
                    let _ = tx.send(Command::RemotePlayed { gen, position });
                }
                Err(error) => {
                    let failure = matches!(
                        error.kind(),
                        SourceErrorKind::SignIn | SourceErrorKind::Setup
                    )
                    .then(|| (error.kind(), error.reason_text().to_string()));
                    let _ = tx.send(Command::RemoteFailed {
                        gen,
                        problem: RemoteProblem {
                            message: error_text(&error),
                            source: source_id,
                            failure,
                        },
                    });
                }
            }
        }));
    }

    /// The IDs of the queue's tracks of `source`, in play order, and where
    /// the current one is among them.
    fn remote_queue(&self, source: &str) -> (Vec<String>, i64) {
        let mut ids = Vec::new();
        let mut start = 0;
        for (position, &index) in self.queue.order().iter().enumerate() {
            if position as i32 == self.queue.at() {
                start = ids.len() as i64;
            }
            let track = &self.queue.tracks()[index];
            if track.source.as_deref() == Some(source) {
                ids.push(track.id.clone());
            }
        }
        (ids, start)
    }

    fn remote_command(
        &self,
        source: Arc<dyn Source>,
        command: impl FnOnce(&dyn Source) -> SourceResult<()> + Send + 'static,
    ) {
        let gen = self.gen;
        let source_id = source.info().id;
        let tx = self.tx.clone();
        let _ = self.remote_tx.send(Box::new(move || {
            if let Err(error) = command(source.as_ref()) {
                let failure = matches!(
                    error.kind(),
                    SourceErrorKind::SignIn | SourceErrorKind::Setup
                )
                .then(|| (error.kind(), error.reason_text().to_string()));
                let _ = tx.send(Command::RemoteFailed {
                    gen,
                    problem: RemoteProblem {
                        message: error_text(&error),
                        source: source_id,
                        failure,
                    },
                });
            }
        }));
    }

    /// Puts `tracks` next or last in the queue, or plays them when there is
    /// nothing queued yet, as `PlayNext` and `Enqueue` do in MyGo's player.
    fn insert_queue(&mut self, tracks: Vec<Track>, next: bool) {
        if tracks.is_empty() {
            return;
        }
        let idle = self.queue.at() < 0 || self.queue.is_empty();
        if idle {
            self.end_radio_now();
            if !self.queue.replace(tracks, Some(0)) {
                return;
            }
            self.refresh_order();
            self.load(0, true, Duration::ZERO, 0, 1);
            return;
        }
        if next {
            self.queue.play_next(tracks);
        } else {
            self.queue.enqueue(tracks);
        }
        self.refresh_order();
        self.refill();
        if self.out.is_some() {
            self.get_ahead();
        }
        self.sync();
    }

    fn next(&mut self) {
        if self.queue.is_empty() {
            return;
        }
        match self.queue.next_position() {
            Some(position) => self.load(position, self.playing, Duration::ZERO, 0, 1),
            None => {
                if self.radio.is_some() {
                    self.stop_for_feed();
                    self.await_feed();
                    return;
                }
                self.load(0, self.playing, Duration::ZERO, 0, 1);
            }
        }
    }

    fn prev(&mut self) {
        if self.queue.is_empty() {
            return;
        }
        if let Some(position) = self.queue.prev_position() {
            self.load(position, self.playing, Duration::ZERO, 0, -1);
        }
    }

    fn toggle(&mut self) {
        if self.mode == Mode::Remote
            && self
                .remote
                .as_ref()
                .map(|remote| remote.started)
                .unwrap_or(false)
        {
            self.remote_toggle();
            return;
        }
        if self.out.is_none() {
            if self.loading {
                self.playing = !self.playing;
                self.sync();
            } else if !self.queue.is_empty() {
                let position = self.queue.at().max(0) as usize;
                let from = self.pending;
                self.load(position, true, from, 0, 0);
            }
            return;
        }
        if self.playing {
            self.playing = false;
            self.fade.fade(0.0, FADE_OUT);
            self.fade_stops = true;
            self.sync();
            return;
        }
        self.playing = true;
        self.record();
        let paused = self.out.as_ref().map(|out| out.is_paused()).unwrap_or(false);
        if !self.seeking && paused {
            let position = self.position();
            let duration = self.duration();
            if duration > Duration::ZERO && position + Duration::from_secs(1) >= duration {
                if let Some(out) = &self.out {
                    let _ = out.try_seek(Duration::ZERO);
                }
            }
            if let Some(out) = &self.out {
                out.play();
            }
        }
        self.fade.fade(1.0, FADE_IN);
        self.fade_stops = false;
        self.sync();
    }

    fn remote_toggle(&mut self) {
        let Some(remote) = &mut self.remote else { return };
        let source = remote.source.clone();
        if self.playing {
            remote.pos = remote.position_at(Instant::now());
            remote.at = Instant::now();
            remote.running = false;
            self.playing = false;
            self.remote_command(source, |source| source.remote_pause());
        } else {
            remote.at = Instant::now();
            remote.running = true;
            self.playing = true;
            self.remote_command(source, |source| source.remote_resume());
            self.remote_last_poll = Instant::now() - Duration::from_secs(2);
        }
        self.sync();
    }

    fn seek(&mut self, position: Duration) {
        if self.mode == Mode::Remote
            && self
                .remote
                .as_ref()
                .map(|remote| remote.started)
                .unwrap_or(false)
        {
            let source = self.remote.as_ref().map(|remote| remote.source.clone());
            if let Some(remote) = &mut self.remote {
                remote.pos = position;
                remote.at = Instant::now();
            }
            if let Some(source) = source {
                let milliseconds = position.as_millis() as i64;
                self.remote_command(source, move |source| source.remote_seek(milliseconds));
            }
            self.sync();
            return;
        }
        let Some(out) = self.out.clone() else {
            self.pending = position;
            self.sync();
            return;
        };
        let was_seeking = self.seeking;
        self.seek_gen += 1;
        let gen = self.seek_gen;
        self.seeking = true;
        self.seek_to = position;
        // Paused, it jumps at once; playing, it pauses for the jump, so the
        // output fades over a few milliseconds rather than clicking.
        let gap = if out.is_paused() && !was_seeking {
            Duration::ZERO
        } else {
            out.pause();
            SEEK_GAP
        };
        let tx = self.tx.clone();
        std::thread::Builder::new()
            .name("jiyin-seek".into())
            .spawn(move || {
                if !gap.is_zero() {
                    std::thread::sleep(gap);
                }
                let _ = out.try_seek(position);
                let _ = tx.send(Command::SeekLanded { gen });
            })
            .ok();
        self.sync();
    }

    fn seek_landed(&mut self, gen: u64) {
        if gen != self.seek_gen {
            return;
        }
        self.seeking = false;
        if let Some(out) = &self.out {
            if self.playing || !self.fade.silent() {
                out.play();
            }
        }
        self.sync();
    }

    fn set_volume(&mut self, volume: f32) {
        self.volume = volume.clamp(0.0, 1.0);
        self.apply_gain();
        if self.mode == Mode::Remote && self.remote.as_ref().map(|r| r.started).unwrap_or(false) {
            if let Some(remote) = &self.remote {
                let source = remote.source.clone();
                let percent = (self.volume * 100.0).round() as i64;
                self.remote_command(source, move |source| source.remote_volume(percent));
            }
        }
        self.sync();
    }

    fn apply_gain(&mut self) {
        let mut gain = self.volume * self.volume;
        if self.normalize {
            gain *= self.gain;
        }
        self.fade.set_gain(gain);
        self.apply_volume();
    }

    fn apply_volume(&self) {
        if let Some(out) = &self.out {
            out.set_volume(self.fade.volume());
        }
    }

    fn ended(&mut self) {
        if self.queue.repeat() == Repeat::One {
            if let Some(out) = &self.out {
                let _ = out.try_seek(Duration::ZERO);
                out.play();
            }
            return;
        }
        if self.queue.next_position().is_none() {
            if self.radio.is_some() {
                self.await_feed();
                return;
            }
            if self.queue.repeat() == Repeat::Off {
                self.playing = false;
                self.sync();
                return;
            }
        }
        self.next();
    }

    fn remote_ended(&mut self) {
        match self.queue.repeat() {
            Repeat::One => {
                let position = self.queue.at().max(0) as usize;
                self.load(position, true, Duration::ZERO, 0, 0);
            }
            _ => {
                if let Some(position) = self.queue.next_position() {
                    self.load(position, true, Duration::ZERO, 0, 1);
                } else if self.radio.is_some() {
                    self.stop_for_feed();
                    self.await_feed();
                } else if self.queue.repeat() == Repeat::All {
                    self.load(0, true, Duration::ZERO, 0, 1);
                } else {
                    self.playing = false;
                    if let Some(remote) = &mut self.remote {
                        remote.running = false;
                    }
                    self.sync();
                }
            }
        }
    }

    fn stop_for_feed(&mut self) {
        let playing = self.playing;
        if let Some(remote) = &self.remote {
            if remote.started && playing {
                let source = remote.source.clone();
                self.remote_command(source, |source| source.remote_pause());
            }
        }
        self.stop_audio();
        self.remote = None;
    }

    fn tick(&mut self) {
        self.apply_volume();
        if self.fade_stops && self.fade.silent() {
            self.fade_stops = false;
            if !self.playing {
                if let Some(out) = &self.out {
                    out.pause();
                }
            }
        }
        match self.mode {
            Mode::Local => {
                if self.playing && !self.loading {
                    if let Some(out) = &self.out {
                        if out.empty() {
                            self.ended();
                        }
                    }
                }
            }
            Mode::Remote => {
                let started = self.remote.as_ref().map(|r| r.started).unwrap_or(false);
                if started
                    && self.playing
                    && !self.remote_polling
                    && self.remote_last_poll.elapsed() >= Duration::from_secs(1)
                {
                    self.poll_remote();
                }
            }
            Mode::Idle => {}
        }
        self.sync();
    }

    fn poll_remote(&mut self) {
        let Some(remote) = &self.remote else { return };
        if !remote.started {
            return;
        }
        self.remote_polling = true;
        self.remote_last_poll = Instant::now();
        let source = remote.source.clone();
        let source_id = source.info().id;
        let gen = self.gen;
        let tx = self.tx.clone();
        std::thread::Builder::new()
            .name("jiyin-remote-poll".into())
            .spawn(move || {
                let result = source.remote_state().map(Some).map_err(|error| {
                    let failure = matches!(
                        error.kind(),
                        SourceErrorKind::SignIn | SourceErrorKind::Setup
                    )
                    .then(|| (error.kind(), error.reason_text().to_string()));
                    RemoteProblem {
                        message: error_text(&error),
                        source: source_id,
                        failure,
                    }
                });
                let _ = tx.send(Command::RemoteState { gen, result });
            })
            .ok();
    }

    fn remote_state(
        &mut self,
        gen: u64,
        result: Result<Option<RemoteState>, RemoteProblem>,
    ) {
        self.remote_polling = false;
        if gen != self.gen || !self.playing {
            return;
        }
        let started = self.remote.as_ref().map(|r| r.started).unwrap_or(false);
        if !started {
            return;
        }
        match result {
            Err(RemoteProblem {
                message,
                source,
                failure,
            }) => {
                if let Some(remote) = &mut self.remote {
                    remote.fails += 1;
                }
                let fails = self.remote.as_ref().map(|r| r.fails).unwrap_or(0);
                let fatal = failure.is_some();
                if fatal || fails >= 3 {
                    self.playing = false;
                    if let Some(remote) = &mut self.remote {
                        let pos = remote.position_at(Instant::now());
                        remote.pos = pos;
                        remote.at = Instant::now();
                        remote.running = false;
                    }
                    self.error = message;
                    if let Some((kind, reason)) = failure {
                        self.report_failure(&source, kind, reason);
                    }
                }
                self.sync();
            }
            Ok(None) => {
                // A source may still speak of what it played before, having
                // just been told to play something else.
                let settling = self
                    .remote
                    .as_ref()
                    .map(|remote| remote.started_at.elapsed() < Duration::from_secs(3))
                    .unwrap_or(false);
                if settling {
                    self.sync();
                } else {
                    self.remote_ended();
                }
            }
            Ok(Some(state)) => self.remote_goes(state),
        }
    }

    fn remote_goes(&mut self, state: RemoteState) {
        let settling = self
            .remote
            .as_ref()
            .map(|remote| remote.started_at.elapsed() < Duration::from_secs(3))
            .unwrap_or(false);
        if let Some(remote) = &mut self.remote {
            remote.fails = 0;
        }
        let current = self.queue.current().cloned();
        if let (Some(track_id), Some(track)) = (state.track_id.clone(), current) {
            if track_id != track.id {
                if settling {
                    return;
                }
                let position = self.queue.tracks().iter().position(|candidate| {
                    candidate.id == track_id
                        && candidate.source.as_deref() == track.source.as_deref()
                });
                if let Some(position) = position.and_then(|index| self.queue.position_of(index)) {
                    self.follow(position, &state);
                    return;
                }
                self.playing = false;
                self.error = "Playing something else elsewhere".into();
                self.sync();
                return;
            }
        }
        if state.playing {
            let position = Duration::from_millis(state.position.max(0) as u64);
            if let Some(remote) = &mut self.remote {
                remote.pos = position;
                remote.at = Instant::now();
                remote.running = true;
                if state.duration > 0 {
                    remote.duration = Duration::from_millis(state.duration as u64);
                }
            }
            self.sync();
            return;
        }
        let position = Duration::from_millis(state.position.max(0) as u64);
        let end = self.duration();
        if end > Duration::ZERO && position + Duration::from_millis(2500) >= end {
            self.remote_ended();
            return;
        }
        if let Some(remote) = &mut self.remote {
            remote.pos = position;
            remote.at = Instant::now();
            remote.running = false;
        }
        self.playing = false;
        self.sync();
    }

    /// Makes the current track the one the source plays itself.
    fn follow(&mut self, position: usize, state: &RemoteState) {
        self.gen += 1;
        let gen = self.gen;
        self.queue.set_at(position as i32);
        self.refresh_order();
        self.lyrics = None;
        self.lyrics_loaded = false;
        self.recorded.clear();
        if let Some(remote) = &mut self.remote {
            remote.pos = Duration::from_millis(state.position.max(0) as u64);
            remote.at = Instant::now();
            remote.running = state.playing;
            remote.fails = 0;
            if state.duration > 0 {
                remote.duration = Duration::from_millis(state.duration as u64);
            }
        }
        self.playing = state.playing;
        if let Some(track) = self.queue.current().cloned() {
            if let Some(source) = self.source_of(&track) {
                self.load_lyrics(gen, source, track.id.clone());
            }
        }
        self.record();
        self.sync();
    }

    fn record(&mut self) {
        if !self.playing {
            return;
        }
        let Some(track) = self.queue.current().cloned() else {
            return;
        };
        let key = format!(
            "{}\u{0}{}",
            track.source.clone().unwrap_or_default(),
            track.id
        );
        if key == self.recorded {
            return;
        }
        self.recorded = key;
        if let Some(source) = self.source_of(&track) {
            std::thread::Builder::new()
                .name("jiyin-played".into())
                .spawn(move || source.played(track))
                .ok();
        }
    }

    fn refill(&mut self) {
        let Some(radio) = &self.radio else { return };
        if self.feeding {
            return;
        }
        let len = self.queue.order().len() as i32;
        if self.queue.at() < len - 2 {
            return;
        }
        self.feeding = true;
        let gen = self.radio_gen;
        let feed = radio.feed.clone();
        let tx = self.tx.clone();
        std::thread::Builder::new()
            .name("jiyin-radio".into())
            .spawn(move || {
                feed(Box::new(move |tracks| {
                    let _ = tx.send(Command::Feed { gen, tracks });
                }));
            })
            .ok();
    }

    fn await_feed(&mut self) {
        self.awaiting = true;
        self.refill();
        if !self.feeding && self.radio.is_none() {
            self.playing = false;
        }
        self.sync();
    }

    fn fed(&mut self, gen: u64, tracks: Vec<Track>) {
        if gen != self.radio_gen {
            return;
        }
        self.feeding = false;
        self.queue.append_unique(tracks);
        self.refresh_order();
        if !self.awaiting {
            self.sync();
            return;
        }
        if let Some(position) = self.queue.next_position() {
            self.awaiting = false;
            let from = Duration::ZERO;
            self.load(position, self.playing, from, 0, 1);
            return;
        }
        self.awaiting = false;
        self.playing = false;
        self.error = "The station has nothing more right now".into();
        self.sync();
    }

    fn end_radio_now(&mut self) {
        self.radio_gen += 1;
        self.radio = None;
        self.feeding = false;
        self.awaiting = false;
    }

    fn refresh_order(&mut self) {
        self.queue_arc = Arc::new(self.queue.tracks().to_vec());
        self.order_arc = Arc::new(self.queue.order().to_vec());
    }

    fn position(&self) -> Duration {
        match self.mode {
            Mode::Remote => match &self.remote {
                Some(remote) if remote.started => remote.position_at(Instant::now()),
                _ => self.pending,
            },
            Mode::Local if self.seeking => self.seek_to,
            Mode::Local => self
                .out
                .as_ref()
                .map(|out| out.get_pos())
                .unwrap_or(self.pending),
            Mode::Idle => self.pending,
        }
    }

    fn duration(&self) -> Duration {
        if let Some(remote) = &self.remote {
            if remote.duration > Duration::ZERO {
                return remote.duration;
            }
        }
        self.queue
            .current()
            .map(|track| track.length())
            .unwrap_or_default()
    }

    fn sync(&mut self) {
        let position = self.position();
        let duration = self.duration();
        let mut snapshot = self.shared.write().unwrap();
        snapshot.track = self.queue.current().cloned();
        snapshot.queue = self.queue_arc.clone();
        snapshot.order = self.order_arc.clone();
        snapshot.at = self.queue.at();
        snapshot.playing = self.playing;
        snapshot.loading = self.loading
            || self.awaiting
            || self.watch.as_ref().is_some_and(|watch| watch.starved());
        snapshot.ready = self.mode == Mode::Local && self.out.is_some()
            || self.remote.as_ref().map(|r| r.started).unwrap_or(false);
        snapshot.position = position;
        snapshot.duration = duration;
        snapshot.volume = self.volume;
        snapshot.shuffle = self.queue.shuffle();
        snapshot.repeat = self.queue.repeat();
        snapshot.error = self.error.clone();
        snapshot.downloaded = self
            .download
            .as_ref()
            .and_then(|download| download.progress())
            .unwrap_or(1.0);
        snapshot.lyrics = self.lyrics.clone();
        snapshot.lyrics_loaded = self.lyrics_loaded;
        snapshot.radio = self.radio.as_ref().map(|r| r.name.clone()).unwrap_or_default();
        snapshot.stream = self.stream.clone();
    }
}

fn open_audio(
    source: &dyn Source,
    track: &Track,
    quality: &str,
    cache: &Cache,
    pre: Option<Arc<Ahead>>,
    tx: Sender<Command>,
) -> Result<Loaded, SourceError> {
    let prepared = match pre {
        Some(ahead) => match ahead.take() {
            Some(AheadAudio::File { stream, path }) => Some((
                Audio::File(
                    File::open(&path).map_err(|error| SourceError::message(error.to_string()))?,
                ),
                stream,
            )),
            Some(AheadAudio::Download { stream, download }) => {
                Some((Audio::Network(download), stream))
            }
            None => None,
        },
        None => None,
    };
    let (audio, stream) = match prepared {
        Some(prepared) => prepared,
        None => {
            let stream = source.stream(&track.id, quality)?;
            let audio = match file_path(&stream.url) {
                Some(path) => Audio::File(
                    File::open(&path).map_err(|error| SourceError::message(error.to_string()))?,
                ),
                None => {
                    let limit = cache.limit();
                    let kept = cache.path(
                        track.source.as_deref().unwrap_or(""),
                        &track.id,
                        quality,
                    );
                    let cached = if limit > 0 {
                        // Played now: the last to go.
                        if let Ok(handle) = std::fs::OpenOptions::new().write(true).open(&kept) {
                            let _ = handle.set_modified(std::time::SystemTime::now());
                        }
                        File::open(&kept).ok()
                    } else {
                        None
                    };
                    match cached {
                        Some(file) => Audio::File(file),
                        None => {
                            // A song more than a quarter of the cache would push out
                            // too many to keep; one the cache keeps none of streams
                            // from a file of its own, gone once let go.
                            let keep = limit > 0
                                && (stream.size <= 0 || stream.size as u64 <= limit / 4);
                            let download = if keep {
                                let part = Cache::part(&kept);
                                Download::start_cached(
                                    &stream.url,
                                    &stream.headers,
                                    part,
                                    kept,
                                    cache.clone(),
                                )
                            } else {
                                Download::start_uncached(
                                    &stream.url,
                                    &stream.headers,
                                    cache.scratch(),
                                )
                            };
                            Audio::Network(download.map_err(SourceError::message)?)
                        }
                    }
                }
            };
            (audio, stream)
        }
    };
    let byte_len = audio.byte_len();
    let download = match &audio {
        Audio::Network(download) => Some(download.status()),
        Audio::File(_) => None,
    };
    let watch = Arc::new(WatchState::new(tx));
    let watched = Watched {
        inner: audio,
        watch: watch.clone(),
    };
    let mut builder = rodio::Decoder::<Watched>::builder().with_data(watched);
    if let Some(byte_len) = byte_len {
        builder = builder.with_byte_len(byte_len);
    }
    builder = builder.with_seekable(true);
    let decoder = builder
        .build()
        .map_err(|error| SourceError::message(error.to_string()))?;
    let spectrum = Arc::new(Spectrum::new(decoder.sample_rate().get()));
    let channels = decoder.channels().get() as usize;
    let decoder = Metered::new(decoder, spectrum.clone(), channels);
    Ok(Loaded {
        decoder,
        spectrum,
        download,
        stream,
        watch,
    })
}

fn error_text(error: &SourceError) -> String {
    match error.kind() {
        SourceErrorKind::SignIn => "Sign in to play this song".into(),
        SourceErrorKind::Setup => {
            if error.reason_text().is_empty() {
                "The plugin needs setting up".into()
            } else {
                error.reason_text().to_string()
            }
        }
        SourceErrorKind::Unavailable => "This song isn't available".into(),
        SourceErrorKind::Unsupported => {
            if error.reason_text().is_empty() {
                "Not supported by this source".into()
            } else {
                error.reason_text().to_string()
            }
        }
        SourceErrorKind::Message => error.reason_text().to_string(),
    }
}

/// The gain that brings a track as loud as others, as its source measured it,
/// but never so loud that its peaks would clip.
fn norm_gain(stream: &Stream) -> f32 {
    if stream.gain == 0.0 && stream.peak == 0.0 {
        return 1.0;
    }
    let mut gain = 10f64.powf((stream.gain + 4.0) / 20.0);
    if stream.peak > 0.0 {
        gain = gain.min(1.0 / stream.peak);
    }
    gain as f32
}

#[cfg(test)]
mod tests {
    use super::*;

    // A call that waits past the threshold for bytes says it's buffering,
    // until the wait is over, as the stream of `starved.go` does.
    #[test]
    fn a_call_waiting_past_the_threshold_says_it_is_buffering() {
        let (tx, rx) = mpsc::channel();
        let watch = WatchState::new(tx);
        assert!(!watch.starved());
        let started = watch.begin();
        std::thread::sleep(Duration::from_millis(20));
        watch.end(started);
        assert!(!watch.starved());
        assert!(rx.try_recv().is_err());
        let started = watch.begin();
        std::thread::sleep(STARVED_AFTER + Duration::from_millis(60));
        assert!(watch.starved());
        watch.end(started);
        assert!(!watch.starved());
        assert!(matches!(rx.try_recv(), Ok(Command::Wake)));
    }

    fn stand_in_engine(dir: &std::path::Path) -> (Engine, Receiver<Command>, Arc<RwLock<Snapshot>>) {
        let shared = Arc::new(RwLock::new(Snapshot::default()));
        let (tx, rx) = mpsc::channel();
        let engine = Engine::new(
            shared.clone(),
            Arc::new(|_| None),
            Cache::new(dir),
            tx,
            Arc::new(Mutex::new(Vec::new())),
            Arc::new(Mutex::new(None)),
        );
        (engine, rx, shared)
    }

    // A seek shows where it goes until the jump lands, off the engine's
    // thread, and one overtaken by a later seek doesn't land it.
    #[test]
    fn a_seek_shows_where_it_goes_until_it_lands() {
        let dir = std::env::temp_dir().join(format!("jiyin-engine-test-{}", std::process::id()));
        let (mut engine, rx, _) = stand_in_engine(&dir);
        // A player with nothing appended, standing in for the output.
        engine.out = Some(Arc::new(rodio::Player::new().0));
        engine.mode = Mode::Local;
        engine.playing = true;
        engine.seek(Duration::from_secs(90));
        assert!(engine.seeking);
        assert_eq!(engine.position(), Duration::from_secs(90));
        let mut landed = None;
        for _ in 0..200 {
            if let Ok(Command::SeekLanded { gen }) = rx.recv_timeout(Duration::from_millis(10)) {
                landed = Some(gen);
                break;
            }
        }
        let gen = landed.expect("the seek didn't land");
        assert_eq!(gen, engine.seek_gen);
        engine.seek_landed(gen);
        assert!(!engine.seeking);
        engine.seek(Duration::from_secs(10));
        let old = engine.seek_gen;
        engine.seek(Duration::from_secs(20));
        engine.seek_landed(old);
        assert!(engine.seeking);
        assert_eq!(engine.position(), Duration::from_secs(20));
        let _ = std::fs::remove_dir_all(&dir);
    }

    fn track(id: &str) -> Track {
        Track {
            id: id.into(),
            source: Some("s".into()),
            ..Track::default()
        }
    }

    struct Asked {
        asked: Arc<Mutex<Vec<String>>>,
    }

    impl Source for Asked {
        fn info(&self) -> jiyin_core::Info {
            jiyin_core::Info {
                id: "s".into(),
                name: "s".into(),
                ..jiyin_core::Info::default()
            }
        }

        fn can(&self, _what: &str) -> bool {
            false
        }

        fn stream(&self, id: &str, _quality: &str) -> SourceResult<Stream> {
            self.asked.lock().unwrap().push(id.to_string());
            Err(SourceError::unavailable("no"))
        }
    }

    fn eventually(what: &str, mut cond: impl FnMut() -> bool) {
        let deadline = Instant::now() + Duration::from_secs(2);
        while !cond() {
            if Instant::now() > deadline {
                panic!("{what}");
            }
            std::thread::sleep(Duration::from_millis(5));
        }
    }

    // The next track is asked for ahead; the last has nothing after it, and
    // the first again only with the queue repeating.
    #[test]
    fn ahead_follows_what_is_next() {
        let dir = std::env::temp_dir().join(format!("jiyin-ahead-engine-{}", std::process::id()));
        let (mut engine, _rx, _) = stand_in_engine(&dir);
        let asked = Arc::new(Mutex::new(Vec::new()));
        let source: Arc<dyn Source> = Arc::new(Asked {
            asked: asked.clone(),
        });
        let lookup = source.clone();
        engine.sources = Arc::new(move |id| (id == "s").then(|| lookup.clone()));
        engine
            .queue
            .replace(vec![track("a"), track("b"), track("c")], Some(0));
        engine.refresh_order();
        engine.out = Some(Arc::new(rodio::Player::new().0));
        engine.get_ahead();
        eventually("the next track wasn't asked for", || {
            asked.lock().unwrap().iter().any(|id| id == "b")
        });
        assert!(engine.ahead.as_ref().unwrap().is(&track("b"), "high"));
        // The last track: nothing after it.
        engine.queue.set_at(2);
        engine.get_ahead();
        assert!(engine.ahead.is_none());
        // Repeating all: the first again.
        engine.queue.cycle_repeat();
        engine.get_ahead();
        eventually("the first wasn't asked for again", || {
            asked.lock().unwrap().iter().any(|id| id == "a")
        });
        assert!(engine.ahead.as_ref().unwrap().is(&track("a"), "high"));
        let asked = asked.lock().unwrap().clone();
        assert_eq!(asked.iter().filter(|id| *id == "b").count(), 1);
        assert_eq!(asked.iter().filter(|id| *id == "a").count(), 1);
        let _ = std::fs::remove_dir_all(&dir);
    }

    fn wav_bytes() -> Vec<u8> {
        let samples: Vec<i16> = vec![0; 800];
        let data_len = (samples.len() * 2) as u32;
        let mut bytes = Vec::new();
        bytes.extend_from_slice(b"RIFF");
        bytes.extend_from_slice(&(36 + data_len).to_le_bytes());
        bytes.extend_from_slice(b"WAVEfmt ");
        bytes.extend_from_slice(&16u32.to_le_bytes());
        bytes.extend_from_slice(&1u16.to_le_bytes());
        bytes.extend_from_slice(&1u16.to_le_bytes());
        bytes.extend_from_slice(&8000u32.to_le_bytes());
        bytes.extend_from_slice(&16000u32.to_le_bytes());
        bytes.extend_from_slice(&2u16.to_le_bytes());
        bytes.extend_from_slice(&16u16.to_le_bytes());
        bytes.extend_from_slice(b"data");
        bytes.extend_from_slice(&data_len.to_le_bytes());
        for sample in samples {
            bytes.extend_from_slice(&sample.to_le_bytes());
        }
        bytes
    }

    // What was asked for ahead is opened from there, its source not asked a
    // second time.
    #[test]
    fn a_track_asked_for_ahead_is_opened_from_it() {
        let dir = std::env::temp_dir().join(format!("jiyin-ahead-open-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let wav = dir.join("song.wav");
        std::fs::write(&wav, wav_bytes()).unwrap();
        let url = url::Url::from_file_path(&wav).unwrap().to_string();
        struct Counting {
            url: String,
            asked: Arc<Mutex<usize>>,
        }
        impl Source for Counting {
            fn info(&self) -> jiyin_core::Info {
                jiyin_core::Info {
                    id: "s".into(),
                    name: "s".into(),
                    ..jiyin_core::Info::default()
                }
            }
            fn can(&self, _what: &str) -> bool {
                false
            }
            fn stream(&self, _id: &str, _quality: &str) -> SourceResult<Stream> {
                *self.asked.lock().unwrap() += 1;
                Ok(Stream {
                    url: self.url.clone(),
                    kind: "wav".into(),
                    ..Stream::default()
                })
            }
        }
        let asked = Arc::new(Mutex::new(0usize));
        let source: Arc<dyn Source> = Arc::new(Counting {
            url: url.clone(),
            asked: asked.clone(),
        });
        let cache = Cache::new(&dir);
        let track = track("b");
        let ahead = Ahead::start(source.clone(), cache.clone(), &track, "high");
        let (tx, _rx) = mpsc::channel();
        let loaded = open_audio(
            source.as_ref(),
            &track,
            "high",
            &cache,
            Some(ahead),
            tx,
        )
        .expect("the song asked for ahead didn't open");
        assert_eq!(*asked.lock().unwrap(), 1);
        assert_eq!(loaded.stream.url, url);
        let _ = std::fs::remove_dir_all(&dir);
    }
}
