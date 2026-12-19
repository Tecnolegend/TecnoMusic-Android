//! Live spectrum for the player's visualiser. The decode thread analyses each
//! chunk it queues and tags it with the position it will be heard at; the UI
//! asks for the bands at the *playhead*, so the picture is in time with what
//! the listener hears, not with what is merely buffered.

use std::collections::VecDeque;
use std::sync::atomic::{AtomicBool, Ordering};

use parking_lot::Mutex;

pub const BANDS: usize = 16;
const N: usize = 1024;

#[derive(Default)]
pub struct Spectrum {
    on: AtomicBool,
    frames: Mutex<VecDeque<(u64, [u8; BANDS])>>,
}

impl Spectrum {
    pub fn set_enabled(&self, on: bool) {
        self.on.store(on, Ordering::Relaxed);
        if !on {
            self.clear();
        }
    }

    pub fn enabled(&self) -> bool {
        self.on.load(Ordering::Relaxed)
    }

    pub fn clear(&self) {
        self.frames.lock().clear();
    }

    /// Bands for audio that will be heard once `at` frames have been played.
    pub fn push(&self, at: u64, bands: [u8; BANDS]) {
        let mut f = self.frames.lock();
        f.push_back((at, bands));
        while f.len() > 256 {
            f.pop_front();
        }
    }

    /// The bands being heard when `played` frames have gone out.
    pub fn at(&self, played: u64) -> [u8; BANDS] {
        let mut f = self.frames.lock();
        // Forget what has been heard already (keep one entry for interpolation).
        while f.len() > 1 && f[1].0 <= played {
            f.pop_front();
        }
        match f.front() {
            Some((at, b)) if *at <= played => *b,
            _ => [0; BANDS],
        }
    }
}

/// 16 log-spaced bands (about 40 Hz to 16 kHz), 0..=255, from the first
/// 1024 frames of `buf` (interleaved).
pub fn analyze(buf: &[f32], channels: usize, rate: u32) -> [u8; BANDS] {
    let ch = channels.max(1);
    let mut re = [0f32; N];
    let mut im = [0f32; N];
    let frames = (buf.len() / ch).min(N);
    if frames < 64 {
        return [0; BANDS];
    }
    for (i, frame) in buf.chunks_exact(ch).take(frames).enumerate() {
        let mono = frame.iter().sum::<f32>() / ch as f32;
        let w = 0.5 - 0.5 * (2.0 * std::f32::consts::PI * i as f32 / (N as f32 - 1.0)).cos();
        re[i] = mono * w;
    }
    fft(&mut re, &mut im);
    let bin_hz = rate as f32 / N as f32;
    let (lo, hi) = (40f32, (rate as f32 / 2.0).min(16_000.0));
    let mut out = [0u8; BANDS];
    for (b, slot) in out.iter_mut().enumerate() {
        let f0 = lo * (hi / lo).powf(b as f32 / BANDS as f32);
        let f1 = lo * (hi / lo).powf((b + 1) as f32 / BANDS as f32);
        let k0 = ((f0 / bin_hz).floor() as usize).max(1);
        let k1 = ((f1 / bin_hz).ceil() as usize).clamp(k0 + 1, N / 2);
        let mut peak = 0f32;
        for k in k0..k1 {
            peak = peak.max((re[k] * re[k] + im[k] * im[k]).sqrt());
        }
        // Hann window halves the amplitude: 4/N scales a full-scale sine to 1.
        let amp = peak * 4.0 / N as f32;
        let db = 20.0 * amp.max(1e-6).log10();
        *slot = (((db + 62.0) / 62.0).clamp(0.0, 1.0) * 255.0) as u8;
    }
    out
}

/// In-place radix-2 FFT, length `N`.
fn fft(re: &mut [f32; N], im: &mut [f32; N]) {
    let mut j = 0usize;
    for i in 1..N {
        let mut bit = N >> 1;
        while j & bit != 0 {
            j ^= bit;
            bit >>= 1;
        }
        j ^= bit;
        if i < j {
            re.swap(i, j);
            im.swap(i, j);
        }
    }
    let mut len = 2;
    while len <= N {
        let ang = -2.0 * std::f32::consts::PI / len as f32;
        let (wr, wi) = (ang.cos(), ang.sin());
        for start in (0..N).step_by(len) {
            let (mut cr, mut ci) = (1f32, 0f32);
            for k in 0..len / 2 {
                let (a, b) = (start + k, start + k + len / 2);
                let tr = re[b] * cr - im[b] * ci;
                let ti = re[b] * ci + im[b] * cr;
                re[b] = re[a] - tr;
                im[b] = im[a] - ti;
                re[a] += tr;
                im[a] += ti;
                let ncr = cr * wr - ci * wi;
                ci = cr * wi + ci * wr;
                cr = ncr;
            }
        }
        len <<= 1;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sine(freq: f32, n: usize) -> Vec<f32> {
        (0..n)
            .flat_map(|i| {
                let v = 0.5 * (2.0 * std::f32::consts::PI * freq * i as f32 / 44_100.0).sin();
                [v, v]
            })
            .collect()
    }

    fn loudest(b: &[u8; BANDS]) -> usize {
        b.iter().enumerate().max_by_key(|(_, v)| **v).unwrap().0
    }

    #[test]
    fn bass_and_treble_light_different_bands() {
        let low = analyze(&sine(80.0, 2048), 2, 44_100);
        let high = analyze(&sine(8_000.0, 2048), 2, 44_100);
        assert!(loudest(&low) < 4, "80 Hz is a low band: {low:?}");
        assert!(loudest(&high) > 10, "8 kHz is a high band: {high:?}");
        assert!(low.iter().max().unwrap() > &150);
    }

    #[test]
    fn silence_is_flat() {
        assert_eq!(analyze(&vec![0.0; 4096], 2, 44_100), [0; BANDS]);
        assert_eq!(analyze(&[0.1; 10], 2, 44_100), [0; BANDS]);
    }

    #[test]
    fn the_picture_follows_the_playhead() {
        let s = Spectrum::default();
        s.push(0, [10; BANDS]);
        s.push(1000, [20; BANDS]);
        s.push(2000, [30; BANDS]);
        assert_eq!(s.at(500)[0], 10);
        assert_eq!(s.at(1500)[0], 20);
        assert_eq!(s.at(5000)[0], 30);
        s.clear();
        assert_eq!(s.at(10), [0; BANDS]);
    }
}
