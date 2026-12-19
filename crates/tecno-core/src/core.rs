//! `Core`: the one object a shell (Android, Windows, CLI) creates. Owns the
//! library, player, downloads and settings, and wires them together.

use std::future::Future;
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::time::{Duration, Instant};

use parking_lot::{Mutex, RwLock};
use serde::{Deserialize, Serialize};

use crate::downloads::Downloads;
use crate::library::Library;
use crate::model::{Provider, Source, Track};
use crate::net::Net;
use crate::player::dsp::{Effects, EqSettings};
use crate::player::{Command, PlayState, Player};
use crate::providers::Keys;
use crate::queue::Repeat;
use crate::scanner::{self, ScanReport};
use crate::taste::{self, Signal};

/// Where things live. Platform shells fill this in.
#[derive(Clone, Debug)]
pub struct Paths {
    /// Database and settings.
    pub data: PathBuf,
    /// Artwork thumbnails and other rebuildable files.
    pub cache: PathBuf,
    /// Saved downloads.
    pub downloads: PathBuf,
    /// Folders scanned for local music.
    pub music: Vec<PathBuf>,
}

impl Paths {
    pub fn art(&self) -> PathBuf {
        self.cache.join("art")
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    pub crossfade_ms: u32,
    pub gapless: bool,
    pub eq: EqSettings,
    /// Slowed + Reverb, Nightcore and friends.
    pub effects: Effects,
    pub reduce_effects: bool,
    /// Accent colour (hex).
    pub accent: String,
    /// Dynamic Island over other apps (Android overlay). Off by default.
    pub island_overlay: bool,
    /// Show short clips and sound effects in the library.
    pub show_clips: bool,
    /// Audio-reactive visualiser in the player.
    pub visualizer: bool,
    /// Shake the phone twice to skip (Android).
    pub shake_skip: bool,
    pub volume: f32,
    pub shuffle: bool,
    pub repeat: Repeat,
    pub extra_music_folders: Vec<String>,
    pub onboarded: bool,
}

impl Default for Settings {
    fn default() -> Self {
        Settings {
            crossfade_ms: 0,
            gapless: true,
            eq: EqSettings::default(),
            effects: Effects::default(),
            reduce_effects: false,
            accent: "#E5171F".into(),
            island_overlay: false,
            show_clips: false,
            visualizer: true,
            shake_skip: false,
            volume: 1.0,
            shuffle: false,
            repeat: Repeat::Off,
            extra_music_folders: Vec::new(),
            onboarded: false,
        }
    }
}

#[derive(Serialize, Deserialize, Default)]
struct Session {
    queue: Vec<Track>,
    pos: usize,
    position_ms: u64,
}

pub struct Core {
    pub lib: Arc<Library>,
    pub player: Player,
    pub downloads: Downloads,
    pub paths: Paths,
    settings: RwLock<Settings>,
    scanning: AtomicBool,
    /// Files seen by the running scan.
    pub scan_progress: AtomicU64,
    /// Bumped when the library changes (scan finished, download, delete).
    pub library_version: AtomicU64,
    /// Seed of the running radio; the queue is topped up while it is set.
    radio: Mutex<Option<Track>>,
    radio_busy: AtomicBool,
    /// Sleep timer: pause at this instant (or at the end of the current song).
    sleep: Mutex<Option<SleepTimer>>,
    /// Remote covers already requested (see `local_artwork`).
    art_fetching: Mutex<std::collections::HashSet<String>>,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum SleepTimer {
    At(Instant),
    EndOfTrack,
}

impl Core {
    pub fn open(paths: Paths) -> anyhow::Result<Arc<Core>> {
        for d in [&paths.data, &paths.cache, &paths.downloads] {
            std::fs::create_dir_all(d)?;
        }
        std::fs::create_dir_all(paths.art())?;
        let lib = Arc::new(Library::open(&paths.data.join("library.db"))?);
        let settings: Settings = lib
            .setting("settings")
            .and_then(|s| serde_json::from_str(&s).ok())
            .unwrap_or_default();
        lib.set_hide_clips(!settings.show_clips);
        let player = Player::start();
        player.set_volume(settings.volume);
        player.send(Command::Crossfade(settings.crossfade_ms));
        player.send(Command::Gapless(settings.gapless));
        player.send(Command::Eq(settings.eq.clone()));
        player.send(Command::Effects(settings.effects));
        player.send(Command::Repeat(settings.repeat));
        let downloads = Downloads::start(Arc::clone(&lib), paths.downloads.clone(), paths.art());
        let core = Arc::new(Core {
            lib,
            player,
            downloads,
            paths,
            settings: RwLock::new(settings),
            scanning: AtomicBool::new(false),
            scan_progress: AtomicU64::new(0),
            library_version: AtomicU64::new(0),
            radio: Mutex::new(None),
            radio_busy: AtomicBool::new(false),
            sleep: Mutex::new(None),
            art_fetching: Mutex::new(Default::default()),
        });
        core.restore_session();
        Core::spawn_monitor(Arc::downgrade(&core));
        Core::spawn_metadata_worker(Arc::downgrade(&core));
        Ok(core)
    }

