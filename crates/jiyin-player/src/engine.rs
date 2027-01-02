//! The playback engine: a thread of its own owns the audio output and the
//! queue, so the views never wait on a device or a download. It is a
//! translation of MyGo Music's `internal/player/player.go`, without the
//! crossfades, which come with the audio effects in M6.

use crate::ahead::{file_path, Ahead, AheadAudio};
use crate::download::{Cache, Download, DownloadStatus};
use crate::fade::{Fader, FADE_IN, FADE_OUT};
use crate::pool;
use crate::queue::{Queue, Repeat};
use crate::spectrum::{analyze_file, Estimate, Metered, Spectrum};
use crate::{Feed, PlaybackFailure, Snapshot, Sources};
use jiyin_core::{
    Playback, RemoteState, Source, SourceError, SourceErrorKind, SourceResult, Stream, Track,
};
use jiyin_lyrics::{from_source, Line};
use rodio::Source as _;
use std::collections::{HashMap, HashSet};
use std::fs::File;
use std::io::{self, Read, Seek, SeekFrom};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
#[cfg(test)]
use std::sync::atomic::AtomicUsize;
use std::sync::mpsc::{self, Receiver, Sender};
use std::sync::{Arc, Condvar, Mutex, RwLock};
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
    /// Whether the audio just after and just before what plays is fetched
    /// ahead of time; the next song is on by default.
    SetPreload {
        next: bool,
        prev: bool,
    },
    /// Whether a song that can't be played gives a ding and moves on.
    SetSkipUnplayable(bool),
    /// How a song hands over to the next: on or off, how many seconds the
    /// overlap lasts, and the shape of the volume curve.
    SetTransition {
        on: bool,
        seconds: f32,
        curve: String,
    },
    /// What hearing the next song's file said of its tempo and key.
    NextEstimate {
        key: String,
        result: Option<Estimate>,
    },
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
    /// Translation / pronunciation overlay for the track that produced them.
    /// Ignored when the listener has already moved to another song.
    EnrichedLyrics {
        track_id: String,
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

/// The shape of the volume handover across a smart transition.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Curve {
    /// Equal power: the sum of squares stays level, no dip in the middle.
    Smooth,
    /// Both move in a straight line.
    Linear,
    /// Each holds its side and the swap happens quickly in the middle.
    Quick,
}

impl Curve {
    fn from_name(name: &str) -> Self {
        match name {
            "linear" => Self::Linear,
            "quick" => Self::Quick,
            _ => Self::Smooth,
        }
    }

    /// How loud the song leaving and the song coming in are at `t` through
    /// the overlap, from 0 to 1.
    fn gains(self, t: f32) -> (f32, f32) {
        let t = t.clamp(0., 1.);
        match self {
            Self::Smooth => {
                let angle = t * std::f32::consts::FRAC_PI_2;
                (angle.cos(), angle.sin())
            }
            Self::Linear => (1. - t, t),
            Self::Quick => {
                let s = t * t * (3. - 2. * t);
                (1. - s, s)
            }
        }
    }
}

// Camelot wheel place of a key: its number 1 to 12, and true for minor.
fn camelot(root: u8, minor: bool) -> (u8, bool) {
    // Camelot: 1A Ab minor, 1B B major; 8A A minor, 8B C major; 9B G major.
    let major = [8, 3, 10, 5, 12, 7, 2, 9, 4, 11, 6, 1];
    let minor_wheel = [5, 12, 7, 2, 9, 4, 11, 6, 1, 8, 3, 10];
    let number = if minor {
        minor_wheel[root as usize % 12]
    } else {
        major[root as usize % 12]
    };
    (number, minor)
}

/// How far apart two keys are on the Camelot wheel: 0 the same, 1 relative
/// or a step round, 2 two steps, and so on.
fn key_distance(a: (u8, bool), b: (u8, bool)) -> u8 {
    let steps = |x: u8, y: u8| -> u8 {
        let d = x.abs_diff(y);
        d.min(12 - d)
    };
    if a.1 == b.1 {
        steps(a.0, b.0)
    } else {
        let d = steps(a.0, b.0);
        if d == 0 {
            1
        } else {
            d + 1
        }
    }
}

/// A song on its way in while the one playing fades out: both play together
/// for `dur`, then the incoming one becomes the output.
struct Xfade {
    incoming: Arc<rodio::Player>,
    spectrum: Arc<Spectrum>,
    stream: Stream,
    watch: Arc<WatchState>,
    download: Option<DownloadStatus>,
    gain: f32,
    /// The place in the play order the incoming song takes.
    next_position: usize,
    dur: Duration,
    curve: Curve,
    elapsed: Duration,
    last: Instant,
}

/// The latest seek handed to the single seek worker: a later request overwrites
/// an earlier one that has not landed yet, so the old target is never tried.
#[derive(Default)]
struct SeekSlot {
    pending: Option<(u64, Duration, Arc<rodio::Player>, Duration)>,
}

/// How many seek worker threads have been spawned, for the tests to check the
/// resident worker is started once only.
#[cfg(test)]
static SEEK_SPAWNED: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);

pub(crate) struct Engine {
    shared: Arc<RwLock<Arc<Snapshot>>>,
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
    /// The current generation, shared with ahead/download workers so a task
    /// started for a superseded track can notice it is stale and give up.
    generation: Arc<AtomicU64>,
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
    /// The latest seek for the resident seek worker, with its wait gap.
    seek: Arc<(Mutex<SeekSlot>, Condvar)>,
    /// Whether the resident seek worker has been spawned already.
    seek_started: bool,
    /// Tells the resident seek worker to stop: set when the engine goes away.
    seek_stop: Arc<AtomicBool>,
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
    /// The previous track fetched ahead into the song cache, so stepping back
    /// opens it from disk at once. Kept apart from `ahead`, which is consumed
    /// when the next track opens.
    prev_ahead: Option<Arc<Ahead>>,
    preload_next: bool,
    preload_prev: bool,
    /// When a song can't be fetched or is VIP-only, skip to the next one and
    /// count it so the app can give a short ding.
    skip_unplayable: bool,
    skips: Arc<Mutex<u64>>,
    /// Smart transition: overlap the next song in on a bar line, aligned in
    /// tempo and key, over `transition_len` seconds along `transition_curve`.
    smart_transition: bool,
    transition_len: Duration,
    transition_curve: Curve,
    xfade: Option<Xfade>,
    /// The spectrum of what plays, kept from open so its tempo and key can
    /// be read for the transition.
    current_spectrum: Option<Arc<Spectrum>>,
    /// What was heard of the next song's file, by source, id and quality.
    next_est: HashMap<String, Option<Estimate>>,
    est_pending: HashSet<String>,
    failures: Arc<Mutex<Vec<PlaybackFailure>>>,
    /// The spectrum of what plays, shared with the player the views read.
    spectrum: Arc<Mutex<Option<Arc<Spectrum>>>>,
    /// Observers notified on the engine thread when a transition-visible
    /// snapshot field changes.
    watchers: Arc<Mutex<Vec<crate::StateWatcher>>>,
    /// Where the bytes of what plays have got to, if they come in over the
    /// network.
    download: Option<DownloadStatus>,
    /// [cfg(test)] how many `sync()` calls took the unchanged early-return
    /// branch, so the unchanged-sync test can prove it actually hits it.
    #[cfg(test)]
    sync_unchanged: AtomicUsize,
}

