//! Playback engine.
//!
//! ```text
//!  UI / Android / CLI ──commands──▶ decode thread ──f32 ring──▶ cpal callback
//!          ▲                          (symphonia, rubato,          (pop, gain,
//!          └──────── status ───────── EQ, crossfade, queue)          write)
//! ```
//!
//! The decode thread owns the queue and every open decoder. It pre-opens the
//! next track so the switch is gapless, mixes the two with an equal-power curve
//! when crossfade is on, and tracks which track the listener is *hearing* by
//! recording where each track starts in the ring.

pub mod dsp;
pub mod output;
pub mod source;
pub mod spectrum;

use std::collections::VecDeque;
use std::sync::Arc;
use std::sync::atomic::Ordering;
use std::time::{Duration, Instant};

use crossbeam_channel::{Receiver, RecvTimeoutError, Sender};
use parking_lot::Mutex;
use rtrb::Producer;
use serde::{Deserialize, Serialize};

use crate::model::Track;
use crate::queue::{Queue, Repeat};
use dsp::{BassBoost, Effects, EqSettings, Equalizer, Reverb, Spatial, crossfade_gains};
use output::{Output, Shared};
use source::TrackSource;

const CHUNK_FRAMES: usize = 2048;
/// Pre-open the next track this long before the current one ends.
const PREOPEN_MS: u64 = 20_000;
/// Suspend the device stream after this long paused.
const SUSPEND_AFTER: Duration = Duration::from_secs(30);

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum PlayState {
    #[default]
    Stopped,
    Loading,
    Playing,
    Paused,
}

#[derive(Debug)]
pub enum Command {
    /// Replace the queue and start at `start`.
    PlayQueue {
        tracks: Vec<Track>,
        start: usize,
        position_ms: u64,
        play: bool,
    },
    Play,
    Pause,
    Toggle,
    Next,
    Previous,
    Seek(u64),
    Jump(usize),
    Enqueue(Track),
    PlayNext(Track),
    Remove(usize),
    Move(usize, usize),
    Shuffle(bool),
    Repeat(Repeat),
    Eq(EqSettings),
    Crossfade(u32),
    Gapless(bool),
    Effects(Effects),
    Stop,
    Shutdown,
}

/// What the UI shows. Cheap to clone; polled.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Status {
    pub state: PlayState,
    pub track: Option<Track>,
    pub position_ms: u64,
    pub duration_ms: u64,
    /// Position in the play-ordered queue of the track being heard.
    pub queue_pos: Option<usize>,
    pub queue_len: usize,
    /// Bumped whenever the queue's contents or order change.
    pub queue_version: u64,
    pub shuffle: bool,
    pub repeat: Repeat,
    pub volume: f32,
    pub crossfade_ms: u32,
    pub gapless: bool,
    pub eq: EqSettings,
    pub effects: Effects,
    /// Last error (track failed to open, etc.) with a sequence number for toasts.
    pub error: Option<String>,
    pub error_seq: u64,
    /// Bumped each time a new track becomes audible (play history).
    pub started_seq: u64,
    pub output: String,
    pub underruns: u64,
}

/// Handle to the playback engine. Clone freely.
#[derive(Clone)]
pub struct Player {
    tx: Sender<Command>,
    shared: Arc<Shared>,
    status: Arc<Mutex<Status>>,
    queue: Arc<Mutex<Vec<Track>>>,
}

impl Player {
    pub fn start() -> Player {
        let (tx, rx) = crossbeam_channel::unbounded();
        let shared = Shared::new();
        let status = Arc::new(Mutex::new(Status {
            volume: 1.0,
            gapless: true,
            ..Default::default()
        }));
        let queue = Arc::new(Mutex::new(Vec::new()));
        let (s2, st2, q2) = (Arc::clone(&shared), Arc::clone(&status), Arc::clone(&queue));
        std::thread::Builder::new()
            .name("tm-decode".into())
            .spawn(move || Engine::new(rx, s2, st2, q2).run())
            .expect("spawn decode thread");
        Player {
            tx,
            shared,
            status,
            queue,
        }
    }

    pub fn send(&self, cmd: Command) {
        let _ = self.tx.send(cmd);
    }

    /// Turns the visualiser's analysis on or off (it costs a little CPU).
    pub fn set_visualizer(&self, on: bool) {
        self.shared.spectrum.set_enabled(on);
    }

