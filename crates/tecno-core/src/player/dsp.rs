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

impl Biquad {
    /// RBJ cookbook low shelf (slope 1).
    fn low_shelf(rate: f32, freq: f32, gain_db: f32) -> Self {
        let a = 10f32.powf(gain_db / 40.0);
        let w0 = 2.0 * std::f32::consts::PI * (freq / rate).min(0.49);
        let (sin, cos) = (w0.sin(), w0.cos());
        let alpha = sin / 2.0 * 2f32.sqrt();
        let t = 2.0 * a.sqrt() * alpha;
        let a0 = (a + 1.0) + (a - 1.0) * cos + t;
        Biquad {
            b0: a * ((a + 1.0) - (a - 1.0) * cos + t) / a0,
            b1: 2.0 * a * ((a - 1.0) - (a + 1.0) * cos) / a0,
            b2: a * ((a + 1.0) - (a - 1.0) * cos - t) / a0,
            a1: -2.0 * ((a - 1.0) + (a + 1.0) * cos) / a0,
            a2: ((a + 1.0) + (a - 1.0) * cos - t) / a0,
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
    /// 8D audio: how far the sound circles the head, 0..=1.
    pub spatial: f32,
    /// Bass boost, 0..=1.
    pub bass: f32,
    /// Sing-along: how far the lead vocal is turned down, 0..=1.
    pub karaoke: f32,
}

impl Effects {
    pub const NONE: Effects = Effects {
        speed: 1.0,
        reverb: 0.0,
        spatial: 0.0,
        bass: 0.0,
        karaoke: 0.0,
    };
}

impl Default for Effects {
    fn default() -> Self {
        Effects::NONE
    }
}

impl Effects {
    /// Speed in thousandths, clamped (1000 = normal).
    pub fn speed_permille(&self) -> u32 {
        (self.speed.clamp(0.5, 1.5) * 1000.0).round() as u32
    }
}

/// Named effect presets shown in the player.
pub const EFFECT_PRESETS: [(&str, Effects); 9] = [
    (
        "Off",
        Effects {
            speed: 1.0,
            reverb: 0.0,
            ..Effects::NONE
        },
    ),
    (
        "Slowed + Reverb",
        Effects {
            speed: 0.85,
            reverb: 0.38,
            ..Effects::NONE
        },
    ),
    (
        "Nightcore",
        Effects {
            speed: 1.25,
            reverb: 0.0,
            ..Effects::NONE
        },
    ),
    (
        "Sped up",
        Effects {
            speed: 1.12,
            reverb: 0.0,
            ..Effects::NONE
        },
    ),
    (
        "Concert hall",
        Effects {
            speed: 1.0,
            reverb: 0.32,
            ..Effects::NONE
        },
    ),
    (
        "Vaporwave",
        Effects {
            speed: 0.8,
            reverb: 0.5,
            ..Effects::NONE
        },
    ),
    (
        "8D audio",
        Effects {
            speed: 1.0,
            reverb: 0.12,
            spatial: 0.9,
            ..Effects::NONE
        },
    ),
    (
        "Bass boosted",
        Effects {
            speed: 1.0,
            reverb: 0.0,
            bass: 0.85,
            ..Effects::NONE
        },
    ),
    (
        "Sing along",
        Effects {
            karaoke: 1.0,
            ..Effects::NONE
        },
    ),
];

/// Turns the lead vocal down. It is nearly always mixed dead centre, so the
/// centre is reduced between the bass and the cymbals, which stay.
pub struct Karaoke {
    amount: f32,
    low: f32,
    high: f32,
    lp: [f32; 2],
    hp: [f32; 2],
}

impl Karaoke {
    pub fn reset(&mut self) {
        self.lp = [0.0; 2];
        self.hp = [0.0; 2];
    }

    pub fn new(rate: u32) -> Self {
        let a = |hz: f32| 1.0 - (-2.0 * std::f32::consts::PI * hz / rate as f32).exp();
        Karaoke {
            amount: 0.0,
            low: a(160.0),
            high: a(7_000.0),
            lp: [0.0; 2],
            hp: [0.0; 2],
        }
    }

    pub fn set(&mut self, amount: f32) {
        self.amount = amount.clamp(0.0, 1.0);
    }

    /// Interleaved stereo only; other layouts pass through.
    pub fn process(&mut self, buf: &mut [f32], channels: usize) {
        if self.amount == 0.0 || channels != 2 {
            return;
        }
        for f in buf.chunks_exact_mut(2) {
            let mid = 0.5 * (f[0] + f[1]);
            // Two poles each side keep the bass and air out of the cut.
            self.lp[0] += self.low * (mid - self.lp[0]);
            self.lp[1] += self.low * (self.lp[0] - self.lp[1]);
            self.hp[0] += self.high * (mid - self.hp[0]);
            self.hp[1] += self.high * (self.hp[0] - self.hp[1]);
            let voice = (self.hp[1] - self.lp[1]) * self.amount;
            f[0] -= voice;
            f[1] -= voice;
        }
    }
}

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

/// Bass boost: a low shelf at 95 Hz, up to +11 dB, with a soft limiter.
pub struct BassBoost {
    rate: f32,
    channels: usize,
    amount: f32,
    filter: Biquad,
    states: Vec<State>,
}

impl BassBoost {
    pub fn new(rate: u32, channels: usize) -> Self {
        BassBoost {
            rate: rate as f32,
            channels,
            amount: 0.0,
            filter: Biquad::default(),
            states: vec![State::default(); channels],
        }
    }

    pub fn set(&mut self, amount: f32) {
        self.amount = amount.clamp(0.0, 1.0);
        self.filter = Biquad::low_shelf(self.rate, 95.0, 11.0 * self.amount);
        if self.amount == 0.0 {
            self.reset();
        }
    }

    pub fn reset(&mut self) {
        self.states.iter_mut().for_each(|s| *s = State::default());
    }

    pub fn process(&mut self, buf: &mut [f32]) {
        if self.amount == 0.0 {
            return;
        }
        let f = self.filter;
        // Leave headroom for the boost.
        let trim = 1.0 - 0.28 * self.amount;
        for frame in buf.chunks_exact_mut(self.channels) {
            for (c, sample) in frame.iter_mut().enumerate() {
                let s = &mut self.states[c];
                let x = *sample;
                let y = f.b0 * x + f.b1 * s.x1 + f.b2 * s.x2 - f.a1 * s.y1 - f.a2 * s.y2;
                s.x2 = s.x1;
                s.x1 = x;
                s.y2 = s.y1;
                s.y1 = y;
                *sample = (y * trim).clamp(-0.98, 0.98);
            }
        }
    }
}

/// "8D" audio: the sound slowly circles the listener. Level and arrival
/// time differ between the ears (pan + a sub-millisecond delay + a duller far
/// ear), the cues the brain uses to place a sound.
pub struct Spatial {
    rate: f32,
    depth: f32,
    phase: f32,
    delay: [Vec<f32>; 2],
    idx: usize,
    lp: [f32; 2],
}

const SPATIAL_DELAY: usize = 48;
const SPATIAL_HZ: f32 = 0.11;

impl Spatial {
    pub fn new(rate: u32) -> Self {
        Spatial {
            rate: rate as f32,
            depth: 0.0,
            phase: 0.0,
            delay: [vec![0.0; SPATIAL_DELAY + 2], vec![0.0; SPATIAL_DELAY + 2]],
            idx: 0,
            lp: [0.0; 2],
        }
    }

    pub fn set(&mut self, depth: f32) {
        self.depth = depth.clamp(0.0, 1.0);
        if self.depth == 0.0 {
            self.reset();
        }
    }

    pub fn reset(&mut self) {
        self.delay.iter_mut().for_each(|d| d.fill(0.0));
        self.lp = [0.0; 2];
    }

    /// Interleaved stereo only; other layouts pass through.
    pub fn process(&mut self, buf: &mut [f32], channels: usize) {
        if self.depth == 0.0 || channels != 2 {
            return;
        }
        let step = 2.0 * std::f32::consts::PI * SPATIAL_HZ / self.rate;
        let len = SPATIAL_DELAY + 2;
        for frame in buf.chunks_exact_mut(2) {
            // Mono core keeps the vocals centred as they travel.
            let mid = 0.5 * (frame[0] + frame[1]);
            let side = 0.5 * (frame[0] - frame[1]);
            self.phase += step;
            if self.phase > 2.0 * std::f32::consts::PI {
                self.phase -= 2.0 * std::f32::consts::PI;
            }
            // -1 = hard left, +1 = hard right.
            let pos = self.phase.sin() * self.depth;
            let ang = (pos + 1.0) * std::f32::consts::FRAC_PI_4;
            let (gl, gr) = (ang.cos() * 2f32.sqrt(), ang.sin() * 2f32.sqrt());
            let near = [mid * gl, mid * gr];
            // The far ear hears it later and duller.
            let lag = (pos.abs() * SPATIAL_DELAY as f32) as usize;
            let far = if pos > 0.0 { 0 } else { 1 }; // left is far when sound is on the right
            for (line, v) in self.delay.iter_mut().zip(near) {
                line[self.idx] = v;
            }
            let read = (self.idx + len - lag) % len;
            let mut out = near;
            let delayed = self.delay[far][read];
            let a = 0.35 + 0.5 * pos.abs();
            self.lp[far] += (delayed - self.lp[far]) * (1.0 - a);
            out[far] = self.lp[far];
            frame[0] = out[0] + side;
            frame[1] = out[1] - side;
            self.idx = (self.idx + 1) % len;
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

    fn sine(freq: f32, rate: f32, n: usize) -> Vec<f32> {
        (0..n)
            .flat_map(|i| {
                let v = 0.3 * (2.0 * std::f32::consts::PI * freq * i as f32 / rate).sin();
                [v, v]
            })
            .collect()
    }

    fn rms(buf: &[f32]) -> f32 {
        (buf.iter().map(|x| x * x).sum::<f32>() / buf.len() as f32).sqrt()
    }

    #[test]
    fn bass_boost_lifts_lows_not_highs() {
        let mut b = BassBoost::new(44_100, 2);
        b.set(1.0);
        let mut low = sine(60.0, 44_100.0, 20_000);
        let mut high = sine(4_000.0, 44_100.0, 20_000);
        let (l0, h0) = (rms(&low[8_000..]), rms(&high[8_000..]));
        b.process(&mut low);
        b.reset();
        b.process(&mut high);
        assert!(rms(&low[8_000..]) > l0 * 1.5, "60 Hz should be louder");
        assert!(rms(&high[8_000..]) < h0 * 1.05, "4 kHz stays put");
        assert!(low.iter().all(|x| x.abs() <= 0.98));
    }

    #[test]
    fn spatial_moves_sound_between_ears_and_stays_bounded() {
        let mut s = Spatial::new(44_100);
        s.set(1.0);
        // 9 s covers a full circle at 0.11 Hz.
        let mut buf = sine(440.0, 44_100.0, 44_100 * 9);
        s.process(&mut buf, 2);
        let (mut lmax, mut rmax) = (0f32, 0f32);
        let mut louder_left = 0usize;
        let mut louder_right = 0usize;
        for w in buf.chunks(4_410 * 2) {
            let l: f32 = w.chunks_exact(2).map(|f| f[0] * f[0]).sum();
            let r: f32 = w.chunks_exact(2).map(|f| f[1] * f[1]).sum();
            if l > r * 1.5 {
                louder_left += 1;
            }
            if r > l * 1.5 {
                louder_right += 1;
            }
            lmax = lmax.max(l);
            rmax = rmax.max(r);
        }
        assert!(
            louder_left > 3 && louder_right > 3,
            "it must travel both ways"
        );
        assert!(buf.iter().all(|x| x.abs() < 1.0));
        // Off means untouched.
        let mut a = sine(440.0, 44_100.0, 1_000);
        let b = a.clone();
        let mut off = Spatial::new(44_100);
        off.process(&mut a, 2);
        assert_eq!(a, b);
    }

    #[test]
    fn sing_along_cuts_the_centre_and_keeps_bass_and_sides() {
        let level = |hz: f32, right: f32| {
            let mut k = Karaoke::new(48_000);
            k.set(1.0);
            let mut b: Vec<f32> = (0..48_000)
                .flat_map(|i| {
                    let s = (i as f32 * hz * std::f32::consts::TAU / 48_000.0).sin() * 0.5;
                    [s, s * right]
                })
                .collect();
            k.process(&mut b, 2);
            let tail = &b[48_000..];
            (tail.iter().map(|s| s * s).sum::<f32>() / tail.len() as f32).sqrt() / 0.3535
        };
        assert!(
            level(1_000.0, 1.0) < 0.35,
            "voice stays: {}",
            level(1_000.0, 1.0)
        );
        assert!(level(50.0, 1.0) > 0.8, "bass lost: {}", level(50.0, 1.0));
        assert!(level(1_000.0, -1.0) > 0.95, "sides lost");
    }
}
