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

/// Playback effects: speed (pitch follows, like a turntable) and reverb.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Effects {
    /// 0.5..=1.5; 1.0 is normal.
    pub speed: f32,
    /// Reverb mix, 0..=1.
    pub reverb: f32,
}

impl Default for Effects {
    fn default() -> Self {
        Effects {
            speed: 1.0,
            reverb: 0.0,
        }
    }
}

impl Effects {
    /// Speed in thousandths, clamped (1000 = normal).
    pub fn speed_permille(&self) -> u32 {
        (self.speed.clamp(0.5, 1.5) * 1000.0).round() as u32
    }
}

/// Named effect presets shown in the player.
pub const EFFECT_PRESETS: [(&str, Effects); 6] = [
    (
        "Off",
        Effects {
            speed: 1.0,
            reverb: 0.0,
        },
    ),
    (
        "Slowed + Reverb",
        Effects {
            speed: 0.85,
            reverb: 0.38,
        },
    ),
    (
        "Nightcore",
        Effects {
            speed: 1.25,
            reverb: 0.0,
        },
    ),
    (
        "Sped up",
        Effects {
            speed: 1.12,
            reverb: 0.0,
        },
    ),
    (
        "Concert hall",
        Effects {
            speed: 1.0,
            reverb: 0.32,
        },
    ),
    (
        "Vaporwave",
        Effects {
            speed: 0.8,
            reverb: 0.5,
        },
    ),
];

struct Comb {
    buf: Vec<f32>,
    idx: usize,
    store: f32,
}

impl Comb {
    fn new(len: usize) -> Self {
        Comb {
            buf: vec![0.0; len.max(1)],
            idx: 0,
            store: 0.0,
        }
    }

    #[inline]
    fn process(&mut self, x: f32, feedback: f32, damp: f32) -> f32 {
        let y = self.buf[self.idx];
        self.store = y * (1.0 - damp) + self.store * damp;
        self.buf[self.idx] = x + self.store * feedback;
        self.idx = (self.idx + 1) % self.buf.len();
        y
    }
}

struct Allpass {
    buf: Vec<f32>,
    idx: usize,
}

impl Allpass {
    fn new(len: usize) -> Self {
        Allpass {
            buf: vec![0.0; len.max(1)],
            idx: 0,
        }
    }

    #[inline]
    fn process(&mut self, x: f32) -> f32 {
        let b = self.buf[self.idx];
        self.buf[self.idx] = x + b * 0.5;
        self.idx = (self.idx + 1) % self.buf.len();
        b - x
    }
}

/// Schroeder/Moorer reverb with the classic Freeverb tunings (public domain).
pub struct Reverb {
    channels: usize,
    mix: f32,
    combs: [Vec<Comb>; 2],
    allpasses: [Vec<Allpass>; 2],
}

const COMBS: [usize; 8] = [1116, 1188, 1277, 1356, 1422, 1491, 1557, 1617];
const ALLPASSES: [usize; 4] = [556, 441, 341, 225];
const SPREAD: usize = 23;

impl Reverb {
    pub fn new(rate: u32, channels: usize) -> Self {
        let k = rate as f32 / 44_100.0;
        let scale = |n: usize| (n as f32 * k) as usize;
        let side = |spread: usize| {
            (
                COMBS.iter().map(|n| Comb::new(scale(n + spread))).collect(),
                ALLPASSES
                    .iter()
                    .map(|n| Allpass::new(scale(n + spread)))
                    .collect(),
            )
        };
        let (cl, al) = side(0);
        let (cr, ar) = side(SPREAD);
        Reverb {
            channels,
            mix: 0.0,
            combs: [cl, cr],
            allpasses: [al, ar],
        }
    }

    pub fn set_mix(&mut self, mix: f32) {
        let mix = mix.clamp(0.0, 1.0);
        if mix == 0.0 && self.mix > 0.0 {
            self.reset();
        }
        self.mix = mix;
    }

    pub fn reset(&mut self) {
        for side in self.combs.iter_mut() {
            for c in side {
                c.buf.fill(0.0);
                c.store = 0.0;
            }
        }
        for side in self.allpasses.iter_mut() {
            for a in side {
                a.buf.fill(0.0);
            }
        }
    }

    /// Processes interleaved samples in place.
    pub fn process(&mut self, buf: &mut [f32]) {
        if self.mix <= 0.0 || self.channels == 0 {
            return;
        }
        let (feedback, damp) = (0.84 * 0.28 + 0.7, 0.25);
        let wet = self.mix * 1.1;
        let dry = 1.0 - self.mix * 0.35;
        let ch = self.channels;
        for frame in buf.chunks_exact_mut(ch) {
            let l = frame[0];
            let r = if ch > 1 { frame[1] } else { l };
            let input = (l + r) * 0.015;
            let mut out = [0.0f32; 2];
            for (side, o) in out.iter_mut().enumerate() {
                let mut acc = 0.0;
                for c in self.combs[side].iter_mut() {
                    acc += c.process(input, feedback, damp);
                }
                for a in self.allpasses[side].iter_mut() {
                    acc = a.process(acc);
                }
                *o = acc;
            }
            frame[0] = l * dry + out[0] * wet;
            if ch > 1 {
                frame[1] = r * dry + out[1] * wet;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reverb_adds_a_decaying_tail() {
        let mut rv = Reverb::new(48_000, 2);
        let mut buf = vec![0.0f32; 48_000 * 2];
        buf[0] = 1.0;
        buf[1] = 1.0;
        let mut dry = buf.clone();
        rv.process(&mut dry);
        assert_eq!(dry, buf, "mix 0 is a bypass");
        rv.set_mix(0.4);
        rv.process(&mut buf);
        let energy = |s: &[f32]| s.iter().map(|x| x * x).sum::<f32>();
        let early = energy(&buf[4_000..20_000]);
        let late = energy(&buf[80_000..96_000]);
        assert!(early > 1e-6, "tail present");
        assert!(late < early, "tail decays");
        assert!(buf.iter().all(|x| x.is_finite() && x.abs() < 2.0));
    }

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
