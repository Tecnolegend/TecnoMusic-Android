//! One open track: demuxer + decoder + resampler, producing interleaved f32 at
//! the output device's rate and channel count.

use std::fs::File;

use audioadapter_buffers::direct::InterleavedSlice;
use rubato::{Fft, FixedSync, Indexing, Resampler};
use symphonia::core::codecs::CodecParameters;
use symphonia::core::codecs::audio::{AudioDecoder, AudioDecoderOptions};
use symphonia::core::errors::Error as SymError;
use symphonia::core::formats::probe::Hint;
use symphonia::core::formats::{FormatOptions, FormatReader, SeekMode, SeekTo, TrackType};
use symphonia::core::io::{MediaSource, MediaSourceStream, MediaSourceStreamOptions};
use symphonia::core::meta::MetadataOptions;
use symphonia::core::units::{Time, TimeBase};

use crate::model::Track;
use crate::net::HttpSource;

const RESAMPLE_CHUNK: usize = 1024;

pub struct TrackSource {
    format: Box<dyn FormatReader>,
    decoder: Box<dyn AudioDecoder>,
    track_id: u32,
    time_base: Option<TimeBase>,
    src_rate: u32,
    out_channels: usize,
    resampler: Option<Fft<f32>>,
    /// Source-rate frames waiting for the resampler (interleaved, out_channels).
    pending_in: Vec<f32>,
    /// Output-rate frames ready to hand out (interleaved, out_channels).
    ready: Vec<f32>,
    ready_pos: usize,
    scratch: Vec<f32>,
    resample_out: Vec<f32>,
    /// Output frames to drop after a resampler reset (its delay).
    skip_out: usize,
    eof: bool,
    flushed: bool,
    pub duration_ms: u64,
}

impl TrackSource {
    pub fn open(track: &Track, out_rate: u32, out_channels: usize) -> anyhow::Result<Self> {
        let source: Box<dyn MediaSource> = if track.is_remote() {
            Box::new(HttpSource::open(&track.location)?)
        } else {
            Box::new(File::open(&track.location)?)
        };
        let mut hint = Hint::new();
        if let Some(ext) = std::path::Path::new(track.location.split('?').next().unwrap_or(""))
            .extension()
            .and_then(|e| e.to_str())
        {
            hint.with_extension(ext);
        }
        let mss = MediaSourceStream::new(source, MediaSourceStreamOptions::default());
        let format = symphonia::default::get_probe().probe(
            &hint,
            mss,
            FormatOptions::default(),
            MetadataOptions::default(),
        )?;
        let t = format
            .default_track(TrackType::Audio)
            .ok_or_else(|| anyhow::anyhow!("no audio track"))?;
        let Some(CodecParameters::Audio(params)) = t.codec_params.clone() else {
            anyhow::bail!("no audio codec parameters");
        };
        let track_id = t.id;
        let time_base = t.time_base;
        let src_rate = params.sample_rate.unwrap_or(44_100);
        let duration_ms = match (t.time_base, t.duration) {
            (Some(tb), Some(d)) => tb
                .calc_duration(d)
                .map(|x| x.as_millis().max(0) as u64)
                .unwrap_or(0),
            _ => t
                .num_frames
                .map(|n| n * 1000 / src_rate.max(1) as u64)
                .unwrap_or(0),
        };
        let decoder = symphonia::default::get_codecs().make_audio_decoder(
            &params,
            &AudioDecoderOptions::default(), /* gapless trimming is on by default */
        )?;
        let resampler = if src_rate != out_rate {
            Some(Fft::<f32>::new(
                src_rate as usize,
                out_rate as usize,
                RESAMPLE_CHUNK,
                out_channels,
                FixedSync::Input,
            )?)
        } else {
            None
        };
        let skip_out = resampler.as_ref().map(|r| r.output_delay()).unwrap_or(0);
        Ok(TrackSource {
            format,
            decoder,
            track_id,
            time_base,
            src_rate,
            out_channels,
            resampler,
            pending_in: Vec::with_capacity(RESAMPLE_CHUNK * 4 * out_channels),
            ready: Vec::with_capacity(8192 * out_channels),
            ready_pos: 0,
            scratch: Vec::new(),
            resample_out: Vec::new(),
            skip_out,
            eof: false,
            flushed: false,
            duration_ms: duration_ms.max(track.duration_ms as u64),
        })
    }

    /// Appends up to `frames` output frames to `out`. Returns frames written;
    /// 0 means the track has ended.
    pub fn read(&mut self, out: &mut Vec<f32>, frames: usize) -> usize {
        let ch = self.out_channels;
        let mut written = 0;
        while written < frames {
            if self.ready_pos < self.ready.len() {
                let avail = (self.ready.len() - self.ready_pos) / ch;
                let n = avail.min(frames - written);
                out.extend_from_slice(&self.ready[self.ready_pos..self.ready_pos + n * ch]);
                self.ready_pos += n * ch;
                written += n;
                continue;
            }
            self.ready.clear();
            self.ready_pos = 0;
            if !self.refill() {
                break;
            }
        }
        written
    }

