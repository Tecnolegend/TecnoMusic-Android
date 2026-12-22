//! Sound map: every measured song as a point of light, slow to fast across and
//! calm to intense upwards. Tap one to play from there, or draw a line and the
//! songs along it become the queue.

use dioxus::prelude::*;
use tecno_core::background;

use crate::components::{Empty, songs};
use crate::icons::Icon;
use crate::state::{core, platform, use_app};

/// Receives `[[id, x, y], ...]` once, then the current song's id whenever it
/// changes; sends back lists of ids to play. It draws only when something
/// changes, never in a loop.
const MAP_JS: &str = r#"
const pts = (await dioxus.recv()).map(([id, x, y]) => ({ id, x, y }));
const c = document.getElementById('tm-map');
if (!c) return;
const ctx = c.getContext('2d');
let w = 0, h = 0, now = null, trail = [], picked = [], queued = false, drawing = false;
const PAD = 22, TOP = 34;
const at = (p) => [PAD + p.x * (w - 2 * PAD), h - TOP - p.y * (h - 2 * TOP)];
const size = () => {
  const d = Math.min(3, devicePixelRatio || 1);
  w = c.clientWidth; h = c.clientHeight;
  c.width = w * d; c.height = h * d; ctx.setTransform(d, 0, 0, d, 0, 0);
};
const r0 = Math.max(2.2, Math.min(6, 60 / Math.sqrt(pts.length)));
const paint = () => {
  queued = false;
  ctx.clearRect(0, 0, w, h);
  const on = new Set(picked.map((p) => p.id));
  for (const p of pts) {
    const [x, y] = at(p), hot = on.has(p.id);
    ctx.globalAlpha = on.size && !hot ? 0.3 : 1;
    ctx.fillStyle = hot ? '#fff' : `hsl(${352 + p.y * 14} ${60 + p.y * 40}% ${24 + p.y * 38}%)`;
    ctx.beginPath(); ctx.arc(x, y, r0 * (0.7 + p.y * 0.6) * (hot ? 1.35 : 1), 0, 7); ctx.fill();
  }
  ctx.globalAlpha = 1;
  if (trail.length > 1) {
    ctx.strokeStyle = 'rgba(255,255,255,.55)'; ctx.lineWidth = 2; ctx.lineJoin = ctx.lineCap = 'round';
    ctx.beginPath(); trail.forEach(([x, y], i) => i ? ctx.lineTo(x, y) : ctx.moveTo(x, y)); ctx.stroke();
  }
  const cur = now && pts.find((p) => p.id === now);
  if (cur) {
    const [x, y] = at(cur);
    ctx.fillStyle = '#fff'; ctx.beginPath(); ctx.arc(x, y, r0 + 1.5, 0, 7); ctx.fill();
    ctx.strokeStyle = '#fff'; ctx.lineWidth = 2; ctx.beginPath(); ctx.arc(x, y, r0 + 8, 0, 7); ctx.stroke();
  }
};
const redraw = () => { if (!queued) { queued = true; requestAnimationFrame(paint); } };
const near = (x, y, max, skip) => {
  let best = null, bd = max * max;
  for (const p of pts) {
    if (skip && skip.has(p.id)) continue;
    const [px, py] = at(p), d = (px - x) ** 2 + (py - y) ** 2;
    if (d < bd) { bd = d; best = p; }
  }
  return best;
};
const local = (e) => { const r = c.getBoundingClientRect(); return [e.clientX - r.left, e.clientY - r.top]; };
c.addEventListener('pointerdown', (e) => { c.setPointerCapture(e.pointerId); drawing = true; picked = []; trail = [local(e)]; redraw(); });
c.addEventListener('pointermove', (e) => {
  if (!drawing) return;
  for (const ev of (e.getCoalescedEvents ? e.getCoalescedEvents() : [e])) {
    const [x, y] = local(ev), [lx, ly] = trail[trail.length - 1];
    if (Math.hypot(x - lx, y - ly) < 6) continue;
    trail.push([x, y]);
    const p = near(x, y, 26, new Set(picked.map((q) => q.id)));
    if (p && picked.length < 60) picked.push(p);
  }
  redraw();
});
const up = (e) => {
  if (!drawing) return;
  drawing = false;
  const length = trail.reduce((s, p, i) => i ? s + Math.hypot(p[0] - trail[i - 1][0], p[1] - trail[i - 1][1]) : 0, 0);
  if (length < 24) {
    // A tap: that song, then a walk through its neighbourhood.
    let p = near(...trail[0], 44);
    picked = [];
    const seen = new Set();
    while (p && picked.length < 25) { picked.push(p); seen.add(p.id); p = near(...at(p), 1e4, seen); }
  }
  if (picked.length) dioxus.send(picked.map((p) => p.id));
  setTimeout(() => { trail = []; picked = []; redraw(); }, 1400);
};
c.addEventListener('pointerup', up);
c.addEventListener('pointercancel', () => { drawing = false; trail = []; picked = []; redraw(); });
new ResizeObserver(() => { size(); redraw(); }).observe(c);
while (true) { now = await dioxus.recv(); redraw(); }
"#;

#[component]
pub fn MapView() -> Element {
    let app = use_app();
    let points = use_resource(|| async {
        background(|| (core().sound_map(), core().analysis_progress()))
            .await
            .unwrap_or_default()
    });
    let data = points.read().clone();
    let Some((map, (done, all))) = data else {
        return rsx! {};
    };
    if map.len() < 12 {
        return rsx! {
            Empty {
                icon: Icon::Dots,
                title: "Your map is being drawn".to_string(),
                body: if all == 0 {
                    "Add songs to this phone and TecnoMusic places them here by tempo and energy.".to_string()
                } else {
                    format!("{done} of {} measured. Come back in a few minutes.", songs(all))
                },
            }
        };
    }
    rsx! {
        div { class: "mapbox",
            p { "Tap a song to start there, or draw a line to play what it crosses." }
            Map { points: map.into_iter().map(|p| (p.id, p.x, p.y)).collect::<Vec<_>>() }
            div { class: "mapends", span { "Slow" } span { if done < all { "{done} of {songs(all)} measured" } else { "{songs(all)}" } } span { "Fast" } }
        }
        span { class: "axis top", "Intense" }
        span { class: "axis bottom", "Calm" }
        if !(app.has_track)() { div { class: "foot-space" } }
    }
}

#[component]
fn Map(points: Vec<(String, f32, f32)>) -> Element {
    let app = use_app();
    let mut eval = use_signal(|| None::<document::Eval>);
    use_effect(move || {
        // The canvas exists once this has rendered.
        let mut e = document::eval(MAP_JS);
        let _ = e.send(&points);
        eval.set(Some(e));
        spawn(async move {
            while let Ok(ids) = e.recv::<Vec<String>>().await {
                platform().haptic();
                let one = ids.len() == 25;
                let n = background(move || core().play_ids(&ids)).await.unwrap_or(0);
                if n > 0 && !one {
                    app.toast(format!("Playing {} along your line", songs(n)));
                }
            }
        });
    });
    use_effect(move || {
        let id = app.current_id();
        if let Some(e) = *eval.read() {
            let _ = e.send(id);
        }
    });
    rsx! { canvas { id: "tm-map", role: "img", aria_label: "Map of your songs by tempo and energy" } }
}
