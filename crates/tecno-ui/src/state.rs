//! App-wide UI state, shared through Dioxus context. Every field is a Signal,
//! so the struct is `Copy` and cheap to pass around.

use std::sync::{Arc, OnceLock};

use dioxus::prelude::*;
use tecno_core::{Core, Settings, Status, Track};

/// Platform services the shell provides (Android bridge, Windows shell).
pub trait Platform: Send + Sync {
    /// Ask for permission to read the music library (Android) and rescan.
    fn request_media_permission(&self) {}
    /// Whether the music-library permission is granted.
    fn has_media_permission(&self) -> bool {
        true
    }
    /// Ask for "Display over other apps" (Android island overlay).
    fn request_overlay_permission(&self) {}
    fn has_overlay_permission(&self) -> bool {
        false
    }
    /// Tell the shell the overlay setting changed.
    fn set_overlay_enabled(&self, _on: bool) {}
    /// Light haptic tick.
    fn haptic(&self) {}
    /// Shake-to-skip on or off (Android accelerometer).
    fn set_shake(&self, _on: bool) {}
    /// Whether this build can show the playing song on Discord.
    fn has_discord(&self) -> bool {
        false
    }
    /// "android" or "windows".
    fn name(&self) -> &'static str {
        "desktop"
    }
    /// Back pressed with nothing left to close: leave the app, keep playing.
    fn exit_to_background(&self) {}
    /// Pick a music folder (desktop); returns the path.
    fn pick_folder(&self) -> Option<String> {
        None
    }
}

struct NoPlatform;
impl Platform for NoPlatform {}

static CORE: OnceLock<Arc<Core>> = OnceLock::new();
static PLATFORM: OnceLock<Box<dyn Platform>> = OnceLock::new();

/// Called once by the shell before `dioxus::launch`.
pub fn init(core: Arc<Core>, platform: Box<dyn Platform>) {
    let _ = CORE.set(core);
    let _ = PLATFORM.set(platform);
}

pub fn core() -> &'static Arc<Core> {
    CORE.get().expect("tecno_ui::init must run before launch")
}

