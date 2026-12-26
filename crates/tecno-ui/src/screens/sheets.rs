use dioxus::prelude::*;
use tecno_core::player::dsp::{EFFECT_PRESETS, EQ_BANDS, EQ_PRESETS};
use tecno_core::{Command, Source, Track, background};

use crate::components::{Art, Switch, songs, source_label};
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
                Sheet::Edit(t) => rsx! { EditSheet { track: t } },
                Sheet::AddToPlaylist(t) => rsx! { AddToPlaylist { track: t } },
                Sheet::Equalizer => rsx! { EqSheet {} },
                Sheet::Info(t) => rsx! { InfoSheet { track: t } },
                Sheet::Sleep => rsx! { SleepSheet {} },
                Sheet::Effects => rsx! { EffectsSheet {} },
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
            h5 {
                span { "Up next" }
                if queue.len() > 3 {
                    button { class: "btn ghost small press", onclick: move |_| {
                        app.toast(if core().smooth_queue() { "Next songs now flow by tempo and energy" } else { "These songs haven't been measured yet" });
                    }, Ico { icon: Icon::Wave } "Smooth" }
                }
                if queue.len() > 1 {
                    button { class: "btn ghost small press", onclick: {
                        let q = queue.clone();
                        move |_| {
                            let n = core().lib.playlists().len() + 1;
                            let id = core().lib.create_playlist(&format!("Saved queue {n}"));
                            for t in q.iter() {
                                core().lib.add_to_playlist(id, t);
                            }
                            app.refresh_library();
                            app.toast(format!("Saved {} songs as a playlist", q.len()));
                        }
                    }, "Save" }
                }
            }
            div { class: "body rows",
                for (i, t) in queue.iter().cloned().enumerate() {
                    div {
                        key: "{t.id}-{i}",
                        class: if Some(i) == cur { "row qrow playing" } else { "row qrow" },
                        draggable: "true",
                        ondragstart: move |_| dragging.set(Some(i)),
                        ondragover: move |e| e.prevent_default(),
                        ondrop: move |_| { if let Some(from) = dragging() { core().player.send(Command::Move(from, i)); } dragging.set(None); },
                        onclick: move |_| core().player.send(Command::Jump(i)),
                        Art { artwork: t.artwork.clone() }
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
    // Reads the loaded lines itself: they arrive after the first render.
    let now = use_memo(move || {
        let ls = lines.read();
        ls.as_ref()
            .and_then(|l| tecno_core::lyrics::current(l, (app.position)()))
    })();
    let lines = lines.read().clone().unwrap_or_default();
    let singing = app.settings.read().effects.karaoke > 0.0;
    let synced = lines.first().map(|l| l.at_ms.is_some()).unwrap_or(false);
    use_effect(use_reactive!(|now| {
        if let Some(i) = now {
            document::eval(&format!(
                "document.getElementById('ly{i}')?.scrollIntoView({{behavior:'smooth',block:'center'}})"
            ));
        }
    }));
    rsx! {
        div { class: "sheet glass full",
            div { class: "grab" }
            h5 { span { "Lyrics" }
                button { class: if singing { "chip on press" } else { "chip press" }, aria_pressed: "{singing}",
                    onclick: move |_| {
                        app.update_settings(|s| s.effects.karaoke = if singing { 0.0 } else { 1.0 });
                        app.toast(if singing { "Vocals back" } else { "Vocals turned down. Sing!" });
                    },
                    Ico { icon: Icon::Mic } "Sing along" }
            }
            div { class: if synced { "body lyrics" } else { "body lyrics plain" },
                if lines.is_empty() {
                    div { class: "empty", b { "No lyrics yet" } "We couldn't find lyrics for this song." }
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
    let offline = !(app.online)();
    let downloaded = t.source == Source::Downloaded || app.downloaded.read().contains(&t.id);
    let can_download = t.is_remote() && t.download_allowed && !downloaded && !t.is_live();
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
    let (r, info, hide, edit) = (t.clone(), t.clone(), t.clone(), t.clone());
    let in_library = t.source != Source::Online;
    rsx! {
        div { class: "sheet glass",
            div { class: "grab" }
            div { class: "menu-head",
                Art { artwork: t.artwork.clone() }
                div { style: "min-width:0", b { "{t.title}" } small { "{t.artist}" } }
            }
            div { class: "body",
                button { class: "menu-item", onclick: move |_| { let mut c = app.car; c.set(true); let mut s = app.sheet; s.set(None); let mut p = app.player_open; p.set(false); },
                    Ico { icon: Icon::Car } "Car mode" }
                if !t.is_live() {
                    button { class: "menu-item", onclick: move |_| app.start_radio(r.clone()),
                        Ico { icon: Icon::Radio } "Start radio" }
                }
                button { class: "menu-item", onclick: move |_| { core().player.send(Command::PlayNext(core().playable(&a).unwrap_or(a.clone()))); close(); app.toast("Playing next"); },
                    Ico { icon: Icon::Next } "Play next" }
                button { class: "menu-item", onclick: move |_| { core().player.send(Command::Enqueue(core().playable(&b).unwrap_or(b.clone()))); close(); app.toast("Added to queue"); },
                    Ico { icon: Icon::Queue } "Add to queue" }
                button { class: "menu-item", onclick: move |_| { app.toggle_like(&c); close(); },
                    Ico { icon: if fav { Icon::HeartFill } else { Icon::Heart } } if fav { "Unlike" } else { "Like" } }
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
                if !t.album.is_empty() && in_library {
                    button { class: "menu-item", onclick: move |_| app.push(View::Album(f.album.clone())), Ico { icon: Icon::Library } "Go to album" }
                }
                if !t.artist.is_empty() && in_library {
                    button { class: "menu-item", onclick: move |_| app.push(View::Artist(g.artist.clone())), Ico { icon: Icon::Search } "Go to artist" }
                }
                button { class: "menu-item", onclick: move |_| { let mut s = app.sheet; s.set(Some(Sheet::Info(info.clone()))); },
                    Ico { icon: Icon::Info } "Song info" }
                if in_library {
                    button { class: "menu-item", onclick: move |_| app.open_sheet(Sheet::Edit(edit.clone())),
                        Ico { icon: Icon::Pen } "Edit names" }
                }
                if !in_library {
                    button { class: "menu-item", onclick: move |_| { core().hide(&hide); close(); app.toast("Got it: fewer songs like this"); },
                        Ico { icon: Icon::Ban } "Not interested" }
                }
                if t.source == Source::Downloaded {
                    button { class: "menu-item danger", onclick: move |_| { core().delete_download(&h); app.refresh_library(); close(); app.toast("Download removed"); },
                        Ico { icon: Icon::Trash } "Remove download" }
                }
            }
        }
    }
}

/// Corrects a song's title, artist and album in the library. The file itself
/// is left alone.
#[component]
fn EditSheet(track: Track) -> Element {
    let app = use_app();
    let mut title = use_signal(|| track.title.clone());
    let mut artist = use_signal(|| track.artist.clone());
    let mut album = use_signal(|| track.album.clone());
    let id = track.id.clone();
    let save = move |_| {
        let (t, a) = (title().trim().to_string(), artist().trim().to_string());
        if t.is_empty() || a.is_empty() {
            app.toast("A song needs a title and an artist");
            return;
        }
        core().lib.edit_track(&id, &t, &a, album().trim());
        app.refresh_library();
        app.close_sheet();
        app.toast("Names saved");
    };
    rsx! {
        div { class: "sheet glass",
            div { class: "grab" }
            h5 { span { "Edit names" } }
            div { class: "body form",
                label { "Title" input { value: "{title}", oninput: move |e| title.set(e.value()) } }
                label { "Artist" input { value: "{artist}", oninput: move |e| artist.set(e.value()) } }
                label { "Album" input { value: "{album}", oninput: move |e| album.set(e.value()) } }
                button { class: "btn primary press", onclick: save, "Save names" }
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
                        Ico { icon: Icon::Queue } "{p.name}" small { "{songs(p.count as usize)}" } }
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
                    div { b { "Preamp" } small { "{eq.preamp} dB. Lower it if boosted bands distort" } }
                    input { r#type: "range", min: "-12", max: "0", step: "0.5", value: "{eq.preamp}",
                        oninput: move |e| { let v: f32 = e.value().parse().unwrap_or(0.0); app.update_settings(|s| s.eq.preamp = v); } }
                }
            }
        }
    }
}

#[component]
fn InfoSheet(track: Track) -> Element {
    let t = track;
    let tags = tecno_core::taste::tags(&t);
    let licence = t
        .licence
        .as_deref()
        .and_then(tecno_core::providers::licence_label);
    let catalogue = t.provider.map(|p| p.label());
    let sound = core().lib.analysis(&t.id);
    rsx! {
        div { class: "sheet glass",
            div { class: "grab" }
            div { class: "menu-head",
                Art { artwork: t.artwork.clone() }
                div { style: "min-width:0", b { "{t.title}" } small { "{t.artist}" } }
            }
            div { class: "body info",
                if !t.album.is_empty() { div { class: "kv", span { "Album" } b { "{t.album}" } } }
                if t.duration_ms > 0 { div { class: "kv", span { "Length" } b { "{t.duration_label()}" } } }
                if let Some(y) = t.year { div { class: "kv", span { "Year" } b { "{y}" } } }
                if let Some(a) = &sound {
                    if a.bpm > 0.0 { div { class: "kv", span { "Tempo" } b { "{a.bpm.round()} BPM" } } }
                    div { class: "kv", span { "Energy" } b { "{(a.energy * 100.0).round()}%" } }
                }
                if !tags.is_empty() { div { class: "kv", span { "Style" } b { "{tags.iter().take(4).cloned().collect::<Vec<_>>().join(\", \")}" } } }
                div { class: "kv", span { "Source" } b { "{source_label(&t)}" } }
                if let Some(l) = licence { div { class: "kv", span { "Licence" } b { "{l}" } } }
                if let Some(c) = catalogue { div { class: "kv", span { "Catalogue" } b { "{c}" } } }
                if t.source == Source::Local { div { class: "kv path", span { "File" } b { "{t.location}" } } }
            }
        }
    }
}

#[component]
fn SleepSheet() -> Element {
    let app = use_app();
    let left = (app.sleep_left)();
    let set = move |m: Option<u32>| {
        core().set_sleep_timer(m);
        let mut l = app.sleep_left;
        l.set(core().sleep_timer());
        let mut s = app.sheet;
        s.set(None);
        app.toast(match m {
            None => "Sleep timer off".to_string(),
            Some(0) => "Stopping after this song".to_string(),
            Some(m) => format!("Stopping in {m} minutes"),
        });
    };
    rsx! {
        div { class: "sheet glass",
            div { class: "grab" }
            h5 { span { "Sleep timer" }
                if let Some(s) = left { small { class: "pill", if s == 0 { "End of song" } else { "{s / 60 + 1} min left" } } }
            }
            div { class: "body",
                for m in [5u32, 15, 30, 45, 60, 90] {
                    button { key: "{m}", class: "menu-item", onclick: move |_| set(Some(m)), Ico { icon: Icon::Timer } "{m} minutes" }
                }
                button { class: "menu-item", onclick: move |_| set(Some(0)), Ico { icon: Icon::Check } "End of this song" }
                if left.is_some() {
                    button { class: "menu-item danger", onclick: move |_| set(None), Ico { icon: Icon::Close } "Turn off" }
                }
            }
        }
    }
}

#[component]
fn EffectsSheet() -> Element {
    let app = use_app();
    let fx = app.settings.read().effects;
    rsx! {
        div { class: "sheet glass",
            div { class: "grab" }
            h5 { span { "Sound effects" } }
            div { class: "body",
                div { class: "fx-grid",
                    for (name, preset) in EFFECT_PRESETS {
                        button { key: "{name}", class: if fx == preset { "fx on press" } else { "fx press" },
                            onclick: move |_| app.update_settings(|s| s.effects = preset),
                            b { "{name}" }
                            small { {fx_label(preset)} }
                        }
                    }
                }
                div { class: "set",
                    div { b { "Speed" } small { "{(fx.speed * 100.0).round()}%" } }
                    input { r#type: "range", min: "70", max: "135", step: "1", value: "{(fx.speed * 100.0).round()}", aria_label: "Speed",
                        onchange: move |e| { let v: f32 = e.value().parse().unwrap_or(100.0); app.update_settings(|s| s.effects.speed = v / 100.0); } }
                }
                div { class: "set",
                    div { b { "Reverb" } small { "{(fx.reverb * 100.0).round()}%" } }
                    input { r#type: "range", min: "0", max: "70", step: "1", value: "{(fx.reverb * 100.0).round()}", aria_label: "Reverb",
                        oninput: move |e| { let v: f32 = e.value().parse().unwrap_or(0.0); app.update_settings(|s| s.effects.reverb = v / 100.0); } }
                }
                div { class: "set",
                    div { b { "8D audio" } small { "{(fx.spatial * 100.0).round()}%" } }
                    input { r#type: "range", min: "0", max: "100", step: "1", value: "{(fx.spatial * 100.0).round()}", aria_label: "8D audio",
                        oninput: move |e| { let v: f32 = e.value().parse().unwrap_or(0.0); app.update_settings(|s| s.effects.spatial = v / 100.0); } }
                }
                div { class: "set",
                    div { b { "Bass boost" } small { "{(fx.bass * 100.0).round()}%" } }
                    input { r#type: "range", min: "0", max: "100", step: "1", value: "{(fx.bass * 100.0).round()}", aria_label: "Bass boost",
                        oninput: move |e| { let v: f32 = e.value().parse().unwrap_or(0.0); app.update_settings(|s| s.effects.bass = v / 100.0); } }
                }
                div { class: "set",
                    div { b { "Sing along" } small { "Vocals turned down {(fx.karaoke * 100.0).round()}%" } }
                    input { r#type: "range", min: "0", max: "100", step: "1", value: "{(fx.karaoke * 100.0).round()}", aria_label: "Sing along",
                        oninput: move |e| { let v: f32 = e.value().parse().unwrap_or(0.0); app.update_settings(|s| s.effects.karaoke = v / 100.0); } }
                }
                button { class: "set", onclick: move |_| app.open_sheet(Sheet::Equalizer),
                    div { b { "Equalizer" } small { if app.settings.read().eq.enabled { "On" } else { "Off" } } }
                    Ico { icon: Icon::Eq }
                }
            }
        }
    }
}

fn fx_label(fx: tecno_core::player::dsp::Effects) -> String {
    let speed = (fx.speed * 100.0).round();
    let mut parts = Vec::new();
    if speed != 100.0 {
        parts.push(format!("{speed}% speed"));
    }
    if fx.reverb > 0.0 {
        parts.push("reverb".to_string());
    }
    if fx.spatial > 0.0 {
        parts.push("circling".to_string());
    }
    if fx.bass > 0.0 {
        parts.push("bass".to_string());
    }
    if fx.karaoke > 0.0 {
        parts.push("vocals down".to_string());
    }
    if parts.is_empty() {
        "As recorded".into()
    } else {
        parts.join(", ")
    }
}
