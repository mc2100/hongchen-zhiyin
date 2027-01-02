//! The spectrum of what plays, measured in chunks of `FFT_SIZE` frames as
//! the decoder hands samples to the output, as `spectrum` in MyGo's
//! `internal/player/stream.go` measures it for the visualizers: 24 bands
//! spaced evenly in pitch from 40 Hz to 14 kHz, each scaled from -60 to
//! -8 dB, with higher bands tilted up as the ear hears them.
//!
//! R2-3: the audio callback thread only mixes to mono and hands each chunk
//! to a bounded channel; the FFT and chroma analysis run on a dedicated
//! `jiyin-spectrum` worker thread. The synchronous [`Spectrum::feed_chunk`]
//! path is kept for the offline file analysis and the unit tests.

use rodio::source::SeekError;
use rodio::{ChannelCount, Sample, SampleRate, Source};
use std::collections::VecDeque;
use std::path::Path;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::mpsc::{sync_channel, Receiver, SyncSender, TrySendError};
use std::sync::{Arc, Mutex, Weak};
use std::time::Duration;

/// How many bands the visualizers read, as `Bands` in `stream.go`.
pub const BANDS: usize = 24;

/// How many frames one measured chunk holds, as `fftSize` in `stream.go`.
pub(crate) const FFT_SIZE: usize = 1024;

/// How many chunks the analysis channel can hold before the newest is
/// dropped. The audio thread never blocks on a full channel.
const RING_CAP: usize = 4;

/// Pitch-class table sentinel: this bin is outside the chroma hearing range.
const PC_SKIP: u8 = 255;

/// What the smart transition hears of a song as it plays: its tempo, and the
/// pitch class its key sits on.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Estimate {
    /// Beats per minute, when a steady pulse was heard.
    pub bpm: Option<f32>,
    /// Pitch class of the tonic, 0 = C.
    pub root: u8,
    pub minor: bool,
    /// How much the key stands out from the next best one, 0 to 1.
    pub key_conf: f32,
}

/// A chunk handed from the audio thread to the analysis thread. Closing the
/// channel signals the worker to exit; there is no explicit shutdown message.
enum Cmd {
    Chunk { epoch: u64, samples: Vec<f32> },
}

/// The spectrum of one stream, keeping the bands of the last chunk decoded,
/// and what the last few seconds of chunks say of tempo and key.
pub(crate) struct Spectrum {
    window: Vec<f32>,
    edges: [usize; BANDS + 1],
    rate: u32,
    latest: Mutex<Latest>,
    tempo: Mutex<Tempo>,
    /// Reused per chunk so the FFT no longer allocates a 16 KB vector ~40
    /// times a second. Only touched by the analysis thread (or by the
    /// synchronous offline caller), so the inner lock is uncontended.
    scratch: Mutex<Vec<Complex>>,
    /// Per-bin pitch class, precomputed from the sample rate; `PC_SKIP`
    /// marks bins outside the chroma range.
    pc_table: Vec<u8>,
    /// Highest bin that falls in the chroma hearing range.
    high_bin: usize,
    /// Onset-flux low band bins, precomputed from the sample rate.
    low_from: usize,
    low_to: usize,
    /// Generation bumped by [`Spectrum::clear`]; stale chunks queued before a
    /// seek are discarded by the analysis thread.
    epoch: AtomicU64,
    tx: Mutex<Option<SyncSender<Cmd>>>,
    rx: Mutex<Option<Receiver<Cmd>>>,
    thread: Mutex<Option<std::thread::JoinHandle<()>>>,
    /// True while the worker thread is alive, for lifecycle tests.
    running: AtomicBool,
    /// Chunks successfully handed to the analysis channel, for tests.
    sent: AtomicU64,
}

struct Latest {
    bands: [f32; BANDS],
    measured: bool,
}

/// Running notes for the tempo and key estimate: onsets of the low band for
/// the pulse, and how much energy each of the twelve pitch classes carried.
struct Tempo {
    /// Energy of the low band in the last chunk, for the onset flux.
    prev_low: f32,
    /// Positive rises of the low band, one per chunk, newest last.
    flux: VecDeque<f32>,
    chroma: [f32; 12],
    chroma_total: f32,
    frames: u32,
}

