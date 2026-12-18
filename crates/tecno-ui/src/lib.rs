//! TecnoMusic shared UI (Dioxus 0.7), "Crimson Glass" design system.
//!
//! The shell (Android app, Windows app) opens a [`tecno_core::Core`], calls
//! [`init`], then launches [`App`].

pub mod components;
pub mod icons;
pub mod screens;
pub mod state;
pub mod virtual_list;

use std::time::Duration;

use dioxus::prelude::*;
use tecno_core::PlayState;

use icons::{Ico, Icon};
use screens::detail::{BrowseView, Detail, view_title};
use screens::home::Home;
use screens::library::{Downloads, Library, rescan};
use screens::player::{CarMode, FullPlayer, MiniPlayer};
use screens::search::Search;
use screens::settings::Settings;
use screens::sheets::Sheets;
use screens::stats::{CreditsView, StatsView};
pub use state::{AppState, Platform, init};
use state::{Tab, View, core, platform};

/// theme.css, app.css, fonts and the logo, served with their file names intact
/// so the relative font URLs inside theme.css resolve.
pub const ASSETS: Asset = asset!("/assets", AssetOptions::folder());

/// Injected into the page head before anything renders: a black screen with
/// the pulsing mark, so the first frames are never unstyled. [`App`] fades it
/// out once the stylesheet and fonts are ready.
pub fn splash_head() -> String {
    let mark = include_str!("../assets/mark.svg").replace('\n', "");
    let mark_js = mark.replace('\\', "\\\\").replace('`', "\\`");
    format!(
        "<style>html,body{{margin:0;background:#050506}}\
#tm-splash{{position:fixed;inset:0;z-index:2147483647;background:radial-gradient(70% 45% at 50% 38%,#2a0509,#050506 70%);display:grid;place-items:center;transition:opacity .45s ease}}\
#tm-splash.out{{opacity:0;pointer-events:none}}\
#tm-splash svg{{width:128px;height:128px;animation:tmpulse 1.7s ease-in-out infinite}}\
@keyframes tmpulse{{0%,100%{{transform:scale(.96);opacity:.85}}50%{{transform:scale(1.05);opacity:1;filter:drop-shadow(0 0 26px rgba(242,1,31,.55))}}}}</style>\
<script>(function(){{var d=document.createElement('div');d.id='tm-splash';d.innerHTML=`{mark_js}`;document.documentElement.appendChild(d);}})();</script>"
    )
}

/// Waits for the stylesheet (app.css sets `--tm-ready`) and fonts, then fades the splash out.
const SPLASH_OFF_JS: &str = r#"
const t0 = performance.now();
const ready = () => getComputedStyle(document.documentElement).getPropertyValue('--tm-ready').trim() === '1';
while (!ready() && performance.now() - t0 < 9000) await new Promise((r) => setTimeout(r, 40));
try { await document.fonts.ready; } catch (e) {}
await new Promise((r) => setTimeout(r, Math.max(0, 650 - (performance.now() - t0))));
await new Promise((r) => requestAnimationFrame(() => requestAnimationFrame(r)));
const s = document.getElementById('tm-splash');
if (s) { s.classList.add('out'); setTimeout(() => s.remove(), 500); }
"#;

/// Scroll position of the active screen (for virtualised lists).
#[derive(Clone, Copy)]
pub struct ScrollTop(pub Signal<f64>);

/// Frame-time meter: median of the last 120 frames once a second. Feeds the
/// automatic "Reduce effects" fallback.
const METER_JS: &str = r#"
const ft = []; let last = performance.now();
const loop = (t) => { ft.push(t - last); last = t; if (ft.length > 120) ft.shift(); requestAnimationFrame(loop); };
requestAnimationFrame(loop);
while (true) {
  await new Promise((r) => setTimeout(r, 1000));
  if (document.hidden || ft.length < 120) continue;
  const s = [...ft].sort((a, b) => a - b);
  dioxus.send(s[s.length >> 1]);
}
"#;