    // ----------------------------------------------------------- settings --

    pub fn settings(&self) -> Settings {
        self.settings.read().clone()
    }

    pub fn update_settings(&self, f: impl FnOnce(&mut Settings)) {
        let mut s = self.settings.write();
        let before = s.clone();
        f(&mut s);
        if s.show_clips != before.show_clips {
            self.lib.set_hide_clips(!s.show_clips);
            self.library_version.fetch_add(1, Ordering::Relaxed);
        }
        if s.crossfade_ms != before.crossfade_ms {
            self.player.send(Command::Crossfade(s.crossfade_ms));
        }
        if s.gapless != before.gapless {
            self.player.send(Command::Gapless(s.gapless));
        }
        if s.eq != before.eq {
            self.player.send(Command::Eq(s.eq.clone()));
        }
        if s.effects != before.effects {
            self.player.send(Command::Effects(s.effects));
        }
        if s.volume != before.volume {
            self.player.set_volume(s.volume);
        }
        self.lib
            .set_setting("settings", &serde_json::to_string(&*s).unwrap_or_default());
    }

    /// The app's own API keys (baked in at build time; users never enter keys).
    pub fn keys(&self) -> Keys {
        Keys::from_build_env()
    }

    /// Catalogues that are usable with the keys this build has.
    pub fn active_providers(&self) -> Vec<Provider> {
        let keys = self.keys();
        Provider::ALL
            .into_iter()
            .filter(|p| *p != Provider::Jamendo || keys.jamendo_client_id.is_some())
            .collect()
    }

    pub fn is_offline(&self) -> bool {
        Net::is_offline()
    }

    /// Connectivity reported by the platform shell (no manual switch).
    pub fn set_network(&self, online: bool) {
        if Net::is_offline() == online {
            Net::set_offline(!online);
            tracing::info!("network: {}", if online { "online" } else { "offline" });
        }
    }

    // ------------------------------------------------------------ library --

    pub fn music_roots(&self) -> Vec<PathBuf> {
        let mut roots = self.paths.music.clone();
        roots.extend(
            self.settings
                .read()
                .extra_music_folders
                .iter()
                .map(PathBuf::from),
        );
        roots.retain(|p| p.exists());
        roots
    }

    pub fn is_scanning(&self) -> bool {
        self.scanning.load(Ordering::Relaxed)
    }

    /// Scans music folders and the download folder (blocking).
    pub fn scan(&self) -> ScanReport {
        if self.scanning.swap(true, Ordering::AcqRel) {
            return ScanReport::default();
        }
        self.scan_progress.store(0, Ordering::Relaxed);
        let art = self.paths.art();
        let mut report = scanner::scan(&self.lib, &self.music_roots(), &art, Source::Local, |n| {
            self.scan_progress.store(n as u64, Ordering::Relaxed)
        });
        report.removed += self.lib.prune_missing();
        self.scanning.store(false, Ordering::Release);
        self.library_version.fetch_add(1, Ordering::Relaxed);
        tracing::info!(
            "scan: {} files, {} new/changed, {} removed, {} unreadable",
            report.seen,
            report.added_or_updated,
            report.removed,
            report.failed
        );
        report
    }

    /// Resolves a track for playback: prefers a downloaded copy, and refuses
    /// online tracks in Offline mode.
    pub fn playable(&self, t: &Track) -> Option<Track> {
        if t.source == Source::Online {
            if let Some(local) = self
                .lib
                .get(&t.id)
                .filter(|x| x.source == Source::Downloaded)
            {
                return Some(local);
            }
            if Net::is_offline() {
                return None;
            }
        }
        Some(t.clone())
    }