/// Krumhansl's key profiles, from C up a major or natural minor scale.
const MAJOR: [f32; 12] = [
    6.35, 2.23, 3.48, 2.33, 4.38, 4.09, 2.52, 5.19, 2.39, 3.66, 2.29, 2.88,
];
const MINOR: [f32; 12] = [
    6.33, 2.68, 3.52, 5.38, 2.60, 3.53, 2.54, 4.75, 3.98, 2.69, 3.34, 3.17,
];

/// How many chunks of onset flux are kept: about twelve seconds at 44.1 kHz.
const FLUX_KEEP: usize = 512;
/// Enough chunks heard for from there on to say something of tempo and key.
const MIN_FRAMES: u32 = 64;

impl Spectrum {
    pub(crate) fn new(rate: u32) -> Self {
        let window: Vec<f32> = (0..FFT_SIZE)
            .map(|i| {
                (0.5 - 0.5 * (2. * std::f32::consts::PI * i as f32 / (FFT_SIZE - 1) as f32).cos())
                    as f32
            })
            .collect();
        let rate_raw = rate.max(1);
        let rate_f64 = rate_raw as f64;
        let mut edges = [0usize; BANDS + 1];
        let lo = 40f64.ln();
        let hi = 14000f64.ln();
        for (i, edge) in edges.iter_mut().enumerate() {
            let f = (lo + (hi - lo) * i as f64 / BANDS as f64).exp();
            *edge = ((f * FFT_SIZE as f64 / rate_f64) as isize)
                .clamp(1, (FFT_SIZE / 2 - 1) as isize) as usize;
        }
        for i in 1..=BANDS {
            edges[i] = edges[i].max(edges[i - 1] + 1);
        }

        let half = FFT_SIZE / 2 - 1;
        let mut pc_table = vec![PC_SKIP; half + 1];
        let mut high_bin = 1usize;
        for k in 1..=half {
            let f = k as f32 * rate_raw as f32 / FFT_SIZE as f32;
            if (55.0..=4000.0).contains(&f) {
                let midi = 69. + 12. * (f / 440.).log2();
                let pc = ((midi.round() as i32 % 12) + 12) % 12;
                pc_table[k] = pc as u8;
                high_bin = k;
            }
        }
        let low_from = ((30. * FFT_SIZE as f64 / rate_f64) as usize).clamp(1, half);
        let low_to = ((180. * FFT_SIZE as f64 / rate_f64) as usize).clamp(low_from, half);

        let (tx, rx) = sync_channel(RING_CAP);
        Self {
            window,
            edges,
            rate: rate_raw,
            latest: Mutex::new(Latest {
                bands: [0.; BANDS],
                measured: false,
            }),
            tempo: Mutex::new(Tempo {
                prev_low: 0.,
                flux: VecDeque::with_capacity(FLUX_KEEP),
                chroma: [0.; 12],
                chroma_total: 0.,
                frames: 0,
            }),
            scratch: Mutex::new(Vec::with_capacity(FFT_SIZE)),
            pc_table,
            high_bin,
            low_from,
            low_to,
            epoch: AtomicU64::new(0),
            tx: Mutex::new(Some(tx)),
            rx: Mutex::new(Some(rx)),
            thread: Mutex::new(None),
            running: AtomicBool::new(false),
            sent: AtomicU64::new(0),
        }
    }

    /// Starts the dedicated analysis thread the first time a [`Metered`]
    /// shares this spectrum. Multiple metered instances on the same
    /// [`Arc<Spectrum>`] reuse the one worker.
    pub(crate) fn start_analysis(self: &Arc<Self>) {
        let mut guard = self.thread.lock().unwrap_or_else(|e| e.into_inner());
        if guard.is_some() {
            return;
        }
        let rx = {
            let mut rx_guard = self.rx.lock().unwrap_or_else(|e| e.into_inner());
            rx_guard.take()
        };
        let Some(rx) = rx else { return };
        let weak = Arc::downgrade(self);
        let handle = std::thread::Builder::new()
            .name("jiyin-spectrum".to_string())
            .spawn(move || analysis_loop(weak, rx))
            .ok();
        if handle.is_some() {
            self.running.store(true, Ordering::Relaxed);
        }
        *guard = handle;
    }

