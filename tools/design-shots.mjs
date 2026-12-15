// Screenshots of the HTML design preview into docs/design/, plus a scroll
// frame-time probe under CPU throttling. Run: node tools/design-shots.mjs
// (after `cargo xtask design`). Uses the Playwright + Chromium on the machine.
import { createRequire } from 'node:module';
import path from 'node:path';
import { fileURLToPath, pathToFileURL } from 'node:url';
const require = createRequire(import.meta.url);
const { chromium } = require('playwright');

const root = path.resolve(path.dirname(fileURLToPath(import.meta.url)), '..');
const url = pathToFileURL(path.join(root, 'docs/design/preview/index.html')).href;
const out = (n) => path.join(root, 'docs/design', `${n}.png`);

const browser = await chromium.launch();
const ctx = await browser.newContext({ viewport: { width: 390, height: 844 }, deviceScaleFactor: 2, hasTouch: false });
const page = await ctx.newPage();
const errors = [];
page.on('pageerror', (e) => errors.push(e.message));
await page.goto(url);
await page.evaluate(() => { localStorage.clear(); document.fonts.ready; });
await page.reload();
await page.waitForTimeout(600);
const shot = async (name) => { await page.waitForTimeout(550); await page.locator('#phone').screenshot({ path: out(name) }); };
const tab = (t) => page.click(`[data-tab=${t}]`);

await shot('screen-home');
await page.click('#island'); await shot('screen-island-expanded'); await page.click('#island');
await page.click('#modeBtn'); await page.waitForTimeout(1700); await shot('screen-home-offline'); await page.click('#modeBtn'); await page.waitForTimeout(1700);
await tab('search'); await shot('screen-search');
await page.fill('#q', 'kaia'); await shot('screen-search-results'); await page.fill('#q', '');
await tab('library'); await shot('screen-library');
await tab('downloads'); await shot('screen-downloads');
await tab('home');
await page.click('#mini .meta'); await shot('screen-player');
await page.click('[data-sheet=queue]'); await shot('screen-queue');
await page.click('#scrim', { position: { x: 195, y: 90 } }); await page.click('[data-sheet=lyrics]'); await shot('screen-lyrics');
await page.click('#scrim', { position: { x: 195, y: 90 } }); await page.click('#pClose');
await page.click('[data-sheet=settings]'); await shot('screen-settings'); await page.click('#scrim', { position: { x: 195, y: 90 } });

// Frame-time probe: 4x CPU throttle (a rough mid-range-phone proxy), scroll
// the library list with glass mini-player + nav on screen.
async function probe(label, reduce) {
  await page.reload(); await page.waitForTimeout(400);
  if (reduce) await page.evaluate(() => document.getElementById('phone').classList.add('reduce-effects'));
  await tab('library');
  const cdp = await ctx.newCDPSession(page);
  await cdp.send('Emulation.setCPUThrottlingRate', { rate: 4 });
  const ft = await page.evaluate(async () => {
    const el = document.getElementById('s-library');
    el.innerHTML += el.innerHTML.repeat(6); // longer list, same DOM shape
    const times = []; let last = performance.now();
    await new Promise((res) => {
      let n = 0; const step = (t) => { times.push(t - last); last = t; el.scrollTop += 9; if (++n < 240) requestAnimationFrame(step); else res(); };
      requestAnimationFrame(step);
    });
    times.shift(); times.sort((a, b) => a - b);
    const q = (p) => times[Math.floor(p * (times.length - 1))];
    return { median: q(0.5), p95: q(0.95), max: times[times.length - 1] };
  });
  await cdp.send('Emulation.setCPUThrottlingRate', { rate: 1 });
  console.log(`${label}: median ${ft.median.toFixed(1)} ms, p95 ${ft.p95.toFixed(1)} ms, max ${ft.max.toFixed(1)} ms`);
}
await probe('glass on, 4x CPU', false);
await probe('reduce effects, 4x CPU', true);
if (errors.length) { console.error('page errors:', errors); process.exitCode = 1; }
await browser.close();