    pub fn play(&self, tracks: &[Track], start: usize) {
        *self.radio.lock() = None;
        if let Some(uuid) = tracks
            .get(start)
            .and_then(|t| t.id.strip_prefix("radio:"))
            .map(str::to_string)
        {
            // Stations ask players to report plays (it ranks them).
            let _ = std::thread::Builder::new()
                .name("tm-radio-click".into())
                .spawn(move || crate::providers::radio::register_click(&uuid));
        }
        self.play_list(tracks, start);
    }

    fn play_list(&self, tracks: &[Track], start: usize) {
        let start_id = tracks.get(start).map(|t| t.id.clone());
        let list: Vec<Track> = tracks.iter().filter_map(|t| self.playable(t)).collect();
        let start = start_id
            .and_then(|id| list.iter().position(|t| t.id == id))
            .unwrap_or(0);
        if list.is_empty() {
            return;
        }
        self.player.send(Command::PlayQueue {
            tracks: list,
            start,
            position_ms: 0,
            play: true,
        });
    }

    pub fn shuffle_play(&self, tracks: &[Track]) {
        self.set_shuffle(true);
        let n = tracks.len().max(1);
        let start = (std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.subsec_nanos() as usize)
            .unwrap_or(0))
            % n;
        self.play(tracks, start);
    }

    pub fn set_shuffle(&self, on: bool) {
        self.player.send(Command::Shuffle(on));
        self.update_settings(|s| s.shuffle = on);
    }

    pub fn cycle_repeat(&self) {
        let r = self.player.status().repeat.cycle();
        self.player.send(Command::Repeat(r));
        self.update_settings(|s| s.repeat = r);
    }

    pub fn toggle_favourite(&self, t: &Track) -> bool {
        let on = self.lib.toggle_favourite(t);
        let sig = if on { Signal::Like } else { Signal::Unlike };
        self.lib.record_event(t, sig.kind(), sig.weight());
        self.library_version.fetch_add(1, Ordering::Relaxed);
        on
    }

    pub fn download(&self, t: &Track) -> Result<(), crate::downloads::DownloadError> {
        self.downloads.enqueue_stream(&self.lib, t)
    }

    /// Queues every streamed song in `tracks` that isn't saved yet. Returns
    /// (queued, already saved or not downloadable).
    pub fn download_all(&self, tracks: &[Track]) -> (usize, usize) {
        let (mut queued, mut skipped) = (0, 0);
        for t in tracks {
            match self.download(t) {
                Ok(()) => queued += 1,
                Err(_) => skipped += 1,
            }
        }
        (queued, skipped)
    }

    /// Hue (0..360) of the track's cover when it is clearly coloured. Blocking.
    pub fn art_hue(&self, t: &Track) -> Option<u16> {
        crate::tint::track_hue(t)
    }

    pub fn delete_download(&self, t: &Track) {
        let _ = crate::downloads::delete(&self.lib, t);
        self.library_version.fetch_add(1, Ordering::Relaxed);
    }

    /// Lyrics for the track: an .lrc next to the file or embedded tags first,
    /// then the online lyrics database (cached). Blocking; call off the UI thread.
    pub fn lyrics(&self, t: &Track) -> Vec<crate::lyrics::Line> {
        if !t.is_remote()
            && let Some(s) = scanner::lyrics_for(std::path::Path::new(&t.location))
        {
            return crate::lyrics::parse(&s);
        }
        crate::meta::lyrics(t, &self.lib, &self.paths.cache.join("lyrics"))
            .map(|s| crate::lyrics::parse(&s))
            .unwrap_or_default()
    }

    /// A local file for the track's artwork: its own thumbnail, or for a
    /// streamed song a cached copy of its cover (fetched in the background on
    /// first use; `None` until it arrives). For the system media controls.
    pub fn local_artwork(&self, t: &Track) -> Option<String> {
        let a = t.artwork.as_deref()?;
        if !a.starts_with("http") {
            return Some(a.to_string());
        }
        let file = self
            .paths
            .art()
            .join(format!("r-{:016x}.jpg", crate::model::fnv1a(a.as_bytes())));
        if file.exists() {
            return Some(file.to_string_lossy().to_string());
        }
        if !Net::is_offline() && self.art_fetching.lock().insert(a.to_string()) {
            let url = a.to_string();
            let _ = std::thread::Builder::new()
                .name("tm-art".into())
                .spawn(move || {
                    if let Ok(bytes) = Net::get_bytes(&url, 4 * 1024 * 1024) {
                        let _ = scanner::save_artwork(&bytes, &file);
                    }
                });
        }
        None
    }