    /// Measures one chunk's mono samples inline, as `analyze` in `stream.go`
    /// does. Used by the offline file analysis and the tests; the playback
    /// path goes through [`Spectrum::push_chunk`] instead.
    pub(crate) fn feed_chunk(&self, chunk: &[f32]) {
        self.analyze(chunk);
    }

    /// Hands one mono chunk to the analysis thread. The audio thread only
    /// copies the chunk into the channel: on a full channel the newest chunk
    /// is dropped instead of blocking, and a disconnected receiver is a
    /// no-op.
    fn push_chunk(&self, chunk: &[f32]) {
        if chunk.len() < FFT_SIZE {
            return;
        }
        let epoch = self.epoch.load(Ordering::Relaxed);
        let msg = Cmd::Chunk {
            epoch,
            samples: chunk.to_vec(),
        };
        let Ok(guard) = self.tx.lock() else { return };
        let Some(tx) = guard.as_ref() else { return };
        match tx.try_send(msg) {
            Ok(()) => {
                self.sent.fetch_add(1, Ordering::Relaxed);
            }
            Err(TrySendError::Full(_)) => {}
            Err(TrySendError::Disconnected(_)) => {}
        }
    }

    /// Chunks successfully handed to the analysis channel (tests only).
    #[cfg(test)]
    pub(crate) fn sent_chunks(&self) -> u64 {
        self.sent.load(Ordering::Relaxed)
    }

    /// Measures one chunk's mono samples into the bands, on the analysis
    /// thread or the synchronous offline caller.
    fn analyze(&self, chunk: &[f32]) {
        if chunk.len() < FFT_SIZE {
            return;
        }
        let mut scratch = self.scratch.lock().unwrap_or_else(|e| e.into_inner());
        scratch.clear();
        scratch.reserve(FFT_SIZE);
        scratch.extend((0..FFT_SIZE).map(|i| Complex {
            re: chunk[i] * self.window[i],
            im: 0.,
        }));
        fft(&mut scratch);
        let x = &scratch;
        let mut bands = [0f32; BANDS];
        for (b, band) in bands.iter_mut().enumerate() {
            let from = self.edges[b];
            let to = self.edges[b + 1];
            let mut sum = 0f32;
            for k in from..to {
                sum += magnitude(x[k]);
            }
            let count = to.saturating_sub(from).max(1);
            let mut mag = sum / count as f32 / (FFT_SIZE as f32 / 4.);
            // Higher bands carry less energy: tilt them up, as the ear hears.
            mag *= 1. + b as f32 / 6.;
            let db = 20. * (mag + 1e-9).log10();
            *band = ((db + 60.) / 52.).clamp(0., 1.);
        }
        if let Ok(mut latest) = self.latest.lock() {
            latest.bands = bands;
            latest.measured = true;
        }
        self.hear(&scratch);
    }

    /// Notes one chunk for the tempo and key estimate: the low band's energy
    /// rise for the pulse, and the pitch classes its harmonics fall on.
    fn hear(&self, x: &[Complex]) {
        let mut low = 0f32;
        for k in self.low_from..=self.low_to {
            low += magnitude(x[k]);
        }
        let Ok(mut tempo) = self.tempo.lock() else { return };
        let rise = (low - tempo.prev_low).max(0.);
        tempo.prev_low = low;
        if tempo.flux.len() == FLUX_KEEP {
            tempo.flux.pop_front();
        }
        tempo.flux.push_back(rise);
        let mut chroma = [0f32; 12];
        for k in 1..=self.high_bin {
            let pc = self.pc_table[k];
            if pc == PC_SKIP {
                continue;
            }
            let mag = magnitude(x[k]);
            if mag <= 1e-4 {
                continue;
            }
            chroma[pc as usize] += mag;
        }
        let add_total: f32 = chroma.iter().sum();
        for (sum, add) in tempo.chroma.iter_mut().zip(chroma) {
            *sum += add;
        }
        tempo.chroma_total += add_total;
        tempo.frames += 1;
    }

