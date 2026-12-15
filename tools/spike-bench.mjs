// Runs the Dioxus spike's built-in scroll benchmark in headless Chromium at
// phone size with CPU throttling. A desktop proxy for the M0 decision gate;
// the real numbers come from `adb logcat | grep tm-` on a device.
// Usage: dx build -p tecnomusic --web --release && node tools/spike-bench.mjs
import { createRequire } from 'node:module';
import http from 'node:http';
import fs from 'node:fs';
import path from 'node:path';
import { fileURLToPath } from 'node:url';
const require = createRequire(import.meta.url);
const { chromium } = require('playwright');

const root = path.resolve(path.dirname(fileURLToPath(import.meta.url)), '..', 'target/dx/tecnomusic/release/web/public');
const types = { '.html': 'text/html', '.js': 'text/javascript', '.wasm': 'application/wasm', '.css': 'text/css', '.svg': 'image/svg+xml', '.woff2': 'font/woff2' };
const server = http.createServer((req, res) => {
  let p = path.join(root, decodeURIComponent(req.url.split('?')[0]));
  if (!p.startsWith(root) || !fs.existsSync(p) || fs.statSync(p).isDirectory()) p = path.join(root, 'index.html');
  res.writeHead(200, { 'content-type': types[path.extname(p)] || 'application/octet-stream' });
  fs.createReadStream(p).pipe(res);
}).listen(0);
const url = `http://127.0.0.1:${server.address().port}/`;

const browser = await chromium.launch();
const results = [];
for (const [label, rate, reduce] of [['glass on, 1x CPU', 1, false], ['glass on, 4x CPU', 4, false], ['reduce effects, 4x CPU', 4, true]]) {
  const ctx = await browser.newContext({ viewport: { width: 390, height: 844 }, deviceScaleFactor: 2 });
  const page = await ctx.newPage();
  const errors = [];
  page.on('pageerror', (e) => errors.push(e.message));
  const t0 = Date.now();
  await page.goto(url);
  await page.waitForSelector('.vrow');
  const firstRows = Date.now() - t0;
  const rows = await page.locator('.vrow').count();
  if (reduce) { await page.click('.mini'); await page.click('text=Reduce effects'); await page.click('[aria-label="Close player"]'); }
  const cdp = await ctx.newCDPSession(page);
  await cdp.send('Emulation.setCPUThrottlingRate', { rate });
  await page.click('.mini');
  await page.waitForTimeout(600);
  await page.click('text=Run scroll test');
  await page.waitForFunction(() => /scroll: median/.test(document.querySelector('.stats')?.textContent || ''), null, { timeout: 120000 });
  const stats = await page.locator('.stats').textContent();
  const dom = await page.evaluate(() => document.getElementsByTagName('*').length);
  if (label.startsWith('glass on, 4x')) await page.screenshot({ path: path.join(root, '../../../../../../docs/design/spike-android-ui.png') });
  results.push({ label, firstRows, rows, dom, stats: stats.replace(/\s+/g, ' ').trim(), errors });
  await ctx.close();
}
await browser.close();
server.close();
for (const r of results) console.log(`${r.label}: ${r.stats} | first rows after ${r.firstRows} ms | ${r.rows} rows in DOM, ${r.dom} elements${r.errors.length ? ' | ERRORS ' + r.errors.join('; ') : ''}`);
