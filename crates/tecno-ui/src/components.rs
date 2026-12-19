//! Shared building blocks: artwork, track rows, lists, cards, switches.

use dioxus::prelude::*;
use tecno_core::taste::Mix;
use tecno_core::{Source, Track};

use crate::icons::{Ico, Icon};
use crate::state::{Sheet, View, core, use_app};
use crate::virtual_list::Window;

/// URL for artwork: local thumbnails go through the `/art/` asset handler;
/// remote artwork only while online.
pub fn art_url(artwork: Option<&str>, offline: bool) -> Option<String> {
    let a = artwork?;
    if a.starts_with("https://") {
        return (!offline).then(|| a.to_string());
    }
    Some(format!("/art/{}", tecno_core::net::enc(a)))
}

/// Artwork with the TecnoMusic mark underneath, so songs without a cover
/// (or while it loads) show the logo instead of a blank tile.
#[component]
pub fn Art(artwork: Option<String>, hues: (u16, u16), class: Option<String>) -> Element {
    let app = use_app();
    let offline = !(app.online)();
    let url = art_url(artwork.as_deref(), offline);
    let mut failed = use_signal(|| false);
    let class = class.unwrap_or_default();
    rsx! {
        div {
            class: "art {class}",
            style: "--a:{hues.0};--b:{hues.1}",
            if let Some(u) = url {
                if !failed() {
                    img { src: "{u}", loading: "lazy", decoding: "async", alt: "", onerror: move |_| failed.set(true) }
                }
            }
        }
    }
}

/// Where a song plays from, without naming catalogues.
pub fn source_label(t: &Track) -> &'static str {
    if t.is_live() {
        return "Live radio";
    }
    match t.source {
        Source::Local => "On this device",
        Source::Downloaded => "Downloaded",
        Source::Online => "Streaming",
    }
}

#[component]
pub fn TrackRow(
    track: Track,
    list: ReadSignal<Vec<Track>>,
    index: usize,
    style: Option<String>,
) -> Element {
    let app = use_app();
    let playing = app.current_id().as_deref() == Some(track.id.as_str());
    let downloaded =
        track.source == Source::Downloaded || app.downloaded.read().contains(&track.id);
    let paused = !(app.playing)();
    let t2 = track.clone();
    remember_swipe(&track);
    rsx! {
        div {
            class: if playing { "row playing" } else { "row" },
            "data-tid": "{track.id}",
            style: style.unwrap_or_default(),
            role: "button",
            onclick: move |_| app.play(&list.read(), index),
            Art { artwork: track.artwork.clone(), hues: track.art_hues }
            div { class: "meta",
                b { "{track.title}" }
                small {
                    if playing {
                        span { class: if paused { "eq paused" } else { "eq" }, i {} i {} i {} }
                    }
                    if downloaded {
                        span { class: "dl", Ico { icon: Icon::DlOk } }
                    }
                    span { "{track.artist}" }
                }
            }
            button {
                class: "icon-btn press",
                aria_label: "More",
                onclick: move |e| {
                    e.stop_propagation();
                    let mut s = app.sheet;
                    s.set(Some(Sheet::Track(t2.clone())));
                },
                Ico { icon: Icon::More }
            }
        }
    }
}

/// Tracks currently on screen, so a swipe-to-queue message (which carries
/// only an id) can find the full track, including streamed ones.
static SWIPE: std::sync::Mutex<Option<std::collections::HashMap<String, Track>>> =
    std::sync::Mutex::new(None);

fn remember_swipe(t: &Track) {
    if let Ok(mut g) = SWIPE.lock() {
        let m = g.get_or_insert_with(Default::default);
        if m.len() > 600 {
            m.clear();
        }
        m.insert(t.id.clone(), t.clone());
    }
}

pub fn swipe_track(id: &str) -> Option<Track> {
    SWIPE.lock().ok()?.as_ref()?.get(id).cloned()
}

/// Plain list for short collections.
#[component]
pub fn TrackList(tracks: ReadSignal<Vec<Track>>) -> Element {
    let n = tracks.read().len();
    rsx! {
        div { class: "rows",
            for i in 0..n {
                TrackRow { key: "{tracks.read()[i].id}-{i}", track: tracks.read()[i].clone(), list: tracks, index: i }
            }
        }
    }
}

const ROW_H: f64 = 60.0;

