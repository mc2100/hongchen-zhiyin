//! Read-only snapshots and write-back messages for the Now Playing child
//! views (`PlayerBar`, `LyricsPane`, `LightStage`).
//!
//! Each child receives a plain copy of only what it draws for the current
//! frame; user actions travel back through [`UiMessage`] and are applied by
//! the owning [`super::AppView`] on the UI thread. The snapshots hold no
//! references into `AppView`, so moving a render function onto a child
//! `Entity` later is a mechanical change. Current phase: the snapshots are
//! already the source the existing render functions read (no duplicate state)
//! and the player-bar / lyric clicks already write back through `UiMessage`.

use std::sync::Arc;
use std::time::{Duration, Instant};

use gpui_kit::*;
use jiyin_player::Snapshot;

use super::AppView;

/// Everything the player bar paints, captured once per frame.
///
/// The snapshot is the read-only side of the contract: the child
/// `PlayerBarView` owns its own temporary interaction state (volume popover
/// open/bounds/pressed, player-bar bounds, local scrub preview) and never
/// reaches back into `AppView` for what it draws.
pub(crate) struct PlayerBarSnapshot {
    /// Player state, shared by reference so a frame's snapshot clones nothing.
    pub(crate) player: Arc<Snapshot>,
    pub(crate) lang: crate::settings::Language,
    /// Current shortcut overrides, so button tooltips show the real binding.
    pub(crate) shortcuts: std::collections::BTreeMap<String, String>,
    /// Now Playing open/close animation phase 0..=1, for the mini cover fade.
    pub(crate) now_t: f32,
    /// Whether Now Playing grows out of the bar cover.
    pub(crate) grow_from_cover: bool,
    pub(crate) reduce_motion: bool,
    /// Whether the progress bar trails smoke.
    pub(crate) smoke: bool,
    /// How loud the low bands are, 0..=1, for the smoke/glow.
    pub(crate) bass: f32,
    /// Whether the floating lyrics overlay is on.
    pub(crate) floating_enabled: bool,
    /// Whether Now Playing is open (drives the lyrics button active state).
    pub(crate) now_playing_open: bool,
    /// Which Now Playing pane is showing (drives the queue button active state).
    pub(crate) now_pane: crate::now_playing::NowPane,
    /// Whether the lyrics preference currently points at the stage.
    pub(crate) lyrics_stage: bool,
    /// Where the pointer holds a scrubber, 0..=1, shared with the global drag
    /// and Now Playing display; `AppView` stays the owner, this is the mirror.
    pub(crate) scrub: Option<f32>,
    /// Whether the current track can be liked at all (heart hidden when false).
    pub(crate) can_like: bool,
    /// Whether the current track is liked.
    pub(crate) liked: bool,
    /// Elapsed time of the like-burst animation for the current track, if any.
    pub(crate) like_burst: Option<Duration>,
    /// Whether the active source can navigate to artist pages.
    pub(crate) can_artist: bool,
    /// Whether the active source can navigate to album pages.
    pub(crate) can_album: bool,
}

impl PlayerBarSnapshot {
    /// Captures every read-only input the bar needs off the owning `AppView`.
    /// The `player` snapshot is passed in as an `Arc` so the caller can keep
    /// the one it already captured instead of cloning another `Snapshot`.
    pub(crate) fn capture(
        view: &AppView,
        player: &Arc<Snapshot>,
        reduce_motion: bool,
    ) -> Self {
        let track = player.track.as_ref();
        let can_like = track.map(|t| view.can_like(t)).unwrap_or(false);
        let liked = track.map(|t| view.is_liked(t)).unwrap_or(false);
        let like_burst = track.and_then(|track| {
            view.like_burst
                .as_ref()
                .filter(|(id, _)| id == &track.id)
                .map(|(_, started)| started.elapsed())
        });
        let active_source = view.sources.get(view.active);
        let can_artist = active_source.map(|s| s.can("artist")).unwrap_or(false);
        let can_album = active_source.map(|s| s.can("album")).unwrap_or(false);
        Self {
            player: player.clone(),
            lang: view.lang,
            shortcuts: view.settings.shortcuts.clone(),
            now_t: view.now_t,
            grow_from_cover: view.settings.grow_from_cover,
            reduce_motion,
            smoke: view.settings.smoke,
            bass: view.smoke_bass(),
            floating_enabled: view.settings.floating.enabled,
            now_playing_open: view.now_playing,
            now_pane: view.now_pane,
            lyrics_stage: view.settings.lyrics_stage,
            scrub: view.scrub,
            can_like,
            liked,
            like_burst,
            can_artist,
            can_album,
        }
    }
}