    /// 16 band levels (0..=255) for the sound being heard right now.
    pub fn spectrum(&self) -> [u8; spectrum::BANDS] {
        if !self.shared.spectrum.enabled() || self.shared.paused.load(Ordering::Relaxed) {
            return [0; spectrum::BANDS];
        }
        self.shared
            .spectrum
            .at(self.shared.consumed.load(Ordering::Acquire))
    }

    pub fn status(&self) -> Status {
        self.status.lock().clone()
    }

    /// Tracks in play order (snapshot taken when `queue_version` changed).
    pub fn queue(&self) -> Vec<Track> {
        self.queue.lock().clone()
    }

    /// 0..=1 slider value; mapped to a perceptual (squared) gain.
    pub fn set_volume(&self, v: f32) {
        let v = v.clamp(0.0, 1.0);
        self.shared
            .volume
            .store((v * v).to_bits(), Ordering::Relaxed);
        self.status.lock().volume = v;
    }
}

struct Active {
    src: TrackSource,
    track: Track,
    qpos: usize,
    /// Output frames produced so far (plus the seek offset).
    frames: u64,
    /// Playback speed this source was opened with (1000 = normal).
    speed: u32,
}

impl Active {
    /// Position in the song (not wall-clock time).
    fn position_ms(&self, rate: u32) -> u64 {
        self.frames * self.speed as u64 / rate as u64
    }

    fn remaining_ms(&self, rate: u32) -> u64 {
        self.src.duration_ms.saturating_sub(self.position_ms(rate))
    }
}

struct Segment {
    /// Ring frame index where this track starts being heard.
    start: u64,
    track: Track,
    qpos: usize,
    offset_ms: u64,
}

struct Engine {
    rx: Receiver<Command>,
    shared: Arc<Shared>,
    status: Arc<Mutex<Status>>,
    queue_out: Arc<Mutex<Vec<Track>>>,
    queue: Queue,
    queue_version: u64,
    out: Output,
    ring: Producer<f32>,
    /// Rings sent to the callback.
    gen_sent: u64,
    written: u64,
    segments: VecDeque<Segment>,
    cur: Option<Active>,
    next: Option<Active>,
    /// Crossfade progress in frames, while mixing.
    xf_pos: Option<u64>,
    crossfade_ms: u32,
    gapless: bool,
    eq: Equalizer,
    reverb: Reverb,
    bass: BassBoost,
    spatial: Spatial,
    effects: Effects,
    state: PlayState,
    ending: bool,
    paused_since: Option<Instant>,
    buf: Vec<f32>,
    buf_next: Vec<f32>,
    error: Option<String>,
    error_seq: u64,
    started_seq: u64,
    last_heard: Option<(String, usize)>,
    failures: u32,
}

impl Engine {
    fn new(
        rx: Receiver<Command>,
        shared: Arc<Shared>,
        status: Arc<Mutex<Status>>,
        queue_out: Arc<Mutex<Vec<Track>>>,
    ) -> Self {
        let (out, ring) = Output::open(Arc::clone(&shared));
        let eq = Equalizer::new(out.rate, out.channels);
        let reverb = Reverb::new(out.rate, out.channels);
        let bass = BassBoost::new(out.rate, out.channels);
        let spatial = Spatial::new(out.rate);
        Engine {
            rx,
            shared,
            status,
            queue_out,
            queue: Queue::new(),
            queue_version: 0,
            ring,
            gen_sent: 0,
            written: 0,
            segments: VecDeque::new(),
            cur: None,
            next: None,
            xf_pos: None,
            crossfade_ms: 0,
            gapless: true,
            eq,
            reverb,
            bass,
            spatial,
            effects: Effects::default(),
            state: PlayState::Stopped,
            ending: false,
            paused_since: None,
            buf: Vec::with_capacity(CHUNK_FRAMES * out.channels * 2),
            buf_next: Vec::with_capacity(CHUNK_FRAMES * out.channels * 2),
            error: None,
            error_seq: 0,
            started_seq: 0,
            last_heard: None,
            failures: 0,
            out,
        }
    }

