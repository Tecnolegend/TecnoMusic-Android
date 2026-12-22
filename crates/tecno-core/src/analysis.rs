//! One pass over a song's audio, on the device: its waveform, tempo, energy,
//! loudness and where the silence at each end stops. This feeds the waveform
//! seek bar, the Sound map, Flow ordering, volume levelling and trimming.

use crate::model::Track;
use crate::player::source::TrackSource;

/// Bars in a stored waveform.
pub const WAVE: usize = 160;
const RATE: u32 = 22_050;
const HOP: usize = 256;
const FPS: f32 = RATE as f32 / HOP as f32;
/// Quieter than about -50 dBFS counts as silence.
const SILENCE: f32 = 0.0032;
/// Levelling target, in dBFS of gated RMS.
const TARGET_DB: f32 = -15.0;

#[derive(Clone, Debug, PartialEq, Default)]
pub struct Analysis {
    /// Beats per minute; 0 when the song has no clear pulse.
    pub bpm: f32,
    /// 0 (calm) ..= 1 (intense).
    pub energy: f32,
    /// Gated loudness in dBFS.
    pub loudness: f32,
    pub peak: f32,
    /// First and last audible moments.
    pub start_ms: u64,
    pub end_ms: u64,
    /// `WAVE` bar heights, 0..=255.
    pub wave: Vec<u8>,
}

impl Analysis {
    /// Gain that brings the song to the common level without clipping.
    pub fn gain(&self) -> f32 {
        if self.peak <= 0.0 {
            return 1.0;
        }
        let g = 10f32.powf((TARGET_DB - self.loudness).clamp(-12.0, 6.0) / 20.0);
        g.min(0.98 / self.peak).max(0.2)
    }
}

/// Decodes and measures a whole song. Blocking: about a second per song on a phone.
pub fn analyze(t: &Track) -> anyhow::Result<Analysis> {
    let mut src = TrackSource::open(t, RATE, 1, 1000)?;
    let mut m = Meter::default();
    let mut buf = Vec::with_capacity(HOP * 16);
    loop {
        buf.clear();
        if src.read(&mut buf, HOP * 16) == 0 {
            break;
        }
        m.push(&buf);
        // Nothing sensible is this long; keep memory flat on broken files.
        if m.peaks.len() as f32 > FPS * 3.0 * 3600.0 {
            break;
        }
    }
    m.finish()
        .ok_or_else(|| anyhow::anyhow!("no audible audio"))
}

#[derive(Default)]
struct Meter {
    carry: Vec<f32>,
    lp_low: f32,
    lp_high: f32,
    prev: [f32; 3],
    /// Peak and mean square per hop.
    peaks: Vec<f32>,
    ms: Vec<f32>,
    /// Onset strength per hop.
    onset: Vec<f32>,
    high: f64,
    total: f64,
}

impl Meter {
    fn push(&mut self, samples: &[f32]) {
        self.carry.extend_from_slice(samples);
        let whole = self.carry.len() / HOP * HOP;
        let carry = std::mem::take(&mut self.carry);
        for hop in carry[..whole].chunks_exact(HOP) {
            self.hop(hop);
        }
        self.carry = carry[whole..].to_vec();
    }

    fn hop(&mut self, hop: &[f32]) {
        // Three bands from two one-pole filters (about 180 Hz and 2.5 kHz).
        const LOW: f32 = 0.05;
        const HIGH: f32 = 0.51;
        let (mut peak, mut e) = (0f32, [0f32; 3]);
        for &s in hop {
            self.lp_low += LOW * (s - self.lp_low);
            self.lp_high += HIGH * (s - self.lp_high);
            let (lo, hi) = (self.lp_low, s - self.lp_high);
            let mid = s - lo - hi;
            e[0] += lo * lo;
            e[1] += mid * mid;
            e[2] += hi * hi;
            peak = peak.max(s.abs());
        }
        let ms = hop.iter().map(|s| s * s).sum::<f32>() / HOP as f32;
        let mut flux = 0.0;
        for (b, weight) in [(0usize, 1.4f32), (1, 0.8), (2, 0.8)] {
            let l = (e[b] / HOP as f32 + 1e-6).ln();
            flux += weight * (l - self.prev[b]).max(0.0);
            self.prev[b] = l;
        }
        if self.peaks.is_empty() {
            flux = 0.0;
        }
        self.high += e[2] as f64;
        self.total += (e[0] + e[1] + e[2]) as f64;
        self.peaks.push(peak);
        self.ms.push(ms);
        self.onset.push(flux);
    }

