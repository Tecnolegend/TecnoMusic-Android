use dioxus::prelude::*;
use tecno_core::library::{Smart, Sort};
use tecno_core::{Source, Track, background};

use crate::components::{Art, Card, Empty, VirtualTrackList, songs};
use crate::icons::{Ico, Icon};
use crate::state::{Dialog, View, core, platform, use_app};

#[derive(Clone, Copy, PartialEq)]
enum Seg {
    Songs,
    Albums,
    Artists,
    Playlists,
    Folders,
}

/// Starts a library scan in the background and reports the result.
pub fn rescan(app: crate::state::AppState) {
    let mut scanning = app.scanning;
    if scanning.peek().is_some() {
        return;
    }
    scanning.set(Some(0));
    spawn(async move {
        let poll = spawn(async move {
            loop {
                tokio::time::sleep(std::time::Duration::from_millis(300)).await;
                let n = core()
                    .scan_progress
                    .load(std::sync::atomic::Ordering::Relaxed);
                scanning.set(Some(n));
            }
        });
        let r = background(|| core().scan()).await.unwrap_or_default();
        poll.cancel();
        scanning.set(None);
        app.refresh_library();
        if !app.settings.peek().onboarded {
            // The welcome screen is still up: don't talk over it.
            return;
        }
        app.toast(if r.added_or_updated > 0 {
            format!("Added {} songs", r.added_or_updated)
        } else {
            format!("{} songs", core().lib.count(None))
        });
    });
}

/// First row of each initial, for the A-Z strip.
fn initials(tracks: &[Track], sort: Sort) -> Vec<(char, usize)> {
    let mut out: Vec<(char, usize)> = Vec::new();
    for (i, t) in tracks.iter().enumerate() {
        let name = match sort {
            Sort::Title => &t.title,
            Sort::Artist => &t.artist,
            Sort::Album => &t.album,
            Sort::Recent => return Vec::new(),
        };
        let c = name
            .chars()
            .next()
            .filter(|c| c.is_alphabetic())
            .and_then(|c| c.to_uppercase().next())
            .unwrap_or('#');
        // Scripts beyond Latin share one stop each, so the strip stays short.
        if out.iter().all(|(o, _)| *o != c) && out.len() < 30 {
            out.push((c, i));
        }
    }
    out
}

#[component]
pub fn Library() -> Element {
    let app = use_app();
    let mut seg = use_signal(|| Seg::Songs);
    let mut sort = use_signal(|| Sort::Recent);
    let playlists = use_memo(move || {
        let _ = app.lib_version.read();
        core().lib.playlists()
    });
    let fav_count = app.favs.read().len();
    let dl_count = app.downloaded.read().len();
    let s = seg();
    let cycle_sort = move |_| {
        let next = match sort() {
            Sort::Recent => Sort::Title,
            Sort::Title => Sort::Artist,
            Sort::Artist => Sort::Album,
            Sort::Album => Sort::Recent,
        };
        sort.set(next);
    };
    rsx! {
        div { class: "pins",
            button { class: "pin press", onclick: move |_| app.push(View::Favourites),
                Ico { icon: Icon::HeartFill } div { b { "Liked songs" } small { "{songs(fav_count)}" } } }
            button { class: "pin press", onclick: move |_| app.push(View::Downloads),
                Ico { icon: Icon::Download } div { b { "Downloads" } small { "{songs(dl_count)}" } } }
        }
        div { class: "chips smart",
            for l in Smart::ALL {
                button { key: "{l.title()}", class: "chip press", onclick: move |_| app.push(View::Smart(l)), "{l.title()}" }
            }
        }
        div { class: "tabs", role: "tablist",
            for (label, v) in [("Songs", Seg::Songs), ("Playlists", Seg::Playlists), ("Albums", Seg::Albums), ("Artists", Seg::Artists), ("Folders", Seg::Folders)] {
                button { key: "{label}", role: "tab", aria_selected: "{s == v}", class: if s == v { "on" } else { "" }, onclick: move |_| seg.set(v), "{label}" }
            }
        }
        if let Some(n) = (app.scanning)() {
            div { class: "scanbar", span { class: "spin" } "Finding your music, {n} files so far" }
        }
        // Each tab loads its own data, and only while it is shown.
        match s {
            Seg::Songs => rsx! { Songs { sort, onsort: cycle_sort } },
            Seg::Albums => rsx! { Groups { albums: true } },
            Seg::Artists => rsx! { Groups { albums: false } },
            Seg::Playlists => rsx! {
                div { class: "rows",
                    button { class: "row", onclick: move |_| { let mut d = app.dialog; d.set(Some(Dialog::NewPlaylist(None))); },
                        div { class: "art plain", Ico { icon: Icon::Plus } }
                        div { class: "meta", b { "New playlist" } }
                    }
                    for p in playlists.read().iter().cloned() {
                        button { key: "{p.id}", class: "row", onclick: move |_| app.push(View::Playlist(p.id, p.name.clone())),
                            Art { artwork: None }
                            div { class: "meta", b { "{p.name}" } small { span { "{songs(p.count as usize)}" } } }
                        }
                    }
                }
            },
            Seg::Folders => rsx! { Folders {} },
        }
        div { class: "foot-space" }
    }
}

