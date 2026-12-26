//! TecnoMusic shared UI (Dioxus 0.7), red and black.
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

use icons::{Ico, Icon};
use screens::detail::{BrowseView, Detail, view_title};
use screens::home::Home;
use screens::library::{Downloads, Library, rescan};
use screens::map::MapView;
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

/// Frame-time meter for the automatic "Reduce effects" fallback. It samples
/// one second of frames when a scroll starts and is otherwise off, so an idle
/// screen draws nothing.
const METER_JS: &str = r#"
let busy = false, last = 0;
addEventListener('scroll', () => {
  const now = performance.now();
  if (busy || now - last < 4000) return;
  busy = true; last = now;
  const ft = []; let prev = 0;
  const step = (t) => {
    if (prev) ft.push(t - prev);
    prev = t;
    if (performance.now() - now < 1000) return requestAnimationFrame(step);
    busy = false;
    if (ft.length < 10) return;
    ft.sort((a, b) => a - b);
    dioxus.send(ft[ft.length >> 1]);
  };
  requestAnimationFrame(step);
}, { capture: true, passive: true });
await new Promise(() => {});
"#;

/// Tells Rust when the app goes to the background, so it can stop polling.
const VISIBLE_JS: &str = r#"
const tell = () => dioxus.send(!document.hidden);
document.addEventListener('visibilitychange', tell);
tell();
await new Promise(() => {});
"#;

