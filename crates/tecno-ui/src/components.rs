//! Shared building blocks: artwork, track rows, lists, cards, switches.

use dioxus::prelude::*;
use tecno_core::taste::Mix;
use tecno_core::{Source, Track};

use crate::icons::{Ico, Icon};
use crate::state::{Sheet, View, core, use_app};
use crate::virtual_list::Window;

/// Cover sizes in pixels: a decoded cover costs four bytes per pixel, so lists
/// ask for no more than they show.
pub const ROW: u32 = 144;
pub const CARD: u32 = 360;
pub const FULL: u32 = 0;

/// URL for artwork: local covers go through the `/art/` asset handler;
/// remote artwork only while online.
pub fn art_url(artwork: Option<&str>, offline: bool, size: u32) -> Option<String> {
    let a = artwork?;
    if a.starts_with("https://") {
        return (!offline).then(|| a.to_string());
    }
    Some(format!("/art/{size}/{}", tecno_core::net::enc(a)))
}

/// Artwork with the TecnoMusic mark underneath, so songs without a cover
/// (or while it loads) show the logo instead of a blank tile.
#[component]
pub fn Art(artwork: Option<String>, class: Option<String>, size: Option<u32>) -> Element {
    let app = use_app();
    let offline = !(app.online)();
    let url = art_url(artwork.as_deref(), offline, size.unwrap_or(ROW));
    // Remembers which cover failed, so the next song's cover gets its chance.
    let mut failed = use_signal(|| None::<String>);
    let class = class.unwrap_or_default();
    rsx! {
        div {
            class: "art {class}",
            if let Some(u) = url {
                if failed.read().as_ref() != Some(&u) {
                    img { key: "{u}", src: "{u}", loading: "lazy", decoding: "async", alt: "", onerror: move |_| failed.set(Some(u.clone())) }
                }
            }
        }
    }
}

/// A waveform as a CSS mask: the page draws it once and colours it by moving
/// a single layer behind it.
pub fn wave_mask(bars: &[f32], width: f32) -> String {
    let n = bars.len().max(1) as f32;
    let step = width / n;
    let w = step * 0.62;
    let mut d = String::with_capacity(bars.len() * 64);
    for (i, b) in bars.iter().enumerate() {
        let h = (b.clamp(0.0, 1.0) * 96.0).max(4.0);
        let x = i as f32 * step + (step - w) / 2.0;
        d.push_str(&format!(
            "%3Crect x='{x:.1}' y='{:.1}' width='{w:.1}' height='{h:.1}' rx='{:.1}'/%3E",
            50.0 - h / 2.0,
            w / 2.0
        ));
    }
    let url = format!(
        "url(\"data:image/svg+xml,%3Csvg xmlns='http://www.w3.org/2000/svg' viewBox='0 0 {width} 100' preserveAspectRatio='none'%3E{d}%3C/svg%3E\")"
    );
    format!("-webkit-mask-image:{url};mask-image:{url}")
}

/// Averages stored bars down to `n`, as 0..=1.
pub fn wave_bars(wave: &[u8], n: usize) -> Vec<f32> {
    if wave.is_empty() {
        return vec![0.0; n];
    }
    (0..n)
        .map(|i| {
            let a = i * wave.len() / n;
            let b = ((i + 1) * wave.len() / n).max(a + 1).min(wave.len());
            wave[a..b].iter().map(|v| *v as f32).sum::<f32>() / (b - a) as f32 / 255.0
        })
        .collect()
}

/// "12 songs", "1 song".
pub fn songs(n: usize) -> String {
    if n == 1 {
        "1 song".into()
    } else {
        format!("{n} songs")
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
            Art { artwork: track.artwork.clone() }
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
    // Songs in the library can be looked up.
    if t.source != Source::Online {
        return;
    }
    if let Ok(mut g) = SWIPE.lock() {
        let m = g.get_or_insert_with(Default::default);
        if m.len() > 300 {
            m.clear();
        }
        m.insert(t.id.clone(), t.clone());
    }
}

pub fn swipe_track(id: &str) -> Option<Track> {
    core()
        .lib
        .get(id)
        .or_else(|| SWIPE.lock().ok()?.as_ref()?.get(id).cloned())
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
/// The page reports how far the list has scrolled past the top of the screen.
/// `rail` adds an A-Z strip to jump by first letter: (letter, first row).
#[component]
pub fn VirtualTrackList(
    tracks: ReadSignal<Vec<Track>>,
    rail: Option<Vec<(char, usize)>>,
) -> Element {
    let scroll = use_context::<crate::ScrollTop>().0;
    // Scroll positions are only sent from the page while a virtual list is on screen.
    use_hook(|| {
        document::eval("window.__tmVirt = true");
    });
    use_drop(|| {
        document::eval("window.__tmVirt = false");
    });
    let len = tracks.read().len();
    if len < 60 {
        return rsx! { TrackList { tracks } };
    }
    let viewport = 1000.0;
    let w = Window::compute(scroll().max(0.0), viewport, ROW_H, len, 8);
    rsx! {
        if let Some(r) = rail.filter(|r| r.len() > 3) {
            div { class: "az", aria_hidden: "true",
                for (c, i) in r { i { key: "{c}", "data-i": "{i}", "{c}" } }
            }
        }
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
    round: Option<bool>,
    onclick: EventHandler<()>,
) -> Element {
    rsx! {
        button { class: if round.unwrap_or(false) { "card round press" } else { "card press" }, onclick: move |_| onclick.call(()),
            Art { artwork, size: CARD }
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
                            onclick: move |_| app.play(&tracks.read(), i),
                        }
                    }
                }
            }
        }
    }
}

/// Cover for a generated mix: one of its songs' covers under the brand's
/// red-to-black, with the mix name set large on it.
#[component]
pub fn MixCover(title: String, artwork: Option<String>, class: Option<String>) -> Element {
    let app = use_app();
    let url = art_url(artwork.as_deref(), !(app.online)(), CARD);
    let class = class.unwrap_or_default();
    // "Lo-Fi Mix" reads as two lines: the name, then what it is.
    let (name, kind) = match title.strip_suffix(" Mix") {
        Some(n) => (n.to_string(), "mix"),
        None => (title.clone(), ""),
    };
    rsx! {
        div { class: "mixcover {class}",
            if let Some(u) = url {
                img { src: "{u}", loading: "lazy", decoding: "async", alt: "" }
            }
            span { class: "mixname", "{name}" if !kind.is_empty() { br {} "{kind}" } }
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
                            MixCover { title: m.title.clone(), artwork: m.artwork.first().cloned() }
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn waves_shrink_to_the_bars_shown() {
        assert_eq!(wave_bars(&[], 3), [0.0, 0.0, 0.0]);
        assert_eq!(wave_bars(&[255, 255, 0, 0], 2), [1.0, 0.0]);
        assert_eq!(wave_bars(&[255], 2), [1.0, 1.0]);
        let m = wave_mask(&[0.0, 1.0], 20.0);
        assert_eq!(m.matches("%3Crect").count(), 4, "two bars, both properties");
        assert!(!m.contains('<') && !m.contains('#'));
    }
}