    fn run(mut self) {
        loop {
            let busy = self.wants_data() && self.ring.slots() >= CHUNK_FRAMES * self.out.channels;
            let timeout = if busy {
                Duration::ZERO
            } else {
                Duration::from_millis(15)
            };
            match self.rx.recv_timeout(timeout) {
                Ok(Command::Shutdown) | Err(RecvTimeoutError::Disconnected) => return,
                Ok(cmd) => {
                    self.handle(cmd);
                    while let Ok(cmd) = self.rx.try_recv() {
                        if matches!(cmd, Command::Shutdown) {
                            return;
                        }
                        self.handle(cmd);
                    }
                }
                Err(RecvTimeoutError::Timeout) => {}
            }
            self.fill();
            self.housekeeping();
            self.publish();
        }
    }

    fn wants_data(&self) -> bool {
        self.cur.is_some()
            && !self.ending
            && matches!(self.state, PlayState::Playing | PlayState::Paused)
    }

    fn rate(&self) -> u32 {
        self.out.rate
    }

    fn set_error(&mut self, e: String) {
        tracing::warn!("{e}");
        self.error = Some(e);
        self.error_seq += 1;
    }

    fn queue_changed(&mut self) {
        self.queue_version += 1;
        *self.queue_out.lock() = self.queue.ordered();
        // A pre-opened next track may no longer be next.
        let want = self.queue.peek_next().map(|t| t.id.clone());
        if self
            .next
            .as_ref()
            .map(|n| Some(n.track.id.clone()) != want)
            .unwrap_or(false)
        {
            self.next = None;
            self.xf_pos = None;
        }
    }

    fn handle(&mut self, cmd: Command) {
        match cmd {
            Command::PlayQueue {
                tracks,
                start,
                position_ms,
                play,
            } => {
                self.queue.set(tracks, start);
                self.queue_changed();
                self.load_current(position_ms, play);
            }
            Command::Play => self.resume(),
            Command::Pause => self.pause(),
            Command::Toggle => {
                if self.state == PlayState::Playing {
                    self.pause()
                } else {
                    self.resume()
                }
            }
            Command::Next => {
                let play = self.state != PlayState::Paused;
                self.sync_queue_to_heard();
                if self.queue.advance(true).is_some() {
                    self.load_current(0, play);
                }
            }
            Command::Previous => {
                let (pos, _) = self.heard();
                let play = self.state != PlayState::Paused;
                self.sync_queue_to_heard();
                // Past 3 s, Previous restarts the track; otherwise it goes back.
                if pos > 3000 || self.queue.previous().is_some() {
                    self.load_current(0, play);
                }
            }
            Command::Seek(ms) => {
                let play = self.state != PlayState::Paused;
                self.sync_queue_to_heard();
                self.load_current(ms, play);
            }
            Command::Jump(pos) => {
                if self.queue.jump(pos).is_some() {
                    self.load_current(0, true);
                }
            }
            Command::Enqueue(t) => {
                self.queue.push(t);
                self.queue_changed();
                if self.cur.is_none() && self.state == PlayState::Stopped {
                    self.load_current(0, false);
                }
            }
            Command::PlayNext(t) => {
                self.queue.insert_next(t);
                self.queue_changed();
            }
            Command::Remove(pos) => {
                self.sync_queue_to_heard();
                let removing_current = self.queue.current_pos() == Some(pos);
                self.queue.remove(pos);
                self.queue_changed();
                if removing_current {
                    let play = self.state == PlayState::Playing;
                    if self.queue.is_empty() {
                        self.stop();
                    } else {
                        self.load_current(0, play);
                    }
                }
            }
            Command::Move(a, b) => {
                self.sync_queue_to_heard();
                self.queue.move_item(a, b);
                self.queue_changed();
            }
            Command::Shuffle(on) => {
                self.sync_queue_to_heard();
                self.queue.set_shuffle(on);
                self.queue_changed();
            }
            Command::Repeat(r) => {
                self.queue.repeat = r;
                self.queue_changed();
            }
            Command::Eq(s) => self.eq.set(s),
            Command::Crossfade(ms) => self.crossfade_ms = ms.min(12_000),
            Command::Gapless(on) => self.gapless = on,
            Command::Effects(fx) => {
                let respeed = fx.speed_permille() != self.effects.speed_permille();
                self.effects = fx;
                self.reverb.set_mix(fx.reverb);
                self.bass.set(fx.bass);
                self.spatial.set(fx.spatial);
                // A new speed needs a new resampler: reopen where the listener is.
                if respeed && self.cur.is_some() {
                    let (pos, _) = self.heard();
                    let play = self.state == PlayState::Playing;
                    self.sync_queue_to_heard();
                    self.load_current(pos, play);
                } else {
                    self.publish();
                }
            }
            Command::Stop => self.stop(),
            Command::Shutdown => {}
        }
    }

