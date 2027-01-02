//! Independent child entity that paints the Now Playing light-stage backdrop
//! from the read-only [`LightStageSnapshot`] plus the compact backdrop
//! settings. The parent only captures the snapshot each frame; all cover/fog
//! element construction, the cover-texture/palette cache and the cross-fade
//! state live here, so an animation frame repaints this one layer instead of
//! rebuilding the whole Now Playing page.

use super::*;
use crate::app_view::contract::LightStageSnapshot;
use std::time::{Duration, Instant};

/// Resolved cover texture + palette for one (settings, image) pair. Reused for
/// every frame until the song or a backdrop setting changes, so painting never
/// re-stats cache files, re-parses URLs or re-runs dominant-colour extraction
/// at the animation frame rate.
#[derive(Clone)]
struct ResolvedSlot {
    settings: BackdropSettings,
    image: Option<String>,
    resolved: ResolvedBackdrop,
}

/// Returns the cached resolution for `(settings, image)`, recomputing only on
/// a miss.
fn resolve_slot(
    slot: &mut Option<ResolvedSlot>,
    settings: &BackdropSettings,
    image: Option<&str>,
) -> ResolvedBackdrop {
    if let Some(cached) = slot.as_ref() {
        if &cached.settings == settings && cached.image.as_deref() == image {
            return cached.resolved.clone();
        }
    }
    let resolved = resolve_backdrop(settings, image);
    *slot = Some(ResolvedSlot {
        settings: settings.clone(),
        image: image.map(str::to_string),
        resolved: resolved.clone(),
    });
    resolved
}

pub(crate) struct LightStageView {
    snapshot: Option<LightStageSnapshot>,
    settings: BackdropSettings,
    backdrop_key: Option<String>,
    backdrop_before: Option<String>,
    backdrop_fade_at: Option<Instant>,
    /// Resolution of the backdrop painted now.
    hot: Option<ResolvedSlot>,
    /// Resolution of the previous song's backdrop while it fades out.
    fading: Option<ResolvedSlot>,
}

impl LightStageView {
    pub(crate) fn new() -> Self {
        Self {
            snapshot: None,
            settings: BackdropSettings::default(),
            backdrop_key: None,
            backdrop_before: None,
            backdrop_fade_at: None,
            hot: None,
            fading: None,
        }
    }

    /// Pushes the current read-only frame snapshot and backdrop settings in.
    /// Called on the UI thread outside draw by the vsync backdrop tick or the
    /// poll timer. `cx.notify()` on this child only (never the parent) is what
    /// makes gpui-fast splice just this layer into the retained page: the
    /// parent AppView is re-rendered on its own much slower cadence.
    pub(crate) fn sync(&mut self, snapshot: LightStageSnapshot, settings: BackdropSettings) {
        self.snapshot = Some(snapshot);
        self.settings = settings;
    }

    /// Whether another song's backdrop is still fading over the last one.
    pub(crate) fn is_fading(&self) -> bool {
        self.backdrop_fade_at
            .is_some_and(|at| at.elapsed() < Duration::from_millis(700))
    }

    /// Drops the snapshot, settings copy, resolved textures and fade state while
    /// the heavy stage covers the light stage or Now Playing is closed. The
    /// entity then keeps no backdrop strings/settings/textures and paints
    /// nothing until synced again.
    pub(crate) fn clear(&mut self) {
        if self.snapshot.is_none()
            && self.backdrop_key.is_none()
            && self.backdrop_before.is_none()
            && self.backdrop_fade_at.is_none()
            && self.hot.is_none()
            && self.fading.is_none()
        {
            return;
        }
        self.snapshot = None;
        self.settings = BackdropSettings::default();
        self.backdrop_key = None;
        self.backdrop_before = None;
        self.backdrop_fade_at = None;
        self.hot = None;
        self.fading = None;
    }