    // -------------------------------------------------------------- taste --

    /// "Not interested": never suggested again, and fewer songs like it.
    pub fn hide(&self, t: &Track) {
        self.lib
            .record_event(t, Signal::Hide.kind(), Signal::Hide.weight());
        self.library_version.fetch_add(1, Ordering::Relaxed);
    }

    /// Instant, on-device part of Home.
    pub fn local_feed(&self) -> taste::LocalFeed {
        taste::local_feed(&self.lib)
    }

    /// Online "made for you" rows (blocking, network).
    pub fn online_feed(&self) -> Vec<taste::Shelf> {
        if Net::is_offline() {
            return Vec::new();
        }
        taste::online_feed(&self.lib, &self.keys(), &self.active_providers())
    }

    /// Plays `seed` now and keeps the queue going with similar songs (blocking).
    pub fn start_radio(&self, seed: &Track) -> usize {
        let exclude = [seed.id.clone()].into_iter().collect();
        let mut list = vec![seed.clone()];
        list.extend(taste::radio(
            &self.lib,
            &self.keys(),
            &self.active_providers(),
            seed,
            &exclude,
            25,
        ));
        let n = list.len() - 1;
        self.set_shuffle(false);
        self.play_list(&list, 0);
        *self.radio.lock() = Some(seed.clone());
        n
    }

    pub fn radio_seed(&self) -> Option<Track> {
        self.radio.lock().clone()
    }

    fn extend_radio(core: &Arc<Core>) {
        if core.radio_busy.swap(true, Ordering::AcqRel) {
            return;
        }
        let core = Arc::clone(core);
        std::thread::spawn(move || {
            if let Some(seed) = core.radio_seed() {
                let queue = core.player.queue();
                let exclude = queue.iter().map(|t| t.id.clone()).collect();
                let more = taste::radio(
                    &core.lib,
                    &core.keys(),
                    &core.active_providers(),
                    queue.last().unwrap_or(&seed),
                    &exclude,
                    15,
                );
                if core.radio_seed().is_some() {
                    for t in more.iter().filter_map(|t| core.playable(t)) {
                        core.player.send(Command::Enqueue(t));
                    }
                }
            }
            core.radio_busy.store(false, Ordering::Release);
        });
    }

    // -------------------------------------------------------- sleep timer --

    /// Pause after `minutes` (with a gentle fade), at the end of the song
    /// (`Some(0)`), or cancel (`None`).
    pub fn set_sleep_timer(&self, minutes: Option<u32>) {
        *self.sleep.lock() = match minutes {
            None => None,
            Some(0) => Some(SleepTimer::EndOfTrack),
            Some(m) => Some(SleepTimer::At(
                Instant::now() + Duration::from_secs(u64::from(m) * 60),
            )),
        };
    }

    /// Seconds left on the sleep timer (`Some(0)` = end of song).
    pub fn sleep_timer(&self) -> Option<u64> {
        match *self.sleep.lock() {
            None => None,
            Some(SleepTimer::EndOfTrack) => Some(0),
            Some(SleepTimer::At(at)) => Some(
                at.saturating_duration_since(Instant::now())
                    .as_secs()
                    .max(1),
            ),
        }
    }

    /// Bytes used by downloads, local music index and cache.
    pub fn storage(&self) -> (u64, u64, u64) {
        fn dir_size(p: &std::path::Path) -> u64 {
            walkdir::WalkDir::new(p)
                .into_iter()
                .flatten()
                .filter_map(|e| e.metadata().ok())
                .filter(|m| m.is_file())
                .map(|m| m.len())
                .sum()
        }
        let local: u64 = self
            .lib
            .tracks(Some(Source::Local), Default::default())
            .iter()
            .filter_map(|t| std::fs::metadata(&t.location).ok())
            .map(|m| m.len())
            .sum();
        (
            dir_size(&self.paths.downloads),
            local,
            dir_size(&self.paths.cache),
        )
    }

