use dioxus::prelude::*;
use tecno_core::providers::{self, GENRES};
use tecno_core::{Provider, Source, Track, background};

use crate::components::{Art, ShelfSkeleton, TrackShelf};
use crate::icons::{Ico, Icon};
use crate::state::{View, core, platform, use_app};

#[derive(Clone, Copy, PartialEq)]
enum Filter {
    All,
    Online,
    Saved,
    Device,
}

#[component]
pub fn Home() -> Element {
    let app = use_app();
    let mut filter = use_signal(|| Filter::All);
    // The WebView knows the local time zone; ask it for the greeting.
    let mut greet = use_signal(|| "Listen now".to_string());
    use_future(move || async move {
        let mut e = document::eval(
            "const h=new Date().getHours(); dioxus.send(h<5?'Good night':h<12?'Good morning':h<18?'Good afternoon':'Good evening')",
        );
        if let Ok(s) = e.recv::<String>().await {
            greet.set(s);
        }
    });
    let offline = app.settings.read().offline;
    let _ = app.lib_version.read();
    let lib = &core().lib;
    let recent = use_memo(move || {
        let _ = app.lib_version.read();
        let off = app.settings.read().offline;
        core()
            .lib
            .recently_played(12)
            .into_iter()
            .filter(|t| !off || t.available_offline() || app.downloaded.peek().contains(&t.id))
            .collect::<Vec<Track>>()
    });
    let downloads = use_memo(move || {
        let _ = app.lib_version.read();
        core()
            .lib
            .tracks(Some(Source::Downloaded), Default::default())
    });
    let device = use_memo(move || {
        let _ = app.lib_version.read();
        core().lib.tracks(Some(Source::Local), Default::default())
    });
    let most = use_memo(move || {
        let _ = app.lib_version.read();
        core().lib.most_played(20)
    });
    let has_local = lib.count(None) > 0;
    let f = filter();
    let show_online = !offline && matches!(f, Filter::All | Filter::Online);
    let show_saved = matches!(f, Filter::All | Filter::Saved);
    let show_device = matches!(f, Filter::All | Filter::Device);
    let toggle_mode = move |_| {
        let off = !app.settings.peek().offline;
        app.update_settings(|s| s.offline = off);
        app.toast(if off {
            "Offline: no network, this device and downloads only"
        } else {
            "Back online"
        });
    };
    rsx! {
        div { class: "hdr",
            h2 { class: "greet", "{greet}" }
            button { class: if offline { "mode glass-thin press off" } else { "mode glass-thin press" }, onclick: toggle_mode, aria_pressed: "{offline}",
                i {} span { if offline { "Offline" } else { "Online" } }
            }
            button { class: "icon-btn press", aria_label: "Settings", onclick: move |_| app.push(View::Settings), Ico { icon: Icon::Gear } }
        }
        div { class: "chips",
            for (label, val) in [("All", Filter::All), ("Discover", Filter::Online), ("Downloaded", Filter::Saved), ("On this device", Filter::Device)] {
                if val != Filter::Online || !offline {
                    button { key: "{label}", class: if f == val { "chip on press" } else { "chip press" }, onclick: move |_| filter.set(val), "{label}" }
                }
            }
        }
        if offline {
            div { class: "note glass", b { "You're offline. " } "Home, Search and Library show music on this device and your downloads. Nothing touches the network." }
        }
        if !has_local && platform().name() == "android" && !platform().has_media_permission() {
            div { class: "note glass",
                b { "Find music on this phone. " }
                "Allow access to your audio files and TecnoMusic will add them to your library."
                div { class: "row-actions",
                    button { class: "btn primary press", onclick: move |_| platform().request_media_permission(), "Allow access" }
                }
            }
        }
        if !recent.read().is_empty() && f == Filter::All {
            div { class: "grid2",
                for (i, t) in recent.read().iter().take(6).cloned().enumerate() {
                    button { key: "{t.id}", class: "tile glass-thin press", onclick: move |_| app.play(&recent.read(), i),
                        Art { artwork: t.artwork.clone(), hues: t.art_hues }
                        span { "{t.title}" }
                    }
                }
            }
        }
        if show_online {
            OnlineShelves {}
            div { class: "sec", h3 { "Moods & genres" } }
            div { class: "moods",
                for (g, a, b) in GENRES.into_iter().take(6) {
                    button { key: "{g}", class: "mood press", style: "--a:{a};--b:{b}", onclick: move |_| open_genre(app, g), "{g}" }
                }
            }
        }
        if show_saved && !downloads.read().is_empty() {
            div { class: "sec", h3 { "Your downloads" } button { onclick: move |_| { let mut t = app.tab; t.set(crate::state::Tab::Downloads); }, "See all" } }
            TrackShelf { tracks: downloads }
        }
        if show_device && !device.read().is_empty() {
            div { class: "sec", h3 { "On this device" } button { onclick: move |_| { let mut t = app.tab; t.set(crate::state::Tab::Library); }, "See all" } }
            TrackShelf { tracks: device }
        }
        if f == Filter::All && !most.read().is_empty() {
            div { class: "sec", h3 { "On repeat" } }
            TrackShelf { tracks: most }
        }
        if !show_online && downloads.read().is_empty() && device.read().is_empty() {
            crate::components::Empty {
                icon: Icon::Library,
                title: "Nothing here yet".to_string(),
                body: if offline { "Download songs while online, or add music files to this device.".to_string() } else { "Music on this device and your downloads will show up here.".to_string() },
            }
        }
    }
}