    /// What the last few seconds of chunks say of tempo and key, once enough
    /// have been heard.
    pub(crate) fn estimate(&self) -> Option<Estimate> {
        let tempo = self.tempo.lock().ok()?;
        if tempo.frames < MIN_FRAMES {
            return None;
        }
        let bpm = estimate_bpm(&tempo.flux, self.rate);
        let (root, minor, key_conf) = estimate_key(tempo.chroma, tempo.chroma_total);
        Some(Estimate {
            bpm,
            root,
            minor,
            key_conf,
        })
    }

    /// Forgets what was heard of tempo and key, as a seek lands somewhere else.
    fn clear_tempo(&self) {
        if let Ok(mut tempo) = self.tempo.lock() {
            tempo.prev_low = 0.;
            tempo.flux.clear();
            tempo.chroma = [0.; 12];
            tempo.chroma_total = 0.;
            tempo.frames = 0;
        }
    }

    /// The bands of the last chunk, and whether one has been measured yet.
    pub(crate) fn latest(&self) -> ([f32; BANDS], bool) {
        match self.latest.lock() {
            Ok(latest) => (latest.bands, latest.measured),
            Err(_) => ([0.; BANDS], false),
        }
    }

    /// Forgets what was measured, as a seek lands somewhere else. Bumps the
    /// generation so chunks still queued from before the seek are discarded
    /// by the analysis thread instead of polluting the new position.
    pub(crate) fn clear(&self) {
        self.epoch.fetch_add(1, Ordering::Relaxed);
        if let Ok(mut latest) = self.latest.lock() {
            latest.bands = [0.; BANDS];
            latest.measured = false;
        }
        self.clear_tempo();
    }
}

impl Drop for Spectrum {
    fn drop(&mut self) {
        // Closing the sender wakes the worker out of `recv`; the handle is
        // joined here so the analysis thread never outlives the spectrum.
        if let Ok(mut guard) = self.tx.lock() {
            *guard = None;
        }
        if let Ok(mut guard) = self.thread.lock() {
            if let Some(handle) = guard.take() {
                let _ = handle.join();
            }
        }
    }
}

