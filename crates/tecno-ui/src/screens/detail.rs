use dioxus::prelude::*;
use tecno_core::Track;

use crate::components::{Art, CARD, Empty, MixCover, VirtualTrackList, songs};
use crate::icons::{Ico, Icon};
use crate::state::{BrowseKind, Dialog, View, core, use_app};

#[component]
pub fn Detail(view: View) -> Element {
    let app = use_app();
    let v2 = view.clone();
    let tracks = use_memo(use_reactive!(|v2| {
        let _ = app.lib_version.read();
        let lib = &core().lib;
        match &v2 {
            View::Album(a) => lib.album_tracks(a),
            View::Artist(a) => lib.artist_tracks(a),
            View::Playlist(id, _) => lib.playlist_tracks(*id),
            View::Favourites => lib.favourites(),
            View::Smart(s) => lib.smart(*s),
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
        View::Artist(a) => (a.clone(), String::new(), true),
        View::Playlist(_, n) => (n.clone(), String::new(), false),
        View::Favourites => ("Liked songs".to_string(), String::new(), false),
        View::Smart(s) => (s.title().to_string(), s.about().to_string(), false),
        View::Online(t, l) if l.first().is_some_and(|x| x.is_live()) => {
            (t.clone(), String::new(), false)
        }
        View::Online(t, _) => (t.clone(), String::new(), false),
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
    let length = if mins >= 60 {
        format!("{} h {} min", mins / 60, mins % 60)
    } else {
        format!("{mins} min")
    };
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
    let live_list = first.as_ref().is_some_and(|t| t.is_live());
    let to_save = {
        let saved = app.downloaded.read();
        tracks
            .read()
            .iter()
            .filter(|t| {
                t.is_remote() && t.download_allowed && !t.is_live() && !saved.contains(&t.id)
            })
            .count()
    };
    rsx! {
        div { class: if round { "detail round" } else { "detail" },
            if matches!(view, View::Favourites) {
                div { class: "art plain big", Ico { icon: Icon::HeartFill } }
            } else if matches!(view, View::Mix(..) | View::Smart(_)) {
                MixCover { title: title.clone(), artwork, class: "big".to_string() }
            } else {
                Art { artwork, size: CARD }
            }
            if !matches!(view, View::Mix(..) | View::Smart(_)) { h2 { "{title}" } }
            if !subtitle.is_empty() { p { "{subtitle}" } }
            p { class: "count", if live_list { "{n} stations" } else if mins > 0 { "{songs(n)}, {length}" } else { "{songs(n)}" } }
            div { class: "actions",
                button { class: "icon-btn press quiet", aria_label: "Shuffle", disabled: n == 0, onclick: move |_| core().shuffle_play(&tracks.read()), Ico { icon: Icon::Shuffle } }
                button { class: "fab press", aria_label: "Play", disabled: n == 0, onclick: move |_| { core().set_shuffle(false); app.play(&tracks.read(), 0); }, Ico { icon: Icon::Play } }
                if to_save > 0 {
                    button { class: "icon-btn press quiet dl-all", aria_label: "Download all",
                        onclick: move |_| {
                            if !*app.online.peek() { app.toast("No connection"); return; }
                            let list = tracks.read().clone();
                            let (queued, _) = core().download_all(&list);
                            app.toast(if queued == 0 { "Nothing new to download".to_string() } else { format!("Downloading {queued} songs") });
                        },
                        Ico { icon: Icon::Download }
                        small { "{to_save}" }
                    }
                }
                if let Some(id) = playlist_id {
                    button { class: "icon-btn press quiet", aria_label: "Rename",
                        onclick: move |_| { let mut d = app.dialog; d.set(Some(Dialog::RenamePlaylist(id, title2.clone()))); },
                        Ico { icon: Icon::More } }
                    button { class: "icon-btn press quiet", aria_label: "Delete playlist",
                        onclick: move |_| { core().lib.delete_playlist(id); app.refresh_library(); app.back(); app.toast("Playlist deleted"); },
                        Ico { icon: Icon::Trash } }
                }
            }
        }
        if n == 0 {
            Empty { icon: Icon::Heart, title: "Nothing here yet".to_string(),
                body: match &view {
                    View::Favourites => "Tap the heart on any song to save it here.".to_string(),
                    View::Smart(_) => "This list fills itself as you listen and as your songs are measured.".to_string(),
                    _ => "Add songs from any song's ⋯ menu.".to_string(),
                } }
        } else {
            VirtualTrackList { tracks }
        }
    }
}

/// A row used for any `View` in the top bar title.
pub fn view_title(v: &View) -> String {
    match v {
        View::Album(a) | View::Artist(a) => a.clone(),
        View::Playlist(_, n) => n.clone(),
        View::Favourites => "Liked songs".into(),
        View::Smart(s) => s.title().into(),
        View::Map => "Sound map".into(),
        View::Online(t, _) | View::Mix(t, _, _) | View::Browse(t, _) => t.clone(),
        View::Downloads => "Downloads".into(),
        View::Stats => "Your listening".into(),
        View::Credits => "Licences and credits".into(),
        View::Settings => "Settings".into(),
    }
}

/// A catalogue list that loads after the screen opens, so a tap always
/// answers at once instead of waiting on the network.
#[component]
pub fn BrowseView(title: String, kind: BrowseKind) -> Element {
    let app = use_app();
    let mut attempt = use_signal(|| 0u32);
    let t = title.clone();
    let res = use_resource(move || {
        let t = t.clone();
        let _ = attempt();
        async move {
            if !*app.online.peek() {
                return None;
            }
            tecno_core::background(move || load_browse(&t, kind)).await
        }
    });
    let loaded = res.read().clone();
    match loaded {
        Some(Some(list)) if !list.is_empty() => {
            rsx! { Detail { view: View::Online(title.clone(), list) } }
        }
        Some(_) => rsx! {
            Empty { icon: Icon::Search, title: "Couldn't load this right now".to_string(),
                body: if (app.online)() { "Check your connection and try again.".to_string() } else { "You're offline.".to_string() } }
            div { class: "center-actions",
                button { class: "pill-btn press", onclick: move |_| attempt.set(attempt() + 1), "Try again" }
            }
        },
        None => rsx! {
            div { class: "detail",
                div { class: "art skeleton big-skel" }
                h2 { "{title}" }
                p { class: "loading-line", i {} "Loading" }
            }
            div { class: "rows",
                for i in 0..7 { div { key: "{i}", class: "row skel-row", div { class: "art skeleton" } div { class: "meta", i { class: "skeleton" } i { class: "skeleton", style: "width:40%" } } } }
            }
        },
    }
}

fn load_browse(title: &str, kind: BrowseKind) -> Vec<Track> {
    use tecno_core::providers;
    match kind {
        BrowseKind::Radio => providers::radio::popular(40).unwrap_or_default(),
        BrowseKind::Mood => {
            let keys = core().keys();
            let provs = core().active_providers();
            let mut all: Vec<Track> = std::thread::scope(|s| {
                let hs: Vec<_> = provs
                    .iter()
                    .map(|p| {
                        let (keys, p) = (&keys, *p);
                        s.spawn(move || providers::mood(p, keys, title, 25).unwrap_or_default())
                    })
                    .collect();
                hs.into_iter()
                    .flat_map(|h| h.join().unwrap_or_default())
                    .collect()
            });
            all.sort_by_key(|t| std::cmp::Reverse(t.popularity));
            let mut seen = std::collections::HashSet::new();
            all.retain(|t| seen.insert(providers::normalize(&format!("{} {}", t.artist, t.title))));
            all
        }
        BrowseKind::Genre => {
            let keys = core().keys();
            let provs = core().active_providers();
            let mut all: Vec<Track> = std::thread::scope(|s| {
                let hs: Vec<_> = provs
                    .iter()
                    .map(|p| {
                        let (keys, p) = (&keys, *p);
                        s.spawn(move || providers::genre(p, keys, title, 25).unwrap_or_default())
                    })
                    .collect();
                hs.into_iter()
                    .flat_map(|h| h.join().unwrap_or_default())
                    .collect()
            });
            all.sort_by_key(|t| std::cmp::Reverse(t.popularity));
            let mut seen = std::collections::HashSet::new();
            all.retain(|t| seen.insert(providers::normalize(&format!("{} {}", t.artist, t.title))));
            all
        }
    }
}