/// Swipe up on the mini player opens the player; dragging the player down
/// closes it, following the finger.
const GESTURE_JS: &str = r#"
let g = null;
const free = (e) => e.target.closest('input[type=range], .sheet, .dialog, .car');
addEventListener('touchstart', (e) => {
  if (free(e)) { g = null; return; }
  const p = e.target.closest('.player'), m = e.target.closest('.mini');
  if (!p && !m) { g = null; return; }
  const t = e.touches[0];
  g = { x: t.clientX, y: t.clientY, at: performance.now(), el: p, kind: p ? 'player' : 'mini', mode: null };
}, { passive: true });
addEventListener('touchmove', (e) => {
  if (!g) return;
  const t = e.touches[0], dy = t.clientY - g.y, dx = t.clientX - g.x;
  if (g.kind === 'player') {
    if (g.mode === null && (Math.abs(dy) > 8 || Math.abs(dx) > 8)) g.mode = (dy > 0 && Math.abs(dy) > Math.abs(dx)) ? 'drag' : 'no';
    if (g.mode === 'drag') { g.el.style.transition = 'none'; g.el.style.transform = `translate3d(0,${Math.max(0, dy)}px,0)`; }
  }
}, { passive: true });
addEventListener('touchend', (e) => {
  if (!g) return;
  const t = e.changedTouches[0], dy = t.clientY - g.y, dx = t.clientX - g.x;
  const v = dy / Math.max(1, performance.now() - g.at);
  if (g.kind === 'player' && g.mode === 'drag') {
    const el = g.el;
    if (dy > 130 || v > 0.7) {
      el.style.transition = 'transform 240ms cubic-bezier(.32,.72,0,1)';
      el.style.transform = 'translate3d(0,100%,0)';
      dioxus.send('close');
      setTimeout(() => { el.style.transition = ''; el.style.transform = ''; }, 320);
    } else {
      el.style.transition = 'transform 280ms cubic-bezier(.32,.72,0,1)';
      el.style.transform = 'translate3d(0,0,0)';
      setTimeout(() => { el.style.transition = ''; el.style.transform = ''; }, 300);
    }
  } else if (g.kind === 'mini' && dy < -28 && Math.abs(dy) > Math.abs(dx)) {
    dioxus.send('open');
  }
  g = null;
}, { passive: true });
await new Promise(() => {});
"#;

/// Back gestures: Android calls window.__tmBack(); desktop uses Escape and
/// the mouse back button.
const BACK_JS: &str = r#"
window.__tmBack = () => dioxus.send('back');
addEventListener('keydown', (e) => { if (e.key === 'Escape') dioxus.send('back'); });
addEventListener('mouseup', (e) => { if (e.button === 3) dioxus.send('back'); });
await new Promise(() => {});
"#;