    fn background(&mut self) -> AnyElement {
        let Some(stage) = self.snapshot.as_ref() else {
            return div().into_any_element();
        };
        let image = stage.track_image.clone();
        let pb_time = stage.time;
        let width = stage.width;
        let height = stage.height;
        let scale_factor = stage.scale_factor;
        let playing = stage.playing;
        // How long another song's backdrop takes to fade in, as `backdropFade`
        // in `backdrop.go` holds it.
        const BACKDROP_FADE: f32 = 0.7;
        let mut old_backdrop: Option<AnyElement> = None;
        let background: AnyElement = if stage.fog_backdrop && stage.has_track {
            self.backdrop_key = None;
            self.backdrop_before = None;
            self.backdrop_fade_at = None;
            self.fading = None;
            let resolved = resolve_slot(&mut self.hot, &self.settings, image.as_deref());
            let (deep, rich, glow) = (resolved.deep, resolved.rich, resolved.glow);
            if stage.fog_overlay_cover {
                // Overlay mode: the normal cover backdrop stays underneath and
                // the fog drifts over it, so both read together.
                let cover = playback_backdrop(
                    &self.settings,
                    &resolved,
                    pb_time,
                    width,
                    height,
                    scale_factor,
                    playing,
                );
                div()
                    .absolute()
                    .top(px(0.))
                    .left(px(0.))
                    .size_full()
                    .child(cover)
                    .child(
                        div()
                            .absolute()
                            .top(px(0.))
                            .left(px(0.))
                            .size_full()
                            .opacity(0.72)
                            .child(fog_backdrop(
                                deep,
                                rich,
                                glow,
                                pb_time,
                                width,
                                height,
                                scale_factor,
                            )),
                    )
                    .into_any_element()
            } else {
                fog_backdrop(
                    deep,
                    rich,
                    glow,
                    pb_time,
                    width,
                    height,
                    scale_factor,
                )
            }
        } else if stage.has_track {
            let key = format!(
                "{}\0{}",
                image.clone().unwrap_or_default(),
                self.settings.custom_image
            );
            match &self.backdrop_key {
                Some(prev) if *prev == key => {}
                Some(prev) => {
                    self.backdrop_before = Some(prev.clone());
                    self.backdrop_fade_at = Some(Instant::now());
                    self.backdrop_key = Some(key);
                }
                None => {
                    self.backdrop_key = Some(key);
                    self.backdrop_before = None;
                    self.backdrop_fade_at = None;
                }
            }
            if let (Some(at), Some(before)) = (self.backdrop_fade_at, self.backdrop_before.clone()) {
                let t = at.elapsed().as_secs_f32() / BACKDROP_FADE;
                if t < 1.0 {
                    // Eased out, as the last one fades away.
                    let opacity = (1.0 - t).powi(3);
                    let before_image = before
                        .split('\0')
                        .next()
                        .filter(|s| !s.is_empty())
                        .map(|s| s.to_string());
                    let old_resolved =
                        resolve_slot(&mut self.fading, &self.settings, before_image.as_deref());
                    old_backdrop = Some(
                        div()
                            .absolute()
                            .top(px(0.))
                            .left(px(0.))
                            .size_full()
                            .opacity(opacity)
                            .child(playback_backdrop(
                                &self.settings,
                                &old_resolved,
                                pb_time,
                                width,
                                height,
                                scale_factor,
                                playing,
                            ))
                            .into_any_element(),
                    );
                } else {
                    self.backdrop_fade_at = None;
                    self.backdrop_before = None;
                    self.fading = None;
                }
            }
            let resolved = resolve_slot(&mut self.hot, &self.settings, image.as_deref());
            playback_backdrop(
                &self.settings,
                &resolved,
                pb_time,
                width,
                height,
                scale_factor,
                playing,
            )
        } else {
            self.backdrop_key = None;
            self.backdrop_before = None;
            self.backdrop_fade_at = None;
            self.hot = None;
            self.fading = None;
            let ink = Hsla::from(Rgba {
                r: 0x0b as f32 / 255.0,
                g: 0x0b as f32 / 255.0,
                b: 0x0d as f32 / 255.0,
                a: 1.0,
            });
            div()
                .absolute()
                .top(px(0.))
                .left(px(0.))
                .size_full()
                .bg(ink)
                .into_any_element()
        };
        div()
            .absolute()
            .top(px(0.))
            .left(px(0.))
            .size_full()
            .child(background)
            .children(old_backdrop)
            .into_any_element()
    }
}

impl Render for LightStageView {
    fn render(&mut self, _window: &mut Window, _cx: &mut Context<Self>) -> impl IntoElement {
        self.background()
    }
}
