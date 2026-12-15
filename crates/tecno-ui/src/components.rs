//! Shared building blocks: artwork, track rows, lists, cards, switches.

use dioxus::prelude::*;
use tecno_core::{Source, Track};

use crate::icons::{Ico, Icon};
use crate::state::{Sheet, core, use_app};
use crate::virtual_list::Window;

/// URL for artwork: local thumbnails go through the `/art/` asset handler;
/// remote artwork is used only while online (Offline makes zero requests).
pub fn art_url(artwork: Option<&str>, offline: bool) -> Option<String> {
    let a = artwork?;
    if a.starts_with("https://") {
        return (!offline).then(|| a.to_string());
    }
    Some(format!("/art/{}", tecno_core::net::enc(a)))
}

#[component]
pub fn Art(artwork: Option<String>, hues: (u16, u16), class: Option<String>) -> Element {
    let app = use_app();
    let offline = app.settings.read().offline;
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

pub fn source_label(t: &Track) -> String {
    match (t.source, t.provider) {
        (Source::Local, _) => "On this device".into(),
        (Source::Downloaded, Some(p)) => format!("Downloaded · {}", p.label()),
        (Source::Downloaded, None) => "Downloaded".into(),
        (Source::Online, Some(p)) => p.label().into(),
        (Source::Online, None) => "Online".into(),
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
    let paused = app.status.read().state != tecno_core::PlayState::Playing;
    let t2 = track.clone();
    rsx! {
        div {
            class: if playing { "row playing" } else { "row" },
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
                    if let Some(l) = &track.licence {
                        if track.source != Source::Local { span { class: "lic", "{l}" } }
                    }
                    span { "{track.artist}" }
                }
            }
            span { class: "side", "{track.duration_label()}" }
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

const ROW_H: f64 = 64.0;

/// Virtualised list for big libraries: only visible rows exist in the DOM.
/// `scroll` is the enclosing screen's scrollTop; `offset` the list's top within it.
#[component]
pub fn VirtualTrackList(
    tracks: ReadSignal<Vec<Track>>,
    scroll: ReadSignal<f64>,
    offset: f64,
) -> Element {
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
    badge: Option<String>,
    round: Option<bool>,
    onclick: EventHandler<()>,
) -> Element {
    rsx! {
        button { class: if round.unwrap_or(false) { "card round press" } else { "card press" }, onclick: move |_| onclick.call(()),
            div { style: "position:relative",
                Art { artwork, hues }
                if let Some(b) = badge { span { class: "badge", "{b}" } }
            }
            b { "{title}" }
            small { "{subtitle}" }
        }
    }
}

/// Horizontal shelf of track cards; tapping plays from that card.
#[component]
pub fn TrackShelf(tracks: ReadSignal<Vec<Track>>) -> Element {
    let app = use_app();
    let n = tracks.read().len().min(30);
    rsx! {
        div { class: "shelf",
            for i in 0..n {
                {
                    let t = tracks.read()[i].clone();
                    let badge = match t.source {
                        Source::Online => t.licence.clone().or(t.provider.map(|p| p.label().to_string())),
                        Source::Downloaded => Some("Saved".to_string()),
                        Source::Local => None,
                    };
                    rsx! {
                        Card {
                            key: "{t.id}",
                            title: t.title.clone(),
                            subtitle: t.artist.clone(),
                            artwork: t.artwork.clone(),
                            hues: t.art_hues,
                            badge,
                            onclick: move |_| app.play(&tracks.read(), i),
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
