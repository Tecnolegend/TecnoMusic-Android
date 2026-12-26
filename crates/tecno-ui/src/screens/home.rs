//! Home: the flow wave (pick how calm or intense, then play), then a personal
//! feed ranked by the on-device taste engine.

use dioxus::prelude::*;
use tecno_core::taste::{LocalFeed, Profile, Shelf, artist_key};
use tecno_core::{Group, background};

use crate::components::{
    Art, Card, Empty, MixShelf, Section, ShelfSkeleton, TrackShelf, wave_mask,
};
use crate::icons::{Ico, Icon};
use crate::state::{AppState, BrowseKind, View, core, platform, use_app};

#[component]
pub fn Home() -> Element {
    let app = use_app();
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
    let more = use_resource(move || async move {
        let _ = app.lib_version.read();
        background(|| (top_artists(), core().lib.newest(20)))
            .await
            .unwrap_or_default()
    });
    let artists = more
        .read()
        .as_ref()
        .map(|m| m.0.clone())
        .unwrap_or_default();
    let recent_added = use_memo(move || {
        more.read()
            .as_ref()
            .map(|m| m.1.clone())
            .unwrap_or_default()
    });
    let f: LocalFeed = feed.read().clone().unwrap_or_default();
    let empty_lib = more.read().as_ref().is_some_and(|m| m.1.is_empty());
    let quick = use_memo(move || {
        feed.read()
            .as_ref()
            .map(|f| f.quick.clone())
            .unwrap_or_default()
    });
    rsx! {
        FlowWave {}
        div { class: "chips moods-row",
            for (name, ..) in tecno_core::providers::MOODS {
                button { key: "{name}", class: "chip press",
                    onclick: move |_| app.push(View::Browse(name.to_string(), BrowseKind::Mood)),
                    "{name}" }
            }
        }
        if empty_lib && platform().name() == "android" && !platform().has_media_permission() {
            div { class: "callout",
                div { b { "Add your music" } small { "Let TecnoMusic find the songs on this phone." } }
                button { class: "btn primary press", onclick: move |_| platform().request_media_permission(), "Allow" }
            }
        }
        if !f.quick.is_empty() {
            div { class: "quick",
                for (i, t) in f.quick.iter().cloned().enumerate() {
                    button { key: "{t.id}", class: "tile press", onclick: move |_| app.play(&quick.read(), i),
                        Art { artwork: t.artwork.clone() }
                        div { b { "{t.title}" } small { "{t.artist}" } }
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
        if !artists.is_empty() {
            Section { title: "Your top artists" }
            div { class: "shelf",
                for g in artists.iter().cloned() {
                    Card { key: "{g.name}", round: true, title: g.name.clone(), subtitle: "Artist".to_string(), artwork: g.artwork.clone(),
                        onclick: move |_| app.push(View::Artist(g.name.clone())) }
                }
            }
        }
        if recent_added.read().len() >= 3 {
            Section { title: "Recently added", onmore: move |_| { let mut t = app.tab; t.set(crate::state::Tab::Library); } }
            TrackShelf { tracks: recent_added }
        }
        if f.quick.is_empty() && f.mixes.is_empty() && !online {
            Empty {
                icon: Icon::Library,
                title: "No music yet".to_string(),
                body: "Add music to this phone, or connect to the internet to stream.".to_string(),
            }
        }
        div { class: "foot-space" }
    }
}

/// How a spot on the wave is described, and the mood that stands in for it
/// while the library has nothing measured.
fn feel(v: f64) -> (&'static str, &'static str) {
    match v {
        v if v < 0.2 => ("Calm", "Sleep"),
        v if v < 0.4 => ("Easy", "Chill"),
        v if v < 0.6 => ("Steady", "Focus"),
        v if v < 0.8 => ("Lively", "Party"),
        _ => ("Intense", "Workout"),
    }
}

/// A wave that swells from calm to intense. Touch it anywhere, press play, and
/// the music starts there.
#[component]
fn FlowWave() -> Element {
    let app = use_app();
    let mut at = use_signal(|| 0.5f64);
    let mut busy = use_signal(|| false);
    // Tempo along the wave, from the listener's own songs.
    let tempos = use_resource(move || async move {
        let _ = app.sound_version.read();
        background(|| {
            core()
                .sound_map()
                .into_iter()
                .map(|p| p.bpm)
                .collect::<Vec<f32>>()
        })
        .await
        .unwrap_or_default()
    });
    let mask = use_hook(|| {
        let n = 56;
        let bars: Vec<f32> = (0..n)
            .map(|i| {
                let x = i as f32 / (n - 1) as f32;
                // A fixed, uneven swell: small and slow on the left, tall and busy on the right.
                let slow = (i as f32 * 0.55).sin() * 0.5 + 0.5;
                let fast = (i as f32 * 2.3).sin() * 0.5 + 0.5;
                (0.07 + 0.16 * slow) * (1.0 - x) + (0.34 + 0.62 * (0.3 * slow + 0.7 * fast)) * x
            })
            .collect();
        wave_mask(&bars, 560.0)
    });
    let v = at();
    let (word, _) = feel(v);
    let about = {
        let t = tempos.read();
        let t = t.as_deref().unwrap_or_default();
        let mid = (v * t.len().saturating_sub(1) as f64).round() as usize;
        let near: Vec<f32> = t
            .iter()
            .skip(mid.saturating_sub(12))
            .take(25)
            .copied()
            .filter(|b| *b > 0.0)
            .collect();
        if near.len() < 5 {
            "Music that fits, one song after another".to_string()
        } else {
            let mean = near.iter().sum::<f32>() / near.len() as f32;
            format!("From your library, around {} BPM", mean.round())
        }
    };
    rsx! {
        section { class: "flow", style: "--p:{v}",
            h2 { "{word}" }
            p { "{about}" }
            div { class: "flowwave",
                div { class: "wavefill", style: "{mask}" }
                input { r#type: "range", min: "0", max: "100", value: "{(v * 100.0).round()}",
                    aria_label: "How intense the music should be", aria_valuetext: "{word}",
                    oninput: move |e| {
                        let new = e.value().parse::<f64>().unwrap_or(50.0) / 100.0;
                        if feel(new).0 != feel(*at.peek()).0 { platform().haptic(); }
                        at.set(new);
                    } }
            }
            div { class: "flowends",
                span { "Calm" }
                button { class: "playpill press", disabled: busy(),
                    onclick: move |_| async move {
                        busy.set(true);
                        start_flow(app, *at.peek()).await;
                        busy.set(false);
                    },
                    Ico { icon: Icon::Play } "Play" }
                span { "Intense" }
            }
        }
    }
}

async fn start_flow(app: AppState, v: f64) {
    platform().haptic();
    let n = background(move || core().flow(v as f32)).await.unwrap_or(0);
    // Nothing measured yet: a streamed mood of the same kind.
    if n == 0 {
        app.push(View::Browse(feel(v).1.to_string(), BrowseKind::Mood));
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
    let mut tracks = use_signal(|| shelf.tracks.clone());
    // The same shelf can come back with other songs.
    if *tracks.peek() != shelf.tracks {
        tracks.set(shelf.tracks.clone());
    }
    let title = shelf.title.clone();
    let all = shelf.tracks.clone();
    rsx! {
        Section { title: shelf.title.clone(), onmore: move |_| app.push(View::Online(title.clone(), all.clone())) }
        TrackShelf { tracks }
    }
}

/// Opens a genre: the screen appears at once and fills in as results arrive.
pub fn open_genre(app: AppState, g: &'static str) {
    app.push(View::Browse(g.to_string(), BrowseKind::Genre));
}
