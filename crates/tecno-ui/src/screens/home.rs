//! Home: a personal feed. Quick picks, daily mixes, "made for you" rows and
//! the listener's own shelves, all ranked by the on-device taste engine.

use dioxus::prelude::*;
use tecno_core::providers;
use tecno_core::taste::{LocalFeed, Profile, Shelf, artist_key};
use tecno_core::{Group, Track, background};

use crate::components::{Art, Card, MixShelf, Section, ShelfSkeleton, TrackShelf};
use crate::icons::Icon;
use crate::state::{View, core, platform, use_app};

#[component]
pub fn Home() -> Element {
    let app = use_app();
    // The WebView knows the local time zone; ask it for the greeting.
    let mut greet = use_signal(String::new);
    use_future(move || async move {
        let mut e = document::eval(
            "const h=new Date().getHours(); dioxus.send(h<5?'Good night':h<12?'Good morning':h<18?'Good afternoon':'Good evening')",
        );
        if let Ok(s) = e.recv::<String>().await {
            greet.set(s);
        }
    });
    // On-device feed: instant, rebuilt when the library or taste changes.
    let feed = use_resource(move || async move {
        let _ = app.lib_version.read();
        background(|| core().local_feed()).await.unwrap_or_default()
    });
    let online = (app.online)();
    let online_rows = use_resource(move || async move {
        let on = (app.online)();
        if !on {
            return Some(Vec::new());
        }
        background(|| core().online_feed()).await
    });
    let artists = use_memo(move || {
        let _ = app.lib_version.read();
        top_artists()
    });
    let recent_added = use_memo(move || {
        let _ = app.lib_version.read();
        core()
            .lib
            .tracks(None, Default::default())
            .into_iter()
            .take(20)
            .collect::<Vec<Track>>()
    });
    let f: LocalFeed = feed.read().clone().unwrap_or_default();
    let empty_lib = recent_added.read().is_empty();
    let quick = use_memo(move || {
        feed.read()
            .as_ref()
            .map(|f| f.quick.clone())
            .unwrap_or_default()
    });
    rsx! {
        div { class: "hdr", h2 { class: "greet", "{greet}" } }
        if empty_lib && platform().name() == "android" && !platform().has_media_permission() {
            div { class: "callout glass-thin",
                div { b { "Add your music" } small { "Let TecnoMusic find the songs on this phone." } }
                button { class: "btn primary press", onclick: move |_| platform().request_media_permission(), "Allow" }
            }
        }
        if !f.quick.is_empty() {
            div { class: "grid2",
                for (i, t) in f.quick.iter().cloned().enumerate() {
                    button { key: "{t.id}", class: "tile press", onclick: move |_| app.play(&quick.read(), i),
                        Art { artwork: t.artwork.clone(), hues: t.art_hues }
                        span { "{t.title}" }
                    }
                }
            }
        }
        if !f.mixes.is_empty() {
            Section { title: "Made for you" }
            MixShelf { mixes: f.mixes.clone() }
        }
        if online {
            match &*online_rows.read() {
                None => rsx! { Section { title: "Recommended for you" } ShelfSkeleton {} },
                Some(Some(rows)) => rsx! {
                    for s in rows.iter().cloned() { FeedShelf { key: "{s.title}", shelf: s } }
                },
                _ => rsx! {},
            }
        }
        for s in f.shelves.iter().cloned() { FeedShelf { key: "{s.title}", shelf: s } }
        if !artists.read().is_empty() {
            Section { title: "Your top artists" }
            div { class: "shelf",
                for g in artists.read().iter().cloned() {
                    Card { key: "{g.name}", round: true, title: g.name.clone(), subtitle: "Artist".to_string(), artwork: g.artwork.clone(), hues: g.art_hues,
                        onclick: move |_| app.push(View::Artist(g.name.clone())) }
                }
            }
        }
        if recent_added.read().len() >= 3 {
            Section { title: "Recently added", onmore: move |_| { let mut t = app.tab; t.set(crate::state::Tab::Library); } }
            TrackShelf { tracks: recent_added }
        }
        if f.quick.is_empty() && f.mixes.is_empty() && !online {
            crate::components::Empty {
                icon: Icon::Library,
                title: "No music yet".to_string(),
                body: "Add music to this phone, or connect to the internet to stream.".to_string(),
            }
        }
        div { class: "foot-space" }
    }
}

/// The listener's favourite artists that exist in the library, with artwork.
fn top_artists() -> Vec<Group> {
    let lib = &core().lib;
    let p = Profile::build(lib);
    if p.cold {
        return Vec::new();
    }
    let groups = lib.artists();
    p.top_artists(12)
        .into_iter()
        .filter_map(|k| groups.iter().find(|g| artist_key(&g.name) == k).cloned())
        .take(10)
        .collect()
}

#[component]
fn FeedShelf(shelf: Shelf) -> Element {
    let app = use_app();
    let tracks = use_signal(|| shelf.tracks.clone());
    let title = shelf.title.clone();
    let all = shelf.tracks.clone();
    rsx! {
        Section { title: shelf.title.clone(), onmore: move |_| app.push(View::Online(title.clone(), all.clone())) }
        TrackShelf { tracks }
    }
}

/// Opens a genre as a ranked list of songs from every catalogue.
pub fn open_genre(app: crate::state::AppState, g: &'static str) {
    spawn(async move {
        if !*app.online.peek() {
            app.toast("No connection");
            return;
        }
        let keys = core().keys();
        let provs = core().active_providers();
        let res = background(move || {
            let mut lists = Vec::new();
            for p in provs {
                if let Ok(v) = providers::genre(p, &keys, g, 25) {
                    lists.push(v);
                }
            }
            let mut all: Vec<Track> = lists.into_iter().flatten().collect();
            all.sort_by_key(|t| std::cmp::Reverse(t.popularity));
            all
        })
        .await
        .unwrap_or_default();
        if res.is_empty() {
            app.toast(format!("Couldn't load {g} right now"));
        } else {
            app.push(View::Online(g.to_string(), res));
        }
    });
}
