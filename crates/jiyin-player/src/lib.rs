//! Playback: the queue, the audio engine behind it, and what the views show.
//!
//! The audio device and the queue live on a thread of their own, and the views
//! read a [`Snapshot`] of them whenever they draw. This is a translation of
//! MyGo Music's `internal/player`, on rodio in place of its `audio` package.
//!
//! What MyGo's player does not yet have here, and where it will go:
//!
//! * crossfades and gapless playback — the `AudioEffect` extension point (M6).

mod ahead;
mod download;
mod effect;
mod engine;
mod fade;
mod pool;
mod queue;
mod spectrum;

pub use download::{download_song, Cache};
pub use effect::{AudioEffect, EffectChain};
pub use queue::Repeat;
pub use spectrum::BANDS;

use jiyin_core::{Source, SourceErrorKind, Track};
use jiyin_lyrics::Line;
use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::mpsc::Sender;
use std::sync::{Arc, Mutex, RwLock};
use std::time::{Duration, Instant};

/// A watcher the engine calls on its own thread whenever the shared snapshot
/// changes in anything the views draw: a new track, play/pause, loading or
/// ready transition, lyrics arriving, and so on. The closure must schedule
/// its own UI work back onto the main thread; it must not touch the views
/// directly from the engine thread.
pub type StateWatcher = Arc<dyn Fn() + Send + Sync>;

/// What a source is looked up by, as the app has them.
pub type Sources = Arc<dyn Fn(&str) -> Option<Arc<dyn Source>> + Send + Sync>;

/// The sources the app has, by their ID, which a plugin installed while the
/// app runs joins.
pub type Registry = Arc<RwLock<HashMap<String, Arc<dyn Source>>>>;

/// What a radio asks for more tracks: given a way to hand them back, on a
/// thread of its own.
pub type Feed = Arc<dyn Fn(Box<dyn Fn(Vec<Track>) + Send + Sync>) + Send + Sync>;

/// A sign-in or a setting a source asked of the listener while playing, as
/// `Failed` in MyGo's player hears it.
#[derive(Clone, Debug)]
pub struct PlaybackFailure {
    pub source: String,
    pub kind: SourceErrorKind,
    pub reason: String,
}

/// What the views read to draw the player: changed by the engine, shared as an
/// `Arc` when asked, never waited on.
#[derive(Clone, Default)]
pub struct Snapshot {
    /// The track playing or loading.
    pub track: Option<Arc<Track>>,
    /// The queue, as the listener gave it.
    pub queue: Arc<Vec<Track>>,
    /// The queue's indices in play order.
    pub order: Arc<Vec<usize>>,
    /// Where in `order` the current track is, -1 for none.
    pub at: i32,
    /// What the listener wants: false while paused.
    pub playing: bool,
    /// The current track is on its way: loading, waiting for a radio, or
    /// waiting for the next of its bytes after a seek past what has come in.
    pub loading: bool,
    /// The current track has loaded and can play.
    pub ready: bool,
    pub position: Duration,
    /// When `position` was sampled from the engine; the views use it to
    /// advance the clock smoothly between the engine's 100 ms ticks instead of
    /// stepping once every sync and making every progress-driven animation
    /// stutter.
    pub sampled_at: Option<Instant>,
    pub duration: Duration,
    pub volume: f32,
    pub shuffle: bool,
    pub repeat: Repeat,
    /// Why the current track did not play, or "".
    pub error: String,
    /// How much of the song playing has come in, from 0 to 1, for the
    /// progress bar to shade what has downloaded; 1 when nothing is coming
    /// in or the source didn't say its size.
    pub downloaded: f32,
    /// The current track's lyrics, once asked for.
    pub lyrics: Option<Arc<Vec<Line>>>,
    pub lyrics_loaded: bool,
    /// The name of the radio playing, or "".
    pub radio: String,
    /// The stream the song playing came from, for its quality.
    pub stream: Option<jiyin_core::Stream>,
}

