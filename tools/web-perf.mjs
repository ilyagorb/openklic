// How the map performs while it is moved: the built page (dist/site) in Chromium through
// Playwright, with every levering given opened at once. For a few views (all of them, then a
// dense spot at PMKL levels 12, 14, 15 and 16) it times a full frame, then drags the map and turns the
// wheel while it records every frame the browser shows and every long main-thread task.
//
//   node tools/web-perf.mjs <levering.zip | folder of zips ...>
//
// The numbers are for comparing before and after a change (CONTRIBUTING.md: put both in the
// commit message). Chromium runs headless with the GPU
// allowed; the WebGL renderer it reports is printed, since frames on a software rasteriser are
// slower than on a real graphics card. Playwright as in web-check.mjs (OPENKLIC_PLAYWRIGHT).

import { createReadStream, existsSync, readdirSync, statSync } from "node:fs";
import { createServer } from "node:http";
import { createRequire } from "node:module";
import { extname, join, resolve } from "node:path";

const root = resolve(new URL("..", import.meta.url).pathname.replace(/^\/([A-Za-z]:)/, "$1"), "dist", "site");
const modules = process.env.OPENKLIC_PLAYWRIGHT;
if (!modules) {
  console.error("set OPENKLIC_PLAYWRIGHT to a node_modules folder that has playwright");
  process.exit(2);
}
const { chromium } = createRequire(join(modules, "noop.js"))("playwright");
const TYPES = { ".html": "text/html", ".js": "text/javascript", ".css": "text/css", ".wasm": "application/wasm",
  ".svg": "image/svg+xml", ".zip": "application/zip" };
const server = createServer((req, res) => {
  const path = join(root, decodeURIComponent(new URL(req.url, "http://x").pathname));
  const file = existsSync(path) && statSync(path).isDirectory() ? join(path, "index.html") : path;
  if (!file.startsWith(root) || !existsSync(file)) { res.writeHead(404).end(); return; }
  res.writeHead(200, { "content-type": TYPES[extname(file)] ?? "application/octet-stream" });
  createReadStream(file).pipe(res);
});
await new Promise((r) => server.listen(0, "127.0.0.1", r));

const files = process.argv.slice(2).flatMap((p) => statSync(p).isDirectory()
  ? readdirSync(p).filter((f) => f.toLowerCase().endsWith(".zip")).sort().map((f) => join(p, f))
  : [p]);
if (!files.length) {
  console.error("usage: node tools/web-perf.mjs <levering.zip | folder of zips ...>");
  process.exit(2);
}

const browser = await chromium.launch({ args: ["--enable-gpu", "--ignore-gpu-blocklist", "--enable-unsafe-swiftshader"] });
const page = await browser.newPage({ viewport: { width: 1440, height: 900 } });
page.on("pageerror", (e) => console.error("page error:", e.message));
await page.goto(`http://127.0.0.1:${server.address().port}/`);
const gpu = await page.evaluate(() => {
  const gl = document.createElement("canvas").getContext("webgl2");
  const ext = gl?.getExtension("WEBGL_debug_renderer_info");
  return gl ? gl.getParameter(ext ? ext.UNMASKED_RENDERER_WEBGL : gl.RENDERER) : "no WebGL2";
});
console.log(`renderer: ${gpu}`);
await page.setInputFiles("#file", files);
await page.waitForFunction(() => !document.querySelector("#viewer").hidden && document.querySelector("#loading").hidden,
  null, { timeout: 300_000 });
await page.waitForTimeout(500);
const box = await page.locator("#map").boundingBox();
const cx = box.x + box.width / 2, cy = box.y + box.height / 2;

/** Frames and long tasks while `act` runs. */
async function frames(act) {
  await page.evaluate(() => {
    window.__frames = [];
    window.__long = [];
    window.__recording = true;
    // A recording of its own: the previous one's loop may not have seen its end yet, and two
    // loops would log every frame twice (gaps of 0 ms, frames counted double).
    const gen = (window.__gen = (window.__gen ?? 0) + 1);
    const tick = (t) => {
      if (!window.__recording || window.__gen !== gen) return;
      window.__frames.push(t);
      requestAnimationFrame(tick);
    };
    requestAnimationFrame(tick);
    window.__obs = new PerformanceObserver((l) => { for (const e of l.getEntries()) window.__long.push(e.duration); });
    window.__obs.observe({ type: "longtask" });
  });
  const t0 = Date.now();
  await act();
  const ms = Date.now() - t0;
  await page.waitForTimeout(400);   // the frame drawn when the hand rests
  return page.evaluate((ms) => {
    window.__recording = false;
    window.__obs.disconnect();
    const f = window.__frames, gaps = [];
    for (let i = 1; i < f.length; i++) gaps.push(f[i] - f[i - 1]);
    gaps.sort((a, b) => a - b);
    const q = (p) => (gaps.length ? gaps[Math.min(gaps.length - 1, Math.floor(p * gaps.length))] : 0);
    return { ms, frames: f.length, p50: q(0.5), p95: q(0.95), worst: gaps.at(-1) ?? 0,
      long: window.__long.length, longest: Math.max(0, ...window.__long) };
  }, ms);
}