/// Opens a genre as a list of online results from every provider.
pub fn open_genre(app: crate::state::AppState, g: &'static str) {
    let app2 = app;
    spawn(async move {
        app2.toast(format!("Loading {g}…"));
        let keys = core().keys();
        let provs = core().active_providers();
        let res = background(move || {
            let mut lists = Vec::new();
            for p in provs {
                if let Ok(v) = providers::genre(p, &keys, g, 20) {
                    lists.push(v);
                }
            }
            lists.into_iter().flatten().collect::<Vec<Track>>()
        })
        .await
        .unwrap_or_default();
        if res.is_empty() {
            app2.toast(format!("No {g} results right now"));
        } else {
            app2.push(View::Online(g.to_string(), res));
        }
    });
}

#[component]
fn OnlineShelves() -> Element {
    let app = use_app();
    let provs = core().active_providers();
    let missing_jamendo = !provs.contains(&Provider::Jamendo)
        && app.settings.read().providers.contains(&Provider::Jamendo);
    rsx! {
        for p in provs {
            ProviderShelf { key: "{p.as_str()}", provider: p }
        }
        if missing_jamendo {
            div { class: "note glass",
                b { "Jamendo is off. " }
                "Add a free Jamendo client ID in Settings to browse 600,000+ Creative Commons songs."
                div { class: "row-actions", button { class: "btn ghost press", onclick: move |_| app.push(View::Settings), "Open Settings" } }
            }
        }
    }
}

#[component]
fn ProviderShelf(provider: Provider) -> Element {
    let app = use_app();
    let res = use_resource(move || async move {
        let _offline = app.settings.read().offline;
        let keys = core().keys();
        background(move || providers::trending(provider, &keys, 20)).await
    });
    let title = match provider {
        Provider::Jamendo => "Trending on Jamendo",
        Provider::Audius => "Hot on Audius",
        Provider::InternetArchive => "From the Internet Archive",
    };
    let list = use_memo(move || match &*res.read() {
        Some(Some(Ok(v))) => v.clone(),
        _ => Vec::new(),
    });
    let state = match &*res.read() {
        None => 0,
        Some(Some(Ok(v))) if !v.is_empty() => 1,
        _ => 2,
    };
    rsx! {
        if state != 2 {
            div { class: "sec", h3 { "{title}" }
                button { onclick: move |_| app.push(View::Online(title.to_string(), list.read().clone())), "Show all" }
            }
            if state == 0 { ShelfSkeleton {} } else { TrackShelf { tracks: list } }
        }
    }
}
