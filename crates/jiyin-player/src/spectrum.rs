//! The spectrum of what plays, measured in chunks of `FFT_SIZE` frames as
//! the decoder hands samples to the output, as `spectrum` in MyGo's
//! `internal/player/stream.go` measures it for the visualizers: 24 bands
//! spaced evenly in pitch from 40 Hz to 14 kHz, each scaled from -60 to
//! -8 dB, with higher bands tilted up as the ear hears them.

use rodio::source::SeekError;
use rodio::{ChannelCount, Sample, SampleRate, Source};
use std::sync::{Arc, Mutex};
use std::time::Duration;

/// How many bands the visualizers read, as `Bands` in `stream.go`.
pub const BANDS: usize = 24;

/// How many frames one measured chunk holds, as `fftSize` in `stream.go`.
pub(crate) const FFT_SIZE: usize = 1024;

/// The spectrum of one stream, keeping the bands of the last chunk decoded.
pub(crate) struct Spectrum {
    window: Vec<f32>,
    edges: [usize; BANDS + 1],
    latest: Mutex<Latest>,
}

struct Latest {
    bands: [f32; BANDS],
    measured: bool,
}

impl Spectrum {
    pub(crate) fn new(rate: u32) -> Self {
        let window: Vec<f32> = (0..FFT_SIZE)
            .map(|i| {
                (0.5 - 0.5 * (2. * std::f64::consts::PI * i as f64 / (FFT_SIZE - 1) as f64).cos())
                    as f32
            })
            .collect();
        let rate = rate.max(1) as f64;
        let mut edges = [0usize; BANDS + 1];
        let lo = 40f64.ln();
        let hi = 14000f64.ln();
        for (i, edge) in edges.iter_mut().enumerate() {
            let f = (lo + (hi - lo) * i as f64 / BANDS as f64).exp();
            *edge = ((f * FFT_SIZE as f64 / rate) as isize)
                .clamp(1, (FFT_SIZE / 2 - 1) as isize) as usize;
        }
        for i in 1..=BANDS {
            edges[i] = edges[i].max(edges[i - 1] + 1);
        }
        Self {
            window,
            edges,
            latest: Mutex::new(Latest {
                bands: [0.; BANDS],
                measured: false,
            }),
        }
    }

    /// Measures one chunk's mono samples into the bands, as `analyze` in
    /// `stream.go` does.
    pub(crate) fn feed_chunk(&self, chunk: &[f32]) {
        if chunk.len() < FFT_SIZE {
            return;
        }
        let mut x: Vec<Complex> = (0..FFT_SIZE)
            .map(|i| Complex {
                re: chunk[i] as f64 * self.window[i] as f64,
                im: 0.,
            })
            .collect();
        fft(&mut x);
        let mut bands = [0f32; BANDS];
        for (b, band) in bands.iter_mut().enumerate() {
            let from = self.edges[b];
            let to = self.edges[b + 1];
            let mut sum = 0f64;
            for k in from..to {
                sum += (x[k].re * x[k].re + x[k].im * x[k].im).sqrt();
            }
            let count = to.saturating_sub(from).max(1);
            let mut mag = sum / count as f64 / (FFT_SIZE as f64 / 4.);
            // Higher bands carry less energy: tilt them up, as the ear hears.
            mag *= 1. + b as f64 / 6.;
            let db = 20. * (mag + 1e-9).log10();
            *band = ((db + 60.) / 52.).clamp(0., 1.) as f32;
        }
        if let Ok(mut latest) = self.latest.lock() {
            latest.bands = bands;
            latest.measured = true;
        }
    }

    /// The bands of the last chunk, and whether one has been measured yet.
    pub(crate) fn latest(&self) -> ([f32; BANDS], bool) {
        match self.latest.lock() {
            Ok(latest) => (latest.bands, latest.measured),
            Err(_) => ([0.; BANDS], false),
        }
    }

