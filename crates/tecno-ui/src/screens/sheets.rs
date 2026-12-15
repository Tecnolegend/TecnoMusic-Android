use dioxus::prelude::*;
use tecno_core::player::dsp::{EQ_BANDS, EQ_PRESETS};
use tecno_core::{Command, Source, Track, background};

use crate::components::{Art, Switch, source_label};
use crate::icons::{Ico, Icon};
use crate::state::{Dialog, Sheet, View, core, use_app};

#[component]
pub fn Sheets() -> Element {
    let app = use_app();
    let sheet = (app.sheet)();
    let dialog = (app.dialog)();
    rsx! {
        if sheet.is_some() {
            div { class: "scrim", onclick: move |_| { let mut s = app.sheet; s.set(None); } }
            match sheet.unwrap() {
                Sheet::Queue => rsx! { QueueSheet {} },
                Sheet::Lyrics => rsx! { LyricsSheet {} },
                Sheet::Track(t) => rsx! { TrackMenu { track: t } },
                Sheet::AddToPlaylist(t) => rsx! { AddToPlaylist { track: t } },
                Sheet::Equalizer => rsx! { EqSheet {} },
            }
        }
        if let Some(d) = dialog {
            div { class: "scrim", style: "z-index:69", onclick: move |_| { let mut x = app.dialog; x.set(None); } }
            NameDialog { dialog: d }
        }
    }
}

#[component]
fn QueueSheet() -> Element {
    let app = use_app();
    let queue = app.queue.read().clone();
    let cur = app.status.read().queue_pos;
    let mut dragging = use_signal(|| None::<usize>);
    rsx! {
        div { class: "sheet glass tall",
            div { class: "grab" }
            h5 { span { "Up next" } small { style: "color:var(--text-3);font-size:13px;font-weight:600", "{queue.len()} songs" } }
            div { class: "body rows",
                for (i, t) in queue.into_iter().enumerate() {
                    div {
                        key: "{t.id}-{i}",
                        class: if Some(i) == cur { "row qrow playing" } else { "row qrow" },
                        draggable: "true",
                        ondragstart: move |_| dragging.set(Some(i)),
                        ondragover: move |e| e.prevent_default(),
                        ondrop: move |_| { if let Some(from) = dragging() { core().player.send(Command::Move(from, i)); } dragging.set(None); },
                        onclick: move |_| core().player.send(Command::Jump(i)),
                        Art { artwork: t.artwork.clone(), hues: t.art_hues }
                        div { class: "meta", b { "{t.title}" } small { span { "{t.artist}" } } }
                        if Some(i) != cur {
                            button { class: "icon-btn press", aria_label: "Move up", onclick: move |e| { e.stop_propagation(); if i > 0 { core().player.send(Command::Move(i, i - 1)); } }, Ico { icon: Icon::Down } }
                            button { class: "icon-btn press", aria_label: "Remove", onclick: move |e| { e.stop_propagation(); core().player.send(Command::Remove(i)); }, Ico { icon: Icon::Close } }
                        } else {
                            span { class: "eq", i {} i {} i {} }
                        }
                    }
                }
            }
        }
    }
}

#[component]
fn LyricsSheet() -> Element {
    let app = use_app();
    let track = app.status.read().track.clone();
    let id = track.as_ref().map(|t| t.id.clone());
    let lines = use_resource(use_reactive!(|id| {
        let t = track.clone();
        async move {
            let _ = id;
            match t {
                Some(t) => background(move || core().lyrics(&t))
                    .await
                    .unwrap_or_default(),
                None => Vec::new(),
            }
        }
    }));
    let pos = app.status.read().position_ms;
    let lines = lines.read().clone().unwrap_or_default();
    let now = tecno_core::lyrics::current(&lines, pos);
    let synced = lines.first().map(|l| l.at_ms.is_some()).unwrap_or(false);
    use_effect(use_reactive!(|now| {
        if let Some(i) = now {
            document::eval(&format!(
                "document.getElementById('ly{i}')?.scrollIntoView({{behavior:'smooth',block:'center'}})"
            ));
        }
    }));
    rsx! {
        div { class: "sheet glass tall",
            div { class: "grab" }
            h5 { span { "Lyrics" } }
            div { class: if synced { "body lyrics" } else { "body lyrics plain" },
                if lines.is_empty() {
                    div { class: "empty", b { "No lyrics for this song" } "Add an .lrc file next to the song, or lyrics in its tags, and they'll appear here, synced when time-stamped." }
                }
                for (i, l) in lines.iter().enumerate() {
                    p { key: "{i}", id: "ly{i}", class: if Some(i) == now { "now" } else { "" },
                        onclick: { let at = l.at_ms; move |_| if let Some(ms) = at { core().player.send(Command::Seek(ms)); } },
                        "{l.text}" }
                }
            }
        }
    }
}