    pub fn clear_cache(&self) {
        let _ = std::fs::remove_dir_all(self.paths.cache.join("net"));
    }

    // ------------------------------------------------------------ session --

    fn restore_session(&self) {
        let Some(s) = self
            .lib
            .setting("session")
            .and_then(|j| serde_json::from_str::<Session>(&j).ok())
        else {
            return;
        };
        let queue: Vec<Track> = s
            .queue
            .into_iter()
            .filter(|t| !t.is_remote() || !Net::is_offline())
            .filter(|t| t.is_remote() || std::path::Path::new(&t.location).exists())
            .collect();
        if queue.is_empty() {
            return;
        }
        let settings = self.settings();
        if settings.shuffle {
            self.player.send(Command::Shuffle(true));
        }
        let pos = s.pos.min(queue.len() - 1);
        // Restore paused, without touching the network until the user presses play.
        if queue[pos].is_remote() {
            self.player.send(Command::PlayQueue {
                tracks: queue,
                start: pos,
                position_ms: 0,
                play: false,
            });
        } else {
            self.player.send(Command::PlayQueue {
                tracks: queue,
                start: pos,
                position_ms: s.position_ms,
                play: false,
            });
        }
    }

    /// Turns how much of a song was heard into a taste signal.
    fn judge(&self, t: &Track, pos: u64, dur: u64) {
        let sig = if dur > 0 && pos * 10 >= dur * 8 {
            Signal::Complete
        } else if pos < 30_000 && (dur == 0 || pos * 2 < dur) {
            Signal::Skip
        } else {
            Signal::Play
        };
        // A skip in the first second is usually "next" spamming: ignore it.
        if sig == Signal::Skip && pos < 1_000 {
            return;
        }
        self.lib.record_event(t, sig.kind(), sig.weight());
        if pos > 30_000 {
            self.lib.record_event(t, "listen", pos as f32 / 60_000.0);
        }
    }

    /// Fills in missing artwork and names from the open music database, a few
    /// songs at a time, while online.
    fn spawn_metadata_worker(core: std::sync::Weak<Core>) {
        let _ = std::thread::Builder::new()
            .name("tm-meta".into())
            .spawn(move || {
                std::thread::sleep(Duration::from_secs(8));
                loop {
                    let Some(c) = core.upgrade() else { return };
                    let mut wait = Duration::from_secs(60);
                    if !Net::is_offline() && !c.is_scanning() {
                        let n = crate::meta::fix_library(&c.lib, &c.paths.art(), 6);
                        if n > 0 {
                            c.library_version.fetch_add(1, Ordering::Relaxed);
                            wait = Duration::from_secs(2);
                        } else if !c.lib.needing_metadata(1).is_empty() {
                            wait = Duration::from_secs(10);
                        }
                    }
                    drop(c);
                    std::thread::sleep(wait);
                }
            });
    }

