use dioxus::prelude::*;
use tecno_core::providers::{self, GENRES};
use tecno_core::{Track, background};

use crate::components::{Empty, TrackList};
use crate::icons::{Ico, Icon};
use crate::screens::home::open_genre;
use crate::state::{core, use_app};

#[component]
pub fn Search() -> Element {
    let app = use_app();
    let mut query = use_signal(String::new);
    let mut local = use_signal(Vec::<Track>::new);
    let mut online = use_signal(Vec::<Track>::new);
    let mut loading = use_signal(|| false);
    let mut errors = use_signal(Vec::<String>::new);
    let mut seq = use_signal(|| 0u64);
    let mut recents = use_signal(|| core().lib.recent_searches(8));
    let offline = app.settings.read().offline;

    let mut run = move |q: String| {
        let n = *seq.peek() + 1;
        seq.set(n);
        let q2 = q.trim().to_string();
        // Local results are instant (FTS5).
        local.set(if q2.is_empty() {
            Vec::new()
        } else {
            core().lib.search(&q2, 40)
        });
        online.set(Vec::new());
        errors.set(Vec::new());
        if q2.len() < 2 || app.settings.peek().offline {
            loading.set(false);
            return;
        }
        loading.set(true);
        spawn(async move {
            // Debounce typing.
            tokio::time::sleep(std::time::Duration::from_millis(350)).await;
            if *seq.peek() != n {
                return;
            }
            let keys = core().keys();
            let provs = core().active_providers();
            let qq = q2.clone();
            let res = background(move || providers::search_all(&provs, &keys, &qq, 12)).await;
            if *seq.peek() != n {
                return;
            }
            if let Some((list, errs)) = res {
                online.set(list);
                errors.set(errs);
            }
            loading.set(false);
            core().lib.remember_search(&q2);
            recents.set(core().lib.recent_searches(8));
        });
    };

    let q = query();
    rsx! {
        div { class: "hdr", h2 { "Search" } }
        label { class: "search glass",
            Ico { icon: Icon::Search }
            input {
                r#type: "search",
                placeholder: if offline { "Search your music" } else { "Songs, artists, albums" },
                value: "{q}",
                autocomplete: "off",
                spellcheck: "false",
                oninput: move |e| {
                    let v = e.value();
                    query.set(v.clone());
                    run(v);
                },
            }
            if !q.is_empty() {
                button { class: "icon-btn press", aria_label: "Clear", onclick: move |_| { query.set(String::new()); run(String::new()); }, Ico { icon: Icon::Close } }
            }
        }
        if offline {
            div { class: "note glass", "Searching " b { "this device and your downloads" } " only while offline." }
        }
        if q.trim().is_empty() {
            if !recents.read().is_empty() {
                div { class: "sec", h3 { "Recent searches" }
                    button { onclick: move |_| { core().lib.clear_searches(); recents.set(Vec::new()); }, "Clear" }
                }
                div { class: "recent",
                    for r in recents.read().clone() {
                        button { key: "{r}", class: "chip press", onclick: move |_| { query.set(r.clone()); run(r.clone()); }, "{r}" }
                    }
                }
            }
            if !offline {
                div { class: "sec", h3 { "Browse genres" } }
                div { class: "moods",
                    for (g, a, b) in GENRES {
                        button { key: "{g}", class: "mood press", style: "--a:{a};--b:{b}", onclick: move |_| open_genre(app, g), "{g}" }
                    }
                }
            }
        } else {
            if !local.read().is_empty() {
                div { class: "sec", h3 { "In your library" } }
                TrackList { tracks: local }
            }
            if !offline {
                div { class: "sec", h3 { "Online" } if loading() { small { style: "color:var(--text-3)", "Searching…" } } }
                if !online.read().is_empty() {
                    TrackList { tracks: online }
                } else if !loading() {
                    div { class: "empty", style: "padding-top:8px", "No online results." }
                }
                for e in errors.read().iter() {
                    div { key: "{e}", class: "empty", style: "padding:4px 20px", small { "{e}" } }
                }
            }
            if local.read().is_empty() && (offline || (online.read().is_empty() && !loading())) {
                Empty { icon: Icon::Search, title: "No matches".to_string(), body: format!("Nothing matched \u{201c}{}\u{201d}.", q.trim()) }
            }
        }
    }
}