/// Everything the lyrics pane needs to choose its visible lines and scroll
/// target for this frame.
pub(crate) struct LyricsPaneSnapshot {
    pub(crate) lang: crate::settings::Language,
    pub(crate) height: f32,
    pub(crate) reduce_motion: bool,
    pub(crate) playing: bool,
    pub(crate) position: Duration,
    pub(crate) at: Option<usize>,
    pub(crate) track_key: Option<String>,
    pub(crate) lines: Option<Arc<Vec<jiyin_lyrics::Line>>>,
    pub(crate) lyrics_loaded: bool,
    pub(crate) has_track: bool,
    pub(crate) quiet: Option<jiyin_core::Comment>,
}

impl LyricsPaneSnapshot {
    pub(crate) fn capture(
        snapshot: &Snapshot,
        lang: crate::settings::Language,
        height: f32,
        reduce_motion: bool,
    ) -> Self {
        let at = snapshot.lyrics.as_ref().and_then(|lines| {
            usize::try_from(jiyin_lyrics::index(lines, snapshot.position)).ok()
        });
        let track_key = snapshot
            .track
            .as_ref()
            .map(|track| format!("{}\0{}", track.source.clone().unwrap_or_default(), track.id));
        Self {
            lang,
            height,
            reduce_motion,
            playing: snapshot.playing,
            position: snapshot.position,
            at,
            track_key,
            lines: snapshot.lyrics.clone(),
            lyrics_loaded: snapshot.lyrics_loaded,
            has_track: snapshot.track.is_some(),
            quiet: None,
        }
    }
}

/// Everything the light-stage backdrop reads in a frame: viewport logical
/// size, DPI scale, monotonic motion phase and playback state.
pub(crate) struct LightStageSnapshot {
    pub(crate) width: f32,
    pub(crate) height: f32,
    pub(crate) scale_factor: f32,
    pub(crate) time: f64,
    pub(crate) playing: bool,
    pub(crate) fog_backdrop: bool,
    pub(crate) fog_overlay_cover: bool,
    /// Album-art URL of the playing track (already filtered to non-empty).
    pub(crate) track_image: Option<String>,
    pub(crate) has_track: bool,
}

impl LightStageSnapshot {
    /// 完整快照便捷构造；120Hz 背景帧改用 `capture_parts`，此构造仅在需要全量快照的路径保留。
    #[allow(dead_code)]
    pub(crate) fn capture(
        view: &AppView,
        snapshot: &Snapshot,
        width: f32,
        height: f32,
    ) -> Self {
        let track_image = snapshot
            .track
            .as_ref()
            .and_then(|track| track.album.image_url.clone())
            .filter(|url| !url.is_empty());
        Self::capture_parts(
            view,
            snapshot.playing,
            track_image,
            snapshot.track.is_some(),
            width,
            height,
        )
    }