#[component]
fn TrackMenu(track: Track) -> Element {
    let app = use_app();
    let t = track.clone();
    let fav = app.favs.read().contains(&t.id);
    let offline = app.settings.read().offline;
    let downloaded = t.source == Source::Downloaded || app.downloaded.read().contains(&t.id);
    let can_download = t.source == Source::Online && t.download_allowed && !downloaded;
    let close = move || {
        let mut s = app.sheet;
        s.set(None);
    };
    let (a, b, c, d, e, f, g, h) = (
        t.clone(),
        t.clone(),
        t.clone(),
        t.clone(),
        t.clone(),
        t.clone(),
        t.clone(),
        t.clone(),
    );
    rsx! {
        div { class: "sheet glass",
            div { class: "grab" }
            div { class: "menu-head",
                Art { artwork: t.artwork.clone(), hues: t.art_hues }
                div { style: "min-width:0", b { "{t.title}" } small { "{t.artist} · {source_label(&t)}" } }
            }
            div { class: "body",
                button { class: "menu-item", onclick: move |_| { core().player.send(Command::PlayNext(core().playable(&a).unwrap_or(a.clone()))); close(); app.toast("Playing next"); },
                    Ico { icon: Icon::Next } "Play next" }
                button { class: "menu-item", onclick: move |_| { core().player.send(Command::Enqueue(core().playable(&b).unwrap_or(b.clone()))); close(); app.toast("Added to queue"); },
                    Ico { icon: Icon::Queue } "Add to queue" }
                button { class: "menu-item", onclick: move |_| { let on = core().toggle_favourite(&c); app.refresh_library(); close(); app.toast(if on { "Added to Favourites" } else { "Removed from Favourites" }); },
                    Ico { icon: if fav { Icon::HeartFill } else { Icon::Heart } } if fav { "Remove from Favourites" } else { "Add to Favourites" } }
                button { class: "menu-item", onclick: move |_| { let mut s = app.sheet; s.set(Some(Sheet::AddToPlaylist(d.clone()))); },
                    Ico { icon: Icon::Plus } "Add to playlist" }
                if can_download && !offline {
                    button { class: "menu-item", onclick: move |_| {
                            match core().download(&e) {
                                Ok(()) => app.toast("Downloading…"),
                                Err(err) => app.toast(err.to_string()),
                            }
                            close();
                        },
                        Ico { icon: Icon::Download } "Download" small { "{e.licence.clone().unwrap_or_default()}" } }
                }
                if t.source == Source::Online && !t.download_allowed {
                    div { class: "menu-item", style: "color:var(--text-3)", Ico { icon: Icon::Download } "Download not offered" small { "The artist hasn't allowed downloads" } }
                }
                if !t.album.is_empty() && t.source != Source::Online {
                    button { class: "menu-item", onclick: move |_| app.push(View::Album(f.album.clone())), Ico { icon: Icon::Library } "Go to album" }
                }
                if !t.artist.is_empty() && t.source != Source::Online {
                    button { class: "menu-item", onclick: move |_| app.push(View::Artist(g.artist.clone())), Ico { icon: Icon::Search } "Go to artist" }
                }
                if t.source == Source::Downloaded {
                    button { class: "menu-item danger", onclick: move |_| { core().delete_download(&h); app.refresh_library(); close(); app.toast("Download removed"); },
                        Ico { icon: Icon::Trash } "Remove download" }
                }
            }
        }
    }
}

