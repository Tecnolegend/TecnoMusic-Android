//! Audio output. The cpal callback only pops samples from a lock-free ring,
//! applies a gain ramp and writes them out: no allocation, locking or I/O.
//!
//! Flushing (seek, skip) works by swapping in a whole new ring: the decode
//! thread sends a fresh consumer through `swap`, the callback adopts it and
//! hands the old one back through `trash` so it is freed off the audio thread.

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering};
use std::time::Duration;

use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
use cpal::{FromSample, SampleFormat, SizedSample};
use rtrb::{Consumer, Producer, RingBuffer};

/// State shared between the decode thread and the callback. Atomics only.
pub struct Shared {
    pub paused: AtomicBool,
    /// f32 bits, 0..=1 (already perceptually mapped by the caller).
    pub volume: AtomicU32,
    /// Frames consumed from the current ring.
    pub consumed: AtomicU64,
    /// Number of rings adopted by the callback.
    pub ring_gen: AtomicU64,
    pub underruns: AtomicU64,
    /// The device went away (headphones, Bluetooth): the stream must be rebuilt.
    pub device_lost: AtomicBool,
    /// Waveform of the current stream, filled in as it plays (streams can't
    /// be analysed ahead): track id and bar heights.
    pub live_wave: parking_lot::Mutex<(String, Vec<u8>)>,
    /// Spectrum for the visualiser.
    pub spectrum: super::spectrum::Spectrum,
}

impl Shared {
    pub fn new() -> Arc<Self> {
        Arc::new(Shared {
            paused: AtomicBool::new(true),
            volume: AtomicU32::new(1.0f32.to_bits()),
            consumed: AtomicU64::new(0),
            ring_gen: AtomicU64::new(0),
            underruns: AtomicU64::new(0),
            device_lost: AtomicBool::new(false),
            live_wave: Default::default(),
            spectrum: Default::default(),
        })
    }
}

struct Callback {
    ring: Consumer<f32>,
    swap: Consumer<Consumer<f32>>,
    trash: Producer<Consumer<f32>>,
    shared: Arc<Shared>,
    channels: usize,
    gain: f32,
    /// Gain change per frame: a ~8 ms ramp avoids clicks on pause/resume.
    step: f32,
}

impl Callback {
    #[inline]
    fn fill<T: SizedSample + FromSample<f32>>(&mut self, data: &mut [T]) {
        if let Ok(new) = self.swap.pop() {
            let old = std::mem::replace(&mut self.ring, new);
            let _ = self.trash.push(old);
            self.shared.consumed.store(0, Ordering::Release);
            self.shared.ring_gen.fetch_add(1, Ordering::AcqRel);
        }
        let paused = self.shared.paused.load(Ordering::Acquire);
        let volume = f32::from_bits(self.shared.volume.load(Ordering::Relaxed));
        let target = if paused { 0.0 } else { volume };
        let silence = T::from_sample(0.0f32);
        if paused && self.gain <= 0.0 {
            data.fill(silence);
            return;
        }
        let ch = self.channels;
        let want = data.len() / ch;
        let avail = self.ring.slots() / ch;
        let frames = want.min(avail);
        if frames < want && !paused {
            self.shared.underruns.fetch_add(1, Ordering::Relaxed);
        }
        if let Ok(chunk) = self.ring.read_chunk(frames * ch) {
            let (a, b) = chunk.as_slices();
            let mut i = 0;
            for frame in a.chunks_exact(ch).chain(b.chunks_exact(ch)) {
                if self.gain < target {
                    self.gain = (self.gain + self.step).min(target);
                } else if self.gain > target {
                    self.gain = (self.gain - self.step).max(target);
                }
                for s in frame {
                    data[i] = T::from_sample(*s * self.gain);
                    i += 1;
                }
            }
            chunk.commit_all();
            self.shared
                .consumed
                .fetch_add(frames as u64, Ordering::AcqRel);
        }
        data[frames * ch..].fill(silence);
    }
}

/// Decode-thread side of the output.
pub struct Output {
    pub rate: u32,
    pub channels: usize,
    pub description: String,
    swap: Producer<Consumer<f32>>,
    trash: Consumer<Consumer<f32>>,
    stream: Option<cpal::Stream>,
    stream_running: bool,
    null_stop: Option<Arc<AtomicBool>>,
    shared: Arc<Shared>,
}

impl Output {
    /// Opens the default device; falls back to a silent real-time sink (no
    /// device, CI) so the rest of the player keeps working.
    pub fn open(shared: Arc<Shared>) -> (Output, Producer<f32>) {
        match Self::open_cpal(Arc::clone(&shared)) {
            Ok(v) => v,
            Err(e) => {
                tracing::warn!("no audio device ({e}); using a silent sink");
                Self::open_null(shared)
            }
        }
    }

    fn channels_ring(rate: u32, channels: usize) -> (Producer<f32>, Consumer<f32>) {
        // ~0.4 s: deep enough to ride out scheduling hiccups, short enough that
        // a flush feels instant even before the swap lands.
        RingBuffer::new((rate as usize * 2 / 5) * channels)
    }