    /// Decodes more audio into `ready`. Returns false at end of stream.
    fn refill(&mut self) -> bool {
        loop {
            if self.flushed {
                return false;
            }
            if self.eof {
                self.flush_resampler();
                self.flushed = true;
                return !self.ready.is_empty();
            }
            match self.format.next_packet() {
                Ok(Some(packet)) => {
                    if packet.track_id != self.track_id {
                        continue;
                    }
                    match self.decoder.decode(&packet) {
                        Ok(buf) => {
                            let src_ch = buf.spec().channels().count().max(1);
                            buf.copy_to_vec_interleaved(&mut self.scratch);
                            map_channels(
                                &self.scratch,
                                src_ch,
                                self.out_channels,
                                &mut self.pending_in,
                            );
                        }
                        Err(SymError::DecodeError(e)) => {
                            tracing::debug!("skipping undecodable packet: {e}");
                            continue;
                        }
                        Err(e) => {
                            tracing::warn!("decode failed: {e}");
                            self.eof = true;
                            continue;
                        }
                    }
                }
                Ok(None) => {
                    self.eof = true;
                    continue;
                }
                Err(SymError::ResetRequired) => {
                    self.decoder.reset();
                    continue;
                }
                Err(e) => {
                    tracing::debug!("end of stream: {e}");
                    self.eof = true;
                    continue;
                }
            }
            if self.process_pending(false) {
                return true;
            }
        }
    }

    /// Runs the resampler over whole chunks of `pending_in` (or passes through).
    fn process_pending(&mut self, last: bool) -> bool {
        let ch = self.out_channels;
        let Some(rs) = self.resampler.as_mut() else {
            self.ready.append(&mut self.pending_in);
            return !self.ready.is_empty();
        };
        let mut consumed = 0;
        loop {
            let need = rs.input_frames_next();
            let have = self.pending_in.len() / ch - consumed;
            if have < need && !(last && have > 0) {
                break;
            }
            let take = have.min(need);
            let out_max = rs.output_frames_max();
            self.resample_out.resize(out_max * ch, 0.0);
            let input = &self.pending_in[consumed * ch..(consumed + take) * ch];
            let Ok(in_adapter) = InterleavedSlice::new(input, ch, take) else {
                break;
            };
            let Ok(mut out_adapter) =
                InterleavedSlice::new_mut(&mut self.resample_out, ch, out_max)
            else {
                break;
            };
            let indexing = (take < need).then(|| Indexing::new().partial_len(take));
            match rs.process_into_buffer(&in_adapter, &mut out_adapter, indexing.as_ref()) {
                Ok((_, produced)) => {
                    let mut start = 0;
                    if self.skip_out > 0 {
                        start = self.skip_out.min(produced);
                        self.skip_out -= start;
                    }
                    self.ready
                        .extend_from_slice(&self.resample_out[start * ch..produced * ch]);
                }
                Err(e) => {
                    tracing::warn!("resampler: {e}");
                    break;
                }
            }
            consumed += take;
        }
        self.pending_in.drain(..consumed * ch);
        !self.ready.is_empty()
    }

    fn flush_resampler(&mut self) {
        let ch = self.out_channels;
        if self.resampler.is_none() {
            self.ready.append(&mut self.pending_in);
            return;
        }
        self.process_pending(true);
        // Push the resampler's delay line out with silence.
        if let Some(rs) = self.resampler.as_mut() {
            let mut remaining = rs.output_delay();
            let silence = vec![0.0f32; rs.input_frames_next() * ch];
            while remaining > 0 {
                let need = rs.input_frames_next();
                let out_max = rs.output_frames_max();
                self.resample_out.resize(out_max * ch, 0.0);
                let (Ok(i), Ok(mut o)) = (
                    InterleavedSlice::new(&silence[..need * ch], ch, need),
                    InterleavedSlice::new_mut(&mut self.resample_out, ch, out_max),
                ) else {
                    break;
                };
                let idx = Indexing::new().partial_len(0);
                match rs.process_into_buffer(&i, &mut o, Some(&idx)) {
                    Ok((_, produced)) => {
                        let n = produced.min(remaining);
                        self.ready.extend_from_slice(&self.resample_out[..n * ch]);
                        remaining -= n;
                        if produced == 0 {
                            break;
                        }
                    }
                    Err(_) => break,
                }
            }
        }
    }

