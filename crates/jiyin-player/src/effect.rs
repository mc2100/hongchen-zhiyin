//! Audio-effect extension point for the future sound-effect module.
//!
//! The engine currently feeds a decoder straight into the output. Sound
//! effects (equalizer, reverb, spatial audio, crossfade ...) belong in a
//! post-decode chain that only touches samples, never the queue or the UI.

/// A real-time sample processor applied after decoding and before output.
///
/// Implementations must be lock-free or use sound internal locking because
/// `process` runs on the audio callback/decoder path, where blocking stalls
/// playback. Channels are interleaved and samples are normalized to `-1..=1`.
pub trait AudioEffect: Send {
    /// Stable diagnostic name.
    fn name(&self) -> &str;

    /// Processes one interleaved buffer in place.
    fn process(&mut self, samples: &mut [f32], channels: u16, sample_rate: u32);

    /// Clears delay lines/filters when playback jumps to another track.
    fn reset(&mut self) {}

    /// Lets the host bypass the effect without unloading its state.
    fn set_enabled(&mut self, _enabled: bool) {}
}

/// Ordered chain of audio effects, with a single bypass switch for the host.
#[derive(Default)]
pub struct EffectChain {
    effects: Vec<Box<dyn AudioEffect>>,
    enabled: bool,
}

impl EffectChain {
    pub fn new() -> Self {
        Self { effects: Vec::new(), enabled: true }
    }

    pub fn push(&mut self, effect: Box<dyn AudioEffect>) {
        self.effects.push(effect);
    }

    pub fn clear(&mut self) {
        self.effects.clear();
    }

    pub fn is_empty(&self) -> bool {
        self.effects.is_empty()
    }

    pub fn set_enabled(&mut self, enabled: bool) {
        self.enabled = enabled;
        for effect in &mut self.effects {
            effect.set_enabled(enabled);
        }
    }

    pub fn is_enabled(&self) -> bool {
        self.enabled
    }

    /// Runs every enabled effect in insertion order.
    pub fn process(&mut self, samples: &mut [f32], channels: u16, sample_rate: u32) {
        if !self.enabled {
            return;
        }
        for effect in &mut self.effects {
            effect.process(samples, channels, sample_rate);
        }
    }

    pub fn reset(&mut self) {
        for effect in &mut self.effects {
            effect.reset();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Gain(f32);
    impl AudioEffect for Gain {
        fn name(&self) -> &str {
            "gain"
        }
        fn process(&mut self, samples: &mut [f32], _: u16, _: u32) {
            for sample in samples {
                *sample *= self.0;
            }
        }
    }

    #[test]
    fn chain_processes_in_order_and_respects_bypass() {
        let mut chain = EffectChain::new();
        chain.push(Box::new(Gain(0.5)));
        chain.push(Box::new(Gain(0.5)));
        let mut samples = [1.0f32, -1.0];
        chain.process(&mut samples, 2, 48_000);
        assert_eq!(samples, [0.25, -0.25]);
        chain.set_enabled(false);
        let mut untouched = [1.0f32];
        chain.process(&mut untouched, 1, 48_000);
        assert_eq!(untouched, [1.0]);
        assert_eq!(chain.is_empty(), false);
    }
}
