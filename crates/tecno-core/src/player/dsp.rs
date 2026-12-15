//! Signal processing that runs on the decode thread (never in the audio
//! callback): a 10-band peaking EQ with preamp, and crossfade gain curves.

use serde::{Deserialize, Serialize};

pub const EQ_BANDS: [f32; 10] = [
    31.0, 62.0, 125.0, 250.0, 500.0, 1000.0, 2000.0, 4000.0, 8000.0, 16000.0,
];

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct EqSettings {
    pub enabled: bool,
    /// dB per band, -12..=12.
    pub gains: [f32; 10],
    /// dB, -12..=0, applied before the bands to leave headroom.
    pub preamp: f32,
}

impl Default for EqSettings {
    fn default() -> Self {
        EqSettings {
            enabled: false,
            gains: [0.0; 10],
            preamp: 0.0,
        }
    }
}

/// Named presets shown in Settings.
pub const EQ_PRESETS: [(&str, [f32; 10]); 7] = [
    ("Flat", [0.0; 10]),
    (
        "Bass boost",
        [6.0, 5.0, 4.0, 2.0, 0.5, 0.0, 0.0, 0.0, 0.0, 0.0],
    ),
    (
        "Electronic",
        [4.5, 4.0, 1.5, 0.0, -1.5, 1.0, 0.5, 1.5, 4.0, 4.5],
    ),
    (
        "Vocal",
        [-2.0, -1.5, -1.0, 1.0, 3.0, 3.5, 3.0, 1.5, 0.0, -1.0],
    ),
    (
        "Acoustic",
        [4.0, 3.5, 3.0, 1.0, 1.5, 1.5, 3.0, 3.5, 3.0, 2.0],
    ),
    (
        "Treble boost",
        [0.0, 0.0, 0.0, 0.0, 0.0, 1.0, 2.5, 4.0, 5.0, 6.0],
    ),
    (
        "Late night",
        [3.0, 2.0, 1.0, 0.0, -1.0, -1.0, 0.0, 1.0, 1.5, 1.0],
    ),
];

#[derive(Clone, Copy, Default)]
struct Biquad {
    b0: f32,
    b1: f32,
    b2: f32,
    a1: f32,
    a2: f32,
}

impl Biquad {
    /// RBJ cookbook peaking EQ.
    fn peaking(rate: f32, freq: f32, q: f32, gain_db: f32) -> Self {
        let a = 10f32.powf(gain_db / 40.0);
        let w0 = 2.0 * std::f32::consts::PI * (freq / rate).min(0.49);
        let alpha = w0.sin() / (2.0 * q);
        let cos = w0.cos();
        let a0 = 1.0 + alpha / a;
        Biquad {
            b0: (1.0 + alpha * a) / a0,
            b1: (-2.0 * cos) / a0,
            b2: (1.0 - alpha * a) / a0,
            a1: (-2.0 * cos) / a0,
            a2: (1.0 - alpha / a) / a0,
        }
    }
}

#[derive(Clone, Copy, Default)]
struct State {
    x1: f32,
    x2: f32,
    y1: f32,
    y2: f32,
}

/// Stereo (or N-channel interleaved) 10-band EQ.
pub struct Equalizer {
    rate: f32,
    channels: usize,
    settings: EqSettings,
    filters: Vec<Biquad>,
    /// [band][channel]
    states: Vec<State>,
    preamp: f32,
}

impl Equalizer {
    pub fn new(rate: u32, channels: usize) -> Self {
        let mut eq = Equalizer {
            rate: rate as f32,
            channels,
            settings: EqSettings::default(),
            filters: Vec::new(),
            states: vec![State::default(); EQ_BANDS.len() * channels],
            preamp: 1.0,
        };
        eq.set(EqSettings::default());
        eq
    }

    pub fn set(&mut self, settings: EqSettings) {
        self.filters = EQ_BANDS
            .iter()
            .zip(settings.gains.iter())
            .map(|(f, g)| Biquad::peaking(self.rate, *f, 1.1, g.clamp(-12.0, 12.0)))
            .collect();
        self.preamp = 10f32.powf(settings.preamp.clamp(-12.0, 0.0) / 20.0);
        self.settings = settings;
    }

    pub fn settings(&self) -> &EqSettings {
        &self.settings
    }

    pub fn reset(&mut self) {
        self.states.iter_mut().for_each(|s| *s = State::default());
    }

    /// Processes interleaved samples in place.
    pub fn process(&mut self, buf: &mut [f32]) {
        if !self.settings.enabled {
            return;
        }
        let ch = self.channels;
        for frame in buf.chunks_exact_mut(ch) {
            for (c, sample) in frame.iter_mut().enumerate() {
                let mut x = *sample * self.preamp;
                for (b, f) in self.filters.iter().enumerate() {
                    let s = &mut self.states[b * ch + c];
                    let y = f.b0 * x + f.b1 * s.x1 + f.b2 * s.x2 - f.a1 * s.y1 - f.a2 * s.y2;
                    s.x2 = s.x1;
                    s.x1 = x;
                    s.y2 = s.y1;
                    s.y1 = y;
                    x = y;
                }
                // Soft clip so boosted bands never wrap.
                *sample = if x.abs() > 0.95 {
                    x.signum() * (0.95 + (x.abs() - 0.95).tanh() * 0.05)
                } else {
                    x
                };
            }
        }
    }
}

/// Equal-power crossfade gains for progress `t` in 0..=1: (outgoing, incoming).
pub fn crossfade_gains(t: f32) -> (f32, f32) {
    let t = t.clamp(0.0, 1.0) * std::f32::consts::FRAC_PI_2;
    (t.cos(), t.sin())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn flat_eq_is_transparent() {
        let mut eq = Equalizer::new(48_000, 2);
        eq.set(EqSettings {
            enabled: true,
            ..Default::default()
        });
        let mut buf: Vec<f32> = (0..2000).map(|i| ((i as f32) * 0.05).sin() * 0.5).collect();
        let orig = buf.clone();
        eq.process(&mut buf);
        for (a, b) in buf.iter().zip(orig.iter()) {
            assert!((a - b).abs() < 1e-3);
        }
    }

    #[test]
    fn bass_boost_raises_low_frequency_energy() {
        let rate = 48_000.0;
        let tone = |eq: &mut Equalizer| {
            let mut buf: Vec<f32> = (0..48_000)
                .flat_map(|i| {
                    let s = (2.0 * std::f32::consts::PI * 50.0 * i as f32 / rate).sin() * 0.1;
                    [s, s]
                })
                .collect();
            eq.process(&mut buf);
            buf[48_000..].iter().map(|s| s * s).sum::<f32>()
        };
        let mut flat = Equalizer::new(48_000, 2);
        flat.set(EqSettings {
            enabled: true,
            ..Default::default()
        });
        let mut boost = Equalizer::new(48_000, 2);
        boost.set(EqSettings {
            enabled: true,
            gains: EQ_PRESETS[1].1,
            preamp: 0.0,
        });
        assert!(tone(&mut boost) > tone(&mut flat) * 2.0);
    }

    #[test]
    fn crossfade_is_equal_power() {
        for i in 0..=10 {
            let (a, b) = crossfade_gains(i as f32 / 10.0);
            assert!((a * a + b * b - 1.0).abs() < 1e-5);
        }
    }
}
