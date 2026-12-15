//! TecnoMusic shared UI (Dioxus 0.7), "Crimson Glass" design system.
//!
//! Milestone 0 holds the decision-gate spike: a virtualised 5,000-row list,
//! a glass mini-player and nav, a full-screen player with an artwork-colour
//! wash, and an in-app frame-time meter with a scripted scroll benchmark.

pub mod icons;
pub mod virtual_list;

use dioxus::prelude::*;
use tecno_core::{Source, Track, demo};

use icons::{Ico, Icon};
use virtual_list::Window;

/// theme.css, app.css, fonts and the logo, served with their file names intact
/// so the relative font URLs inside theme.css resolve.
const ASSETS: Asset = asset!("/assets", AssetOptions::folder());

const ROW_H: f64 = 64.0;
const SPIKE_ROWS: usize = 5_000;

/// Frame-time meter: median / p95 of the last 120 frames once a second, plus
/// JS heap where the WebView exposes it.
const METER_JS: &str = r#"
const ft = []; let last = performance.now();
const loop = (t) => { ft.push(t - last); last = t; if (ft.length > 120) ft.shift(); requestAnimationFrame(loop); };
requestAnimationFrame(loop);
while (true) {
  await new Promise((r) => setTimeout(r, 1000));
  const s = [...ft].sort((a, b) => a - b);
  const heap = performance.memory ? performance.memory.usedJSHeapSize / 1048576 : 0;
  dioxus.send([s[s.length >> 1] || 0, s[Math.floor((s.length - 1) * 0.95)] || 0, heap]);
}
"#;

/// Scroll benchmark: scrolls the list for 240 frames at 18 px/frame and
/// reports [median, p95, max] frame time.
const BENCH_JS: &str = r#"
const el = document.getElementById('vlist');
const times = []; let last = performance.now();
await new Promise((res) => {
  let n = 0;
  const step = (t) => { times.push(t - last); last = t; el.scrollTop += 18; if (++n < 240) requestAnimationFrame(step); else res(); };
  requestAnimationFrame(step);
});
times.shift(); times.sort((a, b) => a - b);
dioxus.send([times[times.length >> 1], times[Math.floor((times.length - 1) * 0.95)], times[times.length - 1]]);
"#;

