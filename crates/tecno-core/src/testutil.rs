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

/// Serves `body`, breaking the first connection off half way. Returns the
/// URL and a count of requests.
pub fn flaky_server(body: Vec<u8>) -> (String, std::sync::Arc<std::sync::atomic::AtomicU64>) {
    use std::io::{BufRead, Write};
    use std::sync::Arc;
    use std::sync::atomic::{AtomicU64, Ordering};
    let l = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let url = format!("http://{}/song.mp3", l.local_addr().unwrap());
    let hits = Arc::new(AtomicU64::new(0));
    let h = Arc::clone(&hits);
    std::thread::spawn(move || {
        for c in l.incoming().flatten() {
            let n = h.fetch_add(1, Ordering::SeqCst);
            let mut from = 0;
            let mut r = std::io::BufReader::new(c.try_clone().unwrap());
            let mut line = String::new();
            while r.read_line(&mut line).unwrap_or(0) > 2 {
                let low = line.to_ascii_lowercase();
                if let Some(v) = low.strip_prefix("range: bytes=") {
                    from = v.trim().trim_end_matches('-').parse().unwrap();
                }
                line.clear();
            }
            let rest = &body[from..];
            let status = if from > 0 {
                "206 Partial Content"
            } else {
                "200 OK"
            };
            let head = format!(
                "HTTP/1.1 {status}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                rest.len()
            );
            let mut c = c;
            let _ = c.write_all(head.as_bytes());
            let cut = if n == 0 { rest.len() / 2 } else { rest.len() };
            let _ = c.write_all(&rest[..cut]);
        }
    });
    (url, hits)
}
