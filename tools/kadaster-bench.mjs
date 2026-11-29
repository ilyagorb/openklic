// How long a levering takes to open in Kadaster's KLIC-viewer and in OpenKLIC, on this machine,
// from the same zip. The numbers behind the README's comparison.
//
//   node tools/kadaster-bench.mjs [runs] <levering.zip | folder of zips ...>
//
// Kadaster's viewer (the installed desktop app; OPENKLIC_KADASTER_VIEWER for another path) is
// started fresh for every run, through Playwright's Electron support. "Open zip" is clicked and
// the file dialog answered from the app's main process with a fresh copy of the zip in an empty
// folder, so the viewer has none of its own helper files from an earlier run. The clock runs from
// the click on "Download" to the dialog "Uitpakken KLIC-levering gelukt", plus two frames.
// OpenKLIC: dist/site in Chromium with a window (as a user has it), the zip given to the file
// input, the clock from there to the page's own "shown" condition (as web-check.mjs), plus two
// frames. Both windows are 1920 by 1040.
//
// What the viewer's time is made of (viewer 7.3.0): it does not read the GML.
// It sends the levering's id to Kadaster's server and downloads layers converted there, one at a
// time, with its processes nearly idle; without that server it does not open the levering at all.
// So its time depends on the network and on Kadaster's server, and every run counts the requests
// it made there, to say so beside the numbers.
//
// Runs leave nothing behind: the copies are made in a temporary folder and removed. Nothing of the
// viewer is copied or kept; it is only run. Playwright as in web-check.mjs (OPENKLIC_PLAYWRIGHT).

import { copyFileSync, createReadStream, existsSync, mkdirSync, mkdtempSync, readdirSync, rmSync, statSync } from "node:fs";
import { createServer } from "node:http";
import { createRequire } from "node:module";
import { tmpdir } from "node:os";
import { basename, extname, join, resolve } from "node:path";

const root = resolve(new URL("..", import.meta.url).pathname.replace(/^\/([A-Za-z]:)/, "$1"), "dist", "site");
const modules = process.env.OPENKLIC_PLAYWRIGHT;
if (!modules) {
  console.error("set OPENKLIC_PLAYWRIGHT to a node_modules folder that has playwright");
  process.exit(2);
}
const { _electron, chromium } = createRequire(join(modules, "noop.js"))("playwright");
const viewer = process.env.OPENKLIC_KADASTER_VIEWER ??
  "C:/Program Files/Kadaster KLIC-viewer team/Kadaster KLIC-viewer/Kadaster KLIC-viewer.exe";

const args = process.argv.slice(2);
const runs = /^\d+$/.test(args[0] ?? "") ? Number(args.shift()) : 3;
const files = args.flatMap((p) => statSync(p).isDirectory()
  ? readdirSync(p).filter((f) => f.toLowerCase().endsWith(".zip")).sort().map((f) => join(p, f))
  : [p]);
if (!files.length || !existsSync(viewer)) {
  console.error(existsSync(viewer) ? "usage: node tools/kadaster-bench.mjs [runs] <levering.zip | folder of zips ...>"
    : `Kadaster's KLIC-viewer is not at ${viewer} (OPENKLIC_KADASTER_VIEWER)`);
  process.exit(2);
}
const work = mkdtempSync(join(tmpdir(), "openklic-kadaster-bench-"));
const twoFrames = () => new Promise((r) => requestAnimationFrame(() => requestAnimationFrame(r)));

