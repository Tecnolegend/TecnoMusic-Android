//! `Core`: the one object a shell (Android, Windows, CLI) creates. Owns the
//! library, player, downloads and settings, and wires them together.

use std::future::Future;
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::time::Duration;

use parking_lot::RwLock;
use serde::{Deserialize, Serialize};

use crate::downloads::Downloads;
use crate::library::Library;
use crate::model::{Provider, Source, Track};
use crate::net::Net;
use crate::player::dsp::EqSettings;
use crate::player::{Command, PlayState, Player};
use crate::providers::Keys;
use crate::queue::Repeat;
use crate::scanner::{self, ScanReport};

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
    pub offline: bool,
    pub crossfade_ms: u32,
    pub gapless: bool,
    pub eq: EqSettings,
    pub reduce_effects: bool,
    /// Accent colour (hex).
    pub accent: String,
    /// Dynamic Island over other apps (Android overlay). Off by default.
    pub island_overlay: bool,
    /// In-app Dynamic Island.
    pub island: bool,
    pub providers: Vec<Provider>,
    pub jamendo_client_id: String,
    pub audius_api_key: String,
    pub volume: f32,
    pub shuffle: bool,
    pub repeat: Repeat,
    pub extra_music_folders: Vec<String>,
    pub onboarded: bool,
}

impl Default for Settings {
    fn default() -> Self {
        Settings {
            offline: false,
            crossfade_ms: 0,
            gapless: true,
            eq: EqSettings::default(),
            reduce_effects: false,
            accent: "#E5171F".into(),
            island_overlay: false,
            island: true,
            providers: Provider::ALL.to_vec(),
            jamendo_client_id: String::new(),
            audius_api_key: String::new(),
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
        Net::set_offline(settings.offline);
        let player = Player::start();
        player.set_volume(settings.volume);
        player.send(Command::Crossfade(settings.crossfade_ms));
        player.send(Command::Gapless(settings.gapless));
        player.send(Command::Eq(settings.eq.clone()));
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
        });
        core.restore_session();
        Core::spawn_monitor(Arc::downgrade(&core));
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
        if s.offline != before.offline {
            Net::set_offline(s.offline);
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
        if s.volume != before.volume {
            self.player.set_volume(s.volume);
        }
        self.lib
            .set_setting("settings", &serde_json::to_string(&*s).unwrap_or_default());
    }

    pub fn keys(&self) -> Keys {
        let s = self.settings.read();
        let build = Keys::from_build_env();
        Keys {
            jamendo_client_id: Some(s.jamendo_client_id.trim().to_string())
                .filter(|k| !k.is_empty())
                .or(build.jamendo_client_id),
            audius_api_key: Some(s.audius_api_key.trim().to_string())
                .filter(|k| !k.is_empty())
                .or(build.audius_api_key),
        }
    }

    /// Providers that are enabled and usable (Jamendo needs a client ID).
    pub fn active_providers(&self) -> Vec<Provider> {
        let keys = self.keys();
        self.settings
            .read()
            .providers
            .iter()
            .copied()
            .filter(|p| *p != Provider::Jamendo || keys.jamendo_client_id.is_some())
            .collect()
    }

    pub fn is_offline(&self) -> bool {
        Net::is_offline()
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
        self.library_version.fetch_add(1, Ordering::Relaxed);
        on
    }

    pub fn download(&self, t: &Track) -> Result<(), crate::downloads::DownloadError> {
        self.downloads.enqueue(&self.lib, t)
    }

    pub fn delete_download(&self, t: &Track) {
        let _ = crate::downloads::delete(&self.lib, t);
        self.library_version.fetch_add(1, Ordering::Relaxed);
    }

    /// Lyrics for the track, if any (local files and downloads only).
    pub fn lyrics(&self, t: &Track) -> Vec<crate::lyrics::Line> {
        if t.is_remote() {
            return Vec::new();
        }
        scanner::lyrics_for(std::path::Path::new(&t.location))
            .map(|s| crate::lyrics::parse(&s))
            .unwrap_or_default()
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

    /// Records play history and saves the session in the background.
    fn spawn_monitor(core: std::sync::Weak<Core>) {
        std::thread::Builder::new()
            .name("tm-monitor".into())
            .spawn(move || {
                let mut last_started = 0;
                let mut last_save = std::time::Instant::now();
                loop {
                    std::thread::sleep(Duration::from_millis(500));
                    let Some(core) = core.upgrade() else { return };
                    let st = core.player.status();
                    if st.started_seq != last_started {
                        last_started = st.started_seq;
                        if let Some(t) = &st.track {
                            core.lib.record_play(t);
                        }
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
            core.update_settings(|s| {
                s.crossfade_ms = 4000;
                s.offline = true;
            });
            let mut online = Track::new("audius:x", "x", "https://example.invalid/x");
            online.source = Source::Online;
            assert!(core.playable(&online).is_none());
            core.update_settings(|s| s.offline = false);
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