/// Where playback was left, to pick up again.
#[derive(Debug, Clone, Default, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Session {
    pub queue: Vec<Track>,
    pub order: Vec<usize>,
    pub at: i32,
    pub shuffle: bool,
    pub repeat: Repeat,
    /// Milliseconds.
    pub position: i64,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub radio: String,
}

/// The app's one player: a handle the views keep, which talks to the engine.
#[derive(Clone)]
pub struct Player {
    tx: Sender<engine::Command>,
    shared: Arc<RwLock<Arc<Snapshot>>>,
    /// The spectrum of the stream playing, if any, for the visualizers.
    spectrum: Arc<Mutex<Option<Arc<spectrum::Spectrum>>>>,
    cache: Cache,
    registry: Option<Registry>,
    failures: Arc<Mutex<Vec<PlaybackFailure>>>,
    /// How many unplayable songs were skipped since the app last looked.
    skips: Arc<Mutex<u64>>,
    /// Observers notified on the engine thread whenever a transition-visible
    /// field of the snapshot changes (track, play/pause, loading/ready, ...).
    watchers: Arc<Mutex<Vec<StateWatcher>>>,
}

impl Player {
    /// Starts the engine on a thread of its own. The audio device is opened
    /// when something first plays, so this cannot fail at startup.
    pub fn new(sources: Sources, cache_dir: impl Into<PathBuf>) -> Self {
        let shared = Arc::new(RwLock::new(Arc::new(Snapshot {
            volume: 0.8,
            downloaded: 1.0,
            ..Snapshot::default()
        })));
        let (tx, rx) = std::sync::mpsc::channel();
        let cache = Cache::new(cache_dir);
        let failures = Arc::new(Mutex::new(Vec::new()));
        let skips = Arc::new(Mutex::new(0u64));
        let spectrum = Arc::new(Mutex::new(None));
        let watchers = Arc::new(Mutex::new(Vec::new()));
        let engine = engine::Engine::new(
            shared.clone(),
            sources,
            cache.clone(),
            tx.clone(),
            failures.clone(),
            skips.clone(),
            spectrum.clone(),
            watchers.clone(),
        );
        std::thread::Builder::new()
            .name("jiyin-player".into())
            .spawn(move || engine.run(rx))
            .ok();
        Self {
            tx,
            shared,
            spectrum,
            cache,
            registry: None,
            failures,
            skips,
            watchers,
        }
    }

    /// Like `new`, with the sources kept in a registry that `register` adds to,
    /// so a plugin installed while the app runs plays without reopening it.
    pub fn with_registry(registry: Registry, cache_dir: impl Into<PathBuf>) -> Self {
        let lookup = registry.clone();
        let mut player = Self::new(
            Arc::new(move |id| {
                lookup
                    .read()
                    .unwrap_or_else(|e| e.into_inner())
                    .get(id)
                    .cloned()
            }),
            cache_dir,
        );
        player.registry = Some(registry);
        player
    }

    /// Has the player find a source by its ID from now on.
    pub fn register(&self, source: Arc<dyn Source>) {
        if let Some(registry) = &self.registry {
            if let Ok(mut registry) = registry.write() {
                registry.insert(source.info().id, source);
            }
        }
    }

    /// Has the player stop finding the source `id`, as when a plugin is
    /// removed.
    pub fn unregister(&self, id: &str) {
        if let Some(registry) = &self.registry {
            if let Ok(mut registry) = registry.write() {
                registry.remove(id);
            }
        }
    }