    /// Records play history and saves the session in the background.
    fn spawn_monitor(core: std::sync::Weak<Core>) {
        std::thread::Builder::new()
            .name("tm-monitor".into())
            .spawn(move || {
                let mut last_started = 0;
                let mut last_save = std::time::Instant::now();
                // The song being heard, and how far it got: (track, max position, duration).
                let mut heard: Option<(Track, u64, u64)> = None;
                let mut fading: Option<(Instant, f32)> = None;
                loop {
                    std::thread::sleep(Duration::from_millis(500));
                    let Some(core) = core.upgrade() else { return };
                    let st = core.player.status();
                    if st.started_seq != last_started {
                        last_started = st.started_seq;
                        if let Some((t, pos, dur)) = heard.take() {
                            core.judge(&t, pos, dur);
                            if *core.sleep.lock() == Some(SleepTimer::EndOfTrack) {
                                *core.sleep.lock() = None;
                                core.player.send(Command::Pause);
                            }
                        }
                        if let Some(t) = &st.track {
                            core.lib.record_play(t);
                        }
                    }
                    if let Some(t) = &st.track {
                        match &mut heard {
                            Some((h, pos, dur)) if h.id == t.id => {
                                *pos = (*pos).max(st.position_ms);
                                *dur = st.duration_ms;
                            }
                            _ => heard = Some((t.clone(), st.position_ms, st.duration_ms)),
                        }
                        if t.duration_ms == 0 && st.duration_ms > 0 && !t.is_remote() {
                            core.lib.set_duration(&t.id, st.duration_ms as u32);
                        }
                    }
                    // Radio: keep a few songs ahead.
                    if core.radio.lock().is_some()
                        && st.queue_pos.map(|p| p + 4 >= st.queue_len).unwrap_or(false)
                    {
                        Core::extend_radio(&core);
                    }
                    // Sleep timer: fade out over the last 20 s, then pause.
                    let timer = *core.sleep.lock();
                    if let Some(SleepTimer::At(at)) = timer {
                        let left = at.saturating_duration_since(Instant::now());
                        if st.state != PlayState::Playing {
                            // nothing to fade
                        } else if left.is_zero() {
                            core.player.send(Command::Pause);
                            if let Some((_, v)) = fading.take() {
                                core.player.set_volume(v);
                            }
                            *core.sleep.lock() = None;
                        } else if left < Duration::from_secs(20) {
                            let base = fading.get_or_insert((Instant::now(), st.volume)).1;
                            core.player.set_volume(base * left.as_secs_f32() / 20.0);
                        }
                    } else if let Some((_, v)) = fading.take() {
                        core.player.set_volume(v);
                    }
                    if last_save.elapsed() > Duration::from_secs(5)
                        && st.state != PlayState::Loading
                    {
                        last_save = std::time::Instant::now();
                        let session = Session {
                            queue: core.player.queue(),
                            pos: st.queue_pos.unwrap_or(0),
                            position_ms: st.position_ms,
                        };
                        if let Ok(j) = serde_json::to_string(&session) {
                            core.lib.set_setting("session", &j);
                        }
                    }
                }
            })
            .expect("spawn monitor");
    }
}

/// Runs blocking work on a thread and awaits it from any executor (the UI).
pub fn background<T: Send + 'static>(
    f: impl FnOnce() -> T + Send + 'static,
) -> impl Future<Output = Option<T>> {
    let (tx, rx) = futures_channel::oneshot::channel();
    std::thread::spawn(move || {
        let _ = tx.send(f());
    });
    async move { rx.await.ok() }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn paths(dir: &std::path::Path) -> Paths {
        Paths {
            data: dir.join("data"),
            cache: dir.join("cache"),
            downloads: dir.join("dl"),
            music: vec![dir.join("music")],
        }
    }

    #[test]
    fn settings_persist_and_offline_blocks_online_playback() {
        let dir = tempfile::tempdir().unwrap();
        {
            let core = Core::open(paths(dir.path())).unwrap();
            core.update_settings(|s| s.crossfade_ms = 4000);
            core.set_network(false);
            let mut online = Track::new("audius:x", "x", "https://example.invalid/x");
            online.source = Source::Online;
            assert!(core.playable(&online).is_none());
            core.set_network(true);
        }
        let core = Core::open(paths(dir.path())).unwrap();
        assert_eq!(core.settings().crossfade_ms, 4000);
        assert!(!core.is_offline());
    }

    #[test]
    fn plays_a_scanned_file_through_the_engine() {
        let dir = tempfile::tempdir().unwrap();
        let music = dir.path().join("music");
        std::fs::create_dir_all(&music).unwrap();
        crate::testutil::write_sine_wav(&music.join("a.wav"), 44_100, 2, 1.0, 440.0);
        crate::testutil::write_sine_wav(&music.join("b.wav"), 48_000, 1, 1.0, 660.0);
        let core = Core::open(paths(dir.path())).unwrap();
        let r = core.scan();
        assert_eq!(r.added_or_updated, 2);
        // One-second test tones count as clips; show them for this test.
        core.update_settings(|s| s.show_clips = true);
        let tracks = core.lib.tracks(None, crate::library::Sort::Title);
        core.play(&tracks, 0);
        // Wait until the second track is audible: proves decode, resample,
        // output and the gapless hand-over all work (silent sink without a device).
        let start = std::time::Instant::now();
        loop {
            let st = core.player.status();
            if st.track.as_ref().map(|t| t.title == "b").unwrap_or(false)
                && st.state == PlayState::Playing
            {
                break;
            }
            assert!(
                start.elapsed() < Duration::from_secs(10),
                "second track never played: {st:?}"
            );
            std::thread::sleep(Duration::from_millis(20));
        }
        assert_eq!(core.player.queue().len(), 2);
    }
}