    fn finish(self) -> Option<Analysis> {
        let first = self.peaks.iter().position(|p| *p > SILENCE)?;
        let last = self.peaks.iter().rposition(|p| *p > SILENCE)?;
        let peak = self.peaks.iter().copied().fold(0.0, f32::max);
        let at = |hop: usize| (hop as f32 * 1000.0 / FPS) as u64;
        let loudness = gated_db(&self.ms[first..=last]);
        let bpm = tempo(&self.onset[first..=last]);
        // Energy: how loud, how bright and how busy, each on a 0..1 scale.
        let busy = {
            let o = &self.onset[first..=last];
            let hits = o.iter().filter(|x| **x > 1.2).count() as f32;
            (hits / (o.len() as f32 / FPS).max(1.0) / 7.0).min(1.0)
        };
        let bright = ((self.high / self.total.max(1e-9)) as f32 * 4.0).min(1.0);
        let loud = ((loudness + 38.0) / 30.0).clamp(0.0, 1.0);
        let quick = if bpm > 0.0 {
            ((bpm - 60.0) / 110.0).clamp(0.0, 1.0)
        } else {
            0.0
        };
        let energy = 0.46 * loud + 0.32 * busy + 0.14 * bright + 0.08 * quick;
        Some(Analysis {
            bpm,
            energy,
            loudness,
            peak,
            start_ms: at(first),
            end_ms: at(last + 1),
            wave: wave(&self.peaks, &self.ms),
        })
    }
}

/// Mean level of the parts that matter: blocks more than 10 dB under the
/// average (intros, breaks) are left out, as in broadcast loudness meters.
fn gated_db(ms: &[f32]) -> f32 {
    let block = (FPS * 0.4) as usize;
    let blocks: Vec<f32> = ms
        .chunks(block.max(1))
        .map(|c| c.iter().sum::<f32>() / c.len() as f32)
        .collect();
    let mean = |v: &[f32]| v.iter().sum::<f32>() / v.len().max(1) as f32;
    let gate = mean(&blocks) * 0.1;
    let kept: Vec<f32> = blocks.iter().copied().filter(|b| *b >= gate).collect();
    10.0 * mean(&kept).max(1e-9).log10()
}

/// Bar heights: mostly body (RMS) with some peak, scaled to the loudest bar.
fn wave(peaks: &[f32], ms: &[f32]) -> Vec<u8> {
    let n = peaks.len().max(1);
    let bars: Vec<f32> = (0..WAVE)
        .map(|i| {
            let a = (i * n / WAVE).min(n - 1);
            let b = ((i + 1) * n / WAVE).clamp(a + 1, n);
            let rms = (ms[a..b].iter().sum::<f32>() / (b - a) as f32).sqrt();
            let pk = peaks[a..b].iter().sum::<f32>() / (b - a) as f32;
            rms * 0.7 + pk * 0.3
        })
        .collect();
    let max = bars.iter().copied().fold(1e-6, f32::max);
    bars.iter()
        .map(|b| ((b / max).powf(0.85) * 255.0) as u8)
        .collect()
}

/// Tempo by autocorrelating the onset curve; 0 when nothing repeats.
fn tempo(onset: &[f32]) -> f32 {
    // Two minutes from the middle say enough.
    let want = (FPS * 120.0) as usize;
    let from = onset.len().saturating_sub(want) / 2;
    let o = &onset[from..(from + want).min(onset.len())];
    if (o.len() as f32) < FPS * 8.0 {
        return 0.0;
    }
    let mean = o.iter().sum::<f32>() / o.len() as f32;
    let x: Vec<f32> = o.iter().map(|v| v - mean).collect();
    let power = x.iter().map(|v| v * v).sum::<f32>() / x.len() as f32;
    // Real beats move the curve a lot; a held note only ripples it.
    if power < 0.02 {
        return 0.0;
    }
    let ac = |lag: usize| -> f32 {
        if lag >= x.len() {
            return 0.0;
        }
        let n = x.len() - lag;
        x[..n]
            .iter()
            .zip(&x[lag..])
            .map(|(a, b)| a * b)
            .sum::<f32>()
            / n as f32
            / power
    };
    let (lo, hi) = ((FPS * 60.0 / 185.0) as usize, (FPS * 60.0 / 55.0) as usize);
    let curve: Vec<f32> = (0..=hi * 4 + 4).map(ac).collect();
    let near = |lag: f32| -> f32 {
        let i = lag.round() as usize;
        (i.saturating_sub(1)..=i + 1)
            .filter_map(|k| curve.get(k))
            .copied()
            .fold(f32::MIN, f32::max)
    };
    let mut best = (0.0f32, 0usize);
    for (lag, c) in curve.iter().enumerate().take(hi + 1).skip(lo) {
        let l = lag as f32;
        let comb = c + 0.5 * near(l * 2.0) + 0.25 * near(l * 4.0);
        // People tap near 120: prefer that among multiples of one pulse.
        let octaves = (FPS * 60.0 / l / 118.0).log2();
        let score = comb * (-0.5 * (octaves / 0.75).powi(2)).exp();
        if score > best.0 {
            best = (score, lag);
        }
    }
    let lag = best.1;
    if lag == 0 || curve[lag].max(near(lag as f32 * 2.0)) < 0.08 {
        return 0.0;
    }
    // Refine on the 4th multiple, where one hop is a quarter of the error.
    let centre = lag * 4;
    let k = (centre.saturating_sub(4)..=(centre + 4).min(curve.len() - 2))
        .max_by(|a, b| curve[*a].total_cmp(&curve[*b]))
        .unwrap_or(centre);
    let (a, b, c) = (curve[k - 1], curve[k], curve[k + 1]);
    let d = a - 2.0 * b + c;
    let off = if d.abs() > 1e-9 {
        (0.5 * (a - c) / d).clamp(-0.5, 0.5)
    } else {
        0.0
    };
    FPS * 60.0 * 4.0 / (k as f32 + off)
}

