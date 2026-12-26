//! "Your listening": on-device stats (this week, this month, all time), and
//! the licences and credits page.

use dioxus::prelude::*;
use tecno_core::taste::Profile;
use tecno_core::{Track, background};

use crate::state::{View, core, use_app};

fn now() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0)
}

#[derive(Clone, PartialEq, Default)]
struct Stats {
    minutes: u32,
    plays: u32,
    songs: u32,
    artists: Vec<(String, u32)>,
    tags: Vec<String>,
    top: Vec<Track>,
    streak: u32,
    hours: Vec<u32>,
}

fn load(days: i64) -> Stats {
    let lib = &core().lib;
    let since = if days == 0 { 0 } else { now() - days * 86_400 };
    let (plays, songs, artists) = lib.listening_stats(since);
    let p = Profile::build(lib);
    Stats {
        minutes: lib.minutes_listened(since),
        plays,
        songs,
        artists,
        tags: p.top_tags(5).into_iter().map(|t| p.tag_name(&t)).collect(),
        top: lib.most_played(10),
        streak: lib.streak(),
        hours: lib.plays_by_hour(since).to_vec(),
    }
}

#[component]
pub fn StatsView() -> Element {
    let app = use_app();
    let mut range = use_signal(|| 7i64);
    let stats = use_resource(move || async move {
        let d = range();
        background(move || load(d)).await.unwrap_or_default()
    });
    let s = stats.read().clone().unwrap_or_default();
    let busiest = s.hours.iter().copied().max().unwrap_or(1).max(1);
    let peak = s.hours.iter().position(|n| *n == busiest).unwrap_or(24);
    let max = s.artists.first().map(|a| a.1).unwrap_or(1).max(1);
    let top = use_memo(move || {
        stats
            .read()
            .as_ref()
            .map(|s| s.top.clone())
            .unwrap_or_default()
    });
    rsx! {
        div { class: "seg",
            for (label, d) in [("7 days", 7i64), ("30 days", 30), ("All time", 0)] {
                button { key: "{label}", class: if range() == d { "chip on press" } else { "chip press" }, onclick: move |_| range.set(d), "{label}" }
            }
        }
        div { class: "stat-hero",
            b { "{s.minutes}" }
            p { if s.minutes == 1 { "minute of music" } else { "minutes of music" } }
            p { if s.plays == 1 { "1 play" } else { "{s.plays} plays" } " of {crate::components::songs(s.songs as usize)}"
                if s.streak > 1 { ", {s.streak} days in a row" } }
        }
        if s.plays > 0 {
            div { class: "sec", h3 { "When you listen" } }
            div { class: "hours", role: "img", aria_label: "Plays by hour of the day, most around {peak}:00",
                for (h, n) in s.hours.iter().copied().enumerate() {
                    i { key: "{h}", class: if h == peak { "peak" } else { "" }, style: "--h:{n as f64 / busiest as f64}" }
                }
            }
            div { class: "hourlabels", span { "Midnight" } span { "6:00" } span { "Noon" } span { "18:00" } span { "Midnight" } }
        }
        if !s.tags.is_empty() {
            div { class: "sec", h3 { "Your sound" } }
            div { class: "recent",
                for t in s.tags.iter() { span { key: "{t}", class: "chip on", "{t}" } }
            }
        }
        if !s.artists.is_empty() {
            div { class: "sec", h3 { "Top artists" } }
            div { class: "bars",
                for (i, (a, n)) in s.artists.iter().cloned().enumerate() {
                    button { key: "{a}", class: "bar-row press", onclick: move |_| app.push(View::Artist(a.clone())),
                        span { class: "rank", "{i + 1}" }
                        div { class: "bar-meta",
                            b { "{a}" }
                            div { class: "bar", i { style: "--p:{n as f64 / max as f64}" } }
                        }
                        small { "{n}" }
                    }
                }
            }
        }
        if !top.read().is_empty() {
            div { class: "sec", h3 { "Most played this month" } }
            crate::components::TrackList { tracks: top }
        }
        if s.plays == 0 {
            crate::components::Empty { icon: crate::icons::Icon::Chart, title: "Nothing yet".to_string(), body: "Play some music and your stats show up here.".to_string() }
        }
        div { class: "foot-space" }
    }
}

/// Open services and assets TecnoMusic uses, with their terms.
const CREDITS: [(&str, &str); 10] = [
    (
        "Jamendo",
        "Creative Commons music via the official Jamendo API. Each song keeps its own CC licence.",
    ),
    (
        "Audius",
        "Independent artists via the official Audius API. Streams and downloads as the artist allows.",
    ),
    (
        "Internet Archive",
        "Netlabel and public-domain recordings, under each item's licence.",
    ),
    (
        "MusicBrainz",
        "Open music metadata (CC0) for song names, albums and genres.",
    ),
    (
        "Cover Art Archive",
        "Album artwork, used under each image's terms.",
    ),
    ("LRCLIB", "Community lyrics database."),
    (
        "Radio Browser",
        "Community directory of live internet radio stations.",
    ),
    ("Archivo typeface", "SIL Open Font License 1.1."),
    ("Opus codec", "Opus decoding by libopus (BSD-3-Clause)."),
    (
        "Open-source software",
        "Rust, Dioxus, Symphonia, cpal, rubato, SQLite and others under MIT, Apache-2.0 and similar licences.",
    ),
];

#[component]
pub fn CreditsView() -> Element {
    rsx! {
        div { class: "settings",
            div { class: "group",
                for (name, body) in CREDITS {
                    div { key: "{name}", class: "set", div { b { "{name}" } small { "{body}" } } }
                }
            }
            div { class: "about", "Songs from open catalogues are credited to their artists in each song's info. TecnoMusic only downloads songs whose artists allow it." }
        }
    }
}