/// Touch gestures that follow the finger: the player drags down to close,
/// the cover flicks sideways to skip, sheets drag down to dismiss from their
/// top edge, and a row swipes right to join the queue. Everything moves via
/// transform only, so it stays on the compositor.
const GESTURE_JS: &str = r#"
let g = null, tick = 0;
const SPRING = 'transform 320ms cubic-bezier(.22,1.12,.36,1)';
const OUT = 'transform 240ms cubic-bezier(.32,.72,0,1)';
const buzz = () => { const n = performance.now(); if (n - tick > 60) { tick = n; dioxus.send('haptic'); } };
const free = (e) => e.target.closest('input[type=range], .dialog, .car, .scrub');
addEventListener('touchstart', (e) => {
  g = null;
  if (free(e)) return;
  const t = e.touches[0], base = { x: t.clientX, y: t.clientY, at: performance.now(), mode: null };
  const sh = e.target.closest('.sheet');
  if (sh) {
    const r = sh.getBoundingClientRect();
    if (t.clientY - r.top < 72) g = { ...base, kind: 'sheet', el: sh, scrim: document.querySelector('.scrim') };
    return;
  }
  const p = e.target.closest('.player');
  if (p) { g = { ...base, kind: 'player', el: p, art: e.target.closest('.big-art') }; return; }
  const m = e.target.closest('.mini');
  if (m) { g = { ...base, kind: 'mini' }; return; }
  const row = e.target.closest('.row[data-tid]');
  if (row) g = { ...base, kind: 'row', el: row, armed: false };
}, { passive: true });
addEventListener('touchmove', (e) => {
  if (!g) return;
  const t = e.touches[0], dy = t.clientY - g.y, dx = t.clientX - g.x;
  const ax = Math.abs(dx), ay = Math.abs(dy);
  if (g.kind === 'player') {
    if (g.mode === null && (ax > 8 || ay > 8)) {
      g.mode = (g.art && ax > ay) ? 'art' : (dy > 0 && ay > ax) ? 'drag' : 'no';
      if (g.mode === 'drag') g.el.classList.add('dragging');
      if (g.mode === 'art') g.art.classList.add('dragging');
    }
    if (g.mode === 'drag') g.el.style.transform = `translate3d(0,${Math.max(0, dy)}px,0)`;
    if (g.mode === 'art') g.art.style.transform = `translate3d(${dx}px,0,0) rotate(${dx / 28}deg) scale(${1 - Math.min(ax, 300) / 1500})`;
  } else if (g.kind === 'sheet') {
    if (g.mode === null && (ax > 8 || ay > 8)) {
      g.mode = (dy > 0 && ay > ax) ? 'drag' : 'no';
      if (g.mode === 'drag') g.el.classList.add('dragging');
    }
    if (g.mode === 'drag') {
      const y = Math.max(0, dy);
      g.el.style.transform = `translate3d(0,${y}px,0)`;
      if (g.scrim) g.scrim.style.opacity = String(Math.max(0, 1 - y / 360));
    }
  } else if (g.kind === 'row') {
    if (g.mode === null && (ax > 10 || ay > 10)) g.mode = (dx > 0 && ax > ay * 1.6) ? 'swipe' : 'no';
    if (g.mode === 'swipe') {
      g.el.classList.add('swiping');
      const x = dx < 90 ? dx : 90 + (dx - 90) * 0.15;
      g.el.style.setProperty('--sx', Math.max(0, x * 0.6) + 'px');
      const armed = dx > 72;
      if (armed !== g.armed) { g.armed = armed; g.el.classList.toggle('swiped', armed); if (armed) buzz(); }
    }
  }
}, { passive: true });
addEventListener('touchend', (e) => {
  if (!g) return;
  const t = e.changedTouches[0], dy = t.clientY - g.y, dx = t.clientX - g.x;
  const dt = Math.max(1, performance.now() - g.at), vy = dy / dt, vx = dx / dt;
  const done = (el, cls) => setTimeout(() => { el.style.transition = ''; el.style.transform = ''; el.classList.remove(cls || 'dragging'); }, 340);
  if (g.kind === 'player' && g.mode === 'drag') {
    const el = g.el; el.classList.remove('dragging'); el.style.transition = (dy > 130 || vy > 0.7) ? OUT : SPRING;
    if (dy > 130 || vy > 0.7) { el.style.transform = 'translate3d(0,100%,0)'; dioxus.send('close'); }
    else el.style.transform = 'translate3d(0,0,0)';
    setTimeout(() => { el.style.transition = ''; el.style.transform = ''; }, 360);
  } else if (g.kind === 'player' && g.mode === 'art') {
    const el = g.art; el.classList.remove('dragging');
    if (Math.abs(dx) > 90 || Math.abs(vx) > 0.5) {
      const dir = dx < 0 ? -1 : 1;
      el.style.transition = 'transform 200ms cubic-bezier(.4,0,1,1), opacity 200ms linear';
      el.style.transform = `translate3d(${dir * 120}%,0,0) rotate(${dir * 14}deg)`; el.style.opacity = '0';
      dioxus.send(dir < 0 ? 'next' : 'prev'); buzz();
      setTimeout(() => {
        el.style.transition = 'none'; el.style.transform = `translate3d(${-dir * 60}%,0,0) scale(.92)`;
        void el.offsetWidth;
        el.style.transition = 'transform 360ms cubic-bezier(.22,1.12,.36,1), opacity 240ms linear';
        el.style.transform = ''; el.style.opacity = '';
        setTimeout(() => { el.style.transition = ''; }, 400);
      }, 190);
    } else {
      el.style.transition = SPRING; el.style.transform = '';
      done(el);
    }
  } else if (g.kind === 'sheet' && g.mode === 'drag') {
    const el = g.el; el.classList.remove('dragging');
    if (dy > 110 || vy > 0.6) {
      el.style.transition = OUT; el.style.transform = 'translate3d(0,100%,0)';
      if (g.scrim) { g.scrim.style.transition = 'opacity 200ms linear'; g.scrim.style.opacity = '0'; }
      setTimeout(() => dioxus.send('sheet-close'), 200);
    } else {
      el.style.transition = SPRING; el.style.transform = '';
      if (g.scrim) g.scrim.style.opacity = '';
      done(el);
    }
  } else if (g.kind === 'row' && g.mode === 'swipe') {
    const el = g.el;
    if (g.armed) dioxus.send('q:' + el.dataset.tid);
    el.classList.remove('swiping');
    el.style.setProperty('--sx', '0px');
    setTimeout(() => el.classList.remove('swiped'), 260);
  } else if (g.kind === 'mini' && dy < -28 && Math.abs(dy) > Math.abs(dx)) {
    dioxus.send('open');
  }
  g = null;
}, { passive: true });
// Android took the touch over (a system gesture): put everything back.
addEventListener('touchcancel', () => {
  const el = g && (g.kind === 'player' && g.mode === 'art' ? g.art : g.el);
  if (el) {
    el.classList.remove('dragging', 'swiping', 'swiped');
    el.style.transform = '';
    el.style.setProperty('--sx', '0px');
    if (g.scrim) g.scrim.style.opacity = '';
  }
  g = null;
}, { passive: true });
await new Promise(() => {});
"#;

