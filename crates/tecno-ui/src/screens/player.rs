use dioxus::prelude::*;
use tecno_core::model::fmt_ms;
use tecno_core::queue::Repeat;
use tecno_core::{Command, PlayState};

use crate::components::{Art, art_url, source_label};
use crate::icons::{Ico, Icon};
use crate::state::{Sheet, core, platform, use_app};

fn send(cmd: Command) {
    core().player.send(cmd);
    platform().haptic();
}

#[component]
fn PlayPause(big: bool) -> Element {
    let app = use_app();
    let st = app.status.read();
    let playing = st.state == PlayState::Playing;
    let loading = st.state == PlayState::Loading;
    rsx! {
        button {
            class: if big { "play-btn press" } else { "icon-btn press" },
            aria_label: if playing { "Pause" } else { "Play" },
            onclick: move |e| { e.stop_propagation(); send(Command::Toggle); },
            if loading && big { div { class: "loading-ring" } }
            else { Ico { icon: if playing { Icon::Pause } else { Icon::Play } } }
        }
    }
}

#[component]
pub fn MiniPlayer() -> Element {
    let app = use_app();
    let st = app.status.read();
    let Some(t) = st.track.clone() else {
        return rsx! {};
    };
    let p = if st.duration_ms > 0 {
        st.position_ms as f64 / st.duration_ms as f64
    } else {
        0.0
    };
    let fav = app.favs.read().contains(&t.id);
    let t2 = t.clone();
    let mut down_x = use_signal(|| 0.0f64);
    rsx! {
        div { class: "mini glass press", role: "button", aria_label: "Open player",
            onclick: move |_| { let mut o = app.player_open; o.set(true); },
            onpointerdown: move |e| down_x.set(e.client_coordinates().x),
            onpointerup: move |e| {
                let dx = e.client_coordinates().x - down_x();
                if dx < -60.0 { send(Command::Next); } else if dx > 60.0 { send(Command::Previous); }
            },
            Art { artwork: t.artwork.clone(), hues: t.art_hues }
            div { class: "meta", b { "{t.title}" } small { "{t.artist}" } }
            button { class: if fav { "icon-btn press heart on" } else { "icon-btn press heart" }, aria_label: "Favourite",
                onclick: move |e| {
                    e.stop_propagation();
                    let on = core().toggle_favourite(&t2);
                    app.refresh_library();
                    app.toast(if on { "Added to Favourites" } else { "Removed from Favourites" });
                },
                Ico { icon: if fav { Icon::HeartFill } else { Icon::Heart } }
            }
            PlayPause { big: false }
            div { class: "prog", i { style: "--p:{p}" } }
        }
    }
}

#[component]
pub fn Island() -> Element {
    let app = use_app();
    let st = app.status.read();
    let mut open = app.island_open;
    let mut nudge = use_signal(|| "");
    let mut down_x = use_signal(|| 0.0f64);
    let Some(t) = st.track.clone() else {
        return rsx! {};
    };
    let playing = st.state == PlayState::Playing;
    let p = if st.duration_ms > 0 {
        st.position_ms as f64 / st.duration_ms as f64
    } else {
        0.0
    };
    let hidden = !app.settings.read().island || (app.player_open)();
    let cls = format!(
        "island{}{}{}",
        if open() { " open" } else { "" },
        if hidden { " hidden" } else { "" },
        nudge()
    );
    rsx! {
        div { class: "{cls}", role: "button", aria_label: "Now playing island",
            onpointerdown: move |e| down_x.set(e.client_coordinates().x),
            onpointerup: move |e| {
                let dx = e.client_coordinates().x - down_x();
                if dx.abs() > 50.0 {
                    nudge.set(if dx < 0.0 { " nudge-l" } else { " nudge-r" });
                    send(if dx < 0.0 { Command::Next } else { Command::Previous });
                    spawn(async move {
                        tokio::time::sleep(std::time::Duration::from_millis(340)).await;
                        nudge.set("");
                    });
                } else if !open() {
                    open.set(true);
                }
            },
            div { onclick: move |e| { if open() { e.stop_propagation(); open.set(false); let mut po = app.player_open; po.set(true); } },
                Art { artwork: t.artwork.clone(), hues: t.art_hues }
            }
            div { class: "ix",
                div { class: "r",
                    div { style: "min-width:0;flex:1", onclick: move |_| open.set(false),
                        div { class: "tt", "{t.title}" }
                        div { class: "ta", "{t.artist}" }
                    }
                    div { class: "ctl",
                        button { class: "icon-btn press", aria_label: "Previous", onclick: move |e| { e.stop_propagation(); send(Command::Previous); }, Ico { icon: Icon::Prev } }
                        PlayPause { big: false }
                        button { class: "icon-btn press", aria_label: "Next", onclick: move |e| { e.stop_propagation(); send(Command::Next); }, Ico { icon: Icon::Next } }
                    }
                }
                div { class: "bar", i { style: "--p:{p}" } }
            }
            span { class: if playing { "eq" } else { "eq paused" }, i {} i {} i {} }
        }
    }
}