    /// Near a track boundary the decoder may be ahead of what is audible;
    /// user actions apply to what the listener hears.
    fn sync_queue_to_heard(&mut self) {
        if let Some(seg) = self.current_segment() {
            let qpos = seg.qpos;
            if self.queue.current_pos() != Some(qpos) {
                self.queue.jump(qpos);
            }
        }
    }

    fn pause(&mut self) {
        if matches!(self.state, PlayState::Playing | PlayState::Loading) {
            self.state = PlayState::Paused;
            self.shared.paused.store(true, Ordering::Release);
            self.paused_since = Some(Instant::now());
        }
    }

    fn resume(&mut self) {
        if self.cur.is_none() {
            if self.queue.current().is_some() {
                self.load_current(0, true);
            }
            return;
        }
        if self.ending {
            // Finished queue: start over from the current track.
            self.load_current(0, true);
            return;
        }
        self.out.suspend(false);
        self.paused_since = None;
        self.state = PlayState::Playing;
        self.shared.paused.store(false, Ordering::Release);
    }

    fn stop(&mut self) {
        self.shared.spectrum.clear();
        self.cur = None;
        self.next = None;
        self.xf_pos = None;
        self.segments.clear();
        self.state = PlayState::Stopped;
        self.ending = false;
        self.shared.paused.store(true, Ordering::Release);
        self.ring = self.out.new_ring();
        self.gen_sent += 1;
        self.written = 0;
    }

    fn open(&mut self, track: &Track, qpos: usize) -> Option<Active> {
        let speed = self.effects.speed_permille();
        // Streaming hosts hiccup (a dead mirror behind a redirect, a reset
        // connection): try a remote song a few times before giving up.
        let tries = if track.is_remote() { 3 } else { 1 };
        let mut opened = TrackSource::open(track, self.out.rate, self.out.channels, speed);
        for _ in 1..tries {
            if opened.is_ok() {
                break;
            }
            std::thread::sleep(Duration::from_millis(350));
            opened = TrackSource::open(track, self.out.rate, self.out.channels, speed);
        }
        match opened {
            Ok(src) => {
                self.failures = 0;
                Some(Active {
                    src,
                    track: track.clone(),
                    qpos,
                    frames: 0,
                    speed,
                })
            }
            Err(e) => {
                self.failures += 1;
                self.set_error(format!(
                    "Couldn't play \u{201c}{}\u{201d}: {e}",
                    track.title
                ));
                None
            }
        }
    }

    /// Flushes and starts the queue's current track at `position_ms`.
    fn load_current(&mut self, position_ms: u64, play: bool) {
        self.shared.spectrum.clear();
        self.ring = self.out.new_ring();
        self.gen_sent += 1;
        self.written = 0;
        self.segments.clear();
        self.next = None;
        self.xf_pos = None;
        self.ending = false;
        self.eq.reset();
        self.reverb.reset();
        self.bass.reset();
        self.spatial.reset();
        self.state = PlayState::Loading;
        self.publish();
        loop {
            let Some(track) = self.queue.current().cloned() else {
                self.stop();
                return;
            };
            let qpos = self.queue.current_pos().unwrap_or(0);
            if let Some(mut a) = self.open(&track, qpos) {
                let mut offset = 0;
                if position_ms > 0 {
                    offset = a.src.seek(position_ms);
                    a.frames = offset * self.rate() as u64 / a.speed.max(1) as u64;
                }
                self.segments.push_back(Segment {
                    start: 0,
                    track,
                    qpos,
                    offset_ms: offset,
                });
                self.cur = Some(a);
                break;
            }
            // Skip unplayable tracks, but don't spin through a broken queue.
            if self.failures >= 5 || self.queue.advance(true).is_none() {
                self.stop();
                return;
            }
        }
        if play {
            self.state = PlayState::Playing;
            self.paused_since = None;
            self.out.suspend(false);
            self.shared.paused.store(false, Ordering::Release);
        } else {
            self.state = PlayState::Paused;
            self.paused_since = Some(Instant::now());
            self.shared.paused.store(true, Ordering::Release);
        }
    }