const views = await page.evaluate(() => {
  const o = window.__map.data && document.title && JSON.parse(JSON.stringify({ b: null }));
  void o;
  const m = window.__map;
  const b = [Infinity, Infinity, -Infinity, -Infinity];
  for (let f = 0; f < m.data.n; f++) {
    if (!(m.data.bbox[f * 4] <= m.data.bbox[f * 4 + 2])) continue;
    b[0] = Math.min(b[0], m.data.bbox[f * 4]); b[1] = Math.min(b[1], m.data.bbox[f * 4 + 1]);
    b[2] = Math.max(b[2], m.data.bbox[f * 4 + 2]); b[3] = Math.max(b[3], m.data.bbox[f * 4 + 3]);
  }
  // The densest spot: the cell of a 50 m grid with the most features.
  const cells = new Map();
  for (let f = 0; f < m.data.n; f++) {
    const x = (m.data.bbox[f * 4] + m.data.bbox[f * 4 + 2]) / 2, y = (m.data.bbox[f * 4 + 1] + m.data.bbox[f * 4 + 3]) / 2;
    if (!isFinite(x)) continue;
    const k = `${Math.floor(x / 50)},${Math.floor(y / 50)}`;
    cells.set(k, (cells.get(k) ?? 0) + 1);
  }
  const [best] = [...cells].sort((a, b) => b[1] - a[1]);
  const [i, j] = best[0].split(",").map(Number);
  return { all: b, dense: [(i + 0.5) * 50, (j + 0.5) * 50], features: m.data.n };
});
console.log(`${files.length} leveringen, ${views.features} features drawn`);
if (process.env.OPENKLIC_PERF_ALL) {
  await page.evaluate(() => { for (const l of window.__map.data.layers) l.visible = true; });
  console.log("every layer on");
}

const rows = [];
for (const [label, set] of [
  ["all", (m, v) => m.fit(v.all)],
  ["level 12", (m, v) => { m.view.cx = v.dense[0]; m.view.cy = v.dense[1]; m.view.res = 3440.64 / 2 ** 12; }],
  ["level 14", (m, v) => { m.view.cx = v.dense[0]; m.view.cy = v.dense[1]; m.view.res = 3440.64 / 2 ** 14; }],
  ["level 15", (m, v) => { m.view.cx = v.dense[0]; m.view.cy = v.dense[1]; m.view.res = 3440.64 / 2 ** 15; }],
  ["level 16", (m, v) => { m.view.cx = v.dense[0]; m.view.cy = v.dense[1]; m.view.res = 3440.64 / 2 ** 16; }],
]) {
  await page.evaluate(([src, v]) => { (0, eval)(src)(window.__map, v); }, [set.toString(), views]);
  // A full frame, five times: the time the main thread is held for each.
  const full = await page.evaluate(() => {
    const m = window.__map, t = [];
    for (let i = 0; i < 5; i++) { m.render(); t.push(m.lastRenderMs); }
    t.sort((a, b) => a - b);
    return t[2];
  });
  const drag = await frames(async () => {
    // The middle button moves the map; the left one draws a selection box.
    await page.mouse.move(cx, cy);
    await page.mouse.down({ button: "middle" });
    for (let i = 1; i <= 40; i++) await page.mouse.move(cx + i * 8, cy + i * 4);
    await page.mouse.up({ button: "middle" });
  });
  const wheel = await frames(async () => {
    for (let i = 0; i < 8; i++) {
      await page.mouse.move(cx, cy);
      await page.mouse.wheel(0, i < 4 ? -120 : 120);
    }
  });
  rows.push({ label, full, drag, wheel });
}
await browser.close();
server.close();

const f = (x) => String(Math.round(x)).padStart(5);
console.log("\nview      | full frame | drag: frames  p50   p95 worst  long tasks (longest) | wheel: frames  p50   p95 worst  long tasks (longest)");
for (const r of rows) {
  console.log(`${r.label.padEnd(9)} | ${f(r.full)} ms   | ${f(r.drag.frames)} ${f(r.drag.p50)} ${f(r.drag.p95)} ${f(r.drag.worst)}  ${f(r.drag.long)} (${f(r.drag.longest)} ms)    | ${f(r.wheel.frames)} ${f(r.wheel.p50)} ${f(r.wheel.p95)} ${f(r.wheel.worst)}  ${f(r.wheel.long)} (${f(r.wheel.longest)} ms)`);
}