    /// Seeks to `ms`; returns the actual position in ms.
    pub fn seek(&mut self, ms: u64) -> u64 {
        let time = Time::try_from_secs_f64(ms as f64 / 1000.0).unwrap_or_default();
        let res = self.format.seek(
            SeekMode::Accurate,
            SeekTo::Time {
                time,
                track_id: Some(self.track_id),
            },
        );
        self.decoder.reset();
        self.ready.clear();
        self.ready_pos = 0;
        self.pending_in.clear();
        self.eof = false;
        self.flushed = false;
        if let Some(rs) = self.resampler.as_mut() {
            rs.reset();
            self.skip_out = rs.output_delay();
        }
        match (res, self.time_base) {
            (Ok(s), Some(tb)) => tb
                .calc_time(s.actual_ts)
                .map(|t| t.as_millis().max(0) as u64)
                .unwrap_or(ms),
            _ => ms,
        }
    }

    pub fn source_rate(&self) -> u32 {
        self.src_rate
    }
}

/// Maps interleaved `src_ch` audio to `dst_ch`, appending to `out`.
pub fn map_channels(input: &[f32], src_ch: usize, dst_ch: usize, out: &mut Vec<f32>) {
    if src_ch == dst_ch {
        out.extend_from_slice(input);
        return;
    }
    for frame in input.chunks_exact(src_ch) {
        match (src_ch, dst_ch) {
            (1, _) => out.extend(std::iter::repeat_n(frame[0], dst_ch)),
            (_, 1) => out.push(frame.iter().sum::<f32>() / src_ch as f32),
            _ => {
                // Front pair plus a share of centre/surround when downmixing.
                let (mut l, mut r) = (frame[0], frame[1]);
                if src_ch >= 3 {
                    l += frame[2] * 0.707;
                    r += frame[2] * 0.707;
                }
                if src_ch >= 6 {
                    l += frame[4] * 0.5;
                    r += frame[5] * 0.5;
                }
                let norm = if src_ch >= 3 { 0.6 } else { 1.0 };
                out.push(l * norm);
                out.push(r * norm);
                for _ in 2..dst_ch {
                    out.push(0.0);
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Serves `body` once over plain HTTP on localhost.
    fn serve_once(body: Vec<u8>) -> String {
        use std::io::{Read, Write};
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = listener.local_addr().unwrap();
        std::thread::spawn(move || {
            if let Ok((mut s, _)) = listener.accept() {
                let mut req = [0u8; 2048];
                let _ = s.read(&mut req);
                let head = format!(
                    "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nContent-Type: audio/wav\r\nConnection: close\r\n\r\n",
                    body.len()
                );
                let _ = s.write_all(head.as_bytes());
                // Dribble the body to exercise the blocking reader.
                for chunk in body.chunks(16 * 1024) {
                    let _ = s.write_all(chunk);
                    std::thread::sleep(std::time::Duration::from_millis(2));
                }
            }
        });
        format!("http://{addr}/tone.wav")
    }

    #[test]
    fn streams_and_resamples_over_http() {
        let dir = tempfile::tempdir().unwrap();
        let wav = dir.path().join("t.wav");
        crate::testutil::write_sine_wav(&wav, 44_100, 2, 1.0, 440.0);
        let url = serve_once(std::fs::read(&wav).unwrap());
        let t = Track::new("url:1", "tone", url);
        let mut src = TrackSource::open(&t, 48_000, 2).expect("open stream");
        assert_eq!(src.source_rate(), 44_100);
        let mut out = Vec::new();
        while src.read(&mut out, 4096) > 0 {}
        let frames = out.len() / 2;
        assert!((47_000..=49_000).contains(&frames), "got {frames} frames");
        let peak = out.iter().fold(0f32, |m, s| m.max(s.abs()));
        assert!((0.45..0.55).contains(&peak), "peak {peak}");
    }

    #[test]
    fn seeks_within_a_file() {
        let dir = tempfile::tempdir().unwrap();
        let wav = dir.path().join("t.wav");
        crate::testutil::write_sine_wav(&wav, 48_000, 2, 2.0, 440.0);
        let mut src =
            TrackSource::open(&Track::new("f", "f", wav.to_string_lossy()), 48_000, 2).unwrap();
        assert_eq!(src.duration_ms, 2000);
        let at = src.seek(1500);
        assert!((1450..=1550).contains(&at));
        let mut out = Vec::new();
        while src.read(&mut out, 4096) > 0 {}
        let frames = out.len() / 2;
        assert!((23_000..=25_000).contains(&frames), "got {frames}");
    }

    #[test]
    fn mono_is_duplicated_to_stereo() {
        let mut out = Vec::new();
        map_channels(&[0.1, 0.2], 1, 2, &mut out);
        assert_eq!(out, vec![0.1, 0.1, 0.2, 0.2]);
    }

    #[test]
    fn stereo_downmixes_to_mono() {
        let mut out = Vec::new();
        map_channels(&[0.2, 0.4], 2, 1, &mut out);
        assert!((out[0] - 0.3).abs() < 1e-6);
    }
}
