use dioxus::prelude::*;
use tecno_core::providers::{self, GENRES};
use tecno_core::{Command, Track, background, ytmusic};

use crate::components::{Art, Empty, TrackList};
use crate::icons::{Ico, Icon};
use crate::screens::home::open_genre;
use crate::state::{Sheet, core, platform, use_app};

#[component]
pub fn Search() -> Element {
    let app = use_app();
    let mut query = use_signal(String::new);
    let mut local = use_signal(Vec::<Track>::new);
    let mut online = use_signal(Vec::<Track>::new);
    let mut stations = use_signal(Vec::<Track>::new);
    let mut yt = use_signal(Vec::<ytmusic::Song>::new);
    let mut loading = use_signal(|| false);
    let mut failed = use_signal(|| false);
    let mut seq = use_signal(|| 0u64);
    let mut recents = use_signal(|| core().lib.recent_searches(8));
    let is_online = (app.online)();

    let mut run = move |q: String| {
        let n = *seq.peek() + 1;
        seq.set(n);
        let q2 = q.trim().to_string();
        if q2.is_empty() {
            local.set(Vec::new());
            online.set(Vec::new());
            stations.set(Vec::new());
            yt.set(Vec::new());
            loading.set(false);
            return;
        }
        loading.set(q2.len() >= 2 && *app.online.peek());
        spawn(async move {
            // Let typing settle: the library first (instant), then online.
            tokio::time::sleep(std::time::Duration::from_millis(90)).await;
            if *seq.peek() != n {
                return;
            }
            let hits = core().lib.search(&q2, 40);
            let ranked = providers::rank(&q2, hits.clone());
            local.set(if ranked.is_empty() { hits } else { ranked });
            online.set(Vec::new());
            stations.set(Vec::new());
            yt.set(Vec::new());
            failed.set(false);
            if q2.len() < 2 || !*app.online.peek() {
                loading.set(false);
                return;
            }
            tokio::time::sleep(std::time::Duration::from_millis(260)).await;
            if *seq.peek() != n {
                return;
            }
            let keys = core().keys();
            let provs = core().active_providers();
            let qq = q2.clone();
            let qr = q2.clone();
            let res = background(move || {
                // Songs, live stations and YouTube Music are searched side by side.
                std::thread::scope(|sc| {
                    let radio = sc.spawn(|| providers::radio::search(&qr, 6).unwrap_or_default());
                    let videos = sc.spawn(|| ytmusic::search(&qr, 10).unwrap_or_default());
                    let songs = providers::search_all(&provs, &keys, &qq, 15);
                    (
                        songs,
                        radio.join().unwrap_or_default(),
                        videos.join().unwrap_or_default(),
                    )
                })
            })
            .await;
            if *seq.peek() != n {
                return;
            }
            let (res, found, videos) = match res {
                Some((songs, radio, videos)) => (Some(songs), radio, videos),
                None => (None, Vec::new(), Vec::new()),
            };
            stations.set(found);
            yt.set(videos);
            if let Some((list, errs)) = res {
                failed.set(list.is_empty() && !errs.is_empty());
                // Songs already in the library are shown there.
                let have: std::collections::HashSet<String> = local
                    .peek()
                    .iter()
                    .map(|t| providers::normalize(&format!("{} {}", t.artist, t.title)))
                    .collect();
                online.set(
                    list.into_iter()
                        .filter(|t| {
                            !have.contains(&providers::normalize(&format!(
                                "{} {}",
                                t.artist, t.title
                            )))
                        })
                        .collect(),
                );
            }
            loading.set(false);
            core().lib.remember_search(&q2);
            recents.set(core().lib.recent_searches(8));
        });
    };

    let q = query();
    // Top result: the best library match if it is a strong one, else the best online match.
    let top: Option<Track> = {
        let nq = providers::normalize(q.trim());
        let l = local.read().first().cloned();
        let o = online.read().first().cloned();
        match (l, o) {
            (Some(l), Some(o)) => {
                if providers::relevance(&nq, &o) > providers::relevance(&nq, &l) + 20.0 {
                    Some(o)
                } else {
                    Some(l)
                }
            }
            (l, o) => l.or(o),
        }
    };
    let songs = use_memo(move || online.read().clone());
    let in_lib = use_memo(move || local.read().clone());
    let live = use_memo(move || stations.read().clone());
    rsx! {
        div { class: "hdr", h2 { "Search" } }
        label { class: "search",
            Ico { icon: Icon::Search }
            input {
                id: "tm-q",
                r#type: "search",
                placeholder: "What do you want to listen to?",
                enterkeyhint: "search",
                autocomplete: "off",
                spellcheck: "false",
                oninput: move |e| {
                    let v = e.value();
                    query.set(v.clone());
                    run(v);
                },
            }
            if !q.is_empty() {
                button { class: "icon-btn press", aria_label: "Clear", onclick: move |_| { set_box(""); query.set(String::new()); run(String::new()); }, Ico { icon: Icon::Close } }
            }
        }
        if q.trim().is_empty() {
            if !recents.read().is_empty() {
                div { class: "sec", h3 { "Recent searches" }
                    button { onclick: move |_| { core().lib.clear_searches(); recents.set(Vec::new()); }, "Clear" }
                }
                div { class: "recent",
                    for r in recents.read().clone() {
                        button { key: "{r}", class: "chip press", onclick: move |_| { set_box(&r); query.set(r.clone()); run(r.clone()); }, "{r}" }
                    }
                }
            }
            if is_online {
                div { class: "sec", h3 { "Browse all" } }
                div { class: "moods",
                    button { key: "live-radio", class: "mood press", style: "--a:#e22134;--b:#7a0c1c", onclick: move |_| open_live_radio(app), "Live radio" }
                    for (g, a, b) in GENRES {
                        button { key: "{g}", class: "mood press", style: "--a:{a};--b:{b}", onclick: move |_| open_genre(app, g), "{g}" }
                    }
                }
            }
        } else {
            if let Some(t) = top {
                div { class: "sec", h3 { "Top result" } }
                TopResult { track: t }
            }
            if !in_lib.read().is_empty() {
                div { class: "sec", h3 { "In your library" } }
                TrackList { tracks: in_lib }
            }
            if is_online {
                if !songs.read().is_empty() {
                    div { class: "sec", h3 { "Songs" } }
                    TrackList { tracks: songs }
                }
                if !yt.read().is_empty() {
                    div { class: "sec", h3 { "YouTube Music" } }
                    div { class: "rows",
                        for (i, song) in yt.read().iter().cloned().enumerate() {
                            button { key: "{song.video_id}-{i}", class: "row",
                                onclick: move |_| play_youtube(app, &yt.peek(), i),
                                div { class: "meta",
                                    b { "{song.title}" }
                                    small { span { "{song.detail}" } }
                                }
                                Ico { icon: Icon::Play }
                            }
                        }
                    }
                }
                if !live.read().is_empty() {
                    div { class: "sec", h3 { "Live radio" } }
                    TrackList { tracks: live }
                }
                if songs.read().is_empty() && live.read().is_empty() && yt.read().is_empty() && loading() {
                    div { class: "rows", for i in 0..5 { div { key: "{i}", class: "row skel-row", div { class: "art skeleton" } div { class: "meta", i { class: "skeleton" } i { class: "skeleton", style: "width:40%" } } } } }
                }
            }
            if !loading() && local.read().is_empty() && online.read().is_empty() && stations.read().is_empty() && yt.read().is_empty() {
                Empty { icon: Icon::Search,
                    title: format!("No results for \u{201c}{}\u{201d}", q.trim()),
                    body: if failed() { "Online music couldn't be reached. Try again in a moment.".to_string() }
                        else if !is_online { "You're offline, so only your library was searched.".to_string() }
                        else { "Check the spelling, or try fewer words.".to_string() } }
            }
        }
        div { class: "foot-space" }
    }
}