#[component]
pub fn App() -> Element {
    let tracks = use_hook(|| std::rc::Rc::new(demo::catalogue(SPIKE_ROWS)));
    let mut scroll_top = use_signal(|| 0.0f64);
    let mut viewport = use_signal(|| 900.0f64);
    let mut current = use_signal(|| 0usize);
    let mut playing = use_signal(|| true);
    let mut open = use_signal(|| false);
    let mut reduce = use_signal(|| false);
    let mut meter = use_signal(|| String::from("measuring…"));
    let mut bench = use_signal(String::new);

    // Frame meter; turns on Reduce effects by itself when frames degrade.
    use_future(move || async move {
        let mut eval = document::eval(METER_JS);
        let mut slow_seconds = 0u32;
        while let Ok((median, p95, heap)) = eval.recv::<(f64, f64, f64)>().await {
            slow_seconds = if median > 20.0 { slow_seconds + 1 } else { 0 };
            if slow_seconds >= 3 && !reduce() {
                reduce.set(true);
                tracing::warn!("frame time degraded (median {median:.1} ms): reduce effects on");
            }
            tracing::info!("tm-meter median={median:.2}ms p95={p95:.2}ms heap={heap:.1}MB");
            meter.set(format!(
                "{:.0} fps · p95 {p95:.1} ms{}",
                1000.0 / median.max(1.0),
                if heap > 0.0 {
                    format!(" · {heap:.0} MB")
                } else {
                    String::new()
                }
            ));
        }
    });

    let run_bench = move |_| {
        spawn(async move {
            bench.set("running…".into());
            let mut eval = document::eval(BENCH_JS);
            if let Ok((median, p95, max)) = eval.recv::<(f64, f64, f64)>().await {
                tracing::info!(
                    "tm-bench median={median:.2}ms p95={p95:.2}ms max={max:.2}ms reduce={}",
                    reduce()
                );
                bench.set(format!(
                    "scroll: median {median:.1} · p95 {p95:.1} · max {max:.1} ms"
                ));
            }
        });
    };

    let win = Window::compute(scroll_top(), viewport(), ROW_H, tracks.len(), 6);
    let now = &tracks[current()];
    let class = format!(
        "app{}{}",
        if open() { " open" } else { "" },
        if reduce() { " reduce-effects" } else { "" }
    );
    let art_style = |t: &Track| format!("--a:{};--b:{}", t.art_hues.0, t.art_hues.1);

    rsx! {
        document::Stylesheet { href: format!("{ASSETS}/theme.css") }
        document::Stylesheet { href: format!("{ASSETS}/app.css") }
        div { class: "{class}",
            div { class: "tm-backdrop" }
            div { class: "app-hdr glass",
                img { src: format!("{ASSETS}/logo-lockup.svg"), alt: "TecnoMusic" }
                div { class: "grow" }
                div { class: "stats", "{meter}\n{bench}" }
            }
            div {
                id: "vlist",
                class: "vlist",
                onscroll: move |e: Event<ScrollData>| {
                    scroll_top.set(e.scroll_top());
                    viewport.set(f64::from(e.client_height()));
                },
                div { class: "vinner", style: "height: {win.total_height}px",
                    for i in win.range() {
                        {
                            let t = &tracks[i];
                            let row_class = if i == current() { "vrow press playing" } else { "vrow press" };
                            let source = match t.source {
                                Source::Local => "On this phone",
                                Source::Downloaded => "Downloaded",
                                Source::Online => "Online",
                            };
                            rsx! {
                                div {
                                    key: "{t.id}",
                                    class: row_class,
                                    style: "transform: translate3d(0, {i as f64 * ROW_H}px, 0)",
                                    onclick: move |_| { current.set(i); playing.set(true); },
                                    div { class: "art", style: art_style(t) }
                                    div { class: "meta",
                                        b { "{t.title}" }
                                        small { "{t.artist} · {source}" }
                                    }
                                    span { class: "dur", "{t.duration_label()}" }
                                }
                            }
                        }
                    }
                }
            }
            div { class: "mini glass press", onclick: move |_| open.set(true),
                div { class: "art", style: art_style(now) }
                div { class: "meta", b { "{now.title}" } small { "{now.artist}" } }
                button {
                    class: "icon-btn press",
                    aria_label: "Play or pause",
                    onclick: move |e| { e.stop_propagation(); playing.toggle(); },
                    Ico { icon: if playing() { Icon::Pause } else { Icon::Play } }
                }
            }
            nav { class: "nav glass",
                button { class: "on", Ico { icon: Icon::Home } "Home" }
                button { Ico { icon: Icon::Search } "Search" }
                button { Ico { icon: Icon::Library } "Library" }
                button { Ico { icon: Icon::Download } "Downloads" }
            }
            div { class: "player",
                div { class: "wash", style: art_style(now) }
                button { class: "icon-btn press", aria_label: "Close player", onclick: move |_| open.set(false), Ico { icon: Icon::Down } }
                div { class: "art big-art", style: art_style(now) }
                h4 { "{now.title}" }
                p { "{now.artist} · {now.album}" }
                div { class: "ctrls",
                    button { class: "icon-btn press", aria_label: "Previous", onclick: move |_| current.set(current().saturating_sub(1)), Ico { icon: Icon::Prev } }
                    button { class: "play-btn press", aria_label: "Play or pause", onclick: move |_| playing.toggle(), Ico { icon: if playing() { Icon::Pause } else { Icon::Play } } }
                    button { class: "icon-btn press", aria_label: "Next", onclick: move |_| current.set((current() + 1) % SPIKE_ROWS), Ico { icon: Icon::Next } }
                }
                div { class: "bench",
                    button { class: "chip press", onclick: move |_| { open.set(false); run_bench(()); }, "Run scroll test" }
                    button { class: if reduce() { "chip on press" } else { "chip press" }, onclick: move |_| reduce.toggle(), "Reduce effects" }
                }
            }
        }
    }
}
