use dioxus::prelude::*;
use tecno_core::library::Sort;
use tecno_core::{Source, Track, background};

use crate::ScrollTop;
use crate::components::{Art, Card, Empty, VirtualTrackList};
use crate::icons::{Ico, Icon};
use crate::state::{Dialog, View, core, platform, use_app};

#[derive(Clone, Copy, PartialEq)]
enum Seg {
    Songs,
    Albums,
    Artists,
    Playlists,
    Downloaded,
    Device,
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
        app.toast(if r.added_or_updated > 0 {
            format!("Added {} songs", r.added_or_updated)
        } else {
            format!("{} songs", core().lib.count(None))
        });
    });
}

#[component]
pub fn Library() -> Element {
    let app = use_app();
    let mut seg = use_signal(|| Seg::Songs);
    let mut sort = use_signal(|| Sort::Recent);
    let scroll = use_context::<ScrollTop>().0;
    let songs = use_memo(move || {
        let _ = app.lib_version.read();
        match seg() {
            Seg::Downloaded => core().lib.tracks(Some(Source::Downloaded), sort()),
            Seg::Device => core().lib.tracks(Some(Source::Local), sort()),
            _ => core().lib.tracks(None, sort()),
        }
    });
    let albums = use_memo(move || {
        let _ = app.lib_version.read();
        core().lib.albums()
    });
    let artists = use_memo(move || {
        let _ = app.lib_version.read();
        core().lib.artists()
    });
    let playlists = use_memo(move || {
        let _ = app.lib_version.read();
        core().lib.playlists()
    });
    // Local songs grouped by the folder they live in, biggest first.
    let folders = use_memo(move || {
        let _ = app.lib_version.read();
        if seg() != Seg::Folders {
            return Vec::new();
        }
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
    let sort_label = match sort() {
        Sort::Recent => "Recently added",
        Sort::Title => "Title",
        Sort::Artist => "Artist",
        Sort::Album => "Album",
    };
    let is_list = matches!(s, Seg::Songs | Seg::Downloaded | Seg::Device);
    rsx! {
        div { class: "hdr",
            h2 { "Your Library" }
            button { class: "icon-btn press", aria_label: "New playlist", onclick: move |_| { let mut d = app.dialog; d.set(Some(Dialog::NewPlaylist(None))); }, Ico { icon: Icon::Plus } }
        }
        div { class: "seg",
            if s != Seg::Songs {
                button { class: "chip press x", aria_label: "Clear filter", onclick: move |_| seg.set(Seg::Songs), Ico { icon: Icon::Close } }
            }
            for (label, v) in [("Playlists", Seg::Playlists), ("Albums", Seg::Albums), ("Artists", Seg::Artists), ("Downloaded", Seg::Downloaded), ("On this device", Seg::Device), ("Folders", Seg::Folders)] {
                if s == Seg::Songs || s == v {
                    button { key: "{label}", class: if s == v { "chip on press" } else { "chip press" }, onclick: move |_| seg.set(if s == v { Seg::Songs } else { v }), "{label}" }
                }
            }
        }
        if let Some(n) = (app.scanning)() {
            div { class: "scanbar", span { class: "spin" } "Scanning your music · {n}" }
        }
        if s == Seg::Songs {
            div { class: "rows",
                button { class: "row pinned", onclick: move |_| app.push(View::Favourites),
                    div { class: "art liked-art", Ico { icon: Icon::HeartFill } }
                    div { class: "meta", b { "Liked Songs" } small { span { "Playlist · {fav_count} songs" } } }
                }
                button { class: "row pinned", onclick: move |_| app.push(View::Downloads),
                    div { class: "art dl-art", Ico { icon: Icon::Download } }
                    div { class: "meta", b { "Downloads" } small { span { "{dl_count} songs saved" } } }
                }
                for p in playlists.read().iter().cloned() {
                    button { key: "{p.id}", class: "row", onclick: move |_| app.push(View::Playlist(p.id, p.name.clone())),
                        Art { artwork: None, hues: Track::hues_for(&p.name) }
                        div { class: "meta", b { "{p.name}" } small { span { "Playlist · {p.count} songs" } } }
                    }
                }
            }
        }
        if is_list {
            if songs.read().is_empty() {
                if s == Seg::Downloaded {
                    Empty { icon: Icon::Download, title: "No downloads yet".to_string(),
                        body: "Songs you download play without a connection.".to_string() }
                } else {
                    Empty { icon: Icon::Folder, title: "No songs yet".to_string(),
                        body: "Music in your Music and Download folders shows up here.".to_string(),
                        if platform().name() == "android" && !platform().has_media_permission() {
                            button { class: "btn primary press", onclick: move |_| platform().request_media_permission(), "Allow access" }
                        }
                        button { class: "btn ghost press", onclick: move |_| rescan(app), "Scan now" }
                    }
                }
            } else {
                div { class: "listbar",
                    button { class: "sortbtn press", onclick: cycle_sort, Ico { icon: Icon::Sort } "{sort_label}" }
                    span { "{songs.read().len()} songs" }
                    button { class: "fab small press", aria_label: "Shuffle play", onclick: move |_| core().shuffle_play(&songs.read()), Ico { icon: Icon::Shuffle } }
                }
                VirtualTrackList { tracks: songs, scroll: scroll, offset: if s == Seg::Songs { 330.0 + 60.0 * playlists.read().len() as f64 } else { 190.0 } }
            }
        }
        match s {
            Seg::Albums => rsx! {
                div { class: "cards-grid",
                    for g in albums.read().iter().cloned() {
                        Card { key: "{g.name}", title: g.name.clone(), subtitle: g.subtitle.clone(), artwork: g.artwork.clone(), hues: g.art_hues,
                            onclick: move |_| app.push(View::Album(g.name.clone())) }
                    }
                }
                if albums.read().is_empty() { Empty { icon: Icon::Library, title: "No albums".to_string(), body: "Albums from your files show up here.".to_string() } }
            },
            Seg::Artists => rsx! {
                div { class: "rows",
                    for g in artists.read().iter().cloned() {
                        button { key: "{g.name}", class: "row", onclick: move |_| app.push(View::Artist(g.name.clone())),
                            Art { artwork: g.artwork.clone(), hues: g.art_hues, class: "round".to_string() }
                            div { class: "meta", b { "{g.name}" } small { span { "Artist · {g.count} songs" } } }
                        }
                    }
                }
                if artists.read().is_empty() { Empty { icon: Icon::Library, title: "No artists".to_string(), body: "Artists from your files show up here.".to_string() } }
            },
            Seg::Playlists => rsx! {
                div { class: "rows",
                    button { class: "row pinned", onclick: move |_| app.push(View::Favourites),
                        div { class: "art liked-art", Ico { icon: Icon::HeartFill } }
                        div { class: "meta", b { "Liked Songs" } small { span { "Playlist · {fav_count} songs" } } }
                    }
                    for p in playlists.read().iter().cloned() {
                        button { key: "{p.id}", class: "row", onclick: move |_| app.push(View::Playlist(p.id, p.name.clone())),
                            Art { artwork: None, hues: Track::hues_for(&p.name) }
                            div { class: "meta", b { "{p.name}" } small { span { "Playlist · {p.count} songs" } } }
                        }
                    }
                    button { class: "row", onclick: move |_| { let mut d = app.dialog; d.set(Some(Dialog::NewPlaylist(None))); },
                        div { class: "art add-art", Ico { icon: Icon::Plus } }
                        div { class: "meta", b { "New playlist" } }
                    }
                }
            },
            Seg::Folders => rsx! {
                div { class: "rows",
                    for (dir, tracks) in folders.read().iter().cloned() {
                        {
                            let name = std::path::Path::new(&dir)
                                .file_name()
                                .map(|n| n.to_string_lossy().into_owned())
                                .unwrap_or_else(|| dir.clone());
                            let n = tracks.len();
                            let title = name.clone();
                            rsx! {
                                button { key: "{dir}", class: "row", onclick: move |_| app.push(View::Online(title.clone(), tracks.clone())),
                                    div { class: "art folder-art", Ico { icon: Icon::Folder } }
                                    div { class: "meta", b { "{name}" } small { span { "{n} songs · {dir}" } } }
                                }
                            }
                        }
                    }
                }
                if folders.read().is_empty() { Empty { icon: Icon::Folder, title: "No folders".to_string(), body: "Songs on this device are grouped by folder here.".to_string() } }
            },
            _ => rsx! {},
        }
        div { class: "foot-space" }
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
    let scroll = use_context::<ScrollTop>().0;
    let list = if seg() == 1 { local } else { saved };
    rsx! {
        div { class: "storage glass-thin",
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
                        Art { artwork: j.track.artwork.clone(), hues: j.track.art_hues }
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
            button { class: if seg() == 0 { "chip on press" } else { "chip press" }, onclick: move |_| seg.set(0), "Downloads · {saved.read().len()}" }
            button { class: if seg() == 1 { "chip on press" } else { "chip press" }, onclick: move |_| seg.set(1), "On this device · {local.read().len()}" }
        }
        if list.read().is_empty() {
            if seg() == 0 {
                Empty { icon: Icon::Download, title: "No downloads yet".to_string(),
                    body: "Tap ⋯ on a song and choose Download, where the artist allows it.".to_string() }
            } else {
                Empty { icon: Icon::Phone, title: "No music files found".to_string(), body: "Copy music to your Music folder, then rescan.".to_string() }
            }
        } else {
            VirtualTrackList { tracks: list, scroll: scroll, offset: 260.0 }
        }
    }
}
