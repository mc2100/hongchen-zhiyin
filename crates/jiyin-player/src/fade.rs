//! Fading the music out and in as it pauses and resumes, translated from
//! MyGo Music's `internal/player/fade.go`.

use std::time::{Duration, Instant};

/// How long pausing and resuming fade the music out and in.
pub(crate) const FADE_OUT: Duration = Duration::from_millis(180);
pub(crate) const FADE_IN: Duration = Duration::from_millis(260);

/// The listener's volume and the track's gain, together, times a level that
/// fades as playback pauses and resumes.
#[derive(Debug)]
pub(crate) struct Fader {
    gain: f32,
    from: f32,
    to: f32,
    start: Instant,
    dur: Duration,
}

impl Default for Fader {
    fn default() -> Self {
        Self {
            gain: 1.0,
            from: 1.0,
            to: 1.0,
            start: Instant::now(),
            dur: Duration::ZERO,
        }
    }
}

impl Fader {
    /// The level at `now`, easing in and out.
    pub(crate) fn level_at(&self, now: Instant) -> f32 {
        let t = if self.dur > Duration::ZERO {
            (now.saturating_duration_since(self.start).as_secs_f64() / self.dur.as_secs_f64())
                .min(1.0) as f32
        } else {
            1.0
        };
        self.from + (self.to - self.from) * (0.5 - 0.5 * (std::f32::consts::PI * t).cos())
    }

    pub(crate) fn level(&self) -> f32 {
        self.level_at(Instant::now())
    }

    /// The volume to play at now: the gain times the faded level.
    pub(crate) fn volume(&self) -> f32 {
        self.gain * self.level()
    }

    pub(crate) fn set_gain(&mut self, gain: f32) {
        self.gain = gain;
    }

    /// Starts the level at `level`, without fading.
    pub(crate) fn attach(&mut self, level: f32) {
        self.attach_at(level, Instant::now());
    }

    fn attach_at(&mut self, level: f32, now: Instant) {
        self.from = level;
        self.to = level;
        self.start = now;
        self.dur = Duration::ZERO;
    }

    /// Ramps the level from where it is now to `to`, over `dur` at most.
    pub(crate) fn fade(&mut self, to: f32, dur: Duration) {
        self.fade_at(to, dur, Instant::now());
    }

    fn fade_at(&mut self, to: f32, dur: Duration, now: Instant) {
        let from = self.level_at(now);
        // Part of the way already: the rest of the time.
        let span = (to - from).abs();
        let dur = if span < 1.0 {
            dur.mul_f64(span as f64)
        } else {
            dur
        };
        self.from = from;
        self.to = to;
        self.start = now;
        self.dur = dur;
    }

    /// Whether the level is at nothing, faded out.
    pub(crate) fn silent(&self) -> bool {
        self.silent_at(Instant::now())
    }

    fn silent_at(&self, now: Instant) -> bool {
        self.level_at(now) == 0.0
    }

    /// Whether a fade is still on its way.
    pub(crate) fn fading(&self) -> bool {
        self.fading_at(Instant::now())
    }

    fn fading_at(&self, now: Instant) -> bool {
        self.dur > Duration::ZERO && now.saturating_duration_since(self.start) < self.dur
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pausing_fades_out_and_resuming_fades_in() {
        let mut fader = Fader::default();
        let t0 = Instant::now();
        fader.attach_at(1.0, t0);
        assert_eq!(fader.level_at(t0), 1.0);
        fader.fade_at(0.0, FADE_OUT, t0);
        assert_eq!(fader.level_at(t0), 1.0);
        assert!((fader.level_at(t0 + FADE_OUT / 2) - 0.5).abs() < 0.01);
        assert!(fader.silent_at(t0 + FADE_OUT));
        assert!(!fader.fading_at(t0 + FADE_OUT));
        fader.fade_at(1.0, FADE_IN, t0 + FADE_OUT);
        assert_eq!(fader.level_at(t0 + FADE_OUT + FADE_IN), 1.0);
        assert!((fader.level_at(t0 + FADE_OUT + FADE_IN / 2) - 0.5).abs() < 0.01);
    }

    #[test]
    fn a_fade_from_partway_takes_only_the_rest() {
        let mut fader = Fader::default();
        let t0 = Instant::now();
        fader.attach_at(1.0, t0);
        fader.fade_at(0.0, FADE_OUT, t0);
        let turned = t0 + FADE_OUT / 2;
        let level = fader.level_at(turned);
        assert!(level > 0.0 && level < 1.0);
        fader.fade_at(1.0, FADE_IN, turned);
        assert!((fader.level_at(turned) - level).abs() < 0.001);
        // It started partway there, so the rest takes the rest of the time.
        assert_eq!(fader.level_at(turned + FADE_IN), 1.0);
        let rest = FADE_IN.mul_f64((1.0 - level) as f64);
        let half = fader.level_at(turned + rest / 2);
        assert!(half > level && half < 1.0);
        assert!(fader.fading_at(turned + rest / 2));
        assert!(!fader.fading_at(turned + rest));
    }

    #[test]
    fn the_gain_rides_on_the_faded_level() {
        let mut fader = Fader::default();
        fader.attach(1.0);
        fader.set_gain(0.64);
        assert_eq!(fader.volume(), 0.64);
        let t0 = Instant::now();
        fader.fade_at(0.0, FADE_OUT, t0);
        assert_eq!(fader.level_at(t0) * 0.64, 0.64);
        assert!(fader.level_at(t0 + FADE_OUT / 2) * 0.64 < 0.64);
    }
}
