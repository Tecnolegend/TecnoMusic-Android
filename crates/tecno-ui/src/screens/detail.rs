use dioxus::prelude::*;
use tecno_core::Track;

use crate::ScrollTop;
use crate::components::{Art, Empty, TrackList, VirtualTrackList};
use crate::icons::{Ico, Icon};
use crate::state::{Dialog, View, core, use_app};

#[component]
pub fn Detail(view: View) -> Element {
    let app = use_app();
    let scroll = use_context::<ScrollTop>().0;
    let v2 = view.clone();
    let tracks = use_memo(use_reactive!(|v2| {
        let _ = app.lib_version.read();
        let lib = &core().lib;
        match &v2 {
            View::Album(a) => lib.album_tracks(a),
            View::Artist(a) => lib.artist_tracks(a),
            View::Playlist(id, _) => lib.playlist_tracks(*id),
            View::Favourites => lib.favourites(),
            View::Online(_, list) => list.clone(),
            View::Settings => Vec::new(),
        }
    }));
    let first: Option<Track> = tracks.read().first().cloned();
    let (title, subtitle, round) = match &view {
        View::Album(a) => (
            a.clone(),
            first.as_ref().map(|t| t.artist.clone()).unwrap_or_default(),
            false,
        ),
        View::Artist(a) => (a.clone(), "Artist".to_string(), true),
        View::Playlist(_, n) => (n.clone(), "Playlist".to_string(), false),
        View::Favourites => (
            "Favourites".to_string(),
            "Songs you love".to_string(),
            false,
        ),
        View::Online(t, _) => (t.clone(), "Online".to_string(), false),
        View::Settings => (String::new(), String::new(), false),
    };
    let n = tracks.read().len();
    let mins: u64 = tracks
        .read()
        .iter()
        .map(|t| t.duration_ms as u64)
        .sum::<u64>()
        / 60_000;
    let hues = first
        .as_ref()
        .map(|t| t.art_hues)
        .unwrap_or(Track::hues_for(&title));
    let artwork = if matches!(view, View::Favourites) {
        None
    } else {
        first.as_ref().and_then(|t| t.artwork.clone())
    };
    let playlist_id = if let View::Playlist(id, _) = &view {
        Some(*id)
    } else {
        None
    };
    let title2 = title.clone();
    rsx! {
        div { class: if round { "detail round" } else { "detail" },
            if matches!(view, View::Favourites) {
                div { class: "art", style: "--a:356;--b:330;display:grid;place-items:center",
                    span { style: "position:relative;z-index:2;width:72px;height:72px;display:grid", Ico { icon: Icon::HeartFill } }
                }
            } else {
                Art { artwork, hues }
            }
            h2 { "{title}" }
            p { "{subtitle} · {n} songs · {mins} min" }
            div { class: "actions",
                button { class: "btn primary press", disabled: n == 0, onclick: move |_| app.play(&tracks.read(), 0), Ico { icon: Icon::Play } "Play" }
                button { class: "btn ghost press", disabled: n == 0, onclick: move |_| core().shuffle_play(&tracks.read()), Ico { icon: Icon::Shuffle } "Shuffle" }
                if let Some(id) = playlist_id {
                    button { class: "icon-btn press glass-thin", aria_label: "Rename",
                        onclick: move |_| { let mut d = app.dialog; d.set(Some(Dialog::RenamePlaylist(id, title2.clone()))); },
                        Ico { icon: Icon::More } }
                    button { class: "icon-btn press glass-thin", aria_label: "Delete playlist",
                        onclick: move |_| { core().lib.delete_playlist(id); app.refresh_library(); app.back(); app.toast("Playlist deleted"); },
                        Ico { icon: Icon::Trash } }
                }
            }
        }
        if n == 0 {
            Empty { icon: Icon::Heart, title: "Nothing here yet".to_string(),
                body: if matches!(view, View::Favourites) { "Tap the heart on any song to keep it here.".to_string() } else { "Add songs from any song's ⋯ menu.".to_string() } }
        } else if n > 150 {
            VirtualTrackList { tracks, scroll, offset: 420.0 }
        } else {
            TrackList { tracks }
        }
    }
}

/// A row used for any `View` in the top bar title.
pub fn view_title(v: &View) -> String {
    match v {
        View::Album(a) | View::Artist(a) => a.clone(),
        View::Playlist(_, n) => n.clone(),
        View::Favourites => "Favourites".into(),
        View::Online(t, _) => t.clone(),
        View::Settings => "Settings".into(),
    }
}
