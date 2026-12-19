//! The little equalizers dancing where a song plays: in its row, beside a
//! playing episode, and in the daily card's play button, as `barState` and
//! `drawBars` in MyGo's `ui_kit.go` draw them from the spectrum of what
//! plays, smoothed between frames: rising fast, falling slowly, and resting
//! low when nothing is measured.

use gpui_kit::component::scroll::ScrollableElement;
use gpui_kit::component::*;
use gpui_kit::prelude::*;
use gpui_kit::*;
use jiyin_player::BANDS;
use std::time::Instant;

/// How many bars an equalizer shows, as `drawBars` is asked for on the rows
/// and the daily card.
pub(crate) const BARS: usize = 4;

/// How tall a resting bar is, in pixels, as `minH` in the draw calls is.
const RESTING: f32 = 2.5;

/// The smoothed bands between frames, as `barState` in `ui_kit.go` holds
/// them.
#[derive(Default)]
pub(crate) struct BarState {
    h: [f32; BANDS],
    last: Option<Instant>,
}

impl BarState {
    /// Moves the bands toward `target` (or darkness when nothing is live) by
    /// `now`, as `step` in `ui_kit.go` does: rising by 18 a second and
    /// falling by 6, with a first or late frame taking 16 ms.
    pub(crate) fn step(&mut self, now: Instant, target: [f32; BANDS], live: bool) {
        let mut dt = self
            .last
            .map(|last| now.saturating_duration_since(last).as_secs_f32())
            .unwrap_or(0.016);
        if self.last.is_none() || dt > 0.2 {
            dt = 0.016;
        }
        self.last = Some(now);
        for (i, height) in self.h.iter_mut().enumerate() {
            let to = if live { target[i] } else { 0. };
            let k = if to < *height { 6. } else { 18. };
            *height += (to - *height) * (k * dt).min(1.);
        }
    }

    /// The mean of bands `[from, to)`, as `group` in `ui_kit.go`.
    pub(crate) fn group(&self, from: usize, to: usize) -> f32 {
        if to <= from {
            return 0.;
        }
        let sum: f32 = self.h[from..to].iter().sum();
        sum / (to - from) as f32
    }

    /// The height of each of the `BARS` bars, from 0 to 1, shaped so low
    /// bands read louder, as `drawBars` shapes them: `v * v * 1.15`, capped
    /// at the whole height.
    pub(crate) fn levels(&self) -> [f32; BARS] {
        let per = BANDS / BARS;
        std::array::from_fn(|i| {
            let v = self.group(i * per, (i + 1) * per);
            (v * v * 1.15).min(1.)
        })
    }

    /// Whether the bars still have anywhere to fall, as `group(0, Bands) >
    /// 0.01` in `nowPlayingBars` keeps the frames coming.
    pub(crate) fn active(&self) -> bool {
        self.group(0, BANDS) > 0.01
    }
}

/// Draws the `BARS` bars across `width` by `height`, centered and never
/// shorter than the resting height, as `drawBars` in `ui_kit.go` draws
/// them.
pub(crate) fn view(levels: [f32; BARS], width: f32, height: f32, color: Hsla) -> AnyElement {
    let gap = width / BARS as f32 * 0.38;
    let bar = (width - gap * (BARS as f32 - 1.)) / BARS as f32;
    h_flex()
        .w(px(width))
        .h(px(height))
        .flex_shrink_0()
        .items_center()
        .gap(px(gap))
        .children(levels.map(|level| {
            let tall = (height * level).clamp(RESTING, height);
            div()
                .w(px(bar))
                .h(px(tall))
                .flex_shrink_0()
                .rounded_full()
                .bg(color)
                .into_any_element()
        }))
        .into_any_element()
}

#[cfg(test)]
mod tests {
    use super::{BarState, BARS};
    use jiyin_player::BANDS;
    use std::time::{Duration, Instant};

    #[test]
    fn bars_rise_fast_fall_slow_and_rest_dark() {
        let mut bars = BarState::default();
        let start = Instant::now();
        let mut target = [0.; BANDS];
        target[0..6].fill(0.5);
        // The first frame takes 16 ms: up by 18 * .016 of the way.
        bars.step(start, target, true);
        let risen = bars.group(0, 6);
        assert!((risen - 0.5 * 18. * 0.016).abs() < 1e-4, "risen {risen}");
        // More frames bring them all the way up without passing the target.
        let mut now = start;
        for _ in 0..60 {
            now += Duration::from_millis(16);
            bars.step(now, target, true);
        }
        assert!((bars.group(0, 6) - 0.5).abs() < 1e-3);
        // Nothing live falls back by 6 a second, not 18.
        let before = bars.group(0, 6);
        bars.step(now + Duration::from_millis(16), target, false);
        let after = bars.group(0, 6);
        assert!((before - after - before * 6. * 0.016).abs() < 1e-3);
        // A long gap steps by 16 ms rather than the whole time away.
        bars.step(now + Duration::from_secs(5), target, false);
        assert!((after - bars.group(0, 6) - after * 6. * 0.016).abs() < 1e-3);
        // Falling settles to darkness.
        now += Duration::from_secs(6);
        for _ in 0..120 {
            now += Duration::from_millis(16);
            bars.step(now, target, false);
        }
        assert!(!bars.active());
        assert!(bars.levels().iter().all(|&level| level < 0.01));
    }

    #[test]
    fn the_bars_shape_their_levels_and_keep_low_ones_from_vanishing() {
        let mut bars = BarState::default();
        let mut target = [0.; BANDS];
        for (i, sample) in target.iter_mut().enumerate() {
            *sample = (i + 1) as f32 / BANDS as f32;
        }
        bars.step(Instant::now(), target, true);
        let levels = bars.levels();
        assert_eq!(levels.len(), BARS);
        // Each of four bars averages six bands, squares loudly and caps at 1.
        assert!(levels.windows(2).all(|pair| pair[1] >= pair[0]));
        assert!(levels[0] > 0. && levels.windows(2).all(|pair| pair[1] <= 1.));
    }
}
