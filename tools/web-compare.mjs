// Pictures of the map at the same spots from two builds of the page, for comparing how they draw:
// after a change to drawing, the new build against the last one.
// Opens the leveringen given, switches every layer on, and photographs the map at the densest
// spot at PMKL levels 11 to 17, and the whole extent. OPENKLIC_COMPARE_KIND (a map kind, such as
// `mantelbuis` or `eisvoorzorgsmaatregel`) takes the densest spot of that kind instead.
//
//   node tools/web-compare.mjs <out dir> <site dir A> <site dir B> <levering.zip | folder ...>
//
// Writes <out>/<A's folder name>-<view>.png and the same for B. The pictures are of real
// leveringen when the inputs are: keep <out> outside the repository. Playwright as in
// web-check.mjs (OPENKLIC_PLAYWRIGHT).

import { createReadStream, existsSync, mkdirSync, readdirSync, statSync } from "node:fs";
import { createServer } from "node:http";
import { createRequire } from "node:module";
import { basename, extname, join, resolve } from "node:path";

const [out, siteA, siteB, ...inputs] = process.argv.slice(2);
if (!inputs.length) {
  console.error("usage: node tools/web-compare.mjs <out dir> <site dir A> <site dir B> <leveringen ...>");
  process.exit(2);
}
const here = resolve(new URL("..", import.meta.url).pathname.replace(/^\/([A-Za-z]:)/, "$1"));
const modules = process.env.OPENKLIC_PLAYWRIGHT;
if (!modules) {
  console.error("set OPENKLIC_PLAYWRIGHT to a node_modules folder that has playwright");
  process.exit(2);
}
const { chromium } = createRequire(join(modules, "noop.js"))("playwright");
mkdirSync(out, { recursive: true });
const files = inputs.flatMap((p) => statSync(p).isDirectory()
  ? readdirSync(p).filter((f) => f.toLowerCase().endsWith(".zip")).sort().map((f) => join(p, f))
  : [p]);
const TYPES = { ".html": "text/html", ".js": "text/javascript", ".css": "text/css", ".wasm": "application/wasm",
  ".svg": "image/svg+xml", ".zip": "application/zip" };

const browser = await chromium.launch({ args: ["--enable-gpu", "--ignore-gpu-blocklist"] });
for (const site of [siteA, siteB]) {
  const root = resolve(site);
  const server = createServer((req, res) => {
    const path = join(root, decodeURIComponent(new URL(req.url, "http://x").pathname));
    const file = existsSync(path) && statSync(path).isDirectory() ? join(path, "index.html") : path;
    if (!file.startsWith(root) || !existsSync(file)) { res.writeHead(404).end(); return; }
    res.writeHead(200, { "content-type": TYPES[extname(file)] ?? "application/octet-stream" });
    createReadStream(file).pipe(res);
  });
  await new Promise((r) => server.listen(0, "127.0.0.1", r));
  const page = await browser.newPage({ viewport: { width: 1200, height: 800 } });
  page.on("pageerror", (e) => console.error(`${basename(root)}: page error: ${e.message}`));
  await page.goto(`http://127.0.0.1:${server.address().port}/`);
  await page.setInputFiles("#file", files);
  await page.waitForFunction(() => !document.querySelector("#viewer").hidden && document.querySelector("#loading").hidden,
    null, { timeout: 300_000 });
  const spot = await page.evaluate((kind) => {
    const m = window.__map, d = m.data;
    for (const l of d.layers) l.visible = true;
    const cells = new Map();
    for (let f = 0; f < d.n; f++) {
      if (kind && d.layers[d.layer[f]].kind !== kind) continue;
      const x = (d.bbox[f * 4] + d.bbox[f * 4 + 2]) / 2, y = (d.bbox[f * 4 + 1] + d.bbox[f * 4 + 3]) / 2;
      if (!isFinite(x)) continue;
      const k = `${Math.floor(x / 40)},${Math.floor(y / 40)}`;
      cells.set(k, (cells.get(k) ?? 0) + 1);
    }
    const [best] = [...cells].sort((a, b) => b[1] - a[1]);
    const [i, j] = best[0].split(",").map(Number);
    return [(i + 0.5) * 40, (j + 0.5) * 40];
  }, process.env.OPENKLIC_COMPARE_KIND ?? "");
  const map = page.locator(".map-wrap");
  for (const level of ["all", 11, 12, 13, 14, 15, 16, 17]) {
    await page.evaluate(([level, spot]) => {
      const m = window.__map;
      if (level === "all") {
        const d = m.data, b = [Infinity, Infinity, -Infinity, -Infinity];
        for (let f = 0; f < d.n; f++) {
          if (!(d.bbox[f * 4] <= d.bbox[f * 4 + 2])) continue;
          b[0] = Math.min(b[0], d.bbox[f * 4]); b[1] = Math.min(b[1], d.bbox[f * 4 + 1]);
          b[2] = Math.max(b[2], d.bbox[f * 4 + 2]); b[3] = Math.max(b[3], d.bbox[f * 4 + 3]);
        }
        m.fit(b);
      } else {
        m.view.cx = spot[0];
        m.view.cy = spot[1];
        m.view.res = 3440.64 / 2 ** level;
      }
      m.render();
    }, [level, spot]);
    await page.waitForTimeout(300);
    await map.screenshot({ path: join(out, `${basename(root)}-${level}.png`) });
  }
  await page.close();
  server.close();
}
await browser.close();
console.log(`pictures in ${out}`);