/// Scrolling stays inside the page: the header firms up via a class on <body>
/// (no Rust round trip), and a position is sent to Rust only while a
/// virtualised list is on screen, at most once per 30 px: how far the top of
/// that list has scrolled past the top of the screen.
const SCROLL_JS: &str = r#"
let ticking = false, last = -999;
addEventListener('scroll', (e) => {
  const el = e.target;
  if (!el || !el.classList || !el.classList.contains('screen') || ticking) return;
  ticking = true;
  requestAnimationFrame(() => {
    ticking = false;
    document.body.classList.toggle('scrolled', el.scrollTop > 8);
    if (!window.__tmVirt) return;
    const list = el.querySelector('.vlist');
    const top = list ? el.getBoundingClientRect().top - list.getBoundingClientRect().top : 0;
    if (Math.abs(top - last) >= 30) { last = top; dioxus.send(top); }
  });
}, { capture: true, passive: true });
// The A-Z rail: slide along it to jump through the list.
const jump = (e) => {
  const rail = e.target.closest && e.target.closest('.az');
  if (!rail) return;
  const p = e.touches ? e.touches[0] : e, r = rail.getBoundingClientRect(), n = rail.children.length;
  const k = Math.max(0, Math.min(n - 1, Math.floor((p.clientY - r.top) / r.height * n)));
  const at = rail.children[k], list = document.querySelector('.vlist, .rows.flat'), scr = rail.closest('.screen') || document.querySelector('.screen');
  if (!at || !list || !scr) return;
  if (e.cancelable) e.preventDefault();
  rail.dataset.at = at.textContent; rail.style.setProperty('--k', (k + 0.5) / n);
  rail.classList.add('on');
  scr.scrollTop += list.getBoundingClientRect().top - scr.getBoundingClientRect().top + at.dataset.i * 60 - 70;
};
const drop = () => document.querySelector('.az.on')?.classList.remove('on');
addEventListener('touchstart', jump, { passive: false });
addEventListener('touchmove', jump, { passive: false });
addEventListener('touchend', drop); addEventListener('touchcancel', drop);
addEventListener('mousedown', jump); addEventListener('mouseup', drop);
window.__tmScrollReset = () => { last = -999; document.body.classList.remove('scrolled'); };
await new Promise(() => {});
"#;