#[component]
fn Songs(sort: Signal<Sort>, onsort: EventHandler<MouseEvent>) -> Element {
    let app = use_app();
    let list = use_memo(move || {
        let _ = app.lib_version.read();
        core().lib.tracks(None, sort())
    });
    let rail = use_memo(move || initials(&list.read(), sort()));
    let label = match sort() {
        Sort::Recent => "Recently added",
        Sort::Title => "Title",
        Sort::Artist => "Artist",
        Sort::Album => "Album",
    };
    if list.read().is_empty() {
        return rsx! {
            Empty { icon: Icon::Folder, title: "No songs yet".to_string(),
                body: "Music in your Music and Download folders shows up here.".to_string(),
                if platform().name() == "android" && !platform().has_media_permission() {
                    button { class: "btn primary press", onclick: move |_| platform().request_media_permission(), "Allow access" }
                }
                button { class: "btn ghost press", onclick: move |_| rescan(app), "Scan now" }
            }
        };
    }
    rsx! {
        div { class: "listbar",
            button { class: "sortbtn press", aria_label: "Sort by", onclick: move |e| onsort.call(e), Ico { icon: Icon::Sort } "{label}" }
            span { "{songs(list.read().len())}" }
            button { class: "fab small press", aria_label: "Shuffle play", onclick: move |_| core().shuffle_play(&list.read()), Ico { icon: Icon::Shuffle } }
        }
        VirtualTrackList { tracks: list, rail: rail() }
    }
}

#[component]
fn Groups(albums: bool) -> Element {
    let app = use_app();
    let groups = use_memo(use_reactive!(|albums| {
        let _ = app.lib_version.read();
        if albums {
            core().lib.albums()
        } else {
            core().lib.artists()
        }
    }));
    if groups.read().is_empty() {
        let (title, body) = if albums {
            ("No albums", "Albums from your files show up here.")
        } else {
            ("No artists", "Artists from your files show up here.")
        };
        return rsx! { Empty { icon: Icon::Library, title: title.to_string(), body: body.to_string() } };
    }
    if albums {
        return rsx! {
            div { class: "cards-grid",
                for g in groups.read().iter().cloned() {
                    Card { key: "{g.name}", title: g.name.clone(), subtitle: g.subtitle.clone(), artwork: g.artwork.clone(),
                        onclick: move |_| app.push(View::Album(g.name.clone())) }
                }
            }
        };
    }
    rsx! {
        div { class: "rows",
            for g in groups.read().iter().cloned() {
                button { key: "{g.name}", class: "row", onclick: move |_| app.push(View::Artist(g.name.clone())),
                    Art { artwork: g.artwork.clone(), class: "round".to_string() }
                    div { class: "meta", b { "{g.name}" } small { span { "{songs(g.count as usize)}" } } }
                }
            }
        }
    }
}

/// Songs on this device by the folder they live in, biggest first.
#[component]
fn Folders() -> Element {
    let app = use_app();
    let folders = use_memo(move || {
        let _ = app.lib_version.read();
        let mut map: std::collections::BTreeMap<String, Vec<Track>> = Default::default();
        for t in core().lib.tracks(Some(Source::Local), Sort::Title) {
            let dir = std::path::Path::new(&t.location)
                .parent()
                .map(|p| p.to_string_lossy().into_owned())
                .unwrap_or_default();
            map.entry(dir).or_default().push(t);
        }
        let mut v: Vec<_> = map.into_iter().collect();
        v.sort_by_key(|(_, t)| std::cmp::Reverse(t.len()));
        v
    });
    if folders.read().is_empty() {
        return rsx! { Empty { icon: Icon::Folder, title: "No folders".to_string(), body: "Songs on this device are grouped by folder here.".to_string() } };
    }
    let rows: Vec<(String, String, usize)> = folders
        .read()
        .iter()
        .map(|(dir, t)| {
            let name = std::path::Path::new(dir)
                .file_name()
                .map(|n| n.to_string_lossy().into_owned())
                .unwrap_or_else(|| dir.clone());
            (dir.clone(), name, t.len())
        })
        .collect();
    rsx! {
        div { class: "rows",
            for (i, (dir, name, n)) in rows.into_iter().enumerate() {
                button { key: "{dir}", class: "row", onclick: { let name = name.clone(); move |_| app.push(View::Online(name.clone(), folders.read()[i].1.clone())) },
                    div { class: "art plain", Ico { icon: Icon::Folder } }
                    div { class: "meta", b { "{name}" } small { span { "{songs(n)} in {dir}" } } }
                }
            }
        }
    }
}