#[component]
fn AddToPlaylist(track: Track) -> Element {
    let app = use_app();
    let lists = core().lib.playlists();
    let t2 = track.clone();
    rsx! {
        div { class: "sheet glass",
            div { class: "grab" }
            h5 { span { "Add to playlist" } }
            div { class: "body",
                button { class: "menu-item", onclick: move |_| { let mut d = app.dialog; d.set(Some(Dialog::NewPlaylist(Some(Box::new(t2.clone()))))); let mut s = app.sheet; s.set(None); },
                    Ico { icon: Icon::Plus } "New playlist" }
                for p in lists {
                    button { key: "{p.id}", class: "menu-item",
                        onclick: { let t = track.clone(); let name = p.name.clone(); move |_| {
                            core().lib.add_to_playlist(p.id, &t);
                            app.refresh_library();
                            let mut s = app.sheet; s.set(None);
                            app.toast(format!("Added to {name}"));
                        } },
                        Ico { icon: Icon::Queue } "{p.name}" small { "{p.count} songs" } }
                }
            }
        }
    }
}

#[component]
fn NameDialog(dialog: Dialog) -> Element {
    let app = use_app();
    let initial = match &dialog {
        Dialog::RenamePlaylist(_, n) => n.clone(),
        Dialog::NewPlaylist(_) => String::new(),
    };
    let mut name = use_signal(|| initial);
    let title = if matches!(dialog, Dialog::NewPlaylist(_)) {
        "New playlist"
    } else {
        "Rename playlist"
    };
    let d2 = dialog.clone();
    let save = use_callback(move |()| {
        let n = name.peek().trim().to_string();
        if n.is_empty() {
            return;
        }
        match &d2 {
            Dialog::NewPlaylist(t) => {
                let id = core().lib.create_playlist(&n);
                if let Some(t) = t {
                    core().lib.add_to_playlist(id, t);
                }
                app.toast(format!("Created {n}"));
            }
            Dialog::RenamePlaylist(id, _) => {
                core().lib.rename_playlist(*id, &n);
                let mut st = app.stack;
                if let Some(View::Playlist(_, old)) = st.write().last_mut() {
                    *old = n.clone();
                }
            }
        }
        app.refresh_library();
        let mut d = app.dialog;
        d.set(None);
    });
    rsx! {
        div { class: "dialog glass",
            h5 { "{title}" }
            input { value: "{name}", placeholder: "Playlist name", autofocus: true,
                oninput: move |e| name.set(e.value()),
                onkeydown: move |e| if e.key() == Key::Enter { save(()) } }
            div { class: "actions",
                button { class: "btn ghost press", onclick: move |_| { let mut d = app.dialog; d.set(None); }, "Cancel" }
                button { class: "btn primary press", onclick: move |_| save(()), "Save" }
            }
        }
    }
}

#[component]
fn EqSheet() -> Element {
    let app = use_app();
    let eq = app.settings.read().eq.clone();
    let preset = EQ_PRESETS
        .iter()
        .find(|(_, g)| *g == eq.gains)
        .map(|(n, _)| *n)
        .unwrap_or("Custom");
    rsx! {
        div { class: "sheet glass",
            div { class: "grab" }
            h5 { span { "Equalizer" } Switch { on: eq.enabled, label: "Equalizer", onchange: move |on| app.update_settings(|s| s.eq.enabled = on) } }
            div { class: "body",
                div { class: "chips", style: "padding:0 8px 12px",
                    for (n, g) in EQ_PRESETS {
                        button { key: "{n}", class: if preset == n { "chip on press" } else { "chip press" },
                            onclick: move |_| app.update_settings(|s| { s.eq.gains = g; s.eq.enabled = true; }), "{n}" }
                    }
                }
                div { class: "eq-bands",
                    for (i, f) in EQ_BANDS.iter().enumerate() {
                        div { key: "{i}", class: "eq-band",
                            input { r#type: "range", min: "-12", max: "12", step: "0.5", value: "{eq.gains[i]}", aria_label: "{f} Hz",
                                oninput: move |e| { let v: f32 = e.value().parse().unwrap_or(0.0); app.update_settings(|s| { s.eq.gains[i] = v; s.eq.enabled = true; }); } }
                            span { if *f >= 1000.0 { "{f / 1000.0}k" } else { "{f}" } }
                        }
                    }
                }
                div { class: "set",
                    div { b { "Preamp" } small { "{eq.preamp} dB · lower it if boosted bands distort" } }
                    input { r#type: "range", min: "-12", max: "0", step: "0.5", value: "{eq.preamp}",
                        oninput: move |e| { let v: f32 = e.value().parse().unwrap_or(0.0); app.update_settings(|s| s.eq.preamp = v); } }
                }
            }
        }
    }
}