/// Orders songs so each follows on from the last: a greedy walk through
/// (tempo, energy) from `from`. Half and double tempo count as the same.
pub fn flow_order(from: Option<(f32, f32)>, songs: &[Option<(f32, f32)>]) -> Vec<usize> {
    let mut left: Vec<usize> = (0..songs.len()).collect();
    let mut out = Vec::with_capacity(songs.len());
    let mut at = from;
    while !left.is_empty() {
        let pick = (0..left.len())
            .min_by(|a, b| {
                let d = |i: usize| match (at, songs[left[i]]) {
                    (Some(p), Some(q)) => distance(p, q),
                    // Songs that aren't measured keep their order, at the end.
                    (_, None) => 1e3 + left[i] as f32,
                    (None, Some(_)) => left[i] as f32 / 1e3,
                };
                d(*a).total_cmp(&d(*b))
            })
            .unwrap_or(0);
        let i = left.remove(pick);
        at = songs[i].or(at);
        out.push(i);
    }
    out
}

fn distance(a: (f32, f32), b: (f32, f32)) -> f32 {
    let tempo = if a.0 > 0.0 && b.0 > 0.0 {
        let o = (a.0 / b.0).log2().abs();
        o.min((o - 1.0).abs() + 0.08)
    } else {
        0.3
    };
    tempo * 2.0 + (a.1 - b.1).abs() * 1.4
}

#[cfg(test)]
mod tests {
    use super::*;

    fn clicks(bpm: f32, secs: f32) -> Vec<f32> {
        let n = (secs * RATE as f32) as usize;
        let beat = 60.0 / bpm;
        (0..n)
            .map(|i| {
                let t = i as f32 / RATE as f32 % beat;
                (t * 60.0 * std::f32::consts::TAU).sin() * (-t * 18.0).exp() * 0.8
            })
            .collect()
    }

    fn run(x: &[f32]) -> Analysis {
        let mut m = Meter::default();
        for c in x.chunks(1000) {
            m.push(c);
        }
        m.finish().unwrap()
    }

    #[test]
    fn finds_the_tempo() {
        for bpm in [84.0, 96.5, 120.0, 128.0, 140.0] {
            let got = run(&clicks(bpm, 40.0)).bpm;
            assert!((got - bpm).abs() < 1.0, "{bpm}: got {got}");
        }
    }

    #[test]
    fn a_steady_tone_has_no_tempo() {
        let x: Vec<f32> = (0..RATE as usize * 20)
            .map(|i| (i as f32 * 220.0 * std::f32::consts::TAU / RATE as f32).sin() * 0.3)
            .collect();
        assert_eq!(run(&x).bpm, 0.0);
    }

    #[test]
    fn finds_silence_at_both_ends() {
        let mut x = vec![0.0; RATE as usize * 2];
        x.extend(clicks(120.0, 10.0));
        x.extend(vec![0.0; RATE as usize * 3]);
        let a = run(&x);
        assert!((1900..=2100).contains(&a.start_ms), "{}", a.start_ms);
        assert!((11_400..=12_100).contains(&a.end_ms), "{}", a.end_ms);
        assert_eq!(a.wave.len(), WAVE);
        assert_eq!(a.wave[0], 0);
        assert_eq!(a.wave[WAVE - 1], 0);
    }

    #[test]
    fn levelling_evens_out_quiet_and_loud_without_clipping() {
        let loud = clicks(120.0, 12.0);
        let quiet: Vec<f32> = loud.iter().map(|s| s * 0.5).collect();
        let (l, q) = (run(&loud), run(&quiet));
        assert!(q.gain() > l.gain());
        for a in [&l, &q] {
            assert!(a.gain() * a.peak <= 0.99);
        }
        assert!(l.energy > q.energy);
    }

    #[test]
    fn flow_goes_to_the_nearest_song_next() {
        let s = [
            Some((170.0, 0.9)),
            Some((122.0, 0.5)),
            None,
            Some((140.0, 0.7)),
        ];
        assert_eq!(flow_order(Some((120.0, 0.5)), &s), vec![1, 3, 0, 2]);
    }
}