/// Hands the results to the YouTube player, silencing the app's own playback.
fn play_youtube(app: crate::state::AppState, songs: &[ytmusic::Song], index: usize) {
    let videos: Vec<(String, String)> = songs
        .iter()
        .map(|s| (s.video_id.clone(), s.title.clone()))
        .collect();
    core().player.send(Command::Pause);
    if !platform().play_youtube(&videos, index) {
        app.toast("YouTube playback works in the Android app only");
    }
}

/// Opens the list of popular live stations.
fn open_live_radio(app: crate::state::AppState) {
    spawn(async move {
        if !*app.online.peek() {
            app.toast("No connection");
            return;
        }
        let list = background(|| providers::radio::popular(40).unwrap_or_default())
            .await
            .unwrap_or_default();
        if list.is_empty() {
            app.toast("Couldn't load live radio right now");
        } else {
            app.push(crate::state::View::Online("Live radio".to_string(), list));
        }
    });
}

/// The search box is uncontrolled (so fast typing never loses letters);
/// this sets its text when the app changes the query itself.
fn set_box(text: &str) {
    let js = format!(
        "const e=document.getElementById('tm-q'); if(e){{e.value={}; e.focus();}}",
        js_string(text)
    );
    document::eval(&js);
}

/// A JavaScript string literal for `s`.
fn js_string(s: &str) -> String {
    let mut out = String::from("\"");
    for c in s.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            c if (c as u32) < 0x20 || c == '<' => out.push_str(&format!("\\u{:04x}", c as u32)),
            c => out.push(c),
        }
    }
    out.push('"');
    out
}

#[component]
fn TopResult(track: Track) -> Element {
    let app = use_app();
    let t = track.clone();
    let t2 = track.clone();
    rsx! {
        div { class: "top-result glass-thin press", role: "button",
            onclick: move |_| app.play(std::slice::from_ref(&t), 0),
            Art { artwork: track.artwork.clone(), hues: track.art_hues }
            div { class: "meta",
                b { "{track.title}" }
                small { "Song · {track.artist}" }
            }
            button { class: "fab press", aria_label: "Play with radio",
                onclick: move |e| { e.stop_propagation(); app.start_radio(t2.clone()); },
                Ico { icon: Icon::Play }
            }
            button { class: "icon-btn press", aria_label: "More",
                onclick: { let t = track.clone(); move |e: MouseEvent| { e.stop_propagation(); let mut s = app.sheet; s.set(Some(Sheet::Track(t.clone()))); } },
                Ico { icon: Icon::More }
            }
        }
    }
}