let viewerVersion = "?";
async function kadaster(zip, run) {
  const dir = join(work, `${run}`);
  rmSync(dir, { recursive: true, force: true });
  mkdirSync(dir);
  const copy = resolve(join(dir, basename(zip)));
  copyFileSync(zip, copy);
  const app = await _electron.launch({ executablePath: viewer, timeout: 60_000 });
  try {
    const win = await app.firstWindow();
    await win.setViewportSize({ width: 1920, height: 1040 });
    const open = win.getByText("Open zip", { exact: true });
    await open.waitFor({ timeout: 60_000 });
    await win.waitForTimeout(2000);   // the start page's own requests settled
    viewerVersion = await app.evaluate(({ dialog, app }, copy) => {
      dialog.showOpenDialogSync = () => [copy];
      return app.getVersion();
    }, copy);
    let server = 0;
    win.on("request", (r) => { if (/^https:\/\/service\d*\.kadaster\.nl\//.test(r.url())) server++; });
    await open.click();
    const go = win.getByRole("button", { name: "Download", exact: true });
    await go.waitFor();
    const t0 = Date.now();
    await go.click();
    await win.getByText("Uitpakken KLIC-levering gelukt").waitFor({ timeout: 600_000 });
    await win.evaluate(twoFrames);
    return { ms: Date.now() - t0, server };
  } finally {
    await app.close();
    rmSync(dir, { recursive: true, force: true });
  }
}

const TYPES = { ".html": "text/html", ".js": "text/javascript", ".css": "text/css", ".wasm": "application/wasm",
  ".svg": "image/svg+xml" };
const site = createServer((req, res) => {
  const path = join(root, decodeURIComponent(new URL(req.url, "http://x").pathname));
  const file = existsSync(path) && statSync(path).isDirectory() ? join(path, "index.html") : path;
  if (!file.startsWith(root) || !existsSync(file)) { res.writeHead(404).end(); return; }
  res.writeHead(200, { "content-type": TYPES[extname(file)] ?? "application/octet-stream" });
  createReadStream(file).pipe(res);
});
await new Promise((r) => site.listen(0, "127.0.0.1", r));
const origin = `http://127.0.0.1:${site.address().port}`;

async function openklic(zip) {
  const browser = await chromium.launch({ headless: false, args: ["--enable-gpu", "--ignore-gpu-blocklist"] });
  try {
    const page = await browser.newPage({ viewport: { width: 1920, height: 1040 } });
    let outside = 0;
    // PDOK's topografie, on from the start, is the one request allowed out; the map is drawn
    // without waiting for it.
    page.on("request", (r) => {
      const u = r.url();
      if (!u.startsWith(origin) && !/^(blob|data):/.test(u) && !u.startsWith("https://service.pdok.nl/")) outside++;
    });
    await page.goto(`${origin}/`);
    await page.waitForTimeout(2000);
    await page.evaluate(() => { window.__shown = document.title; });
    const t0 = Date.now();
    await page.setInputFiles("#file", [zip]);
    await page.waitForFunction(() => document.title !== window.__shown &&
      document.querySelector("#loading").hidden && !document.querySelector("#viewer").hidden, null, { timeout: 600_000 });
    await page.evaluate(twoFrames);
    return { ms: Date.now() - t0, outside };
  } finally {
    await browser.close();
  }
}

const median = (xs) => [...xs].sort((a, b) => a - b)[Math.floor(xs.length / 2)];
const s = (ms) => (ms / 1000).toFixed(ms < 1000 ? 2 : 1);
const rows = [];
for (const zip of files) {
  const k = [], o = [];
  let server = 0, outside = 0, failed = null;
  for (let run = 1; run <= runs && !failed; run++) {
    try {
      const a = await kadaster(zip, run);
      k.push(a.ms); server = Math.max(server, a.server);
    } catch (e) {
      failed = e.message.split("\n")[0];
    }
    const b = await openklic(zip);
    o.push(b.ms); outside += b.outside;
  }
  const mb = statSync(zip).size / 1e6;
  const row = { name: basename(zip), mb, k, o, server, outside, failed };
  rows.push(row);
  console.log(`${row.name} (${mb.toFixed(1)} MB): Kadaster ${failed ? `failed (${failed})` : `${k.map(s).join(" / ")} s`}` +
    ` | OpenKLIC ${o.map(s).join(" / ")} s` + (failed ? "" : ` | ${(median(k) / median(o)).toFixed(0)}x | ${server} requests to Kadaster`) +
    (outside ? ` | OpenKLIC made ${outside} outside requests` : ""));
}
site.close();
rmSync(work, { recursive: true, force: true });

const done = rows.filter((r) => !r.failed);
if (done.length) {
  const k = done.map((r) => median(r.k)), o = done.map((r) => median(r.o)), x = done.map((r) => median(r.k) / median(r.o));
  console.log(`\nKadaster KLIC-viewer ${viewerVersion}, ${done.length} leveringen of ${Math.min(...done.map((r) => r.mb)).toFixed(1)}` +
    ` to ${Math.max(...done.map((r) => r.mb)).toFixed(1)} MB, median of ${runs} runs each:`);
  console.log(`  Kadaster ${s(Math.min(...k))} to ${s(Math.max(...k))} s | OpenKLIC ${s(Math.min(...o))} to ${s(Math.max(...o))} s` +
    ` | ${Math.min(...x).toFixed(0)}x to ${Math.max(...x).toFixed(0)}x faster`);
}
if (rows.some((r) => r.failed)) console.log(`${rows.filter((r) => r.failed).length} leveringen did not open in Kadaster's viewer`);
if (rows.some((r) => r.outside)) { console.log("OpenKLIC made outside requests: that breaks a standing rule"); process.exitCode = 1; }
