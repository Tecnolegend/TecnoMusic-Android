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

/// Every codec Symphonia ships, plus Opus (WhatsApp voice, downloader apps).
fn codecs() -> &'static symphonia::core::codecs::registry::CodecRegistry {
    use std::sync::OnceLock;
    static REG: OnceLock<symphonia::core::codecs::registry::CodecRegistry> = OnceLock::new();
    REG.get_or_init(|| {
        let mut r = symphonia::core::codecs::registry::CodecRegistry::new();
        symphonia::default::register_enabled_codecs(&mut r);
        r.register_audio_decoder::<symphonia_adapter_libopus::OpusDecoder>();
        r
    })
}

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
    /// Endless radio stream: no duration, cannot seek.
    live: bool,
    /// For streams: is there too little data to decode without waiting?
    starving: Option<crate::net::Starving>,
    pub duration_ms: u64,
}

impl TrackSource {
    /// Opens `track` for output at `out_rate`. `speed_permille` other than 1000
    /// plays it faster or slower (pitch follows), by resampling from a
    /// pretend source rate.
    pub fn open(
        track: &Track,
        out_rate: u32,
        out_channels: usize,
        speed_permille: u32,
    ) -> anyhow::Result<Self> {
        let live = track.is_live();
        let mut starving = None;
        let source: Box<dyn MediaSource> = if live {
            let s = crate::net::LiveSource::open(&track.location)?;
            starving = Some(s.starving());
            Box::new(s)
        } else if track.is_remote() {
            let s = HttpSource::open(&track.location)?;
            starving = Some(s.starving());
            Box::new(s)
        } else {
            Box::new(File::open(&track.location)?)
        };
        let mut hint = Hint::new();
        if let Some(ext) = std::path::Path::new(track.location.split('?').next().unwrap_or(""))
            .extension()
            .and_then(|e| e.to_str())
            .filter(|_| !live)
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
        let decoder = codecs().make_audio_decoder(
            &params,
            &AudioDecoderOptions::default(), /* gapless trimming is on by default */
        )?;
        // Rounded to 100 Hz so the resampler's ratio stays small.
        let in_rate = if speed_permille == 1000 {
            src_rate
        } else {
            ((src_rate as u64 * speed_permille as u64 / 1000).div_ceil(100) * 100) as u32
        };
        let resampler = if in_rate != out_rate {
            Some(Fft::<f32>::new(
                in_rate as usize,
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
            live,
            starving,
            duration_ms: if live {
                0
            } else {
                duration_ms.max(track.duration_ms as u64)
            },
        })
    }

    /// Would decoding now wait for the network?
    pub fn starving(&self) -> bool {
        self.ready_pos >= self.ready.len() && self.starving.as_ref().is_some_and(|f| f())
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
        if self.live {
            return 0;
        }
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

/// What symphonia can tell about a file without decoding it. Used by the
/// scanner when the tag reader cannot parse a file (fragmented MP4 from
/// downloaders, odd ID3 layouts).
#[derive(Clone, Debug, Default)]
pub struct ProbeInfo {
    pub duration_ms: u64,
    pub title: Option<String>,
    pub artist: Option<String>,
    pub album: Option<String>,
    pub genre: Option<String>,
    pub picture: Option<Vec<u8>>,
}

pub fn probe_file(path: &std::path::Path) -> Option<ProbeInfo> {
    use symphonia::core::meta::StandardTag;
    let file = File::open(path).ok()?;
    let mut hint = Hint::new();
    if let Some(ext) = path.extension().and_then(|e| e.to_str()) {
        hint.with_extension(ext);
    }
    let mss = MediaSourceStream::new(Box::new(file), MediaSourceStreamOptions::default());
    let mut format = symphonia::default::get_probe()
        .probe(
            &hint,
            mss,
            FormatOptions::default(),
            MetadataOptions::default(),
        )
        .ok()?;
    let t = format.default_track(TrackType::Audio)?;
    let track_id = t.id;
    let time_base = t.time_base;
    let rate = match &t.codec_params {
        Some(CodecParameters::Audio(p)) => p.sample_rate.unwrap_or(0),
        _ => 0,
    };
    let to_ms = |ts: u64| -> u64 {
        match time_base {
            Some(tb) => tb
                .calc_duration(symphonia::core::units::Duration::from(ts))
                .map(|t| t.as_millis().max(0) as u64)
                .unwrap_or(0),
            None if rate > 0 => ts * 1000 / rate as u64,
            None => 0,
        }
    };
    let mut info = ProbeInfo {
        duration_ms: t
            .duration
            .map(|d| to_ms(d.get()))
            .or_else(|| {
                t.num_frames
                    .filter(|_| rate > 0)
                    .map(|n| n * 1000 / rate as u64)
            })
            .unwrap_or(0),
        ..Default::default()
    };
    {
        let mut meta = format.metadata();
        if let Some(rev) = meta.skip_to_latest() {
            for tag in &rev.media.tags {
                match &tag.std {
                    Some(StandardTag::TrackTitle(v)) => info.title = Some(v.to_string()),
                    Some(StandardTag::Artist(v)) => info.artist = Some(v.to_string()),
                    Some(StandardTag::AlbumArtist(v)) if info.artist.is_none() => {
                        info.artist = Some(v.to_string())
                    }
                    Some(StandardTag::Album(v)) => info.album = Some(v.to_string()),
                    Some(StandardTag::Genre(v)) => info.genre = Some(v.to_string()),
                    _ => {}
                }
            }
            info.picture = rev.media.visuals.first().map(|v| v.data.to_vec());
        }
    }
    if info.duration_ms == 0 {
        // No duration in the headers (fragmented MP4, raw AAC): walk the
        // packets. No decoding, so this is about as fast as reading the file.
        let mut end = 0u64;
        let mut n = 0u32;
        while let Ok(Some(p)) = format.next_packet() {
            if p.track_id == track_id {
                end = end.max(p.pts.get().max(0) as u64 + p.dur.get());
            }
            n += 1;
            if n > 2_000_000 {
                break;
            }
        }
        info.duration_ms = to_ms(end);
    }
    Some(info)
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
        let mut src = TrackSource::open(&t, 48_000, 2, 1000).expect("open stream");
        assert_eq!(src.source_rate(), 44_100);
        let mut out = Vec::new();
        while src.read(&mut out, 4096) > 0 {}
        let frames = out.len() / 2;
        assert!((47_000..=49_000).contains(&frames), "got {frames} frames");
        let peak = out.iter().fold(0f32, |m, s| m.max(s.abs()));
        assert!((0.45..0.55).contains(&peak), "peak {peak}");
    }

    #[test]
    fn plays_a_live_stream_without_length_or_seeking() {
        let dir = tempfile::tempdir().unwrap();
        let wav = dir.path().join("t.wav");
        crate::testutil::write_sine_wav(&wav, 44_100, 2, 1.0, 440.0);
        let url = serve_once(std::fs::read(&wav).unwrap());
        let t = Track::new("radio:test", "Test FM", url);
        assert!(t.is_live());
        let mut src = TrackSource::open(&t, 48_000, 2, 1000).expect("open live stream");
        assert_eq!(src.duration_ms, 0, "live streams have no duration");
        assert_eq!(src.seek(5_000), 0, "live streams cannot seek");
        let mut out = Vec::new();
        while src.read(&mut out, 4096) > 0 {}
        assert!(out.len() / 2 > 40_000, "decoded {} frames", out.len() / 2);
    }

    #[test]
    fn seeks_within_a_file() {
        let dir = tempfile::tempdir().unwrap();
        let wav = dir.path().join("t.wav");
        crate::testutil::write_sine_wav(&wav, 48_000, 2, 2.0, 440.0);
        let mut src = TrackSource::open(
            &Track::new("f", "f", wav.to_string_lossy()),
            48_000,
            2,
            1000,
        )
        .unwrap();
        assert_eq!(src.duration_ms, 2000);
        let at = src.seek(1500);
        assert!((1450..=1550).contains(&at));
        let mut out = Vec::new();
        while src.read(&mut out, 4096) > 0 {}
        let frames = out.len() / 2;
        assert!((23_000..=25_000).contains(&frames), "got {frames}");
    }

    #[test]
    fn speed_changes_length() {
        let dir = tempfile::tempdir().unwrap();
        let wav = dir.path().join("t.wav");
        crate::testutil::write_sine_wav(&wav, 44_100, 2, 2.0, 440.0);
        let t = Track::new("f", "f", wav.to_string_lossy());
        for (speed, expect) in [(1250, 76_800), (850, 112_941)] {
            let mut src = TrackSource::open(&t, 48_000, 2, speed).unwrap();
            let mut out = Vec::new();
            while src.read(&mut out, 4096) > 0 {}
            let frames = (out.len() / 2) as i64;
            assert!(
                (frames - expect).abs() < 2_500,
                "speed {speed}: {frames} frames"
            );
        }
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