    /// Opens the next track ahead of time when the current one nears its end.
    fn maybe_preopen(&mut self) {
        if self.next.is_some() || (!self.gapless && self.crossfade_ms == 0) {
            return;
        }
        // A live station has no end to prepare for.
        if self.cur.as_ref().is_some_and(|c| c.track.is_live()) {
            return;
        }
        let rate = self.rate();
        let Some(cur) = &self.cur else { return };
        if cur.remaining_ms(rate) > PREOPEN_MS + self.crossfade_ms as u64 {
            return;
        }
        let Some(next) = self.queue.peek_next().cloned() else {
            return;
        };
        let qpos = match self.queue.current_pos() {
            Some(p) if self.queue.repeat == Repeat::One => p,
            Some(p) if p + 1 < self.queue.len() => p + 1,
            _ => 0,
        };
        self.next = self.open(&next, qpos);
    }

    fn fill(&mut self) {
        if !self.wants_data() {
            return;
        }
        let ch = self.out.channels;
        let mut budget = 8; // chunks per loop, so commands stay responsive
        while budget > 0 && self.ring.slots() >= CHUNK_FRAMES * ch {
            budget -= 1;
            self.maybe_preopen();
            if !self.produce_chunk() {
                break;
            }
        }
    }

    /// Decodes one chunk into the ring. Returns false when nothing more can be produced.
    fn produce_chunk(&mut self) -> bool {
        let rate = self.rate();
        let ch = self.out.channels;
        let xf_frames = self.crossfade_ms as u64 * rate as u64 / 1000;
        self.buf.clear();
        let Some(cur) = self.cur.as_mut() else {
            return false;
        };

        // Crossfade: start mixing once the current track is within the fade window.
        if xf_frames > 0
            && self.next.is_some()
            && self.xf_pos.is_none()
            && cur.remaining_ms(rate) * rate as u64 / 1000 <= xf_frames
            && cur.src.duration_ms > self.crossfade_ms as u64 * 2
        {
            self.xf_pos = Some(0);
            if let Some(n) = &self.next {
                self.segments.push_back(Segment {
                    start: self.written,
                    track: n.track.clone(),
                    qpos: n.qpos,
                    offset_ms: 0,
                });
            }
        }

        let got = cur.src.read(&mut self.buf, CHUNK_FRAMES);
        cur.frames += got as u64;

        if let (Some(xf), Some(next)) = (self.xf_pos, self.next.as_mut()) {
            // Mix the incoming track under the outgoing one.
            self.buf_next.clear();
            let n = next.src.read(&mut self.buf_next, CHUNK_FRAMES);
            next.frames += n as u64;
            let frames = got.max(n);
            self.buf.resize(frames * ch, 0.0);
            self.buf_next.resize(frames * ch, 0.0);
            for f in 0..frames {
                let (go, gi) = crossfade_gains((xf + f as u64) as f32 / xf_frames.max(1) as f32);
                for c in 0..ch {
                    let i = f * ch + c;
                    self.buf[i] = self.buf[i] * go + self.buf_next[i] * gi;
                }
            }
            self.xf_pos = Some(xf + frames as u64);
            if got < CHUNK_FRAMES {
                // Outgoing track finished: the incoming one takes over.
                self.cur = self.next.take();
                self.xf_pos = None;
                self.queue.advance(false);
            }
            self.push_buf();
            return true;
        }

        if got < CHUNK_FRAMES {
            // Current track ended inside this chunk: continue with the next one
            // in the same chunk, so there is no gap.
            let produced = self.buf.len() / ch;
            let ended_at = self.written + produced as u64;
            let following = if self.gapless || self.crossfade_ms > 0 {
                self.next.take()
            } else {
                None
            };
            let following = match following {
                Some(n) => {
                    self.queue.advance(false);
                    Some(n)
                }
                None => match self.queue.advance(false).cloned() {
                    Some(t) => {
                        let qpos = self.queue.current_pos().unwrap_or(0);
                        self.open(&t, qpos)
                    }
                    None => None,
                },
            };
            match following {
                Some(mut n) => {
                    let want = CHUNK_FRAMES - produced;
                    let more = n.src.read(&mut self.buf, want);
                    n.frames += more as u64;
                    self.segments.push_back(Segment {
                        start: ended_at,
                        track: n.track.clone(),
                        qpos: n.qpos,
                        offset_ms: 0,
                    });
                    self.cur = Some(n);
                }
                None => {
                    // End of the queue.
                    self.ending = true;
                }
            }
        }
        if self.buf.is_empty() {
            return !self.ending;
        }
        self.push_buf();
        !self.ending
    }