#[component]
pub fn Downloads() -> Element {
    let app = use_app();
    // Polls download progress while this screen is open.
    let mut tick = use_signal(|| 0u64);
    use_future(move || async move {
        let mut finished = 0;
        loop {
            tokio::time::sleep(std::time::Duration::from_millis(500)).await;
            let fin = core()
                .downloads
                .finished
                .load(std::sync::atomic::Ordering::Relaxed);
            if fin != finished {
                finished = fin;
                app.refresh_library();
            }
            if fin != finished || !core().downloads.jobs().is_empty() || *tick.peek() == 0 {
                *tick.write() += 1;
            }
        }
    });
    let jobs = {
        let _ = tick.read();
        core().downloads.jobs()
    };
    let mut seg = use_signal(|| 0u8);
    let saved = use_memo(move || {
        let _ = app.lib_version.read();
        core()
            .lib
            .tracks(Some(Source::Downloaded), Default::default())
    });
    let local = use_memo(move || {
        let _ = app.lib_version.read();
        core().lib.tracks(Some(Source::Local), Default::default())
    });
    let storage = use_resource(move || async move {
        let _ = app.lib_version.read();
        background(|| core().storage()).await.unwrap_or((0, 0, 0))
    });
    let (dl, lo, ca) = storage.read().unwrap_or((0, 0, 0));
    let total = (dl + lo + ca).max(1) as f64;
    let gb = |b: u64| {
        if b >= 1 << 30 {
            format!("{:.1} GB", b as f64 / (1u64 << 30) as f64)
        } else {
            format!("{:.0} MB", b as f64 / (1u64 << 20) as f64)
        }
    };
    let list = if seg() == 1 { local } else { saved };
    rsx! {
        div { class: "storage",
            b { "{gb(dl + lo)} of music on this phone" }
            div { class: "meter",
                i { style: "width:{dl as f64 / total * 100.0}%;background:var(--red-400)" }
                i { style: "width:{lo as f64 / total * 100.0}%;background:#8C8C96" }
                i { style: "width:{ca as f64 / total * 100.0}%;background:#4A4A52" }
            }
            div { class: "legend",
                span { style: "--c:var(--red-400)", "Downloads {gb(dl)}" }
                span { style: "--c:#8C8C96", "On this device {gb(lo)}" }
                span { style: "--c:#4A4A52", "Cache {gb(ca)}" }
            }
        }
        if !jobs.is_empty() {
            div { class: "sec", h3 { "Downloading" } button { onclick: move |_| core().downloads.dismiss_failed(), "Clear failed" } }
            div { class: "rows",
                for j in jobs {
                    div { key: "{j.track.id}", class: "row",
                        Art { artwork: j.track.artwork.clone() }
                        div { class: "meta",
                            b { "{j.track.title}" }
                            match &j.state {
                                tecno_core::downloads::JobState::Failed(e) => rsx! { small { span { style: "color:var(--red-400)", "Failed: {e}" } } },
                                tecno_core::downloads::JobState::Queued => rsx! { small { span { "Waiting…" } } },
                                _ => rsx! { div { class: "dlprog", style: "--p:{j.progress()}", i {} } },
                            }
                        }
                    }
                }
            }
        }
        div { class: "seg",
            button { class: if seg() == 0 { "chip on press" } else { "chip press" }, onclick: move |_| seg.set(0), "Downloads ({saved.read().len()})" }
            button { class: if seg() == 1 { "chip on press" } else { "chip press" }, onclick: move |_| seg.set(1), "On this device ({local.read().len()})" }
        }
        if list.read().is_empty() {
            if seg() == 0 {
                Empty { icon: Icon::Download, title: "No downloads yet".to_string(),
                    body: "Tap ⋯ on a song and choose Download, where the artist allows it.".to_string() }
            } else {
                Empty { icon: Icon::Phone, title: "No music files found".to_string(), body: "Copy music to your Music folder, then rescan.".to_string() }
            }
        } else {
            VirtualTrackList { tracks: list }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_rail_stops_at_the_first_song_of_each_initial() {
        let t: Vec<Track> = ["12 Bar", "abba", "Air", "Été", "zoo"]
            .iter()
            .map(|n| Track::new(*n, *n, ""))
            .collect();
        assert_eq!(
            initials(&t, Sort::Title),
            [('#', 0), ('A', 1), ('É', 3), ('Z', 4)]
        );
        assert!(initials(&t, Sort::Recent).is_empty());
    }
}