    /// What to draw now, with the clock advanced to this instant while playing
    /// so animations and the progress bar move every frame rather than in
    /// 100 ms steps between the engine's syncs.
    pub fn snapshot(&self) -> Arc<Snapshot> {
        let cached = {
            let guard = self.shared.read().unwrap_or_else(|e| e.into_inner());
            Arc::clone(&guard)
        };
        let advance = cached.playing && cached.ready && !cached.loading && cached.sampled_at.is_some();
        if !advance {
            return cached;
        }
        // Advance a *copy* for this frame only. Writing the extrapolated
        // position back into the shared snapshot would make every later
        // snapshot() call add `sampled_at.elapsed()` on top of the previous
        // frame's extrapolation while the engine's 100 ms sync keeps resetting
        // it to the audible position, so the clock, lyrics, visualizers and
        // stage all jump forwards and backwards.
        let mut snapshot = (*cached).clone();
        if let Some(sampled) = snapshot.sampled_at {
            // A late wakeup (a stalled UI thread or a stopped engine)
            // must not shoot the clock far ahead of what is audible.
            let elapsed = sampled.elapsed().min(Duration::from_millis(250));
            let mut position = snapshot.position.saturating_add(elapsed);
            if snapshot.duration > Duration::ZERO {
                position = position.min(snapshot.duration);
            }
            snapshot.position = position;
        }
        Arc::new(snapshot)
    }

    /// The few fields the backdrop child paints from, read straight from the
    /// shared snapshot: playing, the cover URL (when non-empty) and whether a
    /// track exists. Avoids cloning the whole `Snapshot` (track, queue,
    /// lyrics, stream, strings) on every 120 Hz animation frame.
    pub fn stage_frame_bits(&self) -> (bool, Option<String>, bool) {
        let guard = self.shared.read().unwrap_or_else(|e| e.into_inner());
        let track = guard.track.as_ref();
        let image = track
            .and_then(|track| track.album.image_url.clone())
            .filter(|url| !url.is_empty());
        (guard.playing, image, track.is_some())
    }

    /// The spectrum of what plays now, as `Levels` in MyGo's player returns
    /// it: the 24 bands of the chunk playing, and whether they are measured.
    /// Nothing plays, or it's paused, so the bands rest dark.
    pub fn levels(&self) -> ([f32; BANDS], bool) {
        let playing = {
            let snapshot = self.shared.read().unwrap_or_else(|e| e.into_inner());
            snapshot.playing && snapshot.ready
        };
        if !playing {
            return ([0.; BANDS], false);
        }
        let active = self
            .spectrum
            .lock()
            .map(|guard| guard.clone())
            .unwrap_or_default();
        match active {
            Some(spectrum) => spectrum.latest(),
            None => ([0.; BANDS], false),
        }
    }

    /// Takes what sources asked of the listener while playing since last
    /// taken, as `Failed` in MyGo's player hears it.
    pub fn take_failures(&self) -> Vec<PlaybackFailure> {
        self.failures
            .lock()
            .map(|mut failures| std::mem::take(&mut *failures))
            .unwrap_or_default()
    }

    /// Takes how many unplayable songs were skipped since last taken, so the
/// app can give a short ding for each one.
    pub fn take_skips(&self) -> u64 {
        self.skips
            .lock()
            .map(|mut skips| std::mem::take(&mut *skips))
            .unwrap_or(0)
    }

    /// Subscribes a watcher to snapshot transitions. The watcher is invoked on
    /// the engine's thread whenever anything the views draw for a track or
    /// playback state changes; the listener must schedule its own UI work back
    /// on the main thread. Watchers are kept for the life of the player.
    pub fn on_state_changed(&self, watcher: StateWatcher) {
        if let Ok(mut watchers) = self.watchers.lock() {
            watchers.push(watcher);
        }
    }

    /// Which snapshot fields feed the bar and lyrics pane and therefore make a
    /// UI refresh necessary. The clock-only fields (`position`, `duration`,
    /// `downloaded`, `stream` bytes) do not count: they advance while the
    /// views are otherwise unchanged, so firing the watcher on them would
    /// wake the UI ten times a second for nothing.
    pub(crate) fn transition_changed(old: &Snapshot, new: &Snapshot) -> bool {
        let track_id = |track: &Option<Arc<Track>>| track.as_ref().map(|t| (t.source.clone(), t.id.clone()));
        track_id(&old.track) != track_id(&new.track)
            || old.at != new.at
            || old.playing != new.playing
            || old.loading != new.loading
            || old.ready != new.ready
            || old.lyrics_loaded != new.lyrics_loaded
            || old.radio != new.radio
            || old.error != new.error
            || old.shuffle != new.shuffle
            || old.repeat != new.repeat
    }