#[component]
pub fn FullPlayer() -> Element {
    let app = use_app();
    let mut dragging = use_signal(|| None::<f64>);
    let st = app.status.read().clone();
    let Some(t) = st.track.clone() else {
        return rsx! { div { class: "player" } };
    };
    let offline = !(app.online)();
    let pos = dragging()
        .map(|f| (f * st.duration_ms as f64) as u64)
        .unwrap_or(st.position_ms);
    let p = if st.duration_ms > 0 {
        pos as f64 / st.duration_ms as f64
    } else {
        0.0
    };
    let fav = app.favs.read().contains(&t.id);
    let paused = st.state != PlayState::Playing;
    let wash_img = art_url(t.artwork.as_deref(), offline);
    let t_fav = t.clone();
    let t_menu = t.clone();
    let radio = core().radio_seed();
    let (from_kind, from_name) = match &radio {
        Some(seed) => ("Radio".to_string(), seed.title.clone()),
        None => (
            "Playing from".to_string(),
            if t.album.is_empty() {
                source_label(&t).to_string()
            } else {
                t.album.clone()
            },
        ),
    };
    let licence = t
        .licence
        .as_deref()
        .and_then(tecno_core::providers::licence_label)
        .unwrap_or_default();
    let fx_on = st.effects != Default::default();
    let sleep_on = app.sleep_left.read().is_some();
    let t_radio = t.clone();
    let duration = st.duration_ms;
    let live = t.is_live();
    rsx! {
        div { class: if paused { "player paused" } else { "player" }, style: "--a:{t.art_hues.0};--b:{t.art_hues.1}", aria_hidden: "{!(app.player_open)()}",
            if let Some(u) = wash_img {
                div { class: "wash img", style: "background-image:url('{u}')" }
            } else {
                div { class: "wash" }
            }
            div { class: "ptop",
                button { class: "icon-btn press", aria_label: "Close player", onclick: move |_| { let mut o = app.player_open; o.set(false); }, Ico { icon: Icon::Down } }
                div { small { "{from_kind}" } b { "{from_name}" } }
                button { class: "icon-btn press", aria_label: "More", onclick: move |_| { let mut s = app.sheet; s.set(Some(Sheet::Track(t_menu.clone()))); }, Ico { icon: Icon::More } }
            }
            Art { artwork: t.artwork.clone(), hues: t.art_hues, class: "big-art".to_string() }
            div { class: "ptitle",
                div { h4 { "{t.title}" } p { "{t.artist}" } }
                button { class: if fav { "icon-btn press heart on" } else { "icon-btn press heart" }, aria_label: "Favourite",
                    onclick: move |_| {
                        let on = core().toggle_favourite(&t_fav);
                        app.refresh_library();
                        app.toast(if on { "Added to Favourites" } else { "Removed from Favourites" });
                    },
                    Ico { icon: if fav { Icon::HeartFill } else { Icon::Heart } }
                }
            }
            if live {
                div { class: "live-badge", i {} "LIVE" }
            } else {
            div { class: "scrub", style: "--p:{p}",
                div { class: "track", i {} }
                div { class: "knob" }
                input { r#type: "range", min: "0", max: "1000", value: "{(p * 1000.0) as u32}", aria_label: "Seek",
                    oninput: move |e| dragging.set(Some(e.value().parse::<f64>().unwrap_or(0.0) / 1000.0)),
                    onchange: move |e| {
                        let f = e.value().parse::<f64>().unwrap_or(0.0) / 1000.0;
                        send(Command::Seek((f * duration as f64) as u64));
                        dragging.set(None);
                    },
                }
            }
            div { class: "times", span { "{fmt_ms(pos)}" } span { "-{fmt_ms(duration.saturating_sub(pos))}" } }
            }
            div { class: "ctrls",
                button { class: if st.shuffle { "icon-btn press small on" } else { "icon-btn press small" }, aria_label: "Shuffle",
                    onclick: move |_| { let on = !app.status.peek().shuffle; core().set_shuffle(on); app.toast(if on { "Shuffle on" } else { "Shuffle off" }); },
                    Ico { icon: Icon::Shuffle } }
                button { class: "icon-btn press", aria_label: "Previous", onclick: move |_| send(Command::Previous), Ico { icon: Icon::Prev } }
                PlayPause { big: true }
                button { class: "icon-btn press", aria_label: "Next", onclick: move |_| send(Command::Next), Ico { icon: Icon::Next } }
                button { class: if st.repeat != Repeat::Off { "icon-btn press small on" } else { "icon-btn press small" }, aria_label: "Repeat",
                    onclick: move |_| {
                        core().cycle_repeat();
                        let r = app.status.peek().repeat.cycle();
                        app.toast(match r { Repeat::Off => "Repeat off", Repeat::All => "Repeat all", Repeat::One => "Repeat this song" });
                    },
                    Ico { icon: if st.repeat == Repeat::One { Icon::RepeatOne } else { Icon::Repeat } } }
            }
            div { class: "pfoot",
                button { class: "icon-btn press", aria_label: "Lyrics", onclick: move |_| { let mut s = app.sheet; s.set(Some(Sheet::Lyrics)); }, Ico { icon: Icon::Lyrics } }
                button { class: if fx_on { "icon-btn press on" } else { "icon-btn press" }, aria_label: "Effects", onclick: move |_| { let mut s = app.sheet; s.set(Some(Sheet::Effects)); }, Ico { icon: Icon::Sparkle } }
                if !live {
                    button { class: if radio.is_some() { "icon-btn press on" } else { "icon-btn press" }, aria_label: "Start radio", onclick: move |_| app.start_radio(t_radio.clone()), Ico { icon: Icon::Radio } }
                }
                button { class: if sleep_on { "icon-btn press on" } else { "icon-btn press" }, aria_label: "Sleep timer", onclick: move |_| { let mut s = app.sheet; s.set(Some(Sheet::Sleep)); }, Ico { icon: Icon::Timer } }
                button { class: "icon-btn press", aria_label: "Queue", onclick: move |_| { let mut s = app.sheet; s.set(Some(Sheet::Queue)); }, Ico { icon: Icon::Queue } }
            }
            if !licence.is_empty() {
                div { class: "attr", "{t.artist} · {licence}" }
            }
        }
    }
}