/// Audio-reactive bars under the cover. Rust sends 16 band levels about 30
/// times a second while the player is open; the page smooths them (fast
/// attack, slow release) and draws on a canvas at the display's refresh rate.
const VIZ_JS: &str = r#"
const N = 16;
let cur = new Float32Array(N), tgt = new Float32Array(N), seen = 0, hue = 356, frame = 0, bass = 0, running = false;
(async () => {
  while (true) {
    const m = await dioxus.recv();
    for (let i = 0; i < N; i++) tgt[i] = (m[i] || 0) / 255;
    seen = performance.now();
    if (!running) { running = true; requestAnimationFrame(draw); }
  }
})();
const draw = () => {
  const c = document.getElementById('tm-viz');
  const quiet = performance.now() - seen;
  // Settled after the music stopped: stop drawing until it starts again.
  if (!c || quiet > 1500) { running = false; return; }
  requestAnimationFrame(draw);
  if (quiet > 250) tgt.fill(0);
  const dpr = Math.min(2, window.devicePixelRatio || 1);
  const w = Math.round(c.clientWidth * dpr), h = Math.round(c.clientHeight * dpr);
  if (c.width !== w || c.height !== h) { c.width = w; c.height = h; }
  if ((frame++ & 31) === 0) hue = parseFloat(getComputedStyle(c).getPropertyValue('--a')) || 356;
  let low = 0;
  for (let i = 0; i < N; i++) {
    cur[i] += (tgt[i] - cur[i]) * (tgt[i] > cur[i] ? 0.55 : 0.14);
    if (i < 3) low += cur[i] / 3;
  }
  bass += (low - bass) * 0.35;
  const p = c.closest('.player');
  if (p) p.style.setProperty('--bass', bass.toFixed(3));
  const x = c.getContext('2d');
  x.clearRect(0, 0, w, h);
  const gap = w / N, bw = gap * 0.56;
  const g = x.createLinearGradient(0, h, 0, 0);
  g.addColorStop(0, `hsla(${hue},90%,45%,.9)`);
  g.addColorStop(1, `hsla(${hue + 14},100%,68%,.95)`);
  x.fillStyle = g;
  for (let i = 0; i < N; i++) {
    const bh = Math.max(dpr * 3, cur[i] * h);
    const bx = i * gap + (gap - bw) / 2;
    x.beginPath();
    x.roundRect(bx, h - bh, bw, bh, bw / 2);
    x.fill();
  }
};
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

    // Artwork from the cache folder.
    dioxus_desktop::use_asset_handler("art", move |req, responder| {
        use dioxus_desktop::wry::http::Response;
        // /art/<size>/<path>. Reading and shrinking happens off the UI thread.
        let raw = req.uri().path().trim_start_matches("/art/");
        let (size, raw) = raw.split_once('/').unwrap_or(("0", raw));
        let size = size.parse::<u32>().unwrap_or(0);
        let path = std::path::PathBuf::from(percent_decode(raw));
        let _ = art_pool().send(Box::new(move || {
            // Covers only: nothing outside the cache folder is ever served.
            let inside = path.starts_with(&core().paths.cache)
                && !path
                    .components()
                    .any(|c| c == std::path::Component::ParentDir);
            let body = inside
                .then(|| match size {
                    0 => Some(path.clone()),
                    n => tecno_core::scanner::thumbnail(&path, n),
                })
                .flatten()
                .and_then(|p| std::fs::read(p).ok());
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
        }));
    });

    let mut visible = use_signal(|| true);
    use_future(move || async move {
        let mut eval = document::eval(VISIBLE_JS);
        while let Ok(v) = eval.recv::<bool>().await {
            visible.set(v);
        }
    });

    // Engine -> UI: poll status (cheap clone) and push changes into signals.
    use_future(move || async move {
        let mut last_queue = u64::MAX;
        let mut last_err = 0;
        let mut last_lib = 0;
        let mut last_wave = 0;
        loop {
            // In the background nobody is looking: check once a second.
            if !*visible.peek() {
                tokio::time::sleep(Duration::from_millis(1000)).await;
            }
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
            let av = core()
                .analysis_version
                .load(std::sync::atomic::Ordering::Relaxed);
            if av != last_wave {
                last_wave = av;
                let mut v = app.sound_version;
                v.set(av);
            }
            // The clock goes to its own signal; `status` changes only when
            // something other than the position does.
            let mut position = app.position;
            if position.peek().abs_diff(st.position_ms) >= 200 || st.position_ms == 0 {
                position.set(st.position_ms);
            }
            let mut status = app.status;
            let changed = {
                let mut st = st.clone();
                let cur = status.peek();
                st.position_ms = cur.position_ms;
                *cur != st
            };
            if changed {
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
            if slow >= 3 && !*auto.peek() && !app.settings.peek().reduce_effects {
                tracing::warn!(
                    "frame time degraded (median {median:.1} ms): reducing effects for this session"
                );
                auto.set(true);
                app.toast("Frames dropped: effects reduced for now");
            }
        }
    });

    // Re-arm shake-to-skip after a restart.
    use_hook(move || {
        if app.settings.peek().shake_skip {
            platform().set_shake(true);
        }
    });

    // Hide the start-up splash once styles are in.
    use_hook(|| {
        document::eval(SPLASH_OFF_JS);
    });

    // Scroll position for virtual lists.
    use_future(move || async move {
        let mut eval = document::eval(SCROLL_JS);
        while let Ok(top) = eval.recv::<f64>().await {
            scroll_sig.set(top);
        }
    });

    // Player gestures.
    use_future(move || async move {
        let mut eval = document::eval(GESTURE_JS);
        while let Ok(msg) = eval.recv::<String>().await {
            let mut open = app.player_open;
            match msg.as_str() {
                "open" => open.set(true),
                "close" => open.set(false),
                "next" => core().player.send(tecno_core::Command::Next),
                "prev" => core().player.send(tecno_core::Command::Previous),
                "haptic" => platform().haptic(),
                "sheet-close" => {
                    let mut sheet = app.sheet;
                    sheet.set(None);
                }
                m => {
                    if let Some(id) = m.strip_prefix("q:")
                        && let Some(t) = components::swipe_track(id)
                    {
                        core().player.send(tecno_core::Command::Enqueue(
                            core().playable(&t).unwrap_or(t),
                        ));
                        app.toast("Added to queue");
                    }
                }
            }
        }
    });

    // Visualiser feed: the engine analyses audio only while the bars are visible.
    use_future(move || async move {
        let eval = document::eval(VIZ_JS);
        let mut on = false;
        loop {
            tokio::time::sleep(Duration::from_millis(if on { 33 } else { 250 })).await;
            let want = *app.player_open.peek()
                && *app.playing.peek()
                && *visible.peek()
                && app.settings.peek().visualizer;
            if want != on {
                on = want;
                core().player.set_visualizer(on);
            }
            if on {
                let bands = core().player.spectrum().to_vec();
                if eval.send(bands).is_err() {
                    break;
                }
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
    let has_track = (app.has_track)();
    let paused = !(app.playing)();
    let hues = theme_hues(tint());
    let class = format!(
        "app{}{}{}",
        if settings.reduce_effects || (app.auto_reduce)() {
            " reduce-effects"
        } else {
            ""
        },
        if player_open { " player-open" } else { "" },
        if paused { " is-paused" } else { "" },
    );
    let screen_key = match &top {
        Some(v) => format!("v{}-{}", stack.len(), view_title(v)),
        None => format!("t{tab:?}"),
    };
    use_effect(use_reactive!(|screen_key| {
        let _ = screen_key;
        scroll_sig.set(0.0);
        document::eval("window.__tmScrollReset && window.__tmScrollReset()");
        // The screen element can be reused between views: start each at the top.
        document::eval("document.querySelector('.screen')?.scrollTo(0, 0)");
    }));

    rsx! {
        document::Stylesheet { href: "{ASSETS}/theme.css" }
        document::Stylesheet { href: "{ASSETS}/app.css" }
        div { class: "{class}", style: "--a:{hues.0};--b:{hues.1};--accent:{settings.accent};--accent-hi:{settings.accent}",
            div { class: "ambient" }

            // Top bar: brand on tabs, back + title on detail views.
            div { class: "topbar",
                if let Some(v) = &top {
                    button { class: "icon-btn press back", aria_label: "Back", onclick: move |_| { app.back(); }, Ico { icon: Icon::Back } }
                    h1 { "{view_title(v)}" }
                } else {
                    h1 { class: "brand", img { src: "{ASSETS}/mark.svg", alt: "TecnoMusic" } if tab == Tab::Home { "TecnoMusic" } else if tab == Tab::Search { "Search" } else { "Library" } }
                    if !(app.online)() { span { class: "offline-dot", "Offline" } }
                    button { class: "icon-btn press", aria_label: "Sound map", onclick: move |_| app.push(View::Map), Ico { icon: Icon::Dots } }
                    button { class: "icon-btn press", aria_label: "Your listening", onclick: move |_| app.push(View::Stats), Ico { icon: Icon::Chart } }
                    button { class: "icon-btn press", aria_label: "Settings", onclick: move |_| app.push(View::Settings), Ico { icon: Icon::Gear } }
                }
            }

            div { key: "{screen_key}", class: if on_tab { "screen" } else { "screen push" },
                match top {
                    Some(View::Settings) => rsx! { Settings {} },
                    Some(View::Downloads) => rsx! { Downloads {} },
                    Some(View::Map) => rsx! { MapView {} },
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
            nav { class: "nav",
                for (label, icon, t) in [("Home", Icon::Home, Tab::Home), ("Search", Icon::Search, Tab::Search), ("Library", Icon::Library, Tab::Library)] {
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

type Job = Box<dyn FnOnce() + Send>;

/// Two threads that serve artwork: enough to keep up with a fling, few enough
/// that decoding covers never piles up in memory.
fn art_pool() -> &'static std::sync::mpsc::Sender<Job> {
    static POOL: std::sync::OnceLock<std::sync::mpsc::Sender<Job>> = std::sync::OnceLock::new();
    POOL.get_or_init(|| {
        let (tx, rx) = std::sync::mpsc::channel::<Job>();
        let rx = std::sync::Arc::new(std::sync::Mutex::new(rx));
        for _ in 0..2 {
            let rx = std::sync::Arc::clone(&rx);
            let _ = std::thread::Builder::new()
                .name("tm-covers".into())
                .spawn(move || {
                    loop {
                        let job = rx.lock().ok().and_then(|r| r.recv().ok());
                        match job {
                            Some(j) => j(),
                            None => return,
                        }
                    }
                });
        }
        tx
    })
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
            div {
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
