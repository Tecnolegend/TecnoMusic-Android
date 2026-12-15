//! Test helpers (also used by the CLI's self-test).

use std::io::Write;
use std::path::Path;

/// Writes a 16-bit PCM WAV sine tone.
pub fn write_sine_wav(path: &Path, rate: u32, channels: u16, secs: f32, freq: f32) {
    let frames = (rate as f32 * secs) as u32;
    let data_len = frames * channels as u32 * 2;
    let mut f = std::fs::File::create(path).expect("create wav");
    let mut h = Vec::with_capacity(44);
    h.extend_from_slice(b"RIFF");
    h.extend_from_slice(&(36 + data_len).to_le_bytes());
    h.extend_from_slice(b"WAVEfmt ");
    h.extend_from_slice(&16u32.to_le_bytes());
    h.extend_from_slice(&1u16.to_le_bytes());
    h.extend_from_slice(&channels.to_le_bytes());
    h.extend_from_slice(&rate.to_le_bytes());
    h.extend_from_slice(&(rate * channels as u32 * 2).to_le_bytes());
    h.extend_from_slice(&(channels * 2).to_le_bytes());
    h.extend_from_slice(&16u16.to_le_bytes());
    h.extend_from_slice(b"data");
    h.extend_from_slice(&data_len.to_le_bytes());
    f.write_all(&h).expect("header");
    let mut body = Vec::with_capacity(data_len as usize);
    for i in 0..frames {
        let s = ((2.0 * std::f32::consts::PI * freq * i as f32 / rate as f32).sin() * 0.5 * 32767.0)
            as i16;
        for _ in 0..channels {
            body.extend_from_slice(&s.to_le_bytes());
        }
    }
    f.write_all(&body).expect("body");
}