#[component]
pub fn App() -> Element {
    let app = use_context_provider(AppState::new);
    let scroll = use_context_provider(|| ScrollTop(Signal::new(0.0)));
    let mut scroll_sig = scroll.0;
    let mut tint = use_signal(|| None::<u16>);

    // Artwork thumbnails from the cache folder, served at /art/<path>.
    dioxus_desktop::use_asset_handler("art", move |req, responder| {
        use dioxus_desktop::wry::http::Response;
        let raw = req.uri().path().trim_start_matches("/art/");
        let path = percent_decode(raw);
        let allowed = std::path::Path::new(&path).starts_with(&core().paths.cache);
        let body = if allowed {
            std::fs::read(&path).ok()
        } else {
            None
        };
        let resp = match body {
            Some(b) => Response::builder()
                .header("Content-Type", "image/jpeg")
                .header("Cache-Control", "max-age=31536000")
                .body(b),
            None => Response::builder().status(404).body(Vec::new()),
        };
        if let Ok(r) = resp {
            responder.respond(r);
        }
    });

    // Engine -> UI: poll status (cheap clone) and push changes into signals.
    use_future(move || async move {
        let mut last_queue = u64::MAX;
        let mut last_err = 0;
        let mut last_lib = 0;
        loop {
            let st = core().player.status();
            if st.queue_version != last_queue {
                last_queue = st.queue_version;
                let mut q = app.queue;
                q.set(core().player.queue());
            }
            if st.error_seq != last_err {
                if let Some(e) = &st.error {
                    app.toast(e.clone());
                }
                last_err = st.error_seq;
            }
            let lv = core()
                .library_version
                .load(std::sync::atomic::Ordering::Relaxed);
            if lv != last_lib {
                last_lib = lv;
                app.refresh_library();
            }
            let mut status = app.status;
            if *status.peek() != st {
                status.set(st);
            }
            let mut online = app.online;
            let on = !core().is_offline();
            if *online.peek() != on {
                online.set(on);
            }
            let mut sleep = app.sleep_left;
            let left = core().sleep_timer();
            if *sleep.peek() != left {
                sleep.set(left);
            }
            tokio::time::sleep(Duration::from_millis(150)).await;
        }
    });

    // The app is red and black. When a song's cover has a clearly different
    // colour, the whole UI takes it; red covers and covers without colour keep
    // the brand look.
    let cur = use_memo(move || {
        app.status
            .read()
            .track
            .as_ref()
            .map(|t| (t.id.clone(), t.artwork.clone()))
    });
    use_effect(move || {
        let c = cur();
        spawn(async move {
            let hue = match &c {
                Some((id, Some(art))) => {
                    let mut t = tecno_core::Track::new(id.clone(), "", "");
                    t.artwork = Some(art.clone());
                    tecno_core::background(move || core().art_hue(&t))
                        .await
                        .flatten()
                }
                _ => None,
            };
            if *cur.peek() == c {
                tint.set(hue);
            }
        });
    });

    // Frame meter -> automatic Reduce effects.
    use_future(move || async move {
        // Ignore start-up (first paint, first scan): only sustained jank counts.
        tokio::time::sleep(Duration::from_secs(8)).await;
        let mut eval = document::eval(METER_JS);
        let mut slow = 0;
        while let Ok(median) = eval.recv::<f64>().await {
            let busy = app.scanning.peek().is_some();
            slow = if median > 22.0 && !busy { slow + 1 } else { 0 };
            let mut auto = app.auto_reduce;
            if slow >= 5 && !*auto.peek() && !app.settings.peek().reduce_effects {
                tracing::warn!(
                    "frame time degraded (median {median:.1} ms): reducing effects for this session"
                );
                auto.set(true);
                app.toast("Frames dropped: effects reduced for now");
            }
        }
    });

    // Hide the start-up splash once styles are in.
    use_hook(|| {
        document::eval(SPLASH_OFF_JS);
    });

    // Player gestures.
    use_future(move || async move {
        let mut eval = document::eval(GESTURE_JS);
        while let Ok(msg) = eval.recv::<String>().await {
            let mut open = app.player_open;
            match msg.as_str() {
                "open" => open.set(true),
                "close" => open.set(false),
                _ => {}
            }
        }
    });

    // Back handling.
    use_future(move || async move {
        let mut eval = document::eval(BACK_JS);
        while let Ok(msg) = eval.recv::<String>().await {
            if msg == "back" && !app.back() {
                platform().exit_to_background();
            }
        }
    });

    // First launch: index music in the background (incremental afterwards).
    use_hook(move || {
        if platform().has_media_permission() {
            rescan(app);
        } else {
            app.refresh_library();
        }
    });

    let settings = app.settings.read().clone();
    let tab = (app.tab)();
    let stack = app.stack.read().clone();
    let top = stack.last().cloned();
    let on_tab = top.is_none();
    let player_open = (app.player_open)();
    let (has_track, paused) = {
        let st = app.status.read();
        (st.track.is_some(), st.state != PlayState::Playing)
    };
    let hues = theme_hues(tint());
    let scrolled = scroll_sig() > 8.0;
    let class = format!(
        "app{}{}{}{}",
        if settings.reduce_effects || (app.auto_reduce)() {
            " reduce-effects"
        } else {
            ""
        },
        if player_open { " player-open" } else { "" },
        if paused { " is-paused" } else { "" },
        if scrolled { " scrolled" } else { "" },
    );
    let screen_key = match &top {
        Some(v) => format!("v{}-{}", stack.len(), view_title(v)),
        None => format!("t{tab:?}"),
    };
    use_effect(use_reactive!(|screen_key| {
        let _ = screen_key;
        scroll_sig.set(0.0);
        // The screen element can be reused between views: start each at the top.
        document::eval("document.querySelector('.screen')?.scrollTo(0, 0)");
    }));

    rsx! {
        document::Stylesheet { href: "{ASSETS}/theme.css" }
        document::Stylesheet { href: "{ASSETS}/app.css" }
        div { class: "{class}", style: "--a:{hues.0};--b:{hues.1};--accent:{settings.accent};--accent-hi:{settings.accent}",
            div { class: "ambient", i {} i {} i {} }

            // Top bar: brand on tabs, back + title on detail views.
            div { class: "topbar glass",
                if let Some(v) = &top {
                    button { class: "icon-btn press back", aria_label: "Back", onclick: move |_| { app.back(); }, Ico { icon: Icon::Back } }
                    h1 { "{view_title(v)}" }
                } else {
                    h1 { class: "brand", img { src: "{ASSETS}/mark.svg", alt: "" } span { "Tecno" b { "Music" } } }
                    if !(app.online)() { span { class: "offline-dot", "Offline" } }
                    button { class: "icon-btn press", aria_label: "Your listening", onclick: move |_| app.push(View::Stats), Ico { icon: Icon::Chart } }
                    button { class: "icon-btn press", aria_label: "Settings", onclick: move |_| app.push(View::Settings), Ico { icon: Icon::Gear } }
                }
            }

            div { key: "{screen_key}", class: if on_tab { "screen" } else { "screen push" }, onscroll: move |e| scroll_sig.set(e.data().scroll_top()),
                match top {
                    Some(View::Settings) => rsx! { Settings {} },
                    Some(View::Downloads) => rsx! { Downloads {} },
                    Some(View::Stats) => rsx! { StatsView {} },
                    Some(View::Credits) => rsx! { CreditsView {} },
                    Some(View::Browse(t, k)) => rsx! { BrowseView { title: t, kind: k } },
                    Some(v) => rsx! { Detail { view: v } },
                    None => match tab {
                        Tab::Home => rsx! { Home {} },
                        Tab::Search => rsx! { Search {} },
                        Tab::Library => rsx! { Library {} },
                    },
                }
            }

            if has_track { MiniPlayer {} }
            nav { class: "nav glass",
                for (label, icon, t) in [("Home", Icon::Home, Tab::Home), ("Search", Icon::Search, Tab::Search), ("Your Library", Icon::Library, Tab::Library)] {
                    button {
                        key: "{label}",
                        class: if tab == t && on_tab { "on" } else { "" },
                        onclick: move |_| {
                            let mut tb = app.tab;
                            let mut s = app.stack;
                            s.set(Vec::new());
                            tb.set(t);
                            platform().haptic();
                        },
                        Ico { icon } "{label}"
                    }
                }
            }
            FullPlayer {}
            if (app.car)() { CarMode {} }
            Sheets {}
            Toast {}
            if !settings.onboarded { Onboarding {} }
        }
    }
}