pub fn platform() -> &'static dyn Platform {
    PLATFORM.get().map(|b| b.as_ref()).unwrap_or(&NoPlatform)
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Tab {
    Home,
    Search,
    Library,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum BrowseKind {
    Genre,
    Radio,
    Mood,
}

#[derive(Clone, PartialEq, Debug)]
pub enum View {
    Album(String),
    Artist(String),
    Playlist(i64, String),
    Favourites,
    /// A titled list of songs (genre, shelf "Show all").
    Online(String, Vec<Track>),
    /// A catalogue list fetched on open (genre, popular radio).
    Browse(String, BrowseKind),
    /// A generated mix: title, subtitle, songs.
    Mix(String, String, Vec<Track>),
    /// A playlist that fills itself.
    Smart(tecno_core::library::Smart),
    /// The library as a map of tempo and energy.
    Map,
    Downloads,
    Stats,
    Credits,
    Settings,
}

#[derive(Clone, PartialEq, Debug)]
pub enum Sheet {
    Queue,
    Lyrics,
    Track(Track),
    AddToPlaylist(Track),
    Edit(Track),
    Equalizer,
    Info(Track),
    Sleep,
    Effects,
}

#[derive(Clone, PartialEq, Debug)]
pub enum Dialog {
    NewPlaylist(Option<Box<Track>>),
    RenamePlaylist(i64, String),
}

#[derive(Clone, Copy)]
pub struct AppState {
    pub tab: Signal<Tab>,
    /// Detail views pushed over the current tab.
    pub stack: Signal<Vec<View>>,
    pub player_open: Signal<bool>,
    /// Car mode: one big screen with large controls.
    pub car: Signal<bool>,
    pub sheet: Signal<Option<Sheet>>,
    pub dialog: Signal<Option<Dialog>>,
    /// Everything about playback except the position (see `position`); only
    /// replaced when something other than the clock changes.
    pub status: Signal<Status>,
    /// Playback position in ms. Kept apart so the clock ticking does not
    /// re-render the whole app: only the few widgets that show it read this.
    pub position: Signal<u64>,
    /// Id of the current song; changes only when the song does.
    pub cur_id: Memo<Option<String>>,
    pub playing: Memo<bool>,
    pub has_track: Memo<bool>,
    /// Seconds left on the sleep timer (`Some(0)`: end of song).
    pub sleep_left: Signal<Option<u64>>,
    /// Connectivity, as reported by the platform (no manual switch).
    pub online: Signal<bool>,
    pub queue: Signal<Arc<Vec<Track>>>,
    /// Bumps when another song's sound has been measured.
    pub sound_version: Signal<u64>,
    /// Start of the part to repeat, once it is set and until the end is.
    pub loop_from: Signal<Option<(String, u64)>>,
    pub settings: Signal<Settings>,
    pub toast: Signal<Option<(String, u64)>>,
    /// Bumps whenever library data may have changed.
    pub lib_version: Signal<u64>,
    pub favs: Signal<std::collections::HashSet<String>>,
    /// Ids of tracks saved for offline.
    pub downloaded: Signal<std::collections::HashSet<String>>,
    pub scanning: Signal<Option<u64>>,
    /// Reduce effects switched on by the frame meter: this session only, never saved.
    pub auto_reduce: Signal<bool>,
}

impl AppState {
    pub fn new() -> Self {
        let core = core();
        let status = Signal::new(core.player.status());
        let cur_id = Memo::new(move || status.read().track.as_ref().map(|t| t.id.clone()));
        let playing = Memo::new(move || status.read().state == tecno_core::PlayState::Playing);
        let has_track = Memo::new(move || status.read().track.is_some());
        AppState {
            tab: Signal::new(Tab::Home),
            stack: Signal::new(Vec::new()),
            player_open: Signal::new(false),
            car: Signal::new(false),
            sheet: Signal::new(None),
            dialog: Signal::new(None),
            status,
            position: Signal::new(0),
            cur_id,
            playing,
            has_track,
            online: Signal::new(!core.is_offline()),
            sleep_left: Signal::new(None),
            queue: Signal::new(core.player.queue()),
            sound_version: Signal::new(0),
            loop_from: Signal::new(None),
            settings: Signal::new(core.settings()),
            toast: Signal::new(None),
            lib_version: Signal::new(0),
            favs: Signal::new(core.lib.favourite_ids().into_iter().collect()),
            downloaded: Signal::new(Default::default()),
            scanning: Signal::new(None),
            auto_reduce: Signal::new(false),
        }
    }

    pub fn toast(mut self, msg: impl Into<String>) {
        let seq = self.toast.peek().as_ref().map(|t| t.1 + 1).unwrap_or(1);
        self.toast.set(Some((msg.into(), seq)));
    }

    pub fn push(mut self, v: View) {
        self.stack.write().push(v);
        self.sheet.set(None);
        self.player_open.set(false);
    }

    /// Handles a back gesture. Returns false when there is nothing to close.
    pub fn back(mut self) -> bool {
        if self.dialog.peek().is_some() {
            self.dialog.set(None);
        } else if self.sheet.peek().is_some() {
            self.sheet.set(None);
        } else if *self.car.peek() {
            self.car.set(false);
        } else if *self.player_open.peek() {
            self.player_open.set(false);
        } else if !self.stack.peek().is_empty() {
            self.stack.write().pop();
        } else if *self.tab.peek() != Tab::Home {
            self.tab.set(Tab::Home);
        } else {
            return false;
        }
        true
    }

    pub fn open_sheet(mut self, s: Sheet) {
        self.sheet.set(Some(s));
    }

    pub fn close_sheet(mut self) {
        self.sheet.set(None);
    }

    pub fn toggle_like(self, t: &Track) {
        let on = core().toggle_favourite(t);
        platform().haptic();
        self.refresh_library();
        self.toast(if on {
            "Added to Liked songs"
        } else {
            "Removed from Liked songs"
        });
    }

    pub fn update_settings(mut self, f: impl FnOnce(&mut Settings)) {
        core().update_settings(f);
        self.settings.set(core().settings());
    }

    pub fn refresh_library(mut self) {
        let v = *self.lib_version.peek() + 1;
        self.lib_version.set(v);
        self.favs
            .set(core().lib.favourite_ids().into_iter().collect());
        self.downloaded
            .set(core().lib.downloaded_ids().into_iter().collect());
    }

    pub fn play(self, tracks: &[Track], index: usize) {
        if !*self.online.peek()
            && tracks
                .get(index)
                .map(|t| !t.available_offline() && !self.downloaded.peek().contains(&t.id))
                .unwrap_or(false)
        {
            self.toast("No connection: this song needs the internet");
            return;
        }
        core().play(tracks, index);
        platform().haptic();
    }

    /// Plays `seed` and keeps going with songs like it.
    pub fn start_radio(self, seed: Track) {
        if !*self.online.peek() && seed.is_remote() {
            self.toast("No connection");
            return;
        }
        self.toast(format!(
            "Starting radio from \u{201c}{}\u{201d}",
            seed.title
        ));
        let mut s = self.sheet;
        s.set(None);
        spawn(async move {
            tecno_core::background(move || core().start_radio(&seed)).await;
        });
    }

    pub fn current_id(&self) -> Option<String> {
        (self.cur_id)()
    }
}

impl Default for AppState {
    fn default() -> Self {
        Self::new()
    }
}

pub fn use_app() -> AppState {
    use_context::<AppState>()
}
