use dioxus::prelude::*;
use tecno_core::model::fmt_ms;
use tecno_core::queue::Repeat;
use tecno_core::{Command, PlayState};

use crate::components::{Art, FULL, source_label, wave_bars, wave_mask};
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
    let loading = st.state == PlayState::Loading;
    // Tapping while a stream loads pauses it.
    let playing = loading || st.state == PlayState::Playing;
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
    let duration = st.duration_ms;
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
            Art { artwork: t.artwork.clone() }
            div { class: "meta", b { "{t.title}" } small { if t.is_live() { "On air now" } else { "{t.artist}" } } }
            button { class: if fav { "icon-btn press heart on" } else { "icon-btn press heart" }, aria_label: "Like",
                onclick: move |e| {
                    e.stop_propagation();
                    app.toggle_like(&t2);
                },
                Ico { icon: if fav { Icon::HeartFill } else { Icon::Heart } }
            }
            PlayPause { big: false }
            Progress { duration }
        }
    }
}

/// How much of the song has played, in 1/500 steps: about one phone pixel, so
/// a progress line is only repainted when it would look different.
fn use_share(duration: u64) -> f64 {
    let app = use_app();
    let steps = use_memo(use_reactive!(|duration| {
        ((app.position)() * 500)
            .checked_div(duration)
            .unwrap_or(0)
            .min(500)
    }));
    steps() as f64 / 500.0
}

/// The mini player's thin progress line: the only part that follows the clock.
#[component]
fn Progress(duration: u64) -> Element {
    let p = use_share(duration);
    rsx! { div { class: "prog", i { style: "--p:{p}" } } }
}

/// Waveform of the current song: measured, or drawn as a stream is heard.
fn use_wave(id: ReadSignal<Option<String>>, tick: Memo<u64>) -> Memo<String> {
    let app = use_app();
    use_memo(move || {
        let _ = app.sound_version.read();
        let Some(id) = id() else {
            return String::new();
        };
        let track = app.status.peek().track.clone().filter(|t| t.id == id);
        let Some(t) = track else {
            return String::new();
        };
        let wave = core().wave(&t);
        if t.is_remote() && core().lib.analysis(&id).is_none() {
            // Still being heard: look again every few seconds.
            let _ = tick.read();
        }
        wave_mask(&wave_bars(&wave, 72), 720.0)
    })
}