    /// Like [`Self::capture`] but from the already-extracted `Player::stage_frame_bits`,
    /// so the 120 Hz backdrop tick never clones the full `Snapshot`.
    pub(crate) fn capture_parts(
        view: &AppView,
        playing: bool,
        track_image: Option<String>,
        has_track: bool,
        width: f32,
        height: f32,
    ) -> Self {
        Self {
            width,
            height,
            scale_factor: view.window_scale,
            time: view.backdrop_clock.seconds_f64(),
            playing,
            fog_backdrop: view.settings.fog_backdrop,
            fog_overlay_cover: view.settings.fog_overlay_cover,
            track_image,
            has_track,
        }
    }
}

/// Actions a child view sends back to `AppView` instead of touching player or
/// navigation state directly.
#[derive(Clone, Debug, PartialEq)]
pub(crate) enum UiMessage {
    ToggleShuffle,
    Previous,
    TogglePlay,
    Next,
    CycleRepeat,
    OpenNowPlaying,
    Seek(Duration),
    ShowComments,
    /// Open Now Showing on the lyrics/stage pane the listener chose last.
    OpenLyricsPane,
    /// Open Now Showing on the queue pane.
    OpenQueuePane,
    /// Flip the floating-lyrics overlay on/off.
    ToggleFloatingLyrics,
    /// Set the player volume (0..=1), from the bar slider or scroll.
    SetVolume(f32),
    /// Toggle the like state of the current track.
    ToggleLike,
    /// Navigate to one of the source's pages (artist/album link in the bar).
    OpenRoute(crate::Route),
    /// Mirror the held scrub ratio to the shared `AppView` drag state; `None`
    /// releases it. The bar's local preview lives in the child; this is the
    /// write-back that keeps the global drag and Now Playing in step.
    Scrub(Option<f32>),
}

impl AppView {
    /// Applies one write-back message from a child view on the UI thread.
    /// Mirrors the direct calls the widgets used to make before the contract
    /// existed; no new clock or notification semantics. Transport commands do
    /// not call `cx.notify()` themselves (the engine's snapshot notification /
    /// ticker does, exactly as the old direct player calls); only navigation
    /// (`OpenNowPlaying`) notifies here, matching its old handler.
    pub(crate) fn dispatch_ui_message(
        &mut self,
        message: UiMessage,
        cx: &mut Context<Self>,
    ) {
        match message {
            UiMessage::ToggleShuffle => self.player.toggle_shuffle(),
            UiMessage::Previous => self.player.prev(),
            UiMessage::TogglePlay => self.player.toggle_play(),
            UiMessage::Next => self.player.next(),
            UiMessage::CycleRepeat => self.player.cycle_repeat(),
            UiMessage::OpenNowPlaying => {
                self.show_now_playing();
                cx.notify();
            }
            UiMessage::Seek(at) => {
                self.player.seek(at);
                // The bar's held scrub is released along with the seek, mirroring
                // the old `release_scrub` taking the scrub ratio before seeking.
                self.scrub = None;
            }
            UiMessage::ShowComments => {
                if !self.now_playing {
                    self.show_now_playing();
                }
                self.now_pane = crate::now_playing::NowPane::Comments;
                cx.notify();
            }
            UiMessage::OpenLyricsPane => {
                self.show_now_playing();
                self.now_pane = self.lyrics_pane_chosen();
                cx.notify();
            }
            UiMessage::OpenQueuePane => {
                self.show_now_playing();
                self.now_pane = crate::now_playing::NowPane::Queue;
                cx.notify();
            }
            UiMessage::ToggleFloatingLyrics => self.toggle_floating_enabled(cx),
            UiMessage::SetVolume(volume) => self.set_volume(volume, cx),
            UiMessage::ToggleLike => {
                let track = self.player.snapshot().track.as_ref().map(|t| t.clone());
                if let Some(track) = track {
                    if !self.is_liked(&track) {
                        self.like_burst = Some((track.id.clone(), Instant::now()));
                    }
                    self.toggle_like(&track, cx);
                }
            }
            UiMessage::OpenRoute(route) => {
                self.now_playing = false;
                self.go(route, cx);
            }
            UiMessage::Scrub(ratio) => {
                self.scrub = ratio;
            }
        }
        // R14 crash fix: this dispatch is usually entered from a
        // `PlayerBarView` click listener, while gpui still holds `&mut
        // PlayerBarView` for the event. Updating the child entity synchronously
        // here re-enters its RefCell borrow and panics (abort in release).
        // Defer the child snapshot push until the current event handler has
        // returned; it still runs before the next ticker tick so feedback is
        // immediate, without waiting for the 250 ms poll.
        self.schedule_child_sync(cx);
    }

