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
    /// Floating player over other apps (Android overlay). Off by default.
    pub island_overlay: bool,
    /// Show short clips and sound effects in the library.
    pub show_clips: bool,
    /// Audio-reactive visualiser in the player.
    pub visualizer: bool,
    /// Look up missing covers, names and lyrics in open music databases.
    pub lookups: bool,
    /// Show the playing song on the listener's Discord profile (Android). Off by default.
    pub discord: bool,
    /// Shake the phone twice to skip (Android).
    pub shake_skip: bool,
    /// Play every song at about the same loudness.
    pub level: bool,
    /// Skip silence at the start and end of songs.
    pub trim: bool,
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
            lookups: true,
            discord: false,
            shake_skip: false,
            level: false,
            trim: false,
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
    /// Bumped when a song's sound has been measured.
    pub analysis_version: AtomicU64,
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
        player.send(Command::Level(settings.level));
        player.send(Command::Trim(settings.trim));
        let cues = Arc::clone(&lib);
        player.set_cues(move |id| {
            cues.analysis(id).map(|a| crate::player::Cue {
                gain: a.gain(),
                start_ms: a.start_ms,
                end_ms: a.end_ms,
            })
        });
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
            analysis_version: AtomicU64::new(0),
            radio: Mutex::new(None),
            radio_busy: AtomicBool::new(false),
            sleep: Mutex::new(None),
            art_fetching: Mutex::new(Default::default()),
        });
        core.restore_session();
        Core::spawn_monitor(Arc::downgrade(&core));
        Core::spawn_metadata_worker(Arc::downgrade(&core));
        Core::spawn_analysis_worker(Arc::downgrade(&core));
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
        if s.level != before.level {
            self.player.send(Command::Level(s.level));
        }
        if s.trim != before.trim {
            self.player.send(Command::Trim(s.trim));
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
        let list: Vec<Option<Track>> = tracks.iter().map(|t| self.playable(t)).collect();
        // Songs that can't play right now are left out: start at the one asked
        // for, or the first that can play after it.
        let before = list.iter().take(start).flatten().count();
        let list: Vec<Track> = list.into_iter().flatten().collect();
        let start = if before < list.len() { before } else { 0 };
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
        self.downloads.enqueue(&self.lib, t)
    }

    /// Queues every song in `tracks` that may be saved and isn't yet. Returns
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
        let online = self.settings().lookups;
        crate::meta::lyrics(t, &self.lib, &self.paths.cache.join("lyrics"), online)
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

    // -------------------------------------------------------------- sound --

    /// Waveform bars of a song: measured, or what has been heard of a stream
    /// so far. Empty when nothing is known yet.
    pub fn wave(&self, t: &Track) -> Vec<u8> {
        match self.lib.analysis(&t.id) {
            Some(a) => a.wave,
            None => self.player.live_wave(&t.id),
        }
    }

    /// (measured, all) songs on this device.
    pub fn analysis_progress(&self) -> (usize, usize) {
        let done = self.lib.sound_points().len();
        (done, done + self.lib.unmeasured())
    }

    /// Every measured song placed on the sound map.
    pub fn sound_map(&self) -> Vec<MapPoint> {
        place(self.lib.sound_points())
    }

    /// Plays songs of about this energy (0 calm ..= 1 intense), the ones this
    /// listener likes first, ordered so the tempo drifts instead of jumping.
    /// Returns how many songs were queued.
    pub fn flow(&self, energy: f32) -> usize {
        let picks = self.flow_tracks(energy, 40);
        let n = picks.len();
        if n > 0 {
            self.set_shuffle(false);
            self.play(&picks, 0);
        }
        n
    }

    fn flow_tracks(&self, energy: f32, limit: usize) -> Vec<Track> {
        let profile = taste::Profile::build(&self.lib);
        let salt = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_secs())
            .unwrap_or(0);
        let mut scored: Vec<(f32, MapPoint)> = self
            .sound_map()
            .into_iter()
            .map(|p| {
                let jitter = crate::model::fnv1a(format!("{salt}{}", p.id).as_bytes()) % 100;
                let far = (p.y - energy).abs();
                (jitter as f32 / 400.0 - far * 6.0, p)
            })
            .collect();
        scored.sort_by(|a, b| b.0.total_cmp(&a.0));
        // A wide net by sound, then taste picks from it.
        scored.truncate(limit * 2);
        let mut picks: Vec<(f32, Track, (f32, f32))> = scored
            .into_iter()
            .filter_map(|(s, p)| {
                let t = self.lib.get(&p.id)?;
                let mut liking = profile.score(&t).clamp(-20.0, 4.0) * 0.15;
                if profile.recent.contains(&t.id) {
                    liking -= 0.3;
                }
                Some((s + liking, t, (p.bpm, p.energy)))
            })
            .collect();
        picks.sort_by(|a, b| b.0.total_cmp(&a.0));
        picks.truncate(limit);
        let at: Vec<_> = picks.iter().map(|p| Some(p.2)).collect();
        crate::analysis::flow_order(at.first().copied().flatten(), &at)
            .into_iter()
            .map(|i| picks[i].1.clone())
            .collect()
    }

    /// Plays the songs with these ids, in order. Returns how many were found.
    pub fn play_ids(&self, ids: &[String]) -> usize {
        let list = self.lib.by_ids(ids);
        if !list.is_empty() {
            self.set_shuffle(false);
            self.play(&list, 0);
        }
        list.len()
    }

    /// Reorders the rest of the queue so tempo and energy flow from song to
    /// song. False when too little of it has been measured.
    pub fn smooth_queue(&self) -> bool {
        let st = self.player.status();
        let queue = self.player.queue();
        let from = st.queue_pos.map(|p| p + 1).unwrap_or(0);
        let feel = |t: &Track| self.lib.analysis(&t.id).map(|a| (a.bpm, a.energy));
        let upcoming: Vec<_> = queue.iter().skip(from).map(feel).collect();
        if upcoming.iter().flatten().count() < 2 {
            return false;
        }
        let now = st.track.as_ref().and_then(feel);
        self.player
            .send(Command::ReorderUpcoming(crate::analysis::flow_order(
                now, &upcoming,
            )));
        true
    }

    /// Measures songs one at a time in the background, the one being played
    /// first, resting as long as it works so the phone stays cool.
    fn spawn_analysis_worker(core: std::sync::Weak<Core>) {
        let _ = std::thread::Builder::new()
            .name("tm-analysis".into())
            .spawn(move || {
                let mut idle_at = None;
                loop {
                    let Some(c) = core.upgrade() else { return };
                    let playing = c
                        .player
                        .status()
                        .track
                        .filter(|t| !t.is_remote() && !c.lib.is_measured(&t.id));
                    let version = c.library_version.load(Ordering::Relaxed);
                    // Nothing was left last time and nothing has been added since.
                    let done = idle_at == Some(version);
                    let next = match playing {
                        Some(t) => Some(t),
                        None if done || c.is_scanning() => None,
                        None => c.lib.needing_analysis(1).pop(),
                    };
                    let Some(t) = next else {
                        if !c.is_scanning() {
                            idle_at = Some(version);
                        }
                        drop(c);
                        std::thread::sleep(Duration::from_secs(2));
                        continue;
                    };
                    let started = Instant::now();
                    let result = crate::analysis::analyze(&t);
                    if let Err(e) = &result {
                        tracing::debug!("can't measure {}: {e}", t.location);
                    }
                    c.lib.set_analysis(&t.id, result.as_ref().ok());
                    c.analysis_version.fetch_add(1, Ordering::Relaxed);
                    drop(c);
                    std::thread::sleep(started.elapsed().min(Duration::from_secs(3)));
                }
            });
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
            .local_paths()
            .iter()
            .filter_map(|p| std::fs::metadata(p).ok())
            .map(|m| m.len())
            .sum();
        (
            dir_size(&self.paths.downloads),
            local,
            dir_size(&self.paths.cache),
        )
    }

    /// Deletes cached lyrics and covers no song in the library uses.
    pub fn clear_cache(&self) {
        for dir in ["net", "lyrics"] {
            let _ = std::fs::remove_dir_all(self.paths.cache.join(dir));
        }
        self.lib.forget_lyrics_lookups();
        let used = self.lib.artwork_in_use();
        for e in std::fs::read_dir(self.paths.art())
            .into_iter()
            .flatten()
            .flatten()
        {
            if !used.contains(e.path().to_string_lossy().as_ref()) {
                let _ = std::fs::remove_file(e.path());
            }
        }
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
        // Restored paused: a stream stays unopened until the user presses play.
        let position_ms = if queue[pos].is_live() {
            0
        } else {
            s.position_ms
        };
        self.player.send(Command::PlayQueue {
            tracks: queue,
            start: pos,
            position_ms,
            play: false,
        });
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
                    if c.settings().lookups && !Net::is_offline() && !c.is_scanning() {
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
                let mut saved = (u64::MAX, None, 0);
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
                    // Only write the session when something moved.
                    let now = (st.queue_version, st.queue_pos, st.position_ms / 1000);
                    if last_save.elapsed() > Duration::from_secs(5)
                        && st.state != PlayState::Loading
                        && now != saved
                    {
                        saved = now;
                        last_save = std::time::Instant::now();
                        let session = Session {
                            queue: core.player.queue().to_vec(),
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

/// A song on the sound map.
#[derive(Clone, Debug, PartialEq)]
pub struct MapPoint {
    pub id: String,
    pub bpm: f32,
    pub energy: f32,
    /// Slow (0) to fast (1), and calm (0) to intense (1), relative to the rest
    /// of the library so the map is always filled.
    pub x: f32,
    pub y: f32,
}

/// `songs` come sorted by energy.
fn place(songs: Vec<(String, f32, f32)>) -> Vec<MapPoint> {
    let last = songs.len().saturating_sub(1).max(1) as f32;
    let mut by_tempo: Vec<usize> = (0..songs.len()).collect();
    by_tempo.sort_by(|a, b| songs[*a].1.total_cmp(&songs[*b].1));
    let mut x = vec![0.0; songs.len()];
    for (rank, i) in by_tempo.into_iter().enumerate() {
        x[i] = rank as f32 / last;
    }
    songs
        .into_iter()
        .enumerate()
        .map(|(i, (id, bpm, energy))| MapPoint {
            id,
            bpm,
            energy,
            x: x[i],
            y: i as f32 / last,
        })
        .collect()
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

    #[test]
    fn measures_the_library_and_flows_by_energy() {
        let dir = tempfile::tempdir().unwrap();
        // Filled before the core opens, so its worker finds nothing to measure.
        std::fs::create_dir_all(dir.path().join("data")).unwrap();
        let lib = Library::open(&dir.path().join("data/library.db")).unwrap();
        for i in 0..30u32 {
            let mut t = Track::new(format!("local:{i}"), format!("S{i}"), format!("/x/{i}.mp3"));
            t.artist = format!("A{}", i % 5);
            lib.upsert(&t, 1, 1).unwrap();
            let a = crate::analysis::Analysis {
                bpm: 60.0 + i as f32 * 4.0,
                energy: i as f32 / 30.0,
                ..Default::default()
            };
            lib.set_analysis(&t.id, Some(&a));
        }
        let core = Core::open(paths(dir.path())).unwrap();
        let map = core.sound_map();
        assert_eq!((map[0].x, map[0].y), (0.0, 0.0));
        assert_eq!((map[29].x, map[29].y), (1.0, 1.0));
        let n = |t: &Track| t.title[1..].parse::<u32>().unwrap();
        let (calm, hard) = (core.flow_tracks(0.05, 6), core.flow_tracks(0.95, 6));
        assert_eq!((calm.len(), hard.len()), (6, 6));
        assert!(calm.iter().all(|t| n(t) < 15), "{calm:?}");
        assert!(hard.iter().all(|t| n(t) > 14), "{hard:?}");
        assert_eq!(core.analysis_progress(), (30, 30));
    }

    #[test]
    fn clearing_the_cache_keeps_covers_in_use() {
        let dir = tempfile::tempdir().unwrap();
        let core = Core::open(paths(dir.path())).unwrap();
        let art = dir.path().join("cache/art");
        std::fs::create_dir_all(&art).unwrap();
        std::fs::create_dir_all(dir.path().join("cache/lyrics")).unwrap();
        for f in ["art/used.jpg", "art/old.jpg", "lyrics/a.lrc"] {
            std::fs::write(dir.path().join("cache").join(f), b"x").unwrap();
        }
        let mut t = Track::new("local:1", "a", "/x/a.mp3");
        t.artwork = Some(art.join("used.jpg").to_string_lossy().into());
        core.lib.upsert(&t, 1, 1).unwrap();
        core.lib.mark_lookup("lyrics:a|b", true);
        core.clear_cache();
        assert!(art.join("used.jpg").exists());
        assert!(!art.join("old.jpg").exists());
        assert!(!dir.path().join("cache/lyrics/a.lrc").exists());
        assert!(
            !core.lib.lookup_done("lyrics:a|b"),
            "lyrics can be found again"
        );
    }

    #[test]
    fn a_stream_plays_seeks_and_survives_a_dropped_connection() {
        let dir = tempfile::tempdir().unwrap();
        let wav = dir.path().join("s.wav");
        crate::testutil::write_sine_wav(&wav, 44_100, 2, 5.0, 440.0);
        let (url, hits) = crate::testutil::flaky_server(std::fs::read(&wav).unwrap());
        let mut t = Track::new("audius:t", "stream", url);
        t.source = Source::Online;
        t.duration_ms = 5_000;
        let core = Core::open(paths(dir.path())).unwrap();
        // Restored paused: nothing is fetched until play.
        core.player.send(Command::PlayQueue {
            tracks: vec![t.clone()],
            start: 0,
            position_ms: 1_000,
            play: false,
        });
        wait(&core, "waits at the saved spot", |s| {
            s.state == PlayState::Paused && s.track.is_some() && s.position_ms == 1_000
        });
        std::thread::sleep(Duration::from_millis(150));
        assert_eq!(hits.load(Ordering::SeqCst), 0);
        core.player.send(Command::Toggle);
        wait(&core, "plays from the saved spot", |s| {
            s.state == PlayState::Playing && (1_000..2_500).contains(&s.position_ms)
        });
        core.player.send(Command::Seek(3_500));
        wait(&core, "seeks", |s| {
            s.state == PlayState::Playing && (3_500..4_900).contains(&s.position_ms)
        });
        assert_eq!(hits.load(Ordering::SeqCst), 2, "one download, one resume");
    }

    /// Polls the player until `ok`, or fails after ten seconds.
    fn wait(core: &Core, what: &str, ok: impl Fn(&crate::player::Status) -> bool) {
        let start = Instant::now();
        loop {
            let st = core.player.status();
            if ok(&st) {
                return;
            }
            assert!(start.elapsed() < Duration::from_secs(10), "{what}: {st:?}");
            std::thread::sleep(Duration::from_millis(5));
        }
    }

    #[test]
    fn trims_silence_and_repeats_a_part() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::create_dir_all(dir.path().join("data")).unwrap();
        let file = dir.path().join("a.wav");
        crate::testutil::write_sine_wav(&file, 44_100, 2, 6.0, 440.0);
        let file2 = dir.path().join("b.wav");
        crate::testutil::write_sine_wav(&file2, 44_100, 2, 4.0, 440.0);
        let lib = Library::open(&dir.path().join("data/library.db")).unwrap();
        let mut list = Vec::new();
        for (id, f) in [("local:a", &file), ("local:b", &file2)] {
            let t = Track::new(id, id, f.to_string_lossy());
            lib.upsert(&t, 1, 1).unwrap();
            // Pretend only 2.0 s to 2.6 s of each song is audible.
            let a = crate::analysis::Analysis {
                start_ms: 2_000,
                end_ms: 2_600,
                peak: 0.5,
                ..Default::default()
            };
            lib.set_analysis(id, Some(&a));
            list.push(t);
        }
        let core = Core::open(paths(dir.path())).unwrap();
        core.update_settings(|s| s.trim = true);
        let started = Instant::now();
        core.play(&list, 0);
        wait(&core, "starts past the silence", |s| {
            s.state == PlayState::Playing && s.position_ms >= 1_900
        });
        wait(&core, "leaves before the end silence", |s| {
            s.track.as_ref().is_some_and(|t| t.id == "local:b")
        });
        assert!(started.elapsed() < Duration::from_secs(3), "played it all");
        wait(&core, "second song starts past its silence", |s| {
            (1_900..3_000).contains(&s.position_ms)
        });

        core.update_settings(|s| s.trim = false);
        core.play(&list[..1], 0);
        wait(&core, "plays from the top", |s| {
            s.state == PlayState::Playing && (100..1_500).contains(&s.position_ms)
        });
        core.player.send(Command::Loop(Some((1_000, 1_700))));
        wait(&core, "reaches the part", |s| s.position_ms >= 1_400);
        wait(&core, "jumps back", |s| {
            (900..1_300).contains(&s.position_ms)
        });
        assert_eq!(core.player.status().ab, Some((1_000, 1_700)));
        core.player.send(Command::Loop(None));
        wait(&core, "goes on after the part", |s| s.position_ms > 2_200);
    }
}