    /// Forgets what was measured, as a seek lands somewhere else.
    pub(crate) fn clear(&self) {
        if let Ok(mut latest) = self.latest.lock() {
            latest.bands = [0.; BANDS];
            latest.measured = false;
        }
    }
}

/// A decoded stream measured into bands as the output pulls it, its samples
/// handed on untouched.
pub(crate) struct Metered<S> {
    inner: S,
    spectrum: Arc<Spectrum>,
    channels: usize,
    channel: usize,
    sum: f32,
    chunk: Vec<f32>,
}

impl<S> Metered<S>
where
    S: Source<Item = Sample>,
{
    pub(crate) fn new(inner: S, spectrum: Arc<Spectrum>, channels: usize) -> Self {
        Self {
            inner,
            spectrum,
            channels: channels.max(1),
            channel: 0,
            sum: 0.,
            chunk: Vec::with_capacity(FFT_SIZE),
        }
    }
}

impl<S> Iterator for Metered<S>
where
    S: Source<Item = Sample>,
{
    type Item = Sample;

    fn next(&mut self) -> Option<Sample> {
        let sample = self.inner.next()?;
        self.sum += sample;
        self.channel += 1;
        if self.channel >= self.channels {
            self.chunk.push(self.sum / self.channels as f32);
            self.sum = 0.;
            self.channel = 0;
            if self.chunk.len() == FFT_SIZE {
                self.spectrum.feed_chunk(&self.chunk);
                self.chunk.clear();
            }
        }
        Some(sample)
    }
}

impl<S> Source for Metered<S>
where
    S: Source<Item = Sample>,
{
    fn current_span_len(&self) -> Option<usize> {
        self.inner.current_span_len()
    }

    fn channels(&self) -> ChannelCount {
        self.inner.channels()
    }

    fn sample_rate(&self) -> SampleRate {
        self.inner.sample_rate()
    }

    fn total_duration(&self) -> Option<Duration> {
        self.inner.total_duration()
    }

    fn try_seek(&mut self, pos: Duration) -> Result<(), SeekError> {
        let result = self.inner.try_seek(pos);
        if result.is_ok() {
            self.channel = 0;
            self.sum = 0.;
            self.chunk.clear();
            self.spectrum.clear();
        }
        result
    }
}

#[derive(Clone, Copy)]
struct Complex {
    re: f64,
    im: f64,
}

impl Complex {
    fn add(self, other: Self) -> Self {
        Self {
            re: self.re + other.re,
            im: self.im + other.im,
        }
    }

    fn sub(self, other: Self) -> Self {
        Self {
            re: self.re - other.re,
            im: self.im - other.im,
        }
    }

    fn mul(self, other: Self) -> Self {
        Self {
            re: self.re * other.re - self.im * other.im,
            im: self.re * other.im + self.im * other.re,
        }
    }
}

/// Transforms `x` in place, `x.len()` a power of two, as `fft` in
/// `stream.go` does.
fn fft(x: &mut [Complex]) {
    let n = x.len();
    let mut j = 0usize;
    for i in 1..n {
        let mut bit = n >> 1;
        while j & bit != 0 {
            j ^= bit;
            bit >>= 1;
        }
        j ^= bit;
        if i < j {
            x.swap(i, j);
        }
    }
    let mut len = 2usize;
    while len <= n {
        let angle = -2. * std::f64::consts::PI / len as f64;
        let step = Complex {
            re: angle.cos(),
            im: angle.sin(),
        };
        for start in (0..n).step_by(len) {
            let mut w = Complex { re: 1., im: 0. };
            for k in 0..len / 2 {
                let a = x[start + k];
                let b = x[start + k + len / 2].mul(w);
                x[start + k] = a.add(b);
                x[start + k + len / 2] = a.sub(b);
                w = w.mul(step);
            }
        }
        len <<= 1;
    }
}

#[cfg(test)]
mod tests {
    use super::{fft, Complex, Metered, Spectrum, BANDS, FFT_SIZE};
    use rodio::{Sample, Source};
    use std::sync::Arc;