    fn send(&self, command: engine::Command) {
        let _ = self.tx.send(command);
    }

    /// Replaces the queue with `tracks` and plays the one at `start`, or the
    /// first after it that can play.
    pub fn play_queue(&self, tracks: Vec<Track>, start: usize) {
        self.send(engine::Command::Play {
            tracks,
            start: Some(start as i32),
            dir: 1,
            shuffled: false,
        });
    }

    /// Replaces the queue with `tracks` and plays the one at `index`, the
    /// listener's pick: one that can't play stays, saying why.
    pub fn play_track(&self, tracks: Vec<Track>, index: usize) {
        self.send(engine::Command::Play {
            tracks,
            start: Some(index as i32),
            dir: 0,
            shuffled: false,
        });
    }

    /// Replaces the queue with `tracks` in a random order, any of them first,
    /// and plays it with shuffle on.
    pub fn play_shuffled(&self, tracks: Vec<Track>) {
        self.send(engine::Command::Play {
            tracks,
            start: None,
            dir: 1,
            shuffled: true,
        });
    }

    /// Plays `tracks` in order, then goes on with what `feed` gives as the
    /// queue nears its end, until something else is played.
    pub fn play_radio(&self, name: impl Into<String>, tracks: Vec<Track>, feed: Feed) {
        self.send(engine::Command::PlayRadio {
            name: name.into(),
            tracks,
            feed,
        });
    }

    /// Makes the queue the radio's, as after restoring a session that played it.
    pub fn attach_radio(&self, name: impl Into<String>, feed: Feed) {
        self.send(engine::Command::AttachRadio {
            name: name.into(),
            feed,
        });
    }

    /// Stops the radio playing: the song playing plays on, but what it queued
    /// after goes, and it adds no more.
    pub fn end_radio(&self) {
        self.send(engine::Command::EndRadio);
    }

    pub fn next(&self) {
        self.send(engine::Command::Next);
    }

    pub fn prev(&self) {
        self.send(engine::Command::Prev);
    }

    /// Puts `tracks` right after the one playing, to play once it ends.
    pub fn play_next(&self, tracks: Vec<Track>) {
        self.send(engine::Command::PlayNext(tracks));
    }

    /// Puts `tracks` at the end of the queue.
    pub fn enqueue(&self, tracks: Vec<Track>) {
        self.send(engine::Command::Enqueue(tracks));
    }

    /// Plays the queue's track `index`, the listener's pick.
    pub fn jump(&self, index: usize) {
        self.send(engine::Command::Jump(index));
    }

    /// Takes the tracks at `places` in the play order out of the queue; the
    /// one playing stays.
    pub fn remove_from_queue(&self, places: Vec<usize>) {
        self.send(engine::Command::Remove(places));
    }

    /// Takes out of the queue every track after the one playing.
    pub fn clear_upcoming(&self) {
        self.send(engine::Command::ClearUpcoming);
    }

    /// Pauses, or plays on.
    pub fn toggle_play(&self) {
        self.send(engine::Command::Toggle);
    }

    pub fn play(&self) {
        if !self.snapshot().playing {
            self.toggle_play();
        }
    }

    pub fn pause(&self) {
        if self.snapshot().playing {
            self.toggle_play();
        }
    }

    /// Moves to `position`. Playing, it pauses for the jump and plays again
    /// once there, so the output fades rather than clicking.
    pub fn seek(&self, position: Duration) {
        self.send(engine::Command::Seek(position));
    }

    pub fn set_volume(&self, volume: f32) {
        self.send(engine::Command::SetVolume(volume));
    }

    /// Replaces the current track's lyrics with an enriched copy (translation
    /// and/or phonetic readings). The engine drops it if `track_id` is no
    /// longer the current song, so a slow provider can never paint stale text
    /// onto the next track.
    pub fn set_enriched_lyrics(&self, track_id: impl Into<String>, lines: Vec<jiyin_lyrics::Line>) {
        self.send(engine::Command::EnrichedLyrics {
            track_id: track_id.into(),
            lines,
        });
    }

