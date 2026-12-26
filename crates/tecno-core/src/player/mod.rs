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
use dsp::{BassBoost, Effects, EqSettings, Equalizer, Karaoke, Reverb, Spatial, crossfade_gains};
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

/// What the analysis of a song means for playback.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Cue {
    /// Levelling gain.
    pub gain: f32,
    /// Audible part of the song.
    pub start_ms: u64,
    pub end_ms: u64,
}

type CueLookup = Box<dyn Fn(&str) -> Option<Cue> + Send + Sync>;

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
    /// Play every song at about the same loudness.
    Level(bool),
    /// Skip silence at the start and end of songs.
    Trim(bool),
    /// Repeat a part of the current song (start, end in ms), or stop repeating.
    Loop(Option<(u64, u64)>),
    /// New order for the tracks after the current one (see `Queue::reorder_upcoming`).
    ReorderUpcoming(Vec<usize>),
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
    /// Part of the song being repeated (ms).
    pub ab: Option<(u64, u64)>,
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
    queue: Arc<Mutex<Arc<Vec<Track>>>>,
    cues: Arc<std::sync::OnceLock<CueLookup>>,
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
        let queue = Arc::new(Mutex::new(Arc::new(Vec::new())));
        let cues = Arc::new(std::sync::OnceLock::new());
        let (s2, st2, q2) = (Arc::clone(&shared), Arc::clone(&status), Arc::clone(&queue));
        let c2 = Arc::clone(&cues);
        std::thread::Builder::new()
            .name("tm-decode".into())
            .spawn(move || Engine::new(rx, s2, st2, q2, c2).run())
            .expect("spawn decode thread");
        Player {
            tx,
            shared,
            status,
            queue,
            cues,
        }
    }

    /// Where the engine looks up levelling and trimming for a track id.
    pub fn set_cues(&self, f: impl Fn(&str) -> Option<Cue> + Send + Sync + 'static) {
        let _ = self.cues.set(Box::new(f));
    }

    /// Waveform heard so far of a streamed song (empty when it isn't `id`).
    pub fn live_wave(&self, id: &str) -> Vec<u8> {
        let w = self.shared.live_wave.lock();
        if w.0 == id { w.1.clone() } else { Vec::new() }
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
    pub fn queue(&self) -> Arc<Vec<Track>> {
        Arc::clone(&self.queue.lock())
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
    gain: f32,
    /// Stop here instead of at the end of the file (trailing silence).
    end_ms: Option<u64>,
}

impl Active {
    fn end(&self) -> u64 {
        match self.end_ms {
            Some(e) => e.min(self.src.duration_ms),
            None => self.src.duration_ms,
        }
    }

    /// Reads up to `frames` output frames, levelled, stopping where the song's
    /// sound ends. Fewer than asked means the song is over.
    fn read(&mut self, out: &mut Vec<f32>, frames: usize, rate: u32) -> usize {
        let want = match self.end_ms {
            Some(_) => {
                let left = self.remaining_ms(rate) * rate as u64 / self.speed.max(1) as u64;
                frames.min(left as usize)
            }
            None => frames,
        };
        let from = out.len();
        let got = self.src.read(out, want);
        if self.gain != 1.0 {
            for s in &mut out[from..] {
                *s *= self.gain;
            }
        }
        self.frames += got as u64;
        got
    }

    /// Position in the song (not wall-clock time).
    fn position_ms(&self, rate: u32) -> u64 {
        self.frames * self.speed as u64 / rate as u64
    }

    fn remaining_ms(&self, rate: u32) -> u64 {
        self.end().saturating_sub(self.position_ms(rate))
    }
}

/// Everything needed to open a track, movable to a helper thread.
struct Recipe {
    track: Track,
    qpos: usize,
    position_ms: u64,
    rate: u32,
    channels: usize,
    speed: u32,
    level: bool,
    trim: bool,
    cues: Arc<std::sync::OnceLock<CueLookup>>,
}

impl Recipe {
    fn open(self) -> anyhow::Result<Active> {
        let track = self.track;
        let open = || TrackSource::open(&track, self.rate, self.channels, self.speed);
        // Streaming hosts hiccup (a dead mirror behind a redirect, a reset
        // connection): try a remote song a few times before giving up.
        let mut opened = open();
        for _ in 0..if track.is_remote() { 2 } else { 0 } {
            if opened.is_ok() {
                break;
            }
            std::thread::sleep(Duration::from_millis(350));
            opened = open();
        }
        let src = opened?;
        let cue = (self.level || self.trim)
            .then(|| self.cues.get().and_then(|f| f(&track.id)))
            .flatten();
        let mut a = Active {
            src,
            track,
            qpos: self.qpos,
            frames: 0,
            speed: self.speed,
            gain: cue.filter(|_| self.level).map_or(1.0, |c| c.gain),
            end_ms: None,
        };
        let mut from = self.position_ms;
        if let Some(c) = cue.filter(|_| self.trim) {
            // Leave a natural tail; ignore gaps too short to notice.
            let end = c.end_ms + 250;
            if end + 400 < a.src.duration_ms {
                a.end_ms = Some(end);
            }
            if from == 0 && c.start_ms > 400 {
                from = c.start_ms - 80;
            }
        }
        if from > 0 {
            let at = a.src.seek(from);
            a.frames = at * self.rate as u64 / self.speed.max(1) as u64;
        }
        Ok(a)
    }

    fn open_in_background(self) -> Opening {
        let (tx, rx) = crossbeam_channel::bounded(1);
        let (id, title, speed) = (self.track.id.clone(), self.track.title.clone(), self.speed);
        let _ = std::thread::Builder::new()
            .name("tm-open".into())
            .spawn(move || {
                let _ = tx.send(self.open());
            });
        Opening {
            rx,
            id,
            title,
            speed,
            play: true,
        }
    }
}

/// A track being opened on a helper thread, so a slow server never blocks
/// the controls or the song that is playing.
struct Opening {
    rx: Receiver<anyhow::Result<Active>>,
    id: String,
    title: String,
    speed: u32,
    /// Start playing once it is open.
    play: bool,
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
    queue_out: Arc<Mutex<Arc<Vec<Track>>>>,
    cues: Arc<std::sync::OnceLock<CueLookup>>,
    level: bool,
    trim: bool,
    /// Repeating part of one song: (track id, start, end).
    ab: Option<(String, u64, u64)>,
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
    /// The current track, still being opened.
    opening: Option<Opening>,
    /// The next track, still being opened.
    preopening: Option<Opening>,
    /// A next track that failed to open: not tried again until its turn.
    bad_next: Option<String>,
    /// When to look for an audio device again after losing it.
    retry_output: Option<Instant>,
    /// Crossfade progress in frames, while mixing.
    xf_pos: Option<u64>,
    crossfade_ms: u32,
    gapless: bool,
    eq: Equalizer,
    reverb: Reverb,
    bass: BassBoost,
    spatial: Spatial,
    karaoke: Karaoke,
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
        queue_out: Arc<Mutex<Arc<Vec<Track>>>>,
        cues: Arc<std::sync::OnceLock<CueLookup>>,
    ) -> Self {
        let (out, ring) = Output::open(Arc::clone(&shared));
        let eq = Equalizer::new(out.rate, out.channels);
        let reverb = Reverb::new(out.rate, out.channels);
        let bass = BassBoost::new(out.rate, out.channels);
        let spatial = Spatial::new(out.rate);
        let karaoke = Karaoke::new(out.rate);
        Engine {
            rx,
            shared,
            status,
            queue_out,
            cues,
            level: false,
            trim: false,
            ab: None,
            queue: Queue::new(),
            queue_version: 0,
            ring,
            gen_sent: 0,
            written: 0,
            segments: VecDeque::new(),
            cur: None,
            next: None,
            opening: None,
            preopening: None,
            bad_next: None,
            retry_output: None,
            xf_pos: None,
            crossfade_ms: 0,
            gapless: true,
            eq,
            reverb,
            bass,
            spatial,
            karaoke,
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
            } else if self.state == PlayState::Playing
                || self.opening.is_some()
                || self.preopening.is_some()
            {
                Duration::from_millis(20)
            } else {
                // Nothing moves while paused; commands wake the thread at once.
                Duration::from_millis(1000)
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
            self.poll_opening();
            self.fill();
            self.housekeeping();
            self.publish();
        }
    }

    fn wants_data(&self) -> bool {
        self.cur.as_ref().is_some_and(|c| !c.src.starving())
            && self.opening.is_none()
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
        *self.queue_out.lock() = Arc::new(self.queue.ordered());
        // A pre-opened next track may no longer be next.
        let want = self.queue.peek_next().map(|t| t.id.clone());
        if self
            .next
            .as_ref()
            .map(|n| Some(&n.track.id) != want.as_ref())
            .unwrap_or(false)
        {
            self.next = None;
            self.xf_pos = None;
        }
        if self
            .preopening
            .as_ref()
            .is_some_and(|p| Some(&p.id) != want.as_ref())
        {
            self.preopening = None;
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
                if matches!(self.state, PlayState::Playing | PlayState::Loading) {
                    self.pause()
                } else {
                    self.resume()
                }
            }
            Command::Next => {
                let play = self.wants_play();
                self.sync_queue_to_heard();
                if self.queue.advance(true).is_some() {
                    self.load_current(0, play);
                }
            }
            Command::Previous => {
                let (pos, _) = self.heard();
                let play = self.wants_play();
                self.sync_queue_to_heard();
                // Past 3 s, Previous restarts the track; otherwise it goes back.
                if pos > 3000 || self.queue.previous().is_some() {
                    self.load_current(0, play);
                }
            }
            Command::Seek(ms) => {
                let play = self.wants_play();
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
                    let play = self.state != PlayState::Stopped && self.wants_play();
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
                self.karaoke.set(fx.karaoke);
                // A new speed needs a new resampler: reopen where the listener is.
                if respeed && self.cur.is_some() {
                    let (pos, _) = self.heard();
                    let play = self.wants_play();
                    self.sync_queue_to_heard();
                    self.load_current(pos, play);
                } else {
                    self.publish();
                }
            }
            Command::Level(on) => self.level = on,
            Command::Trim(on) => self.trim = on,
            Command::Loop(ab) => {
                self.ab = match (ab, self.current_segment()) {
                    (Some((a, b)), Some(s)) if b > a + 500 => Some((s.track.id.clone(), a, b)),
                    _ => None,
                }
            }
            Command::ReorderUpcoming(perm) => {
                self.sync_queue_to_heard();
                self.queue.reorder_upcoming(&perm);
                self.queue_changed();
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

    /// Should whatever is loaded next start playing?
    fn wants_play(&self) -> bool {
        match &self.opening {
            Some(o) => o.play,
            None => self.state != PlayState::Paused,
        }
    }

    fn pause(&mut self) {
        if let Some(o) = &mut self.opening {
            o.play = false;
        }
        if matches!(self.state, PlayState::Playing | PlayState::Loading) {
            self.state = PlayState::Paused;
            self.shared.paused.store(true, Ordering::Release);
            self.paused_since = Some(Instant::now());
        }
    }

    fn resume(&mut self) {
        if let Some(o) = &mut self.opening {
            o.play = true;
            self.state = PlayState::Loading;
            self.paused_since = None;
            return;
        }
        if self.cur.is_none() {
            if self.queue.current().is_some() {
                let from = self.segments.front().map_or(0, |s| s.offset_ms);
                self.failures = 0;
                self.load_current(from, true);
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
        self.opening = None;
        self.preopening = None;
        self.failures = 0;
        self.xf_pos = None;
        self.segments.clear();
        self.state = PlayState::Stopped;
        self.ending = false;
        self.shared.paused.store(true, Ordering::Release);
        self.ring = self.out.new_ring();
        self.gen_sent += 1;
        self.written = 0;
    }

    fn recipe(&self, track: &Track, qpos: usize, position_ms: u64) -> Recipe {
        Recipe {
            track: track.clone(),
            qpos,
            position_ms,
            rate: self.out.rate,
            channels: self.out.channels,
            speed: self.effects.speed_permille(),
            level: self.level,
            trim: self.trim,
            cues: Arc::clone(&self.cues),
        }
    }

    fn opened(&mut self, title: &str, r: anyhow::Result<Active>) -> Option<Active> {
        match r {
            Ok(a) => {
                self.failures = 0;
                Some(a)
            }
            Err(e) => {
                self.failures += 1;
                self.set_error(format!("Couldn't play \u{201c}{title}\u{201d}: {e}"));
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
        // Skipping to a track that was opened ahead of time starts at once.
        let mixing = self.xf_pos.take().is_some();
        let mut ready = self.next.take().filter(|_| !mixing && position_ms == 0);
        let mut coming = self.preopening.take().filter(|_| position_ms == 0);
        self.opening = None;
        self.bad_next = None;
        self.ending = false;
        self.eq.reset();
        self.reverb.reset();
        self.bass.reset();
        self.spatial.reset();
        self.karaoke.reset();
        self.state = PlayState::Loading;
        self.publish();
        let speed = self.effects.speed_permille();
        loop {
            let Some(track) = self.queue.current().cloned() else {
                self.stop();
                return;
            };
            let qpos = self.queue.current_pos().unwrap_or(0);
            let ready = ready
                .take()
                .filter(|a| a.track.id == track.id && a.speed == speed);
            if ready.is_none() && track.is_remote() {
                let same = self.cur.as_ref().is_some_and(|c| c.track.id == track.id);
                if !play && !same {
                    // Nobody is listening yet: opened when play is pressed.
                    self.cur = None;
                    self.segments.push_back(Segment {
                        start: 0,
                        track,
                        qpos,
                        offset_ms: position_ms,
                    });
                    self.state = PlayState::Paused;
                    self.paused_since = Some(Instant::now());
                    self.shared.paused.store(true, Ordering::Release);
                    return;
                }
                // The old track stays open until then: a seek shares its data.
                let mut o = coming
                    .take()
                    .filter(|o| o.id == track.id && o.speed == speed)
                    .unwrap_or_else(|| self.recipe(&track, qpos, position_ms).open_in_background());
                o.play = play;
                self.opening = Some(o);
                self.segments.push_back(Segment {
                    start: 0,
                    track,
                    qpos,
                    offset_ms: position_ms,
                });
                if !play {
                    self.state = PlayState::Paused;
                    self.paused_since = Some(Instant::now());
                    self.shared.paused.store(true, Ordering::Release);
                }
                return;
            }
            let active = match ready {
                Some(a) => Some(a),
                None => {
                    let r = self.recipe(&track, qpos, position_ms).open();
                    self.opened(&track.title, r)
                }
            };
            if let Some(a) = active {
                self.begin(a, qpos, play);
                return;
            }
            // Skip unplayable tracks, but don't spin through a broken queue.
            if self.failures >= 5 || self.queue.advance(true).is_none() {
                self.stop();
                return;
            }
        }
    }

    /// Makes `a` the current track, heard from the next sample written.
    fn begin(&mut self, mut a: Active, qpos: usize, play: bool) {
        a.qpos = qpos;
        if self.written == 0 {
            self.segments.clear();
        }
        self.segments.push_back(Segment {
            start: self.written,
            track: a.track.clone(),
            qpos,
            offset_ms: a.position_ms(self.rate()),
        });
        self.cur = Some(a);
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

    /// Picks up tracks that helper threads have finished opening.
    fn poll_opening(&mut self) {
        if let Some(r) = self.preopening.as_ref().and_then(|p| p.rx.try_recv().ok())
            && let Some(p) = self.preopening.take()
        {
            match r {
                Ok(a) => self.next = Some(a),
                // Reported when its turn comes, if it still fails then.
                Err(_) => self.bad_next = Some(p.id),
            }
        }
        if let Some(r) = self.opening.as_ref().and_then(|o| o.rx.try_recv().ok())
            && let Some(o) = self.opening.take()
        {
            match self.opened(&o.title, r) {
                Some(a) => {
                    let qpos = self.queue.current_pos().unwrap_or(0);
                    self.begin(a, qpos, o.play);
                }
                None if self.failures < 5 && self.queue.advance(true).is_some() => {
                    self.load_current(0, o.play)
                }
                None => self.stop(),
            }
        }
    }

    /// Opens the next track ahead of time when the current one nears its end.
    fn maybe_preopen(&mut self) {
        if self.next.is_some()
            || self.preopening.is_some()
            || (!self.gapless && self.crossfade_ms == 0)
        {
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
        if self.bad_next.as_ref() == Some(&next.id) {
            return;
        }
        let qpos = match self.queue.current_pos() {
            Some(p) if self.queue.repeat == Repeat::One => p,
            Some(p) if p + 1 < self.queue.len() => p + 1,
            _ => 0,
        };
        self.preopening = Some(self.recipe(&next, qpos, 0).open_in_background());
    }

    /// The audio device went away: opens the new default one and carries on
    /// from what was being heard.
    fn replace_output(&mut self) {
        let pos = if self.ending { 0 } else { self.heard().0 };
        let play = self.wants_play();
        self.sync_queue_to_heard();
        let (out, ring) = Output::open(Arc::clone(&self.shared));
        // The old stream must be gone before the counters are read.
        drop(std::mem::replace(&mut self.out, out));
        self.ring = ring;
        self.gen_sent = self.shared.ring_gen.load(Ordering::Acquire);
        self.shared.consumed.store(0, Ordering::Release);
        self.shared.device_lost.store(false, Ordering::Release);
        self.written = 0;
        let eq = self.eq.settings().clone();
        self.eq = Equalizer::new(self.out.rate, self.out.channels);
        self.eq.set(eq);
        self.reverb = Reverb::new(self.out.rate, self.out.channels);
        self.reverb.set_mix(self.effects.reverb);
        self.bass = BassBoost::new(self.out.rate, self.out.channels);
        self.bass.set(self.effects.bass);
        self.spatial = Spatial::new(self.out.rate);
        self.spatial.set(self.effects.spatial);
        self.karaoke = Karaoke::new(self.out.rate);
        self.karaoke.set(self.effects.karaoke);
        self.status.lock().output = self.out.description.clone();
        self.retry_output = self
            .out
            .is_silent()
            .then(|| Instant::now() + Duration::from_secs(3));
        // Tracks opened for the old device may have the wrong sample rate.
        self.next = None;
        self.preopening = None;
        if self.cur.is_some() || self.opening.is_some() {
            self.load_current(pos, play);
        }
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
            if !self.wants_data() || !self.produce_chunk() {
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
                    offset_ms: n.position_ms(rate),
                });
            }
        }

        let got = cur.read(&mut self.buf, CHUNK_FRAMES, rate);
        if got > 0 && cur.track.is_remote() && cur.src.duration_ms > 0 {
            let at = cur.position_ms(rate) as f32 / cur.src.duration_ms as f32;
            let mut w = self.shared.live_wave.lock();
            if w.0 != cur.track.id {
                *w = (cur.track.id.clone(), vec![0; crate::analysis::WAVE]);
            }
            let rms = (self.buf.iter().map(|s| s * s).sum::<f32>() / self.buf.len() as f32).sqrt();
            let i = ((at * w.1.len() as f32) as usize).min(w.1.len() - 1);
            w.1[i] = w.1[i].max(((rms * 2.4).min(1.0).powf(0.85) * 255.0) as u8);
        }

        if let (Some(xf), Some(next)) = (self.xf_pos, self.next.as_mut()) {
            // Mix the incoming track under the outgoing one.
            self.buf_next.clear();
            let n = next.read(&mut self.buf_next, CHUNK_FRAMES, rate);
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
            let ahead = self.next.take();
            let pending = self.preopening.take();
            self.bad_next = None;
            let following = match (self.queue.advance(false).cloned(), ahead) {
                (None, _) => None,
                (Some(_), Some(n)) => Some(n),
                (Some(t), None) => {
                    let qpos = self.queue.current_pos().unwrap_or(0);
                    let o = match pending {
                        Some(o) => Some(o),
                        None if t.is_remote() => {
                            Some(self.recipe(&t, qpos, 0).open_in_background())
                        }
                        None => None,
                    };
                    match o {
                        Some(o) if t.is_remote() => {
                            // Not here yet: what is left plays out meanwhile.
                            self.opening = Some(o);
                            self.push_buf();
                            self.state = PlayState::Loading;
                            return false;
                        }
                        Some(o) => {
                            let r = o.rx.recv().unwrap_or_else(|e| Err(e.into()));
                            self.opened(&t.title, r)
                        }
                        None => {
                            let r = self.recipe(&t, qpos, 0).open();
                            self.opened(&t.title, r)
                        }
                    }
                }
            };
            match following {
                Some(mut n) => {
                    let want = CHUNK_FRAMES - produced;
                    self.segments.push_back(Segment {
                        start: ended_at,
                        track: n.track.clone(),
                        qpos: n.qpos,
                        offset_ms: n.position_ms(rate),
                    });
                    n.read(&mut self.buf, want, rate);
                    self.cur = Some(n);
                }
                None if self.failures > 0
                    && self.failures < 5
                    && self.queue.peek_next().is_some() =>
                {
                    // That one can't be played: the next round tries the one after.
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
        if self.buf.is_empty() {
            return;
        }
        if self.shared.spectrum.enabled() {
            let bands = spectrum::analyze(&self.buf, self.out.channels, self.out.rate);
            self.shared.spectrum.push(self.written, bands);
        }
        self.karaoke.process(&mut self.buf, self.out.channels);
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
        if self.shared.device_lost.load(Ordering::Acquire)
            || self.retry_output.is_some_and(|at| Instant::now() >= at)
        {
            self.replace_output();
        }
        // Drop segments the listener has moved past.
        let consumed = self.consumed();
        while self.segments.len() > 1 && self.segments[1].start <= consumed {
            self.segments.pop_front();
        }
        if self.state == PlayState::Playing
            && let Some((id, a, b)) = &self.ab
        {
            let (a, b) = (*a, *b);
            if self.current_segment().map(|s| &s.track.id) != Some(id) {
                self.ab = None;
            } else if self.heard().0 >= b {
                self.sync_queue_to_heard();
                self.load_current(a, true);
                return;
            }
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
        let track = seg.map(|s| &s.track).or_else(|| self.queue.current());
        let qpos = seg.map(|s| s.qpos).or(self.queue.current_pos());
        let mut started = None;
        let q = qpos.unwrap_or(0);
        if let Some(t) = track
            && self.state == PlayState::Playing
            && !matches!(&self.last_heard, Some((id, p)) if *id == t.id && *p == q)
        {
            started = Some((t.id.clone(), q));
        }
        let started_seq = self.started_seq + started.is_some() as u64;
        let duration_ms = match (&self.cur, &track) {
            (Some(c), Some(t)) if c.track.id == t.id => c.src.duration_ms,
            (_, Some(t)) => t.duration_ms as u64,
            _ => 0,
        };
        // Waiting for the network with nothing left to hear.
        let buffering = self.state == PlayState::Playing
            && !self.ending
            && self.consumed() >= self.written
            && self.cur.as_ref().is_some_and(|c| c.src.starving());
        let mut s = self.status.lock();
        s.state = if buffering {
            PlayState::Loading
        } else {
            self.state
        };
        s.position_ms = if self.ending && self.state != PlayState::Playing {
            0
        } else {
            pos.min(duration_ms.max(pos))
        };
        s.duration_ms = duration_ms;
        // This runs many times a second: only copy the track when it changes.
        if s.track.as_ref() != track {
            s.track = track.cloned();
        }
        s.ab = self.ab.as_ref().map(|(_, a, b)| (*a, *b));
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
        if s.error_seq != self.error_seq {
            s.error = self.error.clone();
            s.error_seq = self.error_seq;
        }
        s.started_seq = started_seq;
        if s.output.is_empty() {
            s.output = self.out.description.clone();
        }
        s.underruns = self.shared.underruns.load(Ordering::Relaxed);
        drop(s);
        if started.is_some() {
            self.last_heard = started;
            self.started_seq = started_seq;
        }
    }
}