    fn tone(rate: u32, hz: f32, loudness: f32, len: usize) -> Vec<f32> {
        (0..len)
            .map(|i| {
                loudness
                    * (2. * std::f32::consts::PI * hz * i as f32 / rate as f32).sin()
            })
            .collect()
    }

    #[test]
    fn a_tone_lights_the_bands_near_its_pitch_and_leaves_the_high_ones_dark() {
        let rate = 48000;
        let spectrum = Spectrum::new(rate);
        assert_eq!(spectrum.latest(), ([0.; BANDS], false));
        let samples = tone(rate, 440., 0.8, FFT_SIZE * 3);
        for chunk in samples.chunks_exact(FFT_SIZE) {
            spectrum.feed_chunk(chunk);
        }
        let (bands, measured) = spectrum.latest();
        assert!(measured);
        let (loudest, value) = bands
            .iter()
            .copied()
            .enumerate()
            .max_by(|a, b| a.1.partial_cmp(&b.1).unwrap())
            .unwrap();
        // 440 Hz falls in the tenth band of 24 spaced 40 Hz to 14 kHz.
        assert!((9..=10).contains(&loudest), "loudest band {loudest}");
        assert!(value > 0.3, "loudest band {value}");
        assert!(bands[20] < 0.05, "high band {}", bands[20]);
    }

    #[test]
    fn silence_measures_dark_everywhere() {
        let spectrum = Spectrum::new(44100);
        spectrum.feed_chunk(&[0.; FFT_SIZE]);
        let (bands, measured) = spectrum.latest();
        assert!(measured);
        assert!(bands.iter().all(|&band| band == 0.));
    }

    #[test]
    fn the_transform_finds_a_sine_bin() {
        let samples = tone(1024, 100., 1., FFT_SIZE);
        let mut x: Vec<Complex> = samples
            .iter()
            .map(|&v| Complex {
                re: v as f64,
                im: 0.,
            })
            .collect();
        fft(&mut x);
        let (loudest, _) = x[..FFT_SIZE / 2]
            .iter()
            .enumerate()
            .map(|(k, c)| (k, c.re * c.re + c.im * c.im))
            .fold((0, 0.), |best, now| if now.1 > best.1 { now } else { best });
        assert_eq!(loudest, 100);
    }

    struct Counted {
        left: usize,
        channel: usize,
    }

    impl Iterator for Counted {
        type Item = Sample;
        fn next(&mut self) -> Option<Sample> {
            if self.left == 0 {
                return None;
            }
            self.left -= 1;
            let sample = if self.channel == 0 { 0.5 } else { 0.25 };
            self.channel ^= 1;
            Some(sample)
        }
    }

    impl Source for Counted {
        fn current_span_len(&self) -> Option<usize> {
            Some(self.left)
        }
        fn channels(&self) -> rodio::ChannelCount {
            std::num::NonZero::new(2).unwrap()
        }
        fn sample_rate(&self) -> rodio::SampleRate {
            std::num::NonZero::new(48000).unwrap()
        }
        fn total_duration(&self) -> Option<std::time::Duration> {
            None
        }
    }

    #[test]
    fn the_sampler_hands_every_sample_on_and_measures_a_full_chunk() {
        let spectrum = Arc::new(Spectrum::new(48000));
        let source = Counted {
            left: FFT_SIZE * 2,
            channel: 0,
        };
        let mut metered = Metered::new(source, spectrum.clone(), 2);
        let first = metered.next().unwrap();
        assert_eq!(first, 0.5);
        assert!(!spectrum.latest().1);
        let mut consumed = 1;
        while let Some(sample) = metered.next() {
            if consumed % 2 == 0 {
                assert_eq!(sample, 0.5);
            } else {
                assert_eq!(sample, 0.25);
            }
            consumed += 1;
        }
        assert_eq!(consumed, FFT_SIZE * 2);
        assert!(spectrum.latest().1);
        // A mono DC-like average carries its energy low, not high.
        let (bands, _) = spectrum.latest();
        assert!(bands[0] > bands[BANDS - 1]);
    }
}
