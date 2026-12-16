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
            View::Online(_, list) | View::Mix(_, _, list) => list.clone(),
            _ => Vec::new(),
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
        View::Favourites => ("Liked Songs".to_string(), "Playlist".to_string(), false),
        View::Online(t, _) => (t.clone(), "Playlist".to_string(), false),
        View::Mix(t, sub, _) => (t.clone(), sub.clone(), false),
        _ => (String::new(), String::new(), false),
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
                div { class: "art liked-art big", Ico { icon: Icon::HeartFill } }
            } else if let View::Mix(t, sub, list) = &view {
                crate::components::MixCover { mix: tecno_core::taste::Mix {
                    id: t.clone(), title: t.clone(), subtitle: sub.clone(), tracks: Vec::new(),
                    hues: Track::hues_for(t),
                    artwork: list.iter().filter_map(|x| x.artwork.clone()).take(4).collect(),
                }, class: "big".to_string() }
            } else {
                Art { artwork, hues }
            }
            h2 { "{title}" }
            p { if mins > 0 { "{subtitle} · {n} songs · {mins} min" } else { "{subtitle} · {n} songs" } }
            div { class: "actions",
                button { class: "icon-btn press glass-thin", aria_label: "Shuffle", disabled: n == 0, onclick: move |_| core().shuffle_play(&tracks.read()), Ico { icon: Icon::Shuffle } }
                button { class: "fab press", aria_label: "Play", disabled: n == 0, onclick: move |_| { core().set_shuffle(false); app.play(&tracks.read(), 0); }, Ico { icon: Icon::Play } }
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
                body: if matches!(view, View::Favourites) { "Tap the heart on any song to save it here.".to_string() } else { "Add songs from any song's ⋯ menu.".to_string() } }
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
        View::Favourites => "Liked Songs".into(),
        View::Online(t, _) | View::Mix(t, _, _) => t.clone(),
        View::Downloads => "Downloads".into(),
        View::Stats => "Your listening".into(),
        View::Credits => "Licences and credits".into(),
        View::Settings => "Settings".into(),
    }
}