/// Virtualised list for big libraries: only visible rows exist in the DOM.
/// `scroll` is the enclosing screen's scrollTop; `offset` the list's top within it.
#[component]
pub fn VirtualTrackList(
    tracks: ReadSignal<Vec<Track>>,
    scroll: ReadSignal<f64>,
    offset: f64,
) -> Element {
    // Scroll positions are only sent from the page while a virtual list is on screen.
    use_hook(|| {
        document::eval("window.__tmVirt = true");
    });
    use_drop(|| {
        document::eval("window.__tmVirt = false");
    });
    let len = tracks.read().len();
    if len < 120 {
        return rsx! { TrackList { tracks } };
    }
    let viewport = 1200.0;
    let w = Window::compute((scroll() - offset).max(0.0), viewport, ROW_H, len, 10);
    rsx! {
        div { class: "rows",
            div { class: "vlist", style: "height:{w.total_height}px",
                for i in w.first..w.last {
                    TrackRow {
                        key: "{tracks.read()[i].id}-{i}",
                        track: tracks.read()[i].clone(),
                        list: tracks,
                        index: i,
                        style: format!("transform:translate3d(0,{}px,0)", i as f64 * ROW_H),
                    }
                }
            }
        }
    }
}

#[component]
pub fn Card(
    title: String,
    subtitle: String,
    artwork: Option<String>,
    hues: (u16, u16),
    round: Option<bool>,
    onclick: EventHandler<()>,
) -> Element {
    rsx! {
        button { class: if round.unwrap_or(false) { "card round press" } else { "card press" }, onclick: move |_| onclick.call(()),
            Art { artwork, hues }
            b { "{title}" }
            small { "{subtitle}" }
        }
    }
}

/// Horizontal shelf of song cards; tapping plays from that card.
#[component]
pub fn TrackShelf(tracks: ReadSignal<Vec<Track>>) -> Element {
    let app = use_app();
    let n = tracks.read().len().min(30);
    rsx! {
        div { class: "shelf",
            for i in 0..n {
                {
                    let t = tracks.read()[i].clone();
                    rsx! {
                        Card {
                            key: "{t.id}",
                            title: t.title.clone(),
                            subtitle: t.artist.clone(),
                            artwork: t.artwork.clone(),
                            hues: t.art_hues,
                            onclick: move |_| app.play(&tracks.read(), i),
                        }
                    }
                }
            }
        }
    }
}

/// Cover for a generated mix: a 2x2 collage of its songs' artwork, or the
/// mark on the mix's colour, with the mix name printed on it.
#[component]
pub fn MixCover(mix: Mix, class: Option<String>) -> Element {
    let app = use_app();
    let offline = !(app.online)();
    let urls: Vec<String> = mix
        .artwork
        .iter()
        .filter_map(|a| art_url(Some(a), offline))
        .collect();
    let class = class.unwrap_or_default();
    rsx! {
        div { class: "mixcover {class}", style: "--a:{mix.hues.0};--b:{mix.hues.1}",
            if urls.len() >= 4 {
                div { class: "collage", for u in urls.iter().take(4) { img { key: "{u}", src: "{u}", loading: "lazy", alt: "" } } }
            } else if let Some(u) = urls.first() {
                img { class: "solo", src: "{u}", loading: "lazy", alt: "" }
            } else {
                div { class: "art" }
            }
            span { class: "mixname", "{mix.title}" }
        }
    }
}

#[component]
pub fn MixShelf(mixes: Vec<Mix>) -> Element {
    let app = use_app();
    rsx! {
        div { class: "shelf",
            for m in mixes {
                {
                    let m2 = m.clone();
                    rsx! {
                        button { key: "{m.id}", class: "card mix press",
                            onclick: move |_| app.push(View::Mix(m2.title.clone(), m2.subtitle.clone(), m2.tracks.clone())),
                            MixCover { mix: m.clone() }
                            small { "{m.subtitle}" }
                        }
                    }
                }
            }
        }
    }
}

#[component]
pub fn ShelfSkeleton() -> Element {
    rsx! {
        div { class: "shelf",
            for i in 0..4 {
                div { key: "{i}", class: "skel-card", div { class: "skeleton" } i { class: "skeleton" } i { class: "skeleton", style: "width:45%" } }
            }
        }
    }
}

/// Section heading with an optional "Show all".
#[component]
pub fn Section(title: String, onmore: Option<EventHandler<()>>) -> Element {
    rsx! {
        div { class: "sec",
            h3 { "{title}" }
            if let Some(h) = onmore {
                button { onclick: move |_| h.call(()), "Show all" }
            }
        }
    }
}

#[component]
pub fn Switch(on: bool, label: String, onchange: EventHandler<bool>) -> Element {
    rsx! {
        button {
            class: if on { "sw on" } else { "sw" },
            role: "switch",
            aria_checked: "{on}",
            aria_label: "{label}",
            onclick: move |_| onchange.call(!on),
        }
    }
}

#[component]
pub fn Empty(icon: Icon, title: String, body: String, children: Element) -> Element {
    rsx! {
        div { class: "empty",
            Ico { icon }
            b { "{title}" }
            "{body}"
            div { style: "margin-top:16px;display:flex;gap:8px;justify-content:center;flex-wrap:wrap", {children} }
        }
    }
}

/// Is this track available to play right now?
pub fn playable_now(t: &Track) -> bool {
    core().playable(t).is_some()
}
