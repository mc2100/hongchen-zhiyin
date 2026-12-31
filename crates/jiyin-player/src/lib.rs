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

/// What the views read to draw the player: changed by the engine, cloned when
/// asked, never waited on.
#[derive(Clone, Default)]
pub struct Snapshot {
    /// The track playing or loading.
    pub track: Option<Track>,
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
    shared: Arc<RwLock<Snapshot>>,
    /// The spectrum of the stream playing, if any, for the visualizers.
    spectrum: Arc<Mutex<Option<Arc<spectrum::Spectrum>>>>,
    cache: Cache,
    registry: Option<Registry>,
    failures: Arc<Mutex<Vec<PlaybackFailure>>>,
    /// How many unplayable songs were skipped since the app last looked.
    skips: Arc<Mutex<u64>>,
}

impl Player {
    /// Starts the engine on a thread of its own. The audio device is opened
    /// when something first plays, so this cannot fail at startup.
    pub fn new(sources: Sources, cache_dir: impl Into<PathBuf>) -> Self {
        let shared = Arc::new(RwLock::new(Snapshot {
            volume: 0.8,
            downloaded: 1.0,
            ..Snapshot::default()
        }));
        let (tx, rx) = std::sync::mpsc::channel();
        let cache = Cache::new(cache_dir);
        let failures = Arc::new(Mutex::new(Vec::new()));
        let skips = Arc::new(Mutex::new(0u64));
        let spectrum = Arc::new(Mutex::new(None));
        let engine = engine::Engine::new(
            shared.clone(),
            sources,
            cache.clone(),
            tx.clone(),
            failures.clone(),
            skips.clone(),
            spectrum.clone(),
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
        }
    }

    /// Like `new`, with the sources kept in a registry that `register` adds to,
    /// so a plugin installed while the app runs plays without reopening it.
    pub fn with_registry(registry: Registry, cache_dir: impl Into<PathBuf>) -> Self {
        let lookup = registry.clone();
        let mut player = Self::new(
            Arc::new(move |id| lookup.read().unwrap().get(id).cloned()),
            cache_dir,
        );
        player.registry = Some(registry);
        player
    }

    /// Has the player find a source by its ID from now on.
    pub fn register(&self, source: Arc<dyn Source>) {
        if let Some(registry) = &self.registry {
            registry
                .write()
                .unwrap()
                .insert(source.info().id, source);
        }
    }

    /// Has the player stop finding the source `id`, as when a plugin is
    /// removed.
    pub fn unregister(&self, id: &str) {
        if let Some(registry) = &self.registry {
            registry.write().unwrap().remove(id);
        }
    }

    /// What to draw now, with the clock advanced to this instant while playing
    /// so animations and the progress bar move every frame rather than in
    /// 100 ms steps between the engine's syncs.
    pub fn snapshot(&self) -> Snapshot {
        let mut snapshot = self.shared.read().unwrap().clone();
        if snapshot.playing && snapshot.ready && !snapshot.loading {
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
        }
        snapshot
    }

    /// The spectrum of what plays now, as `Levels` in MyGo's player returns
    /// it: the 24 bands of the chunk playing, and whether they are measured.
    /// Nothing plays, or it's paused, so the bands rest dark.
    pub fn levels(&self) -> ([f32; BANDS], bool) {
        let playing = {
            let snapshot = self.shared.read().unwrap();
            snapshot.playing && snapshot.ready
        };
        if !playing {
            return ([0.; BANDS], false);
        }
        let active = self.spectrum.lock().unwrap().clone();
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
            radio: snapshot.radio,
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
}