/// UI hues for a cover colour: brand red unless the cover is clearly another colour.
fn theme_hues(cover: Option<u16>) -> (u16, u16) {
    match cover {
        Some(h) if (24..334).contains(&h) => (h, (h + 26) % 360),
        _ => (356, 344),
    }
}

#[component]
fn Toast() -> Element {
    let mut toast = state::use_app().toast;
    let current = toast();
    use_effect(move || {
        if let Some((_, seq)) = toast() {
            spawn(async move {
                tokio::time::sleep(Duration::from_millis(1900)).await;
                if toast.peek().as_ref().map(|t| t.1) == Some(seq) {
                    toast.set(None);
                }
            });
        }
    });
    rsx! {
        if let Some((msg, seq)) = current {
            div { key: "{seq}", class: "toast glass", role: "status", "{msg}" }
        }
    }
}

#[component]
fn Onboarding() -> Element {
    let app = state::use_app();
    let android = platform().name() == "android";
    rsx! {
        div { class: "onboard",
            img { src: "{ASSETS}/logo-lockup.svg", alt: "TecnoMusic" }
            div { class: "card-g glass",
                h2 { "All your music. One place." }
                p { "Your songs, plus free music to stream and discover." }
                div { style: "display:flex;gap:10px;flex-wrap:wrap",
                    if android && !platform().has_media_permission() {
                        button { class: "btn primary press", onclick: move |_| { platform().request_media_permission(); app.update_settings(|s| s.onboarded = true); }, "Allow music access" }
                        button { class: "btn ghost press", onclick: move |_| app.update_settings(|s| s.onboarded = true), "Not now" }
                    } else {
                        button { class: "btn primary press", onclick: move |_| app.update_settings(|s| s.onboarded = true), "Get started" }
                    }
                }
            }
        }
    }
}

/// Decodes %XX escapes (the inverse of `tecno_core::net::enc`).
fn percent_decode(s: &str) -> String {
    let b = s.as_bytes();
    let mut out = Vec::with_capacity(b.len());
    let mut i = 0;
    while i < b.len() {
        if b[i] == b'%'
            && i + 2 < b.len() + 1
            && let Some(v) = b
                .get(i + 1..i + 3)
                .and_then(|h| std::str::from_utf8(h).ok())
                .and_then(|h| u8::from_str_radix(h, 16).ok())
        {
            out.push(v);
            i += 3;
            continue;
        }
        out.push(b[i]);
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

#[cfg(test)]
mod tests {
    #[test]
    fn red_and_colourless_covers_keep_the_brand_look() {
        assert_eq!(super::theme_hues(None), (356, 344));
        assert_eq!(super::theme_hues(Some(2)), (356, 344));
        assert_eq!(super::theme_hues(Some(350)), (356, 344));
        assert_eq!(super::theme_hues(Some(215)), (215, 241));
    }

    #[test]
    fn percent_decode_round_trips() {
        let p = "/data/user/0/com.x/cache/art/ab cd é.jpg";
        assert_eq!(super::percent_decode(&tecno_core::net::enc(p)), p);
    }
}