    fn open_cpal(shared: Arc<Shared>) -> anyhow::Result<(Output, Producer<f32>)> {
        let host = cpal::default_host();
        let device = host
            .default_output_device()
            .ok_or_else(|| anyhow::anyhow!("no default output device"))?;
        let supported = device.default_output_config()?;
        let format = supported.sample_format();
        let config: cpal::StreamConfig = supported.into();
        let rate = config.sample_rate;
        let channels = config.channels as usize;
        let (prod, cons) = Self::channels_ring(rate, channels);
        let (swap_tx, swap_rx) = RingBuffer::new(8);
        let (trash_tx, trash_rx) = RingBuffer::new(8);
        let mut cb = Callback {
            ring: cons,
            swap: swap_rx,
            trash: trash_tx,
            shared: Arc::clone(&shared),
            channels,
            gain: 0.0,
            step: 1.0 / (rate as f32 * 0.008),
        };
        let lost = Arc::clone(&shared);
        let err = move |e: cpal::Error| {
            use cpal::ErrorKind::{DeviceNotAvailable, StreamInvalidated};
            tracing::warn!("audio stream: {e}");
            if matches!(e.kind(), DeviceNotAvailable | StreamInvalidated) {
                lost.device_lost.store(true, Ordering::Release);
            }
        };
        let stream = match format {
            SampleFormat::F32 => device.build_output_stream(
                config,
                move |d: &mut [f32], _: &cpal::OutputCallbackInfo| cb.fill(d),
                err,
                None,
            )?,
            SampleFormat::I16 => device.build_output_stream(
                config,
                move |d: &mut [i16], _: &cpal::OutputCallbackInfo| cb.fill(d),
                err,
                None,
            )?,
            SampleFormat::I32 => device.build_output_stream(
                config,
                move |d: &mut [i32], _: &cpal::OutputCallbackInfo| cb.fill(d),
                err,
                None,
            )?,
            SampleFormat::U16 => device.build_output_stream(
                config,
                move |d: &mut [u16], _: &cpal::OutputCallbackInfo| cb.fill(d),
                err,
                None,
            )?,
            other => anyhow::bail!("unsupported sample format {other}"),
        };
        stream.play()?;
        let description = format!(
            "{} · {} kHz · {format}",
            device_name(&device),
            rate as f32 / 1000.0
        );
        Ok((
            Output {
                rate,
                channels,
                description,
                swap: swap_tx,
                trash: trash_rx,
                stream: Some(stream),
                stream_running: true,
                null_stop: None,
                shared,
            },
            prod,
        ))
    }

    /// True when there is no real device behind this output.
    pub fn is_silent(&self) -> bool {
        self.stream.is_none()
    }

    fn open_null(shared: Arc<Shared>) -> (Output, Producer<f32>) {
        let rate = 48_000;
        let channels = 2;
        let (prod, cons) = Self::channels_ring(rate, channels);
        let (swap_tx, swap_rx) = RingBuffer::new(8);
        let (trash_tx, trash_rx) = RingBuffer::new(8);
        let mut cb = Callback {
            ring: cons,
            swap: swap_rx,
            trash: trash_tx,
            shared: Arc::clone(&shared),
            channels,
            gain: 0.0,
            step: 1.0 / (rate as f32 * 0.008),
        };
        let stop = Arc::new(AtomicBool::new(false));
        let stop2 = Arc::clone(&stop);
        let _ = std::thread::Builder::new()
            .name("tm-null-sink".into())
            .spawn(move || {
                let mut buf = vec![0f32; 480 * channels];
                while !stop2.load(Ordering::Relaxed) {
                    std::thread::sleep(Duration::from_millis(10));
                    cb.fill(&mut buf);
                }
            });
        (
            Output {
                rate,
                channels,
                description: "No audio device (silent)".into(),
                swap: swap_tx,
                trash: trash_rx,
                stream: None,
                stream_running: true,
                null_stop: Some(stop),
                shared,
            },
            prod,
        )
    }

    /// Replaces the ring (flush). Returns the new producer.
    pub fn new_ring(&mut self) -> Producer<f32> {
        while self.trash.pop().is_ok() {}
        let (prod, cons) = Self::channels_ring(self.rate, self.channels);
        if self.swap.push(cons).is_err() {
            tracing::warn!("ring swap queue full");
        }
        prod
    }

    /// Frees rings the callback has handed back.
    pub fn collect_garbage(&mut self) {
        while self.trash.pop().is_ok() {}
    }

    /// Suspends the device stream after a long pause (saves battery).
    pub fn suspend(&mut self, suspend: bool) {
        if let Some(s) = &self.stream {
            if suspend && self.stream_running {
                let _ = s.pause();
                self.stream_running = false;
            } else if !suspend && !self.stream_running {
                if s.play().is_err() {
                    // The device changed while the stream was asleep.
                    self.shared.device_lost.store(true, Ordering::Release);
                }
                self.stream_running = true;
            }
        }
    }
}

impl Drop for Output {
    fn drop(&mut self) {
        if let Some(s) = &self.null_stop {
            s.store(true, Ordering::Relaxed);
        }
    }
}

fn device_name(device: &cpal::Device) -> String {
    device
        .description()
        .map(|d| d.name().to_string())
        .unwrap_or_else(|_| "Default output".into())
}