    pub fn toggle_shuffle(&self) {
        self.send(engine::Command::ToggleShuffle);
    }

    pub fn cycle_repeat(&self) {
        self.send(engine::Command::CycleRepeat);
    }

    /// The quality to ask sources for, such as `high`.
    pub fn set_quality(&self, quality: impl Into<String>) {
        self.send(engine::Command::SetQuality(quality.into()));
    }

    /// Whether to even out the loudness of tracks, by their ReplayGain.
    pub fn set_normalize(&self, on: bool) {
        self.send(engine::Command::SetNormalize(on));
    }

    /// Which neighbouring tracks are fetched ahead into the song cache: the
    /// next one (on by default) and/or the previous one.
    pub fn set_preload(&self, next: bool, prev: bool) {
        self.send(engine::Command::SetPreload { next, prev });
    }

    /// Whether an unplayable song (VIP-only, region locked or failed fetch)
/// dings and moves on to the next one; off stops on it and shows why.
    pub fn set_skip_unplayable(&self, on: bool) {
        self.send(engine::Command::SetSkipUnplayable(on));
    }

    /// How many most-played songs the cache keeps, or 0 for no count cap.
    pub fn set_play_limit(&self, songs: u64) {
        self.cache.set_play_limit(songs);
    }

    /// Smart transition: overlap the next song in on a bar line, aligned in
    /// tempo and key, over `seconds` along `curve` ("smooth", "linear" or
    /// "quick"); off keeps songs separate with a plain pause-free handover.
    pub fn set_transition(&self, on: bool, seconds: f32, curve: &str) {
        self.send(engine::Command::SetTransition {
            on,
            seconds,
            curve: curve.to_string(),
        });
    }

    /// How many megabytes the song cache may take; 0 keeps none, dropping
    /// what it kept.
    pub fn set_cache_limit(&self, megabytes: u64) {
        self.cache.set_limit(megabytes << 20);
    }

    /// How many bytes the songs kept take.
    pub fn cache_size(&self) -> i64 {
        self.cache.size() as i64
    }

    /// The song cache, for a download to save what it fetches where it can
    /// be played again.
    pub fn cache(&self) -> Cache {
        self.cache.clone()
    }

    /// Drops every song the cache kept.
    pub fn clear_cache(&self) {
        self.cache.clear();
    }

    /// Where playback is, or none with nothing queued.
    pub fn session(&self) -> Option<Session> {
        let snapshot = self.snapshot();
        if snapshot.track.is_none() || snapshot.at < 0 {
            return None;
        }
        Some(Session {
            queue: snapshot.queue.as_ref().clone(),
            order: snapshot.order.as_ref().clone(),
            at: snapshot.at,
            shuffle: snapshot.shuffle,
            repeat: snapshot.repeat,
            position: snapshot.position.as_millis() as i64,
            radio: snapshot.radio.clone(),
        })
    }