    fn push_buf(&mut self) {
        if self.shared.spectrum.enabled() {
            let bands = spectrum::analyze(&self.buf, self.out.channels, self.out.rate);
            self.shared.spectrum.push(self.written, bands);
        }
        self.eq.process(&mut self.buf);
        self.bass.process(&mut self.buf);
        self.reverb.process(&mut self.buf);
        self.spatial.process(&mut self.buf, self.out.channels);
        let ch = self.out.channels;
        let mut slice = &self.buf[..];
        while !slice.is_empty() {
            let (_, rest) = self.ring.push_partial_slice(slice);
            if rest.len() == slice.len() {
                // Ring full (we only write when there is room, so rare).
                std::thread::sleep(Duration::from_millis(2));
            }
            slice = rest;
        }
        self.written += (self.buf.len() / ch) as u64;
    }

    fn consumed(&self) -> u64 {
        if self.shared.ring_gen.load(Ordering::Acquire) == self.gen_sent {
            self.shared.consumed.load(Ordering::Acquire)
        } else {
            0
        }
    }

    fn current_segment(&self) -> Option<&Segment> {
        let consumed = self.consumed();
        self.segments
            .iter()
            .rev()
            .find(|s| s.start <= consumed)
            .or(self.segments.front())
    }

    /// (position ms, segment index) of what is audible.
    fn heard(&self) -> (u64, Option<usize>) {
        let consumed = self.consumed();
        let rate = self.rate() as u64;
        match self.segments.iter().rposition(|s| s.start <= consumed) {
            Some(i) => {
                let s = &self.segments[i];
                let speed = self.effects.speed_permille() as u64;
                (s.offset_ms + (consumed - s.start) * speed / rate, Some(i))
            }
            None => (
                self.segments.front().map(|s| s.offset_ms).unwrap_or(0),
                None,
            ),
        }
    }

    fn housekeeping(&mut self) {
        self.out.collect_garbage();
        // Drop segments the listener has moved past.
        let consumed = self.consumed();
        while self.segments.len() > 1 && self.segments[1].start <= consumed {
            self.segments.pop_front();
        }
        // Queue finished and the last samples have been heard.
        if self.ending && consumed >= self.written && self.state == PlayState::Playing {
            self.state = PlayState::Paused;
            self.shared.paused.store(true, Ordering::Release);
            self.paused_since = Some(Instant::now());
        }
        if let Some(since) = self.paused_since
            && since.elapsed() > SUSPEND_AFTER
        {
            self.out.suspend(true);
        }
    }

    fn publish(&mut self) {
        let (pos, _) = self.heard();
        let seg = self.current_segment();
        let track = seg
            .map(|s| s.track.clone())
            .or_else(|| self.queue.current().cloned());
        let qpos = seg.map(|s| s.qpos).or(self.queue.current_pos());
        if let Some(t) = &track {
            let key = (t.id.clone(), qpos.unwrap_or(0));
            if self.state == PlayState::Playing && self.last_heard.as_ref() != Some(&key) {
                self.last_heard = Some(key);
                self.started_seq += 1;
            }
        }
        let duration_ms = match (&self.cur, &track) {
            (Some(c), Some(t)) if c.track.id == t.id => c.src.duration_ms,
            (_, Some(t)) => t.duration_ms as u64,
            _ => 0,
        };
        let mut s = self.status.lock();
        s.state = self.state;
        s.position_ms = if self.ending && self.state != PlayState::Playing {
            0
        } else {
            pos.min(duration_ms.max(pos))
        };
        s.duration_ms = duration_ms;
        s.track = track;
        s.queue_pos = qpos;
        s.queue_len = self.queue.len();
        s.queue_version = self.queue_version;
        s.shuffle = self.queue.shuffle;
        s.repeat = self.queue.repeat;
        s.crossfade_ms = self.crossfade_ms;
        s.gapless = self.gapless;
        s.effects = self.effects;
        if &s.eq != self.eq.settings() {
            s.eq = self.eq.settings().clone();
        }
        s.error = self.error.clone();
        s.error_seq = self.error_seq;
        s.started_seq = self.started_seq;
        if s.output.is_empty() {
            s.output = self.out.description.clone();
        }
        s.underruns = self.shared.underruns.load(Ordering::Relaxed);
    }
}