    /// Schedules a draw-outside refresh of the child entities after the
    /// current event/render pass. Does not touch a child from inside its own
    /// listener (which would re-enter the entity borrow).
    pub(crate) fn schedule_child_sync(&mut self, cx: &mut Context<Self>) {
        let weak = cx.entity().downgrade();
        cx.defer(move |cx| {
            weak.update(cx, |view, cx| {
                view.sync_player_bar_view(cx);
                view.sync_lyrics_pane_view(cx);
                cx.notify();
            })
            .ok();
        });
    }
}

#[cfg(test)]
mod tests {
    use super::{LyricsPaneSnapshot, UiMessage};
    use jiyin_player::Snapshot;
    use std::time::Duration;

    #[test]
    fn lyrics_snapshot_carries_identity_and_derived_line_index() {
        let mut snapshot = Snapshot::default();
        let snap = LyricsPaneSnapshot::capture(&snapshot, crate::settings::Language::Chinese, 640.0, false);
        assert_eq!(snap.lang, crate::settings::Language::Chinese);
        assert_eq!(snap.height, 640.0);
        assert!(snap.track_key.is_none());
        assert!(!snap.playing);
        assert!(snap.at.is_none());
        snapshot.playing = true;
        let snap = LyricsPaneSnapshot::capture(&snapshot, crate::settings::Language::English, 720.0, true);
        assert_eq!(snap.lang, crate::settings::Language::English);
        assert_eq!(snap.height, 720.0);
        assert!(snap.playing);
        assert!(snap.reduce_motion);
    }

    #[test]
    fn lyrics_snapshot_carries_loaded_state_and_show_comments_message() {
        let mut snapshot = Snapshot::default();
        snapshot.lyrics_loaded = true;
        let snap = LyricsPaneSnapshot::capture(&snapshot, crate::settings::Language::Chinese, 480.0, false);
        assert!(snap.lyrics_loaded);
        assert!(!snap.has_track);
        assert!(snap.lines.is_none());
        assert!(snap.quiet.is_none());
        let msg = UiMessage::ShowComments;
        assert_eq!(msg, UiMessage::ShowComments);
    }

    #[test]
    fn ui_messages_are_closed_commands() {
        let at = Duration::from_millis(4200);
        let messages = [
            UiMessage::ToggleShuffle,
            UiMessage::Previous,
            UiMessage::TogglePlay,
            UiMessage::Next,
            UiMessage::CycleRepeat,
            UiMessage::OpenNowPlaying,
            UiMessage::Seek(at),
            UiMessage::OpenLyricsPane,
            UiMessage::OpenQueuePane,
            UiMessage::ToggleFloatingLyrics,
            UiMessage::SetVolume(0.42),
            UiMessage::ToggleLike,
            UiMessage::Scrub(Some(0.5)),
            UiMessage::Scrub(None),
        ];
        assert_eq!(messages.len(), 14);
        assert_eq!(UiMessage::Seek(at), UiMessage::Seek(Duration::from_millis(4200)));
        assert_eq!(UiMessage::SetVolume(0.42), UiMessage::SetVolume(0.42));
        assert_ne!(UiMessage::SetVolume(0.42), UiMessage::SetVolume(0.43));
        assert_eq!(UiMessage::OpenRoute(crate::Route::Album("a".into())), UiMessage::OpenRoute(crate::Route::Album("a".into())));
    }
}