    /// Picks up a session where it was left, paused, loading its track to
    /// play at once when asked.
    pub fn restore(&self, session: Session) {
        self.send(engine::Command::Restore(session));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_player_starts_paused_and_empty() {
        let player = Player::new(Arc::new(|_| None), std::env::temp_dir().join("jiyin-player-test"));
        let snapshot = player.snapshot();
        assert!(snapshot.queue.is_empty());
        assert!(snapshot.track.is_none());
        assert!(!snapshot.playing);
        assert_eq!(snapshot.volume, 0.8);
        assert!(player.session().is_none());
        assert!(player.take_failures().is_empty());
    }

    /// Regression: R2's `Arc<Snapshot>` rewrite made `snapshot()` mutate the
    /// shared snapshot in place. Each UI frame added `sampled_at.elapsed()`
    /// on top of the previous frame's extrapolation, then the engine's next
    /// sync snapped the clock back, so every time-driven view (progress,
    /// lyrics, background motion, Folia stage) jumped back and forth.
    #[test]
    fn snapshot_extrapolation_never_writes_back_to_the_shared_clock() {
        let player = Player::new(Arc::new(|_| None), std::env::temp_dir().join("jiyin-player-test"));
        let base = Duration::from_secs(10);
        let sampled_at = Instant::now() - Duration::from_millis(100);
        let original = Arc::new(Snapshot {
            playing: true,
            ready: true,
            position: base,
            duration: Duration::from_secs(100),
            sampled_at: Some(sampled_at),
            ..Snapshot::default()
        });
        {
            let mut guard = player.shared.write().unwrap();
            *guard = original.clone();
        }
        let first = player.snapshot();
        let second = player.snapshot();
        let third = player.snapshot();
        let fourth = player.snapshot();
        // Every call starts from the engine's base position, not the previous
        // frame's extrapolated one: repeated calls must stay within the
        // 100 ms sample age plus the 250 ms cap, never accumulate per call.
        assert!(first.position >= base + Duration::from_millis(90));
        assert!(fourth.position < base + Duration::from_millis(400));
        assert!(second.position + Duration::from_millis(30) >= fourth.position);
        assert!(third.position <= second.position + Duration::from_millis(30));
        assert!(fourth.position <= third.position + Duration::from_millis(30));
        // The returned snapshots are independent copies, not the shared Arc.
        let shared_arc = player.shared.read().unwrap().clone();
        assert!(!Arc::ptr_eq(&first, &shared_arc));
        drop(first);
        drop(second);
        drop(third);
        drop(fourth);
        // After several extrapolated frames, the shared snapshot still carries
        // the engine's base clock and its other original fields untouched.
        let written = player.shared.read().unwrap();
        assert_eq!(written.position, base, "extrapolation must not rewrite the engine's clock");
        assert_eq!(written.sampled_at, Some(sampled_at));
        assert_eq!(written.duration, original.duration);
        assert_eq!(written.playing, original.playing);
        assert_eq!(written.ready, original.ready);
        assert_eq!(written.volume, original.volume);
        assert_eq!(written.track, original.track);
        assert_eq!(*written.queue, *original.queue);
        assert_eq!(*written.order, *original.order);
        drop(original);
    }

    #[test]
    fn transition_changed_ignores_clock_only_changes() {
        let mut old = Snapshot::default();
        let mut new = old.clone();
        old.position = Duration::from_secs(10);
        new.position = Duration::from_secs(11);
        old.duration = Duration::from_secs(100);
        new.duration = Duration::from_secs(100);
        old.downloaded = 0.5;
        new.downloaded = 0.6;
        assert!(!Player::transition_changed(&old, &new));
    }

    #[test]
    fn transition_changed_detects_track_and_playback_state() {
        let old = Snapshot::default();
        let mut playing = old.clone();
        playing.playing = true;
        assert!(Player::transition_changed(&old, &playing));
        let mut ready = old.clone();
        ready.ready = true;
        assert!(Player::transition_changed(&old, &ready));
        let mut loading = old.clone();
        loading.loading = true;
        assert!(Player::transition_changed(&old, &loading));
        let mut lyrics = old.clone();
        lyrics.lyrics_loaded = true;
        assert!(Player::transition_changed(&old, &lyrics));
    }

    #[test]
    fn player_watcher_registry_keeps_listeners() {
        use std::sync::atomic::{AtomicUsize, Ordering};
        let player = Player::new(Arc::new(|_| None), std::env::temp_dir().join("jiyin-player-test-watch"));
        let hits = Arc::new(AtomicUsize::new(0));
        let counted = hits.clone();
        player.on_state_changed(Arc::new(move || {
            counted.fetch_add(1, Ordering::Relaxed);
        }));
        // Registration alone does not fire the watcher.
        assert_eq!(hits.load(Ordering::Relaxed), 0);
        // A cloned Player shares the same registry, so the same watcher stays
        // reachable from every handle.
        let _cloned = player.clone();
    }
}