impl Engine {
    pub(crate) fn new(
        shared: Arc<RwLock<Arc<Snapshot>>>,
        sources: Sources,
        cache: Cache,
        tx: Sender<Command>,
        failures: Arc<Mutex<Vec<PlaybackFailure>>>,
        skips: Arc<Mutex<u64>>,
        spectrum: Arc<Mutex<Option<Arc<Spectrum>>>>,
        watchers: Arc<Mutex<Vec<crate::StateWatcher>>>,
    ) -> Self {
        // Remote commands run one after another, off the engine's thread, for
        // a pause and a play not to pass each other on the way to a plugin.
        // This is a resident worker of its own, not a per-track pool job.
        let (remote_tx, remote_rx) = mpsc::channel::<Box<dyn FnOnce() + Send>>();
        std::thread::Builder::new()
            .name("jiyin-remote".into())
            .spawn(move || {
                while let Ok(job) = remote_rx.recv() {
                    job();
                }
            })
            .ok();
        let generation = Arc::new(AtomicU64::new(0));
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
            generation,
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
            seek: Arc::new((Mutex::new(SeekSlot::default()), Condvar::new())),
            seek_started: false,
            seek_stop: Arc::new(AtomicBool::new(false)),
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
            prev_ahead: None,
            preload_next: true,
            preload_prev: false,
            skip_unplayable: true,
            skips,
            smart_transition: false,
            transition_len: Duration::from_secs(4),
            transition_curve: Curve::Smooth,
            xfade: None,
            current_spectrum: None,
            next_est: HashMap::new(),
            est_pending: HashSet::new(),
            failures,
            spectrum,
            watchers,
            download: None,
            #[cfg(test)]
            sync_unchanged: AtomicUsize::new(0),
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
            let wait = if self.fade.fading() || self.xfade.is_some() {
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
                // Restored paused: keep the queue, cover and lyrics in memory
                // but leave the audio device, decoder and stream closed until
                // the listener presses play. An app opened on a paused song
                // then starts without the playback pipeline's memory.
                self.restore_paused(position, from);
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
            Command::SetPreload { next, prev } => {
                self.preload_next = next;
                self.preload_prev = prev;
                if !next {
                    self.cancel_xfade();
                    self.drop_ahead();
                }
                if !prev {
                    self.prev_ahead = None;
                }
                self.get_ahead();
            }
            Command::SetSkipUnplayable(on) => self.skip_unplayable = on,
            Command::SetTransition { on, seconds, curve } => {
                self.smart_transition = on;
                self.transition_len =
                    Duration::from_secs_f32(seconds.clamp(1.0, 15.0));
                self.transition_curve = Curve::from_name(&curve);
                if !on {
                    self.cancel_xfade();
                } else {
                    self.get_ahead();
                }
            }
            Command::NextEstimate { key, result } => {
                self.est_pending.remove(&key);
                // Bound the per-song estimate cache; when it fills, drop half so
                // a long library cannot accumulate one entry per song forever.
                const EST_CAP: usize = 256;
                if self.next_est.len() >= EST_CAP {
                    let keep: std::collections::HashSet<String> = self
                        .next_est
                        .keys()
                        .cloned()
                        .take(self.next_est.len() / 2)
                        .collect();
                    self.next_est.retain(|k, _| keep.contains(k));
                }
                self.next_est.insert(key, result);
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
            Command::EnrichedLyrics { track_id, lines } => {
                let current = self.queue.current().is_some_and(|t| t.id == track_id);
                if current && !lines.is_empty() {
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
                self.current_spectrum = Some(loaded.spectrum.clone());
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
                    // Count the play for the most-played cache: when its song
                    // cap is full, the least played one is pushed out.
                    if let Some(track) = self.queue.current() {
                        self.cache.played(
                            track.source.as_deref().unwrap_or(""),
                            &track.id,
                            &self.quality,
                        );
                    }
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
        self.cancel_xfade();
        if let Some(out) = self.out.take() {
            out.stop();
        }
        if let Ok(mut active) = self.spectrum.lock() {
            *active = None;
        }
        self.current_spectrum = None;
        self.download = None;
        self.watch = None;
        self.ahead = None;
        self.prev_ahead = None;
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
        self.up_next_at().map(|(_, track)| track)
    }

    /// The track that plays when the current one ends, and its place in the
    /// play order, if one does by itself: not a radio's next, which its feed
    /// may not have given yet.
    fn up_next_at(&self) -> Option<(usize, Track)> {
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
        let track = self.queue.tracks().get(index).cloned()?;
        Some((next, track))
    }

    /// Asks for the next track's audio once the current one plays, unless it's
    /// kept already or its source plays it elsewhere. What was asked for
    /// before that isn't next any more is let go.
    fn get_ahead(&mut self) {
        // Nothing is open yet (a session restored paused, or playback idle):
        // prefetching the next song would download or decode a track nobody is
        // about to play, and keep its buffer in memory. The prefetch starts
        // when a track is actually loaded, in `loaded`.
        if self.out.is_none() {
            self.drop_ahead();
            self.prev_ahead = None;
            return;
        }
        let quality = self.quality.clone();
        if self.preload_next {
            if let Some(track) = self.up_next() {
                let current = self.ahead.as_ref().is_some_and(|ahead| ahead.is(&track, &quality));
                if !current {
                    self.drop_ahead();
                    let source = self.source_of(&track);
                    if let Some(source) = source {
                        if source.info().playback != Playback::Remote {
                            let source_id = track.source.clone().unwrap_or_default();
                            if !self.cache.has(&source_id, &track.id, &quality) {
                            self.ahead = Some(Ahead::start(
                                source,
                                self.cache.clone(),
                                &track,
                                &quality,
                                self.gen,
                                Some(self.generation.clone()),
                            ));
                            }
                        }
                    }
                }
            } else {
                self.drop_ahead();
            }
        } else {
            self.drop_ahead();
        }
        if self.preload_prev {
            if let Some(track) = self.up_prev() {
                let current = self
                    .prev_ahead
                    .as_ref()
                    .is_some_and(|ahead| ahead.is(&track, &quality));
                if !current {
                    self.prev_ahead = None;
                    if let Some(source) = self.source_of(&track) {
                        let source_id = track.source.clone().unwrap_or_default();
                        if source.info().playback != Playback::Remote
                            && !self.cache.has(&source_id, &track.id, &quality)
                        {
                            self.prev_ahead = Some(Ahead::start(
                                source,
                                self.cache.clone(),
                                &track,
                                &quality,
                                self.gen,
                                Some(self.generation.clone()),
                            ));
                        }
                    }
                }
            } else {
                self.prev_ahead = None;
            }
        } else {
            self.prev_ahead = None;
        }
    }

    /// The track just before what plays in the play order, wrapping to the
    /// last like the previous button does.
    fn up_prev(&self) -> Option<Track> {
        let at = self.queue.at();
        let len = self.queue.order().len();
        if at < 0 || at as usize >= len || len <= 1 {
            return None;
        }
        let prev = self.queue.prev_position()?;
        if prev == at as usize {
            return None;
        }
        let index = *self.queue.order().get(prev)?;
        self.queue.tracks().get(index).cloned()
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

    /// Picks up the current track of a restored session without opening or
    /// decoding its audio yet. Everything the UI needs while paused — the
    /// track, its saved position, its cover from the queue and its lyrics —
    /// is put in place; pressing play later runs through the normal `load`
    /// path starting at `pending`, so resuming at the saved spot works even
    /// though no output was ever opened.
    fn restore_paused(&mut self, position: usize, from: Duration) {
        let Some(index) = self.queue.order().get(position).copied() else {
            return;
        };
        let Some(track) = self.queue.tracks().get(index).cloned() else {
            return;
        };
        self.stop_audio();
        self.gen += 1;
        self.generation.store(self.gen, Ordering::Relaxed);
        let gen = self.gen;
        self.queue.set_at(position as i32);
        self.loading = false;
        self.playing = false;
        self.error.clear();
        self.pending = from;
        self.lyrics = None;
        self.lyrics_loaded = false;
        self.stream = None;
        self.recorded.clear();
        self.remote = None;
        self.refresh_order();
        self.sync();
        if let Some(source) = self.source_of(&track) {
            self.load_lyrics(gen, source, track.id.clone());
        }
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
        self.generation.store(self.gen, Ordering::Relaxed);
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
        pool::spawn_io(move || {
            let result = open_audio(source.as_ref(), &track, &quality, &cache, pre, tx.clone());
            let _ = tx.send(Command::Loaded {
                gen,
                result,
                skipped,
                dir,
            });
        });
    }

    fn failed(&mut self, message: String, skipped: usize, dir: i32) {
        self.loading = false;
        self.error = message;
        let len = self.queue.order().len();
        let step = if dir == 0 { 1 } else { dir };
        if self.skip_unplayable && len > 1 && skipped + 1 < len {
            if let Ok(mut skips) = self.skips.lock() {
                *skips += 1;
            }
            let at = self.queue.at();
            let len = len as i32;
            let next = ((at + step) % len + len) % len;
            let playing = self.playing;
            self.load(next as usize, playing, Duration::ZERO, skipped + 1, step);
            return;
        }
        self.playing = false;
        self.sync();
    }

    fn load_lyrics(&self, gen: u64, source: Arc<dyn Source>, id: String) {
        let tx = self.tx.clone();
        pool::spawn(move || {
            let lines = if source.can("lyrics") {
                source
                    .lyrics(&id)
                    .map(|lyrics| from_source(Some(&lyrics)))
                    .unwrap_or_default()
            } else {
                Vec::new()
            };
            let _ = tx.send(Command::Lyrics { gen, lines });
        });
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
        self.cancel_xfade();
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
        self.cancel_xfade();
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
        // The decoder reached its end and `ended()` stopped playback. The
        // rodio output is empty (not paused) and can never produce sound
        // again by simply calling play(), so reload the current track from
        // zero: pressing play at the end restarts the song from the head.
        if !self.loading
            && self.out.as_ref().is_some_and(|out| out.empty())
            && !self.queue.is_empty()
        {
            let position = self.queue.at().max(0) as usize;
            self.load(position, true, Duration::ZERO, 0, 0);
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
        if let Some(xfade) = &self.xfade {
            xfade.incoming.play();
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
        self.cancel_xfade();
        let was_seeking = self.seeking;
        self.seek_gen += 1;
        let gen = self.seek_gen;
        self.seeking = true;
        self.seek_to = position;
        // Paused, or a later request while a seek is already on its way: jump
        // at once and do not pause again; the first request from playing pauses
        // for the gap, so the output fades over a few milliseconds rather than
        // clicking.
        let gap = if !was_seeking && !out.is_paused() {
            out.pause();
            SEEK_GAP
        } else {
            Duration::ZERO
        };
        {
            let (lock, cvar) = &*self.seek;
            let mut state = lock.lock().unwrap_or_else(|e| e.into_inner());
            // The new request overwrites what has not been landed yet.
            state.pending = Some((gen, position, out.clone(), gap));
            cvar.notify_one();
        }
        self.ensure_seek_worker();
        self.sync();
    }

    /// Starts the single resident seek worker the first time a seek goes out;
    /// later requests just refill its slot. If spawning fails, the seek state
    /// is rolled back so a later seek can retry rather than hang waiting.
    fn ensure_seek_worker(&mut self) {
        if self.seek_started {
            return;
        }
        let shared = self.seek.clone();
        let stop = self.seek_stop.clone();
        let tx = self.tx.clone();
        match std::thread::Builder::new()
            .name("jiyin-seek".into())
            .spawn(move || Self::seek_worker(shared, stop, tx))
        {
            Ok(_) => {
                self.seek_started = true;
                #[cfg(test)]
                SEEK_SPAWNED.fetch_add(1, Ordering::Relaxed);
            }
            Err(_) => {
                // No worker exists: drop the pending target and end the wait,
                // leaving seek_started false so the next seek retries spawn.
                let (lock, _) = &*self.seek;
                let mut state = lock.lock().unwrap_or_else(|e| e.into_inner());
                state.pending = None;
                self.seeking = false;
            }
        }
    }

    /// The resident seek worker: waits for the latest seek in the slot, waits
    /// out its gap, lands it, and reports the landed generation back. It stops
    /// on the engine's signal and is not joined.
    fn seek_worker(
        shared: Arc<(Mutex<SeekSlot>, Condvar)>,
        stop: Arc<AtomicBool>,
        tx: Sender<Command>,
    ) {
        let (lock, cvar) = &*shared;
        loop {
            let pending = {
                let mut state = lock.lock().unwrap_or_else(|e| e.into_inner());
                loop {
                    if stop.load(Ordering::Relaxed) {
                        return;
                    }
                    if let Some(pending) = state.pending.take() {
                        break pending;
                    }
                    state = cvar.wait(state).unwrap_or_else(|e| e.into_inner());
                }
            };
            let (gen, position, out, gap) = pending;
            if !gap.is_zero() {
                std::thread::sleep(gap);
            }
            if stop.load(Ordering::Relaxed) {
                return;
            }
            // A newer seek may have overwritten the slot during the gap: skip
            // the old target, land only the latest, and go back to wait.
            {
                let state = lock.lock().unwrap_or_else(|e| e.into_inner());
                if let Some((latest_gen, ..)) = state.pending.as_ref() {
                    if *latest_gen != gen {
                        continue;
                    }
                }
            }
            let _ = out.try_seek(position);
            // The engine went away: the channel is closed, so the worker stops.
            if tx.send(Command::SeekLanded { gen }).is_err() {
                return;
            }
        }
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
        if self.xfade.is_some() {
            self.finish_xfade();
            return;
        }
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

    /// Stops a song coming in for a smart transition and leaves the song
    /// that was playing as it was, at its own volume.
    fn cancel_xfade(&mut self) {
        if let Some(xfade) = self.xfade.take() {
            xfade.incoming.stop();
            self.apply_volume();
        }
    }

    /// Gets the next song's audio, and what its file says of its tempo and
    /// key, ready as the current one nears its end.
    fn prepare_transition(&mut self) {
        if !self.smart_transition
            || self.xfade.is_some()
            || self.mode != Mode::Local
            || !self.playing
            || self.loading
            || self.seeking
        {
            return;
        }
        let duration = self.duration();
        if duration.is_zero() {
            return;
        }
        let remaining = duration.saturating_sub(self.position());
        if remaining.is_zero() {
            return;
        }
        let Some((_, next)) = self.up_next_at() else {
            return;
        };
        let Some(source) = self.source_of(&next) else {
            return;
        };
        if source.info().playback == Playback::Remote {
            return;
        }
        let quality = self.quality.clone();
        // Tee up the audio only near the end, cached or not, so the overlap
        // can begin the moment its bar line comes.
        if remaining <= self.transition_len + Duration::from_secs(12) {
            let teed = self
                .ahead
                .as_ref()
                .is_some_and(|ahead| ahead.is(&next, &quality));
            if !teed {
                self.ahead = Some(Ahead::start(
                    source,
                    self.cache.clone(),
                    &next,
                    &quality,
                    self.gen,
                    Some(self.generation.clone()),
                ));
            }
        }
        // Hear the next song's file ahead when it's kept on disk.
        if remaining <= Duration::from_secs(32) {
            let source_id = next.source.clone().unwrap_or_default();
            if self.cache.has(&source_id, &next.id, &quality) {
                let key = transition_key(&next, &quality);
                if !self.next_est.contains_key(&key) && !self.est_pending.contains(&key) {
                    self.est_pending.insert(key.clone());
                    let path = self.cache.path(&source_id, &next.id, &quality);
                    let tx = self.tx.clone();
                    pool::spawn_io(move || {
                        let result = analyze_file(&path);
                        let _ = tx.send(Command::NextEstimate { key, result });
                    });
                }
            }
        }
    }

    /// Begins overlapping the next song in once the current one reaches the
    /// transition's start, a bar line of its tempo where it can be heard.
    fn maybe_start_xfade(&mut self) {
        if !self.smart_transition
            || self.xfade.is_some()
            || self.mode != Mode::Local
            || !self.playing
            || self.loading
            || self.seeking
        {
            return;
        }
        let duration = self.duration();
        if duration.is_zero() {
            return;
        }
        let position = self.position();
        let remaining = duration.saturating_sub(position);
        if remaining < Duration::from_millis(450) {
            return;
        }
        let Some((next_position, next)) = self.up_next_at() else {
            return;
        };
        let quality = self.quality.clone();
        let Some(ahead) = self
            .ahead
            .as_ref()
            .filter(|ahead| ahead.is(&next, &quality))
            .cloned()
        else {
            return;
        };
        let current = self.current_spectrum.as_ref().and_then(|s| s.estimate());
        let next_est = self
            .next_est
            .get(&transition_key(&next, &quality))
            .copied()
            .flatten();
        let mut len = self.transition_len;
        // Keys far apart on the Camelot wheel get a shorter overlap, so they
        // only touch; close keys get the full blend.
        if let (Some(a), Some(b)) = (current, next_est) {
            let distance = key_distance(
                camelot(a.root, a.minor),
                camelot(b.root, b.minor),
            );
            if distance >= 3 {
                len = len.min(Duration::from_millis(1800));
            } else if distance == 2 {
                len = len.mul_f32(0.72);
            }
        }
        len = len
            .max(Duration::from_millis(600))
            .min(duration.mul_f32(0.5))
            .min(Duration::from_millis(15000));
        let mut start = duration.saturating_sub(len);
        // Land the handover on a bar line of the song playing, when its
        // tempo is known: four beats to the bar.
        if let Some(bpm) = current.and_then(|heard| heard.bpm) {
            if (60. ..=200.).contains(&bpm) {
                let bar = Duration::from_secs_f32((4. * 60. / bpm).clamp(0.6, 10.));
                let target = start.as_secs_f32();
                let bars = (target / bar.as_secs_f32()).round().max(1.0);
                let aligned = bars * bar.as_secs_f32();
                if aligned > 0. && aligned < duration.as_secs_f32() - 0.35 {
                    start = Duration::from_secs_f32(aligned);
                }
            }
        }
        if position + Duration::from_millis(80) < start {
            return;
        }
        if position + Duration::from_millis(420) >= duration {
            return;
        }
        let actual_len = if remaining < len {
            remaining.mul_f32(0.95).max(Duration::from_millis(420))
        } else {
            len
        };
        let Some(taken) = ahead.try_take() else {
            return;
        };
        self.ahead = None;
        let Some(audio) = taken else {
            return;
        };
        let Some(source) = self.source_of(&next) else {
            return;
        };
        let tx = self.tx.clone();
        let Ok(loaded) = open_audio_prepared(
            source.as_ref(),
            &next,
            &quality,
            &self.cache,
            Some(audio),
            tx,
        ) else {
            return;
        };
        if self.sink.is_none() && !self.open_sink() {
            return;
        }
        let Some(sink) = self.sink.as_ref() else {
            return;
        };
        let incoming = Arc::new(rodio::Player::connect_new(sink.mixer()));
        incoming.set_volume(0.0);
        let gain = norm_gain(&loaded.stream);
        incoming.append(loaded.decoder);
        incoming.play();
        self.xfade = Some(Xfade {
            incoming,
            spectrum: loaded.spectrum,
            stream: loaded.stream,
            watch: loaded.watch,
            download: loaded.download,
            gain,
            next_position,
            dur: actual_len,
            curve: self.transition_curve,
            elapsed: Duration::ZERO,
            last: Instant::now(),
        });
    }

    /// Moves both songs' volumes along the curve as the overlap goes on, and
    /// finishes it when the incoming song has fully taken over.
    fn advance_xfade(&mut self) {
        let Some(out) = self.out.clone() else {
            return;
        };
        let volume = self.volume;
        let normalize = self.normalize;
        let old_gain = self.gain;
        let fade_volume = self.fade.volume();
        let moving = self.playing && !self.loading && self.mode == Mode::Local;
        let (finished, out_gain, in_gain, in_base, level) = {
            let Some(xfade) = self.xfade.as_mut() else {
                return;
            };
            let now = Instant::now();
            let delta = now.saturating_duration_since(xfade.last);
            xfade.last = now;
            if moving {
                xfade.elapsed += delta;
            }
            let t = (xfade.elapsed.as_secs_f32() / xfade.dur.as_secs_f32().max(0.001))
                .clamp(0., 1.);
            let (out_gain, in_gain) = xfade.curve.gains(t);
            let base_out = volume * volume * if normalize { old_gain } else { 1. };
            let level = if base_out > 1e-9 {
                (fade_volume / base_out).clamp(0., 1.)
            } else {
                1.
            };
            let in_base = volume * volume * if normalize { xfade.gain } else { 1. };
            (t >= 1., out_gain, in_gain, in_base, level)
        };
        out.set_volume(fade_volume * out_gain);
        if let Some(xfade) = &self.xfade {
            xfade
                .incoming
                .set_volume(in_base * in_gain * level);
        }
        if finished {
            self.finish_xfade();
        }
    }

    /// The incoming song takes over: it becomes the output, the queue moves
    /// to it, and its lyrics, play count and what follows are taken up.
    fn finish_xfade(&mut self) {
        let Some(xfade) = self.xfade.take() else {
            return;
        };
        if let Some(out) = self.out.take() {
            out.stop();
        }
        self.out = Some(xfade.incoming);
        self.mode = Mode::Local;
        self.loading = false;
        self.seeking = false;
        self.error.clear();
        self.gain = xfade.gain;
        self.stream = Some(xfade.stream);
        self.watch = Some(xfade.watch);
        self.download = xfade.download;
        self.current_spectrum = Some(xfade.spectrum.clone());
        if let Ok(mut active) = self.spectrum.lock() {
            *active = Some(xfade.spectrum);
        }
        self.queue.set_at(xfade.next_position as i32);
        self.gen += 1;
        self.generation.store(self.gen, Ordering::Relaxed);
        let gen = self.gen;
        self.lyrics = None;
        self.lyrics_loaded = false;
        self.recorded.clear();
        self.pending = Duration::ZERO;
        self.fade.attach(1.0);
        self.fade_stops = false;
        self.playing = true;
        self.apply_gain();
        if let Some(out) = &self.out {
            out.play();
        }
        self.refresh_order();
        if let Some(track) = self.queue.current().cloned() {
            self.cache.played(
                track.source.as_deref().unwrap_or(""),
                &track.id,
                &self.quality,
            );
            if let Some(source) = self.source_of(&track) {
                self.load_lyrics(gen, source, track.id.clone());
            }
        }
        self.record();
        self.sync();
        self.get_ahead();
    }

    fn tick(&mut self) {
        self.apply_volume();
        if self.xfade.is_some() {
            self.advance_xfade();
        }
        if self.fade_stops && self.fade.silent() {
            self.fade_stops = false;
            if !self.playing {
                if let Some(out) = &self.out {
                    out.pause();
                }
                if let Some(xfade) = &self.xfade {
                    xfade.incoming.pause();
                }
            }
        }
        match self.mode {
            Mode::Local => {
                if self.playing && !self.loading {
                    if let Some(out) = &self.out {
                        if out.empty() {
                            if self.xfade.is_some() {
                                self.finish_xfade();
                            } else {
                                self.ended();
                            }
                        }
                    }
                    if self.xfade.is_none()
                        && self.smart_transition
                        && self.mode == Mode::Local
                        && self.playing
                        && !self.loading
                    {
                        self.prepare_transition();
                        self.maybe_start_xfade();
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
        pool::spawn(move || {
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
        });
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
        self.generation.store(self.gen, Ordering::Relaxed);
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
            pool::spawn(move || source.played(track));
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
        pool::spawn_io(move || {
            feed(Box::new(move |tracks| {
                let _ = tx.send(Command::Feed { gen, tracks });
            }));
        });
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
        // A changed order or queue means the teed-up next song may no longer
        // be next: let it go and leave the song playing as it was.
        self.cancel_xfade();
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
        let track = self.queue.current().cloned().map(Arc::new);
        let at = self.queue.at();
        let playing = self.playing;
        let loading = self.loading
            || self.awaiting
            || self.watch.as_ref().is_some_and(|watch| watch.starved());
        let ready = self.mode == Mode::Local && self.out.is_some()
            || self.remote.as_ref().map(|r| r.started).unwrap_or(false);
        let volume = self.volume;
        let shuffle = self.queue.shuffle();
        let repeat = self.queue.repeat();
        let error = self.error.clone();
        let downloaded = self
            .download
            .as_ref()
            .and_then(|download| download.progress())
            .unwrap_or(1.0);
        let lyrics = self.lyrics.clone();
        let lyrics_loaded = self.lyrics_loaded;
        let radio = self.radio.as_ref().map(|r| r.name.clone()).unwrap_or_default();
        let stream = self.stream.clone();

        let mut guard = self.shared.write().unwrap_or_else(|e| e.into_inner());
        let cached = &**guard;
        let unchanged = option_arc_eq(&cached.track, &track)
            && Arc::ptr_eq(&cached.queue, &self.queue_arc)
            && Arc::ptr_eq(&cached.order, &self.order_arc)
            && cached.at == at
            && cached.playing == playing
            && cached.loading == loading
            && cached.ready == ready
            && cached.position == position
            && cached.duration == duration
            && cached.volume == volume
            && cached.shuffle == shuffle
            && cached.repeat == repeat
            && cached.error == error
            && (cached.downloaded - downloaded).abs() < f32::EPSILON
            && option_arc_ptr_eq(&cached.lyrics, &lyrics)
            && cached.lyrics_loaded == lyrics_loaded
            && cached.radio == radio
            && cached.stream == stream;
        if unchanged {
            // Even when nothing else changed (paused, or the audio clock has
            // not moved yet), the sample timestamp must advance so views do
            // not keep extrapolating from a stale instant and jump when the
            // next engine sync lands.
            #[cfg(test)]
            self.sync_unchanged.fetch_add(1, Ordering::Relaxed);
            Arc::make_mut(&mut guard).sampled_at = Some(Instant::now());
            return;
        }
        let old = Arc::clone(&guard);
        let snapshot = Arc::make_mut(&mut guard);
        snapshot.track = track;
        snapshot.queue = self.queue_arc.clone();
        snapshot.order = self.order_arc.clone();
        snapshot.at = at;
        snapshot.playing = playing;
        snapshot.loading = loading;
        snapshot.ready = ready;
        snapshot.position = position;
        snapshot.duration = duration;
        snapshot.volume = volume;
        snapshot.shuffle = shuffle;
        snapshot.repeat = repeat;
        snapshot.error = error;
        snapshot.downloaded = downloaded;
        snapshot.lyrics = lyrics;
        snapshot.lyrics_loaded = lyrics_loaded;
        snapshot.radio = radio;
        snapshot.stream = stream;
        snapshot.sampled_at = Some(Instant::now());
        let changed = crate::Player::transition_changed(&old, &snapshot);
        drop(guard);
        if changed {
            // Fire the watchers outside the shared-snapshot lock. They run on
            // this engine thread and must schedule their own UI work back on
            // the main thread.
            let watchers = self.watchers.lock().unwrap_or_else(|e| e.into_inner());
            for watcher in watchers.iter() {
                watcher();
            }
        }
    }
}

fn option_arc_eq(a: &Option<Arc<Track>>, b: &Option<Arc<Track>>) -> bool {
    match (a, b) {
        (Some(a), Some(b)) => Arc::ptr_eq(a, b) || **a == **b,
        (None, None) => true,
        _ => false,
    }
}

fn option_arc_ptr_eq<T: ?Sized>(a: &Option<Arc<T>>, b: &Option<Arc<T>>) -> bool {
    match (a, b) {
        (Some(a), Some(b)) => Arc::ptr_eq(a, b),
        (None, None) => true,
        _ => false,
    }
}

impl Drop for Engine {
    fn drop(&mut self) {
        // Tell the resident seek worker to stop and wake it up; it exits on
        // its own, and is not joined so dropping never blocks this thread.
        self.seek_stop.store(true, Ordering::Relaxed);
        let (_, cvar) = &*self.seek;
        cvar.notify_all();
    }
}

fn transition_key(track: &Track, quality: &str) -> String {
    format!(
        "{}\u{0}{}\u{0}{}",
        track.source.clone().unwrap_or_default(),
        track.id,
        quality
    )
}

fn open_audio(
    source: &dyn Source,
    track: &Track,
    quality: &str,
    cache: &Cache,
    pre: Option<Arc<Ahead>>,
    tx: Sender<Command>,
) -> Result<Loaded, SourceError> {
    let prepared = pre.and_then(|ahead| ahead.take());
    open_audio_prepared(source, track, quality, cache, prepared, tx)
}

fn open_audio_prepared(
    source: &dyn Source,
    track: &Track,
    quality: &str,
    cache: &Cache,
    prepared: Option<AheadAudio>,
    tx: Sender<Command>,
) -> Result<Loaded, SourceError> {
    let prepared = match prepared {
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

    /// Serializes the tests that call `seek()`: the resident seek worker spawn
    /// counter (`SEEK_SPAWNED`) is global, so two seek tests running in
    /// parallel would otherwise count each other's spawns and fail the
    /// "worker started once" assertion. The lock only guards tests; production
    /// code is unchanged.
    static SEEK_TEST_LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());

    #[test]
    fn a_smooth_handover_keeps_the_power_and_others_swap() {
        let (out, incoming) = Curve::Smooth.gains(0.);
        assert!((out - 1.).abs() < 1e-6 && incoming < 1e-6);
        let (out, incoming) = Curve::Smooth.gains(0.5);
        assert!((out * out + incoming * incoming - 1.).abs() < 1e-5);
        let (out, incoming) = Curve::Quick.gains(0.5);
        assert!((out - 0.5).abs() < 1e-6 && (incoming - 0.5).abs() < 1e-6);
        let (out, incoming) = Curve::Linear.gains(0.25);
        assert!((out - 0.75).abs() < 1e-6 && (incoming - 0.25).abs() < 1e-6);
        assert_eq!(Curve::from_name("quick"), Curve::Quick);
        assert_eq!(Curve::from_name("whatever"), Curve::Smooth);
    }

    #[test]
    fn the_camelot_wheel_puts_relatives_and_neighbours_close() {
        // C major is 8B, A minor 8A; both are relatives, one step apart.
        assert_eq!(camelot(0, false), (8, false));
        assert_eq!(camelot(9, true), (8, true));
        assert_eq!(key_distance(camelot(0, false), camelot(0, false)), 0);
        assert_eq!(
            key_distance(camelot(0, false), camelot(7, false)),
            1,
            "C and G are neighbours"
        );
        assert_eq!(
            key_distance(camelot(0, false), camelot(9, true)),
            1,
            "C major and A minor are relatives"
        );
        assert!(
            key_distance(camelot(0, false), camelot(6, false)) >= 3,
            "C and F# are far apart"
        );
    }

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

    fn stand_in_engine(dir: &std::path::Path) -> (Engine, Receiver<Command>, Arc<RwLock<Arc<Snapshot>>>) {
        let shared = Arc::new(RwLock::new(Arc::new(Snapshot::default())));
        let (tx, rx) = mpsc::channel();
        let engine = Engine::new(
            shared.clone(),
            Arc::new(|_| None),
            Cache::new(dir),
            tx,
            Arc::new(Mutex::new(Vec::new())),
            Arc::new(Mutex::new(0u64)),
            Arc::new(Mutex::new(None)),
            Arc::new(Mutex::new(Vec::new())),
        );
        (engine, rx, shared)
    }

    #[test]
    fn watcher_fires_on_transition_not_on_unchanged_sync() {
        use std::sync::atomic::{AtomicUsize, Ordering};
        let dir = std::env::temp_dir().join(format!("jiyin-engine-watch-{}", std::process::id()));
        let shared = Arc::new(RwLock::new(Arc::new(Snapshot::default())));
        let (tx, _rx) = mpsc::channel();
        let watchers: Arc<Mutex<Vec<crate::StateWatcher>>> = Arc::new(Mutex::new(Vec::new()));
        let hits = Arc::new(AtomicUsize::new(0));
        {
            let counted = hits.clone();
            watchers.lock().unwrap().push(Arc::new(move || {
                counted.fetch_add(1, Ordering::Relaxed);
            }));
        }
        let mut engine = Engine::new(
            shared.clone(),
            Arc::new(|_| None),
            Cache::new(&dir),
            tx,
            Arc::new(Mutex::new(Vec::new())),
            Arc::new(Mutex::new(0u64)),
            Arc::new(Mutex::new(None)),
            watchers,
        );
        // Fresh engine, default snapshot: nothing transitions, watcher silent.
        engine.sync();
        assert_eq!(hits.load(Ordering::Relaxed), 0);
        // A play/pause transition lands: the watcher fires once.
        engine.playing = true;
        engine.sync();
        assert_eq!(hits.load(Ordering::Relaxed), 1);
        // Re-publishing an unchanged snapshot must not wake the watcher again.
        engine.sync();
        assert_eq!(hits.load(Ordering::Relaxed), 1);
    }

    // A seek shows where it goes until the jump lands, off the engine's
    // thread, and one overtaken by a later seek doesn't land it.
    #[test]
    fn a_seek_shows_where_it_goes_until_it_lands() {
        let _guard = SEEK_TEST_LOCK.lock().unwrap_or_else(|e| e.into_inner());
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

    // A burst of rapid seeks goes to one resident worker: only the latest
    // target lands, the worker is started once, and an old generation arriving
    // late still can't take the engine over.
    #[test]
    fn rapid_seeks_land_only_the_latest_on_one_worker() {
        let _guard = SEEK_TEST_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        let dir = std::env::temp_dir().join(format!("jiyin-engine-rapid-{}", std::process::id()));
        let (mut engine, rx, _) = stand_in_engine(&dir);
        engine.out = Some(Arc::new(rodio::Player::new().0));
        engine.mode = Mode::Local;
        engine.playing = true;
        let before = SEEK_SPAWNED.load(Ordering::Relaxed);
        for i in 0..30 {
            engine.seek(Duration::from_secs(i * 3));
        }
        let final_gen = engine.seek_gen;
        assert_eq!(final_gen, 30);
        let mut landed = Vec::new();
        let deadline = Instant::now() + Duration::from_secs(5);
        loop {
            match rx.recv_timeout(Duration::from_millis(20)) {
                Ok(Command::SeekLanded { gen }) => landed.push(gen),
                Ok(_) => {}
                Err(mpsc::RecvTimeoutError::Timeout) if Instant::now() < deadline => continue,
                Err(_) => break,
            }
        }
        assert!(!landed.is_empty(), "the final seek didn't land");
        assert_eq!(landed.last(), Some(&final_gen));
        assert!(landed.iter().all(|gen| *gen <= final_gen));
        // The resident worker was started once for this burst of seeks.
        assert_eq!(SEEK_SPAWNED.load(Ordering::Relaxed) - before, 1);
        engine.seek_landed(final_gen);
        assert!(!engine.seeking);
        let _ = std::fs::remove_dir_all(&dir);
    }

    // Dropping the engine signals the seek worker to stop and wakes it, without
    // joining it; the worker exits on its own rather than leaking a parked thread.
    #[test]
    fn dropping_engine_signals_the_seek_worker_to_stop() {
        let _guard = SEEK_TEST_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        let dir = std::env::temp_dir().join(format!("jiyin-engine-drop-{}", std::process::id()));
        let (mut engine, _rx, _) = stand_in_engine(&dir);
        engine.out = Some(Arc::new(rodio::Player::new().0));
        engine.mode = Mode::Local;
        engine.playing = true;
        engine.seek(Duration::from_secs(5));
        assert!(engine.seek_started);
        let stopped = engine.seek_stop.clone();
        drop(engine);
        assert!(stopped.load(Ordering::Relaxed));
        let _ = std::fs::remove_dir_all(&dir);
    }

    fn track(id: &str) -> Track {
        Track {
            id: id.into(),
            source: Some("s".into()),
            ..Track::default()
        }
    }

    // A session restored paused keeps its track, saved position and lyrics,
    // but leaves the audio output and plugin stream closed until play is
    // pressed; play then opens the track at the saved spot.
    #[test]
    fn a_paused_restore_does_not_open_audio_until_play() {
        let _guard = SEEK_TEST_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        let dir = std::env::temp_dir().join(format!(
            "jiyin-engine-restore-test-{}",
            std::process::id()
        ));
        let asked = Arc::new(Mutex::new(Vec::new()));
        let source: Arc<dyn Source> = Arc::new(Asked {
            asked: asked.clone(),
        });
        let fallback = source.clone();
        let sources: Sources = Arc::new(move |id: &str| (id == "s").then(|| fallback.clone()));
        let shared = Arc::new(RwLock::new(Arc::new(Snapshot::default())));
        let (tx, _rx) = mpsc::channel();
        let mut engine = Engine::new(
            shared.clone(),
            sources,
            Cache::new(&dir),
            tx,
            Arc::new(Mutex::new(Vec::new())),
            Arc::new(Mutex::new(0u64)),
            Arc::new(Mutex::new(None)),
            Arc::new(Mutex::new(Vec::new())),
        );
        engine.handle(Command::Restore(crate::Session {
            queue: vec![track("a")],
            order: vec![0],
            at: 0,
            position: 42_000,
            ..Default::default()
        }));
        let snap = shared.read().unwrap();
        assert_eq!(snap.track.as_ref().map(|t| t.id.as_str()), Some("a"));
        assert_eq!(snap.position, Duration::from_secs(42));
        assert!(!snap.playing && !snap.loading && !snap.ready);
        drop(snap);
        assert!(engine.out.is_none(), "restoring opened the audio output");
        assert!(
            asked.lock().unwrap().is_empty(),
            "restoring asked the plugin for the stream"
        );
        // Turning preload on before anything is open must not fetch the next
        // track either; only playing does.
        engine.handle(Command::SetPreload {
            next: true,
            prev: true,
        });
        assert!(engine.ahead.is_none() && engine.prev_ahead.is_none());
        assert!(
            asked.lock().unwrap().is_empty(),
            "preload fetched a track before anything was playing"
        );
        // Seeking while closed only moves the saved spot, and play opens
        // the track there rather than from the start.
        engine.seek(Duration::from_secs(10));
        assert_eq!(engine.pending, Duration::from_secs(10));
        assert_eq!(engine.position(), Duration::from_secs(10));
        engine.toggle();
        eventually("play should load the restored track", || {
            !asked.lock().unwrap().is_empty()
        });
        assert_eq!(
            engine.pending,
            Duration::from_secs(10),
            "play should resume at the moved saved spot, not from the start"
        );
        let _ = std::fs::remove_dir_all(&dir);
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

    // End of the queue with Repeat::Off stops at the last track; pressing play
    // must reload that track from zero instead of staying silent on an empty,
    // finished rodio output.
    #[test]
    fn play_after_the_queue_ended_restarts_the_track_from_zero() {
        let _guard = SEEK_TEST_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        let dir = std::env::temp_dir().join(format!(
            "jiyin-engine-end-restart-{}",
            std::process::id()
        ));
        let (mut engine, _rx, _) = stand_in_engine(&dir);
        let asked = Arc::new(Mutex::new(Vec::new()));
        let source: Arc<dyn Source> = Arc::new(Asked {
            asked: asked.clone(),
        });
        let lookup = source.clone();
        engine.sources = Arc::new(move |id: &str| (id == "s").then(|| lookup.clone()));
        engine.mode = Mode::Local;
        engine.out = Some(Arc::new(rodio::Player::new().0)); // finished/empty output
        engine.queue.replace(vec![track("a"), track("b")], Some(1));
        engine.refresh_order();
        engine.playing = true;
        engine.pending = Duration::from_secs(180);
        engine.ended();
        assert!(!engine.playing, "Repeat::Off at the last track stops");
        assert_eq!(engine.queue.at(), 1);

        engine.toggle();
        assert_eq!(engine.pending, Duration::ZERO, "play at ended must restart at 0");
        assert!(engine.playing && engine.loading);
        assert_eq!(engine.queue.at(), 1, "restart keeps the current track");
        assert!(engine.gen >= 1);
        let _ = std::fs::remove_dir_all(&dir);
    }

    // With a following track, reaching the end advances automatically.
    #[test]
    fn ended_advances_to_the_next_track_playing() {
        let _guard = SEEK_TEST_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        let dir = std::env::temp_dir().join(format!(
            "jiyin-engine-end-next-{}",
            std::process::id()
        ));
        let (mut engine, _rx, _) = stand_in_engine(&dir);
        let asked = Arc::new(Mutex::new(Vec::new()));
        let source: Arc<dyn Source> = Arc::new(Asked {
            asked: asked.clone(),
        });
        let lookup = source.clone();
        engine.sources = Arc::new(move |id: &str| (id == "s").then(|| lookup.clone()));
        engine.mode = Mode::Local;
        engine.out = Some(Arc::new(rodio::Player::new().0)); // empty = ended
        engine.queue.replace(vec![track("a"), track("b")], Some(0));
        engine.refresh_order();
        engine.playing = true;
        engine.ended();
        assert_eq!(engine.queue.at(), 1, "ended should auto-advance");
        assert!(engine.playing, "the next track must start playing");
        assert_eq!(engine.pending, Duration::ZERO);
        assert!(engine.loading);
        let _ = std::fs::remove_dir_all(&dir);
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

    // Smart transition: the next song's audio teed up near the end is let in
    // before this one finishes, and takes over the output and the queue when
    // the overlap is done.
    #[test]
    fn a_smart_transition_hands_over_to_the_next_song() {
        let dir = std::env::temp_dir().join(format!("jiyin-xfade-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let make_wav = |name: &str, hz: f32, secs: f32| -> String {
            let rate = 8000u32;
            let count = (rate as f32 * secs) as usize;
            let mut bytes = Vec::new();
            let data_len = (count * 2) as u32;
            bytes.extend_from_slice(b"RIFF");
            bytes.extend_from_slice(&(36 + data_len).to_le_bytes());
            bytes.extend_from_slice(b"WAVEfmt ");
            bytes.extend_from_slice(&16u32.to_le_bytes());
            bytes.extend_from_slice(&1u16.to_le_bytes());
            bytes.extend_from_slice(&1u16.to_le_bytes());
            bytes.extend_from_slice(&rate.to_le_bytes());
            bytes.extend_from_slice(&(rate * 2).to_le_bytes());
            bytes.extend_from_slice(&2u16.to_le_bytes());
            bytes.extend_from_slice(&16u16.to_le_bytes());
            bytes.extend_from_slice(b"data");
            bytes.extend_from_slice(&data_len.to_le_bytes());
            for i in 0..count {
                let v = (0.25
                    * (2. * std::f32::consts::PI * hz * i as f32 / rate as f32).sin()
                    * i16::MAX as f32) as i16;
                bytes.extend_from_slice(&v.to_le_bytes());
            }
            let path = dir.join(name);
            std::fs::write(&path, bytes).unwrap();
            url::Url::from_file_path(&path).unwrap().to_string()
        };
        let a = make_wav("a.wav", 440., 4.0);
        let b = make_wav("b.wav", 660., 4.0);
        struct Local {
            urls: Arc<HashMap<String, String>>,
        }
        impl Source for Local {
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
                self.urls
                    .get(id)
                    .map(|url| Stream {
                        url: url.clone(),
                        kind: "wav".into(),
                        ..Stream::default()
                    })
                    .ok_or_else(|| SourceError::unavailable("no"))
            }
        }
        let mut urls = HashMap::new();
        urls.insert("a".to_string(), a);
        urls.insert("b".to_string(), b);
        let urls = Arc::new(urls);
        let (mut engine, rx, shared) = stand_in_engine(&dir);
        let lookup_urls = urls.clone();
        engine.sources = Arc::new(move |id| {
            (id == "s").then(|| {
                Arc::new(Local {
                    urls: lookup_urls.clone(),
                }) as Arc<dyn Source>
            })
        });
        let mut first = track("a");
        first.duration = 4000;
        let mut second = track("b");
        second.duration = 4000;
        engine.handle(Command::SetTransition {
            on: true,
            seconds: 1.0,
            curve: "smooth".into(),
        });
        engine.handle(Command::Play {
            tracks: vec![first, second],
            start: Some(0),
            dir: 1,
            shuffled: false,
        });
        let deadline = Instant::now() + Duration::from_secs(8);
        let mut handed_over = false;
        while Instant::now() < deadline {
            while let Ok(command) = rx.try_recv() {
                engine.handle(command);
            }
            engine.tick();
            if engine.out.is_none() && engine.error.starts_with("audio output") {
                // No sound card to play through here: nothing to hand over.
                let _ = std::fs::remove_dir_all(&dir);
                return;
            }
            let snapshot = shared.read().unwrap();
            if snapshot.track.as_ref().map(|t| t.id.as_str()) == Some("b") {
                assert_eq!(snapshot.at, 1);
                assert!(snapshot.playing);
                handed_over = true;
                break;
            }
            std::thread::sleep(Duration::from_millis(20));
        }
        if let Some(out) = &engine.out {
            out.stop();
        }
        if let Some(xfade) = &engine.xfade {
            xfade.incoming.stop();
        }
        assert!(handed_over, "did not hand over to the next song");
        assert!(engine.xfade.is_none());
        let _ = std::fs::remove_dir_all(&dir);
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
        let ahead = Ahead::start(source.clone(), cache.clone(), &track, "high", 0, None);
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

    #[test]
    fn sync_refreshes_the_sample_time_even_when_nothing_else_changed() {
        let dir = std::env::temp_dir().join(format!("jiyin-sync-sample-{}", std::process::id()));
        let (mut engine, _rx, shared) = stand_in_engine(&dir);
        engine.sync();
        let first_snap = {
            let guard = shared.read().unwrap();
            guard.clone()
        };
        let first = first_snap
            .sampled_at
            .expect("first sync timestamps the sample");
        // Between the two syncs the engine state is untouched, so the second
        // sync must take the unchanged early-return branch rather than rebuild
        // the snapshot from scratch.
        let unchanged_before = engine.sync_unchanged.load(Ordering::Relaxed);
        std::thread::sleep(Duration::from_millis(15));
        engine.sync();
        let unchanged_hits =
            engine.sync_unchanged.load(Ordering::Relaxed) - unchanged_before;
        assert_eq!(
            unchanged_hits, 1,
            "the second sync must take the unchanged early-return branch"
        );
        let second_snap = {
            let guard = shared.read().unwrap();
            guard.clone()
        };
        let second = second_snap
            .sampled_at
            .expect("second sync timestamps the sample");
        assert!(
            second > first,
            "an unchanged sync must still refresh sampled_at or views extrapolate from a stale clock"
        );
        // The early-return branch only refreshes sampled_at; every other field
        // must still match the first snapshot.
        assert_eq!(second_snap.position, first_snap.position);
        assert_eq!(second_snap.duration, first_snap.duration);
        assert_eq!(second_snap.at, first_snap.at);
        assert_eq!(second_snap.playing, first_snap.playing);
        assert_eq!(second_snap.loading, first_snap.loading);
        assert_eq!(second_snap.ready, first_snap.ready);
        assert_eq!(second_snap.volume, first_snap.volume);
        assert_eq!(second_snap.shuffle, first_snap.shuffle);
        assert_eq!(second_snap.repeat, first_snap.repeat);
        assert_eq!(second_snap.error, first_snap.error);
        assert!(
            (second_snap.downloaded - first_snap.downloaded).abs() < f32::EPSILON
        );
        assert_eq!(second_snap.lyrics_loaded, first_snap.lyrics_loaded);
        assert_eq!(second_snap.radio, first_snap.radio);
        assert_eq!(second_snap.stream, first_snap.stream);
        assert!(option_arc_eq(&second_snap.track, &first_snap.track));
        assert!(Arc::ptr_eq(&second_snap.queue, &first_snap.queue));
        assert!(Arc::ptr_eq(&second_snap.order, &first_snap.order));
        assert!(option_arc_ptr_eq(&second_snap.lyrics, &first_snap.lyrics));
    }

    #[test]
    fn transition_key_combines_source_id_quality() {
        let t = Track { id: "1".into(), source: Some("net".into()), ..Track::default() };
        assert_eq!(transition_key(&t, "high"), "net\u{0}1\u{0}high");
        let t = Track { id: "2".into(), source: None, ..Track::default() };
        assert_eq!(transition_key(&t, "standard"), "\u{0}2\u{0}standard");
    }

    #[test]
    fn option_arc_eq_follows_pointer_then_value() {
        let a = Arc::new(Track { id: "x".into(), ..Track::default() });
        let b = Arc::new(Track { id: "x".into(), ..Track::default() });
        assert!(option_arc_eq(&Some(a.clone()), &Some(a.clone())));
        assert!(option_arc_eq(&Some(a.clone()), &Some(b.clone())));
        assert!(!option_arc_eq(&Some(a), &None));
        let none: Option<Arc<Track>> = None;
        assert!(option_arc_eq(&none, &none));
        assert!(!option_arc_eq(&none, &Some(b)));
    }

    #[test]
    fn norm_gain_stays_one_with_no_levels_and_caps_at_the_peak() {
        let flat = Stream { url: "u".into(), kind: "mp3".into(), ..Stream::default() };
        assert_eq!(norm_gain(&flat), 1.0);
        // A hot peak caps the gain so it never clips above 1/peak.
        let hot = Stream {
            url: "u".into(),
            kind: "mp3".into(),
            peak: 0.5,
            gain: 0.0,
            ..Stream::default()
        };
        let g = norm_gain(&hot);
        assert!(g <= 1.0 / 0.5 + 1e-6);
        assert!(g > 1.0);
    }

    #[test]
    fn error_text_prefers_the_source_reason_where_one_exists() {
        assert_eq!(error_text(&SourceError::sign_in("")), "Sign in to play this song");
        assert_eq!(error_text(&SourceError::unavailable("")), "This song isn't available");
        assert_eq!(error_text(&SourceError::setup("missing plugin")), "missing plugin");
        assert_eq!(error_text(&SourceError::unsupported("")), "Not supported by this source");
        assert_eq!(error_text(&SourceError::message("boom")), "boom");
    }
}