/// Seek bar, bookmarks and the repeated part. Reads the clock itself so the
/// rest of the player does not.
#[component]
fn Scrub(duration: u64, id: String) -> Element {
    let app = use_app();
    // A closed player doesn't follow the clock: it would repaint unseen.
    let clock = use_memo(move || {
        if (app.player_open)() {
            (app.position)()
        } else {
            *app.position.peek()
        }
    });
    // For waveforms still being drawn: every three seconds of playback.
    let tick = use_memo(move || clock() / 3000);
    let mut dragging = use_signal(|| None::<f64>);
    let mut cur = use_signal(|| Some(id.clone()));
    if cur.peek().as_deref() != Some(id.as_str()) {
        cur.set(Some(id.clone()));
    }
    let mask = use_wave(cur.into(), tick);
    let mut marks = use_signal(Vec::<u64>::new);
    use_effect(move || marks.set(cur().map(|i| core().lib.moments(&i)).unwrap_or_default()));
    let pos = match dragging() {
        Some(f) => (f * duration as f64) as u64,
        None => clock(),
    };
    let at = move |ms: u64| {
        if duration > 0 {
            (ms as f64 / duration as f64).min(1.0)
        } else {
            0.0
        }
    };
    let p = at(pos);
    let ab = app.status.read().ab;
    let from = app
        .loop_from
        .read()
        .as_ref()
        .filter(|(i, _)| *i == id)
        .map(|(_, ms)| *ms);
    let marked = marks.read().iter().any(|m| m.abs_diff(pos) < 1500);
    let (id2, id3) = (id.clone(), id.clone());
    rsx! {
        div { class: if dragging().is_some() { "scrub held" } else { "scrub" }, style: "--p:{p}",
            if let Some((a, b)) = ab {
                div { class: "part", style: "left:{at(a) * 100.0}%;width:{(at(b) - at(a)) * 100.0}%" }
            } else if let Some(a) = from {
                div { class: "part open", style: "left:{at(a) * 100.0}%" }
            }
            div { class: "wave", style: "{mask}", i {} }
            input { r#type: "range", min: "0", max: "1000", value: "{(p * 1000.0) as u32}", aria_label: "Seek", aria_valuetext: "{fmt_ms(pos)}",
                oninput: move |e| dragging.set(Some(e.value().parse::<f64>().unwrap_or(0.0) / 1000.0)),
                onchange: move |e| {
                    let f = e.value().parse::<f64>().unwrap_or(0.0) / 1000.0;
                    let ms = (f * duration as f64) as u64;
                    send(Command::Seek(ms));
                    // Show the new place at once instead of the old one until the engine answers.
                    let mut position = app.position;
                    position.set(ms);
                    dragging.set(None);
                },
            }
            for m in marks.read().iter().copied() {
                button { key: "{m}", class: "markdot", style: "left:{at(m) * 100.0}%", aria_label: "Go to {fmt_ms(m)}",
                    onclick: move |_| send(Command::Seek(m)) }
            }
        }
        div { class: "times",
            span { "{fmt_ms(pos)}" }
            div { class: "tools",
                button { class: if marked { "press on" } else { "press" }, aria_label: "Bookmark this moment",
                    onclick: move |_| {
                        let added = core().lib.toggle_moment(&id2, *app.position.peek());
                        marks.set(core().lib.moments(&id2));
                        platform().haptic();
                        app.toast(if added { "Moment saved" } else { "Moment removed" });
                    },
                    Ico { icon: if marked { Icon::MarkFill } else { Icon::Mark } } }
                button { class: if ab.is_some() || from.is_some() { "press on" } else { "press" }, aria_label: "Repeat a part",
                    onclick: move |_| {
                        let mut start = app.loop_from;
                        let now = *app.position.peek();
                        if ab.is_some() {
                            send(Command::Loop(None));
                            app.toast("Part no longer repeats");
                        } else if let Some(a) = from {
                            if now < a + 1000 {
                                app.toast("Pick an end at least a second later");
                                return;
                            }
                            send(Command::Loop(Some((a, now))));
                            start.set(None);
                            app.toast(format!("Repeating {} to {}", fmt_ms(a), fmt_ms(now)));
                        } else {
                            start.set(Some((id3.clone(), now)));
                            platform().haptic();
                            app.toast(format!("Starts at {}. Tap again where it should end", fmt_ms(now)));
                        }
                    },
                    Ico { icon: Icon::Loop } }
            }
            span { "-{fmt_ms(duration.saturating_sub(pos))}" }
        }
    }
}

#[component]
fn Tool(icon: Icon, label: String, on: Option<bool>, onclick: EventHandler<()>) -> Element {
    rsx! {
        button { class: if on.unwrap_or(false) { "press on" } else { "press" }, onclick: move |_| onclick.call(()),
            Ico { icon }
            span { "{label}" }
        }
    }
}