/// Worker loop: receives chunks and runs the FFT/chroma analysis off the
/// audio thread.
fn analysis_loop(weak: Weak<Spectrum>, rx: Receiver<Cmd>) {
    while let Ok(cmd) = rx.recv() {
        let Some(spec) = weak.upgrade() else { break };
        match cmd {
            Cmd::Chunk { epoch, samples } => {
                if epoch == spec.epoch.load(Ordering::Relaxed) {
                    spec.analyze(&samples);
                }
            }
        }
    }
    if let Some(spec) = weak.upgrade() {
        spec.running.store(false, Ordering::Relaxed);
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
        spectrum.start_analysis();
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
                self.spectrum.push_chunk(&self.chunk);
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
    re: f32,
    im: f32,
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

fn magnitude(c: Complex) -> f32 {
    (c.re * c.re + c.im * c.im).sqrt()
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
        let angle = -2. * std::f32::consts::PI / len as f32;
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

/// Tempo in beats per minute from the onset flux, by autocorrelation over
/// lags from 55 to 200, favouring a walking pace and the score of the
/// multiples of the lag, then refined to a fraction of a chunk.
fn estimate_bpm(flux: &VecDeque<f32>, rate: u32) -> Option<f32> {
    let n = flux.len();
    if n < 96 {
        return None;
    }
    let mean = flux.iter().sum::<f32>() / n as f32;
    let x: Vec<f32> = flux.iter().map(|value| value - mean).collect();
    let energy = x.iter().map(|value| value * value).sum::<f32>();
    if energy <= 1e-6 || !energy.is_finite() {
        return None;
    }
    let hop = rate as f32 / FFT_SIZE as f32; // chunks per second
    if hop <= 0. {
        return None;
    }
    let min_lag = ((60. / 200. * hop).floor() as usize).max(1);
    let max_lag = ((60. / 55. * hop).ceil() as usize).min(n / 2);
    if max_lag <= min_lag + 2 {
        return None;
    }
    let ac = |lag: usize| -> f32 {
        if lag == 0 || lag >= n {
            return 0.;
        }
        let mut sum = 0f32;
        for i in lag..n {
            sum += x[i] * x[i - lag];
        }
        sum / (energy * (n - lag) as f32 / n as f32).max(1e-9)
    };
    let mut best_lag = 0usize;
    let mut best_score = f32::MIN;
    for lag in min_lag..=max_lag {
        let bpm = 60. * hop / lag as f32;
        let prior = 0.55 + 0.45 * (-0.5 * ((bpm - 120.) / 55.).powi(2)).exp();
        let mut score = ac(lag) * prior;
        if lag * 2 <= max_lag.min(n / 2) {
            score += 0.35 * ac(lag * 2);
        }
        if lag * 3 <= max_lag.min(n / 2) {
            score += 0.15 * ac(lag * 3);
        }
        if score > best_score {
            best_score = score;
            best_lag = lag;
        }
    }
    if best_lag == 0 || best_score < 0.1 {
        return None;
    }
    // Parabolic peaks: between two chunks, the pulse can sit on a fraction.
    let mut refined = best_lag as f32;
    if best_lag > min_lag && best_lag < max_lag {
        let before = ac(best_lag - 1);
        let here = ac(best_lag);
        let after = ac(best_lag + 1);
        let denom = before - 2. * here + after;
        if denom.abs() > 1e-6 {
            let shift = (0.5 * (before - after) / denom).clamp(-0.5, 0.5);
            refined += shift;
        }
    }
    let mut bpm = 60. * hop / refined;
    while bpm < 70. {
        bpm *= 2.;
    }
    while bpm > 190. {
        bpm /= 2.;
    }
    bpm.is_finite().then_some(bpm)
}

/// The key whose profile best matches the chroma heard: its tonic pitch
/// class, whether minor, and how far ahead of the next best it is.
fn estimate_key(chroma: [f32; 12], total: f32) -> (u8, bool, f32) {
    if total <= 1e-6 || !total.is_finite() {
        return (0, false, 0.);
    }
    let mut norm = [0f32; 12];
    for (slot, value) in norm.iter_mut().zip(chroma) {
        *slot = value / total;
    }
    let mut best = (0u8, false, f32::MIN);
    let mut second = f32::MIN;
    for minor in [false, true] {
        let profile = if minor { MINOR } else { MAJOR };
        for root in 0..12u8 {
            let mut score = 0f32;
            for (j, weight) in profile.iter().enumerate() {
                score += norm[(root as usize + j) % 12] * weight;
            }
            if score > best.2 {
                if best.2 > second {
                    second = best.2;
                }
                best = (root, minor, score);
            } else if score > second {
                second = score;
            }
        }
    }
    let confidence = if best.2 > 1e-6 {
        ((best.2 - second) / best.2).clamp(0., 1.)
    } else {
        0.
    };
    (best.0, best.1, confidence)
}

/// Reads the first half minute of a song file on a background caller's
/// thread, to hear its tempo and key ahead of a smart transition.
pub(crate) fn analyze_file(path: &Path) -> Option<Estimate> {
    let file = std::fs::File::open(path).ok()?;
    let decoder = rodio::Decoder::new(std::io::BufReader::new(file)).ok()?;
    let rate = decoder.sample_rate().get();
    let channels = decoder.channels().get() as usize;
    let spectrum = Spectrum::new(rate);
    let limit = (rate as usize).saturating_mul(channels.max(1)).saturating_mul(30);
    let mut mono = Vec::with_capacity(FFT_SIZE);
    let mut sum = 0f32;
    let mut channel = 0usize;
    let mut seen = 0usize;
    for sample in decoder.take(limit) {
        sum += sample;
        channel += 1;
        seen += 1;
        if channel >= channels.max(1) {
            mono.push(sum / channels.max(1) as f32);
            sum = 0.;
            channel = 0;
            if mono.len() == FFT_SIZE {
                spectrum.feed_chunk(&mono);
                mono.clear();
            }
        }
    }
    if mono.len() == FFT_SIZE {
        spectrum.feed_chunk(&mono);
    }
    let _ = seen;
    spectrum.estimate()
}

#[cfg(test)]
mod tests {
    use super::{fft, Complex, Metered, Spectrum, BANDS, FFT_SIZE};
    use rodio::{Sample, Source};
    use std::sync::Arc;
    use std::time::{Duration, Instant};

    fn tone(rate: u32, hz: f32, loudness: f32, len: usize) -> Vec<f32> {
        (0..len)
            .map(|i| {
                loudness
                    * (2. * std::f32::consts::PI * hz * i as f32 / rate as f32).sin()
            })
            .collect()
    }

    /// Polls until the analysis thread has measured at least one chunk, or the
    /// two-second deadline passes.
    fn wait_measured(spectrum: &Spectrum) {
        let deadline = Instant::now() + Duration::from_secs(2);
        while !spectrum.latest().1 {
            if Instant::now() >= deadline {
                break;
            }
            std::thread::sleep(Duration::from_millis(5));
        }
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
                re: v,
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
        wait_measured(&spectrum);
        assert!(spectrum.latest().1);
        // A mono DC-like average carries its energy low, not high.
        let (bands, _) = spectrum.latest();
        assert!(bands[0] > bands[BANDS - 1]);
    }

    #[test]
    fn a_pulse_at_a_hundred_and_twenty_is_heard_as_such() {
        // 43008 / 1024 = 42 chunks a second, so 120 BPM is one click every
        // 21 chunks exactly.
        let rate = 43008;
        let spectrum = Spectrum::new(rate);
        let click = tone(rate, 80., 0.9, FFT_SIZE);
        let silence = vec![0f32; FFT_SIZE];
        for i in 0..240 {
            if i % 21 == 0 {
                spectrum.feed_chunk(&click);
            } else {
                spectrum.feed_chunk(&silence);
            }
        }
        let heard = spectrum.estimate().expect("nothing was heard");
        let bpm = heard.bpm.expect("no tempo was heard");
        assert!((bpm - 120.).abs() < 3., "bpm {bpm}");
    }

    #[test]
    fn a_steady_a_is_keyed_on_a() {
        let rate = 44100;
        let spectrum = Spectrum::new(rate);
        let samples = tone(rate, 440., 0.8, FFT_SIZE);
        for _ in 0..80 {
            spectrum.feed_chunk(&samples);
        }
        let heard = spectrum.estimate().expect("nothing was heard");
        assert_eq!(heard.root, 9, "root {heard:?}");
        assert!((0. ..=1.).contains(&heard.key_conf), "confidence {}", heard.key_conf);
    }

    /// A mono sample sequence that implements rodio's `Source` for the async
    /// playback-path tests.
    struct Seq {
        samples: Vec<f32>,
        idx: usize,
        rate: u32,
    }

    impl Iterator for Seq {
        type Item = Sample;
        fn next(&mut self) -> Option<Sample> {
            let value = *self.samples.get(self.idx)?;
            self.idx += 1;
            Some(value)
        }
    }

    impl Source for Seq {
        fn current_span_len(&self) -> Option<usize> {
            Some(self.samples.len() - self.idx)
        }
        fn channels(&self) -> rodio::ChannelCount {
            std::num::NonZero::new(1).unwrap()
        }
        fn sample_rate(&self) -> rodio::SampleRate {
            std::num::NonZero::new(self.rate).unwrap()
        }
        fn total_duration(&self) -> Option<std::time::Duration> {
            None
        }
    }

    #[test]
    fn async_analysis_matches_the_synchronous_feed() {
        let rate = 48000;
        let samples = tone(rate, 440., 0.8, FFT_SIZE * 3);

        // Synchronous reference: analyze inline.
        let reference = Spectrum::new(rate);
        for chunk in samples.chunks_exact(FFT_SIZE) {
            reference.feed_chunk(chunk);
        }
        let (ref_bands, _) = reference.latest();

        // Async: the Metered playback path hands chunks to the worker thread.
        let async_spec = Arc::new(Spectrum::new(rate));
        let source = Seq {
            samples: samples.clone(),
            idx: 0,
            rate,
        };
        let mut metered = Metered::new(source, async_spec.clone(), 1);
        while metered.next().is_some() {}
        wait_measured(&async_spec);
        let (async_bands, measured) = async_spec.latest();
        assert!(measured);
        for (a, b) in async_bands.iter().zip(ref_bands.iter()) {
            assert!((a - b).abs() <= 0.02, "band {a} vs reference {b}");
        }
    }

    #[test]
    fn next_on_the_audio_path_hands_chunks_off_without_running_fft_inline() {
        let rate = 48000;
        let spectrum = Arc::new(Spectrum::new(rate));
        let samples = tone(rate, 440., 0.8, FFT_SIZE * 8);
        let source = Seq {
            samples,
            idx: 0,
            rate,
        };
        let mut metered = Metered::new(source, spectrum.clone(), 1);
        let start = Instant::now();
        while metered.next().is_some() {}
        let elapsed = start.elapsed();
        // The drain only mixes mono and pushes chunks; it must finish far
        // faster than eight inline FFTs would.
        assert!(elapsed < Duration::from_millis(100), "elapsed {elapsed:?}");
        // Chunks were actually delivered to the analysis channel. The channel
        // holds only RING_CAP chunks; overflow drops the newest, so the count
        // sits between the capacity and the eight drained chunks.
        let sent = spectrum.sent_chunks();
        assert!(
            sent >= super::RING_CAP as u64 && sent <= 8,
            "chunks sent {sent}"
        );
        wait_measured(&spectrum);
        assert!(spectrum.latest().1);
    }

    #[test]
    fn overflowing_the_analysis_channel_does_not_block_or_panic() {
        let spectrum = Arc::new(Spectrum::new(48000));
        spectrum.start_analysis();
        let chunk = tone(48000, 220., 0.9, FFT_SIZE);
        for _ in 0..64 {
            spectrum.push_chunk(&chunk);
        }
        // At least the channel capacity worth of chunks was accepted; the
        // rest were dropped on a full channel without blocking.
        assert!(spectrum.sent_chunks() >= super::RING_CAP as u64);
        wait_measured(&spectrum);
        assert!(spectrum.latest().1);
    }

    #[test]
    fn dropping_the_spectrum_stops_the_analysis_thread() {
        let spectrum = Arc::new(Spectrum::new(48000));
        spectrum.start_analysis();
        assert!(spectrum.running.load(std::sync::atomic::Ordering::Relaxed));
        let weak = Arc::downgrade(&spectrum);
        drop(spectrum);
        // Drop joins the worker handle; reaching here means the thread exited
        // rather than hanging. The weak reference is gone with the spectrum.
        assert!(weak.upgrade().is_none());
    }

    #[test]
    fn chunks_queued_before_a_seek_do_not_pollute_after_clear() {
        let spectrum = Arc::new(Spectrum::new(48000));
        spectrum.start_analysis();
        let loud = tone(48000, 440., 0.9, FFT_SIZE);
        for _ in 0..4 {
            spectrum.push_chunk(&loud);
        }
        wait_measured(&spectrum);
        assert!(spectrum.latest().1);

        // Seek: clear bumps the generation; loud chunks still queued are stale.
        spectrum.clear();
        assert!(!spectrum.latest().1);

        let silence = vec![0f32; FFT_SIZE];
        for _ in 0..4 {
            spectrum.push_chunk(&silence);
        }
        let deadline = Instant::now() + Duration::from_secs(2);
        let mut bands = [0.; BANDS];
        let mut measured = false;
        while Instant::now() < deadline {
            let (b, m) = spectrum.latest();
            bands = b;
            measured = m;
            if measured && bands.iter().all(|&band| band == 0.) {
                break;
            }
            std::thread::sleep(Duration::from_millis(5));
        }
        assert!(measured, "silence was never analyzed");
        assert!(bands.iter().all(|&band| band == 0.), "bands {bands:?}");
    }
}