#[component]
pub fn FullPlayer() -> Element {
    let app = use_app();
    let st = app.status.read().clone();
    let Some(t) = st.track.clone() else {
        return rsx! { div { class: "player" } };
    };
    let fav = app.favs.read().contains(&t.id);
    let paused = st.state != PlayState::Playing;
    let t_fav = t.clone();
    let t_menu = t.clone();
    let radio = core().radio_seed();
    let from = match &radio {
        Some(seed) => format!("Radio from {}", seed.title),
        None if t.album.is_empty() => source_label(&t).to_string(),
        None => t.album.clone(),
    };
    let licence = t
        .licence
        .as_deref()
        .and_then(tecno_core::providers::licence_label)
        .unwrap_or_default();
    let fx_on = st.effects != Default::default();
    let sleep = (app.sleep_left)();
    let t_radio = t.clone();
    let duration = st.duration_ms;
    let live = t.is_live();
    let viz = app.settings.read().visualizer;
    let pclass = format!(
        "player{}{}",
        if paused { " paused" } else { "" },
        if viz { "" } else { " no-viz" }
    );
    rsx! {
        div { class: "{pclass}", aria_hidden: "{!(app.player_open)()}",
            div { class: "stage",
                Art { artwork: t.artwork.clone(), class: "big-art".to_string(), size: FULL }
                div { class: "shade" }
                canvas { id: "tm-viz", aria_hidden: "true" }
            }
            div { class: "ptop",
                button { class: "icon-btn press", aria_label: "Close player", onclick: move |_| { let mut o = app.player_open; o.set(false); }, Ico { icon: Icon::Down } }
                span { "{from}" }
                button { class: "icon-btn press", aria_label: "More", onclick: move |_| app.open_sheet(Sheet::Track(t_menu.clone())), Ico { icon: Icon::More } }
            }
            div { class: "ptitle",
                div { h4 { "{t.title}" } p { "{t.artist}" } }
                button { class: if fav { "icon-btn press heart on" } else { "icon-btn press heart" }, aria_label: "Like",
                    onclick: move |_| app.toggle_like(&t_fav),
                    Ico { icon: if fav { Icon::HeartFill } else { Icon::Heart } }
                }
            }
            if live {
                div { class: "live-badge", i {} "On air now" }
            } else {
                Scrub { duration, id: t.id.clone() }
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
                Tool { icon: Icon::Lyrics, label: "Lyrics", onclick: move |_| app.open_sheet(Sheet::Lyrics) }
                Tool { icon: Icon::Sparkle, label: "Effects", on: fx_on, onclick: move |_| app.open_sheet(Sheet::Effects) }
                if !live {
                    Tool { icon: Icon::Radio, label: "Radio", on: radio.is_some(), onclick: move |_| app.start_radio(t_radio.clone()) }
                }
                Tool { icon: Icon::Timer, on: sleep.is_some(), onclick: move |_| app.open_sheet(Sheet::Sleep),
                    label: match sleep { None => "Sleep".to_string(), Some(0) => "Song end".to_string(), Some(s) => format!("{} min", s / 60 + 1) } }
                Tool { icon: Icon::Queue, label: "Queue", onclick: move |_| app.open_sheet(Sheet::Queue) }
            }
            if !licence.is_empty() {
                div { class: "attr", "{t.artist}, {licence}" }
            }
        }
    }
}

/// Car mode: the song, a big progress bar and three huge buttons.
#[component]
pub fn CarMode() -> Element {
    let app = use_app();
    let st = app.status.read().clone();
    let Some(t) = st.track.clone() else {
        return rsx! {};
    };
    let playing = st.state == PlayState::Playing;
    let duration = st.duration_ms;
    rsx! {
        div { class: "car", role: "dialog", aria_label: "Car mode",
            button { class: "icon-btn press car-x", aria_label: "Close car mode", onclick: move |_| { let mut c = app.car; c.set(false); }, Ico { icon: Icon::Down } }
            div { class: "car-art", Art { artwork: t.artwork.clone(), size: FULL } }
            div { class: "car-title",
                b { "{t.title}" }
                small { if t.is_live() { "Live radio" } else { "{t.artist}" } }
            }
            CarBar { duration }
            div { class: "car-ctl",
                button { class: "press", aria_label: "Previous", onclick: move |_| send(Command::Previous), Ico { icon: Icon::Prev } }
                button { class: if playing { "press big on" } else { "press big" }, aria_label: "Play or pause", onclick: move |_| send(Command::Toggle),
                    Ico { icon: if playing { Icon::Pause } else { Icon::Play } } }
                button { class: "press", aria_label: "Next", onclick: move |_| send(Command::Next), Ico { icon: Icon::Next } }
            }
        }
    }
}

#[component]
fn CarBar(duration: u64) -> Element {
    let p = use_share(duration);
    rsx! { div { class: "car-bar", i { style: "--p:{p}" } } }
}
