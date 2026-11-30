// Checks the built page (dist/site) in a real browser, headless Chromium through Playwright:
// it opens the welcome page (its logo played to the end, the footer at a tall window's bottom)
// and the example levering, then, given paths, all those leveringen
// at once as a user selects them; works the map (the card or the list on a cable, the details
// opened from the card's header and last line, beside the list too, a click and
// the chooser, the details over the map with the documents last and a layer hidden and undone, a double click, a selection box, moving with the middle
// and the right button), works the side panel's tabs (dragging over layer rows, a right-click on a row and on a group, a group's box, a
// row under the pointer, a levering's details, closing one), takes every download from the menu
// and a GeoPackage in PMKL's look, and switches the maps on. It fails
// on a console error, on words index.html writes that strings.js does not, on a request from the
// welcome page, on a request that leaves the site for
// anyone but PDOK's tiles, on a
// levering the page cannot show, or on a download that is not what it says or not named for the
// day it is made (`KLIC_<date>`, the files in it too, apart each levering's by its
// KLIC-meldnummer). It prints the time
// to read and draw, the longest main-thread task and the JavaScript heap, and writes screenshots
// outside the repository.
//
//   node tools/web-check.mjs [levering.zip | folder of zips ...]
//
// Playwright is found through OPENKLIC_PLAYWRIGHT (a node_modules folder that has it). Screenshots and downloads go to
// OPENKLIC_WEB_OUT, by default the system's temp folder: a real levering's map never enters the
// repository.

import { createReadStream, existsSync, mkdirSync, readdirSync, readFileSync, statSync, writeFileSync } from "node:fs";
import { createServer } from "node:http";
import { createRequire } from "node:module";
import { DatabaseSync } from "node:sqlite";
import { tmpdir } from "node:os";
import { extname, join, resolve } from "node:path";
import { pathToFileURL } from "node:url";
import { readZip } from "./zip-read.mjs";

const root = resolve(new URL("..", import.meta.url).pathname.replace(/^\/([A-Za-z]:)/, "$1"), "dist", "site");
const modules = process.env.OPENKLIC_PLAYWRIGHT;
if (!modules) {
  console.error("set OPENKLIC_PLAYWRIGHT to a node_modules folder that has playwright");
  process.exit(2);
}
const { chromium } = createRequire(join(modules, "noop.js"))("playwright");
const out = process.env.OPENKLIC_WEB_OUT ?? join(tmpdir(), "openklic-web-check");
mkdirSync(out, { recursive: true });

const TYPES = { ".html": "text/html", ".js": "text/javascript", ".css": "text/css", ".wasm": "application/wasm",
  ".svg": "image/svg+xml", ".zip": "application/zip", ".json": "application/json" };

const server = createServer((req, res) => {
  const path = join(root, decodeURIComponent(new URL(req.url, "http://x").pathname));
  const file = existsSync(path) && statSync(path).isDirectory() ? join(path, "index.html") : path;
  if (!file.startsWith(root) || !existsSync(file)) {
    res.writeHead(404).end();
    return;
  }
  res.writeHead(200, { "content-type": TYPES[extname(file)] ?? "application/octet-stream" });
  createReadStream(file).pipe(res);
});
await new Promise((r) => server.listen(0, "127.0.0.1", r));
const site = `http://127.0.0.1:${server.address().port}/`;

// The GPU, as a user's browser has it: without it headless Chromium draws WebGL in software,
// which turns every redraw on the corpus into a second and every timing here into noise.
const browser = await chromium.launch({ args: ["--enable-gpu", "--ignore-gpu-blocklist", "--enable-unsafe-swiftshader"] });
const page = await browser.newPage({ viewport: { width: 1440, height: 900 }, acceptDownloads: true });
/** Opens the download menu unless it is open: it stays open after a download. */
const openDownloads = async () => {
  if (await page.locator("#download-menu").isHidden()) await page.click("#download-button");
};
const problems = [];
const outside = [];
const isPdok = (u) => u.startsWith("https://service.pdok.nl/");
page.on("console", (m) => {
  if (m.type() === "error") problems.push(`console: ${m.text()}`);
  else if (m.type() === "warning") console.log(`   (warning) ${m.text()}`);
});
page.on("pageerror", (e) => problems.push(`page error: ${e.message}`));
page.on("request", (r) => { if (!r.url().startsWith(site) && !r.url().startsWith("blob:") && !r.url().startsWith("data:")) outside.push(r.url()); });
await page.addInitScript(() => {
  window.__longest = 0;
  // When the pointer last moved and when a hover card last appeared, timed in the page.
  document.addEventListener("pointermove", () => { window.__lastMove = performance.now(); }, true);
  new MutationObserver((list) => {
    if (list.some((m) => [...m.addedNodes].some((n) => n.classList?.contains("hover-card")))) window.__cardAt = performance.now();
  }).observe(document, { childList: true, subtree: true });
  new PerformanceObserver((l) => {
    for (const e of l.getEntries()) window.__longest = Math.max(window.__longest, e.duration);
  }).observe({ type: "longtask", buffered: true });
});
const cdp = await page.context().newCDPSession(page);
await cdp.send("Performance.enable");
const heapMb = async () => {
  const { metrics } = await cdp.send("Performance.getMetrics");
  return Math.round(metrics.find((m) => m.name === "JSHeapUsedSize").value / 1e6);
};
const offRows = (scope) => page.locator(`${scope} .drag-row.off`).count();

await page.goto(site);
await page.screenshot({ path: join(out, "welcome-start.png") });
// The logo plays for about nine seconds: until the name is written in full.
await page.waitForFunction(() => {
  const svg = document.getElementById("intro");
  const clip = svg?.querySelector("clipPath rect"), word = svg?.querySelector("text");
  return clip && word && Number(clip.getAttribute("width")) >= word.getComputedTextLength();
}, null, { timeout: 15_000 }).catch(() => {});
await page.screenshot({ path: join(out, "welcome.png"), fullPage: true });
{
  // The logo played to its end: the name written in full beside the tile.
  const logo = await page.evaluate(() => {
    const svg = document.getElementById("intro");
    const word = svg?.querySelector("text");
    const clip = svg?.querySelector("clipPath rect");
    return svg ? { children: svg.childElementCount, reveal: Number(clip?.getAttribute("width")), word: word?.getComputedTextLength() } : null;
  });
  if (!logo || logo.children < 5 || !(logo.reveal >= logo.word)) problems.push(`the welcome logo did not play to its end: ${JSON.stringify(logo)}`);
  // On a tall window the footer is at its bottom, not in the middle.
  await page.setViewportSize({ width: 1440, height: 2000 });
  const gap = await page.evaluate(() => innerHeight - document.querySelector(".site-footer").getBoundingClientRect().bottom);
  if (Math.abs(gap) > 1) problems.push(`on a tall window the footer ends ${gap} px above the bottom`);
  await page.screenshot({ path: join(out, "welcome-tall.png") });
  await page.setViewportSize({ width: 1440, height: 900 });
}
if (outside.length) problems.push(`the welcome page asked ${outside.length} requests outside the site: ${outside.slice(0, 3).join(", ")}`);
{
  // The words written in index.html for readers that do not run the page are strings.js's words,
  // and the error dialog's title is not among them.
  const { T } = await import(pathToFileURL(join(root, "js", "strings.js")).href);
  const html = readFileSync(join(root, "index.html"), "utf8");
  for (const [, key, text] of html.matchAll(/data-t="([\w.]+)"[^>]*>([^<]*)</g)) {
    const want = key.split(".").reduce((o, k) => o?.[k], T);
    if (text.trim() && text !== want) problems.push(`index.html writes "${text}" for ${key}; strings.js says "${want}"`);
  }
  if (!/id="error-title"[^>]*><\//.test(html)) problems.push("index.html writes a title in the error dialog");
}
await page.goto(site);

/** Where a feature of `kind` drawn now lies on the map, away from its edges: the middle of a
 *  segment, in the canvas' own pixels. */
const spotOf = (kind) => page.evaluate((kind) => {
  const m = window.__map, d = m.data;
  for (let f = 0; f < d.n; f++) {
    if (d.layers[d.layer[f]].kind !== kind || !m.shown(f, m.level)) continue;
    for (let p = d.first[f]; p < d.first[f + 1]; p++) {
      const s = d.parts[p * 4 + 2], c = d.parts[p * 4 + 3];
      if (c < 2) continue;
      const [sx, sy] = m.toScreen((d.coords[s * 2] + d.coords[s * 2 + 2]) / 2, (d.coords[s * 2 + 1] + d.coords[s * 2 + 3]) / 2);
      if (sx > 40 && sx < m.w - 40 && sy > 40 && sy < m.h - 40) return [sx, sy];
    }
  }
  return null;
}, kind);

/** Opens the details from the card's head or foot (`part`), as a click on its object does. The
 *  pointer goes onto the card, from the list beside it a few pixels at a time as a hand moves (a
 *  gap of map between them would close a list that resting opened); the card stays and lights
 *  its object. The click shows that one object in the panel, and the card and the list go. `reach` brings up a card and says where the pointer is then.
 *  Returns whether it worked; the selection is cleared again after. */
async function openFromCard(label, part, reach) {
  const what = `${label}: clicking the card's ${part === "head" ? "header" : "last line"}`;
  const from = await reach();
  if (!from) {
    problems.push(`${what}: no card came up to click`);
    return false;
  }
  const cb = await page.locator(".hover-card").boundingBox();
  const y = Math.max(cb.y + 6, Math.min(from.at[1], cb.y + cb.height - 6));
  const to = [cb.x + cb.width / 2, y];
  const steps = from.beside ? Math.ceil(Math.hypot(to[0] - from.at[0], to[1] - from.at[1]) / 4) : 1;
  await page.mouse.move(to[0], to[1], { steps });
  await page.waitForTimeout(500);   // past the grace the card and a list opened by resting give
  if (!(await page.isVisible(".hover-card"))) {
    problems.push(`${what}: the card went when the pointer moved onto it`);
    return false;
  }
  const i = await page.evaluate(() => window.__map.hovered);
  const head = (await page.textContent(".hover-card .card-head")).trim();
  if (i < 0) problems.push(`${what}: the card under the pointer does not light its object`);
  await page.hover(`.hover-card .card-${part}`);
  await page.screenshot({ path: join(out, `${label}-card-${part}-hover.png`), clip: await page.locator(".hover-card").boundingBox() });
  await page.click(`.hover-card .card-${part}`);
  await page.waitForTimeout(300);
  const after = await page.evaluate(() => ({
    card: !!document.querySelector(".hover-card"),
    chooser: !!document.querySelector(".chooser"),
    detail: !document.querySelector("#detail").hidden,
    selected: [...window.__map.selection],
    title: document.querySelector("#detail .detail-head h2")?.textContent.trim() ?? null,
  }));
  const wrong = [];
  if (!after.detail) wrong.push("did not open the details");
  if (after.selected.length !== 1 || (i >= 0 && after.selected[0] !== i)) wrong.push(`selected [${after.selected}], not its object ${i}`);
  if (after.detail && after.title !== head) wrong.push(`showed the details of "${after.title}", not of "${head}"`);
  if (after.card) wrong.push("left the card open");
  if (after.chooser) wrong.push("left the list open");
  if (wrong.length) problems.push(`${what}: ${wrong.join("; ")}`);
  await page.screenshot({ path: join(out, `${label}-card-${part}.png`) });
  await page.keyboard.press("Escape");
  return !wrong.length;
}

/** The map as a user works it: resting on a cable shows its card; a click takes it (or opens the
 *  chooser, when more lie within reach); a double click clears the selection without zooming; a
 *  box from left to right selects many; the middle and right buttons move the map. Returns whether a
 *  click showed the details. */
async function workMap(label) {
  const box = await page.locator("#map").boundingBox();
  const view = () => page.evaluate(() => ({ ...window.__map.view, selected: window.__map.selection.size }));
  const spot = await spotOf("kabel");
  let detail = false;
  if (!spot) {
    problems.push(`${label}: no cable in view to click`);
  } else {
    const [x, y] = [box.x + spot[0], box.y + spot[1]];
    await page.mouse.move(x - 30, y - 30);
    await page.mouse.move(x, y, { steps: 4 });
    // Resting on it: its card, or with more lines or points within reach the list of them.
    const shown = await page.waitForSelector(".hover-card, .chooser", { timeout: 3000 }).then(() => true, () => false);
    const listed = await page.locator(".chooser-item").count();
    let cardText = "";
    if (!shown) problems.push(`${label}: neither a card nor a list while the pointer rests on a cable`);
    else if (listed) cardText = `a list of ${listed}`;
    else {
      const ms = await page.evaluate(() => Math.round(window.__cardAt - window.__lastMove));
      cardText = `${(await page.textContent(".hover-card")).slice(0, 60)}… after ${ms} ms`;
    }
    await page.screenshot({ path: join(out, `${label}-hover.png`) });
    if (listed) {
      // An entry under the pointer shows its card beside the list.
      await page.locator(".chooser-item").first().hover();
      if (!(await page.waitForSelector(".hover-card", { timeout: 3000 }).then(() => true, () => false))) {
        problems.push(`${label}: an entry of the list under the pointer showed no card`);
      }
      await page.screenshot({ path: join(out, `${label}-hover-list.png`) });
      await page.mouse.move(x, y);
    }
    // The card's header and its last line open the details, from a card at the cable or beside
    // the list resting opened.
    const opened = [];
    if (shown) {
      const rest = async () => {
        await page.mouse.move(x - 30, y - 30);
        await page.mouse.move(x, y, { steps: 4 });
        if (!(await page.waitForSelector(".hover-card, .chooser", { timeout: 3000 }).then(() => true, () => false))) return null;
        if (!(await page.locator(".chooser-item").count())) return { at: [x, y] };
        const item = page.locator(".chooser-item").first();
        await item.hover();
        const b = await item.boundingBox();
        return page.waitForSelector(".hover-card", { timeout: 3000 })
          .then(() => ({ at: [b.x + b.width / 2, b.y + b.height / 2], beside: true }), () => null);
      };
      for (const part of ["head", "foot"]) if (await openFromCard(label, part, rest)) opened.push(listed ? `${part} beside the list` : part);
      await page.mouse.move(x, y);
    }
    const mapBefore = await page.locator("#map").boundingBox();
    await page.mouse.click(x, y);
    await page.waitForTimeout(300);
    const chooser = await page.locator(".chooser-item").count();
    if (chooser) {
      if (chooser < 2) problems.push(`${label}: a chooser with ${chooser} entry`);
      await page.locator(".chooser-item").nth(1).hover();
      await page.waitForTimeout(300);
      await page.screenshot({ path: join(out, `${label}-chooser.png`) });
      // The card beside a list a click opened: its header takes that entry; a click brings the
      // list back for the rest.
      const item = await page.locator(".chooser-item").nth(1).boundingBox();
      if (await openFromCard(label, "head", async () => (await page.isVisible(".hover-card"))
        ? { at: [item.x + item.width / 2, item.y + item.height / 2], beside: true } : null)) opened.push("head beside the chooser");
      await page.mouse.click(x, y);
      await page.waitForTimeout(300);
      if (await page.locator(".chooser-item").count()) await page.locator(".chooser-item").first().click();
      else problems.push(`${label}: a second click at the same place opened no chooser`);
      await page.waitForTimeout(300);
    }
    detail = await page.isVisible("#detail");
    // The details lie over the map: it keeps its size.
    const mapAfter = await page.locator("#map").boundingBox();
    if (detail && mapAfter.width !== mapBefore.width) problems.push(`${label}: the details made the map ${mapBefore.width - mapAfter.width} px narrower`);
    await page.screenshot({ path: join(out, `${label}-click.png`) });
    if (detail) {
      // The documents come last, after the properties.
      const last = await page.evaluate(() => document.querySelector("#detail-body > section:last-of-type")?.className);
      if (last !== "detail-docs") problems.push(`${label}: the details end with "${last}", not the documents`);
      // "Laag verbergen" hides the layer and stays pressed, its text unchanged; pressed again,
      // it puts the layer back.
      const hide = page.locator("#detail .detail-actions button").nth(1);
      const name = await hide.textContent();
      const layersOn = () => page.evaluate(() => window.__map.data.layers.filter((l) => l.visible).length);
      const on = await layersOn();
      await hide.click();
      const hidden = on - await layersOn(), pressed = await hide.getAttribute("aria-pressed"), pressedText = await hide.textContent();
      await hide.click();
      const back = await layersOn(), released = await hide.getAttribute("aria-pressed");
      if (hidden !== 1 || pressed !== "true" || pressedText !== name || back !== on || released !== "false") {
        problems.push(`${label}: "${name}" hid ${hidden} layers, pressed=${pressed}, read "${pressedText}"; pressed again it left ${back} of ${on} on, pressed=${released}`);
      }
    }
    const before = await view();
    await page.mouse.dblclick(x, y);
    await page.waitForTimeout(300);
    const after = await view();
    if (after.res !== before.res) problems.push(`${label}: a double click zoomed`);
    if (after.selected || await page.isVisible("#detail")) problems.push(`${label}: a double click left the selection`);
    console.log(`   rest: ${cardText} | click: ${chooser ? `a chooser of ${chooser}` : "one feature"}, details ${detail} | details from the card: ${opened.join(", ") || "none"}`);
  }
  // A box from left to right over the middle: many features, listed in the panel.
  await page.mouse.move(box.x + box.width * 0.3, box.y + box.height * 0.3);
  await page.mouse.down();
  await page.mouse.move(box.x + box.width * 0.6, box.y + box.height * 0.6, { steps: 8 });
  await page.screenshot({ path: join(out, `${label}-box.png`) });
  await page.mouse.up();
  await page.waitForTimeout(400);
  const boxed = (await view()).selected;
  await page.screenshot({ path: join(out, `${label}-box-selected.png`) });
  if (boxed > 1 && !(await page.isVisible("#detail .sel-list"))) problems.push(`${label}: a box of ${boxed} showed no list`);
  await page.keyboard.press("Escape");
  if ((await view()).selected) problems.push(`${label}: Esc left the selection`);
  // The left button did not move the map; the middle and the right one do.
  const moved = {};
  for (const button of ["middle", "right"]) {
    const v0 = await view();
    await page.mouse.move(box.x + box.width / 2, box.y + box.height / 2);
    await page.mouse.down({ button });
    await page.mouse.move(box.x + box.width / 2 + 120, box.y + box.height / 2 + 60, { steps: 6 });
    await page.mouse.up({ button });
    const v1 = await view();
    if (v0.cx === v1.cx) problems.push(`${label}: the ${button} button did not move the map`);
    if (v1.selected) problems.push(`${label}: a drag with the ${button} button selected`);
    moved[button] = Math.round(v0.cx - v1.cx);
  }
  console.log(`   box: ${boxed} selected | moved the map ${moved.middle} m with the middle button, ${moved.right} m with the right`);
  return detail;
}

async function show(label, open) {
  const t0 = Date.now();
  await page.evaluate(() => { window.__longest = 0; window.__shown = document.title; });
  await open();
  await page.waitForFunction(() => document.title !== window.__shown &&
    document.querySelector("#loading").hidden && !document.querySelector("#viewer").hidden,
    null, { timeout: 300_000 });
  await page.waitForTimeout(400);
  const ms = Date.now() - t0;
  const name = await page.textContent("#levering-name");
  const leveringen = await page.locator("#panel-leveringen .drag-row").count();
  if (!(await page.isVisible("#panel-lagen"))) problems.push(`${label}: the page did not open on the Lagen tab`);
  const longest = await page.evaluate(() => Math.round(window.__longest));
  await page.screenshot({ path: join(out, `${label}.png`) });
  const detail = await workMap(label);
  // At street level (PMKL level 16), where labels, dimensions and symbols show.
  for (let i = 0; i < 3; i++) await page.click("#zoom-in");
  await page.waitForTimeout(500);
  await page.screenshot({ path: join(out, `${label}-street.png`) });
  // A cable there: its card, as the pointer rests on it.
  const near = await spotOf("kabel");
  if (near) {
    const box = await page.locator("#map").boundingBox();
    await page.mouse.move(box.x + near[0], box.y + near[1]);
    await page.waitForTimeout(800);
    await page.screenshot({ path: join(out, `${label}-street-hover.png`) });
    await page.mouse.move(box.x + 5, box.y + box.height - 5);
  }
  const t = await page.evaluate(() => window.__timings ?? {});
  const r = (x) => Math.round(x ?? 0);
  console.log(`${label}: ${name} | ${leveringen} leveringen | shown in ${ms} ms | longest task ${longest} ms | page heap ${await heapMb()} MB | engine memory ${t.engineMb} MB | detail on click: ${detail}`);
  console.log(`   files read ${r(t.read)} ms, engine reading ${r(t.add)} ms, combining ${r(t.combine)} ms, drawing ${r(t.show)} ms`);
}

// The synthetic levering build-web.sh zips beside the site.
await show("example", () => page.setInputFiles("#file", resolve(root, "..", "example", "Levering_99S0000001_1.zip")));

const files = process.argv.slice(2).flatMap((p) => statSync(p).isDirectory()
  ? readdirSync(p).filter((f) => f.toLowerCase().endsWith(".zip")).sort().map((f) => join(p, f))
  : [p]);
if (files.length) await show(files.length === 1 ? "levering" : `${files.length}-leveringen`, () => page.setInputFiles("#file", files));

// Each tab, as the user sees it with everything open.
if (await page.isVisible("#detail")) await page.click("#detail-close");
for (const tab of ["netbeheerders", "leveringen", "lagen"]) {
  await page.click(`#tab-${tab}`);
  if (!(await page.isVisible(`#panel-${tab}`))) problems.push(`the ${tab} tab did not show its panel`);
  if (tab === "netbeheerders") await page.locator("#panel-netbeheerders .drag-row .icon-button").first().click();
  await page.waitForTimeout(150);
  await page.screenshot({ path: join(out, `tab-${tab}.png`) });
}
const tabLines = () => page.evaluate(() => new Set([...document.querySelectorAll(".tabs [role=tab]")].map((b) => b.offsetTop)).size);
if (await tabLines() !== 1) problems.push(`the tabs take ${await tabLines()} lines`);

// The layer rows: a drag over four of them turns them off together; a right-click keeps one.
const rows = page.locator("#panel-lagen .drag-row");
const before = await offRows("#panel-lagen");
// The rows the drag passes that are on now (Annotatie and Maatvoering start off).
const wasOn = await page.evaluate(() => [...document.querySelectorAll("#panel-lagen .drag-row")]
  .slice(0, 4).filter((r) => !r.classList.contains("off")).length);
await rows.nth(3).scrollIntoViewIfNeeded();
const first = await rows.nth(0).boundingBox();
const fourth = await rows.nth(3).boundingBox();
await page.mouse.move(first.x + 40, first.y + first.height / 2);
await page.mouse.down();
await page.mouse.move(fourth.x + 40, fourth.y + fourth.height / 2, { steps: 6 });
await page.mouse.up();
const dragged = await offRows("#panel-lagen") - before;
if (dragged !== wasOn) problems.push(`a drag over four layer rows, ${wasOn} of them on, turned ${dragged} off`);
await page.screenshot({ path: join(out, "layers-drag.png") });
await rows.nth(1).click({ button: "right" });
const shownAfterSolo = (await rows.count()) - (await offRows("#panel-lagen"));
if (shownAfterSolo !== 1) problems.push(`a right-click left ${shownAfterSolo} layers on`);
await page.screenshot({ path: join(out, "layers-solo.png") });
await page.click("#panel-lagen .panel-tools button:nth-child(3)");   // Standaard
// A group's box: everything in the group off, then on again.
const group = page.locator("#panel-lagen .layer-group").first();
const inGroup = await group.locator(".drag-row").count();
await group.locator(".group-box").click();
const groupOff = await group.locator(".drag-row.off").count();
await group.locator(".group-box").click();
const groupOn = inGroup - await group.locator(".drag-row.off").count();
if (groupOff !== inGroup || groupOn !== inGroup) problems.push(`a group's box turned ${groupOff} of ${inGroup} off and ${groupOn} on again`);
if (!(await group.evaluate((g) => g.open))) problems.push("a click on a group's box folded the group");
// A right-click on a group's heading keeps only that group; a second one turns everything on.
await group.locator(".group-name").click({ button: "right" });
const soloGroup = { inside: inGroup - await group.locator(".drag-row.off").count(), outside: (await rows.count()) - inGroup - (await offRows("#panel-lagen")) };
await group.locator(".group-name").click({ button: "right" });
const allAgain = await offRows("#panel-lagen");
if (soloGroup.inside !== inGroup || soloGroup.outside !== 0 || allAgain) {
  problems.push(`a right-click on a group left ${soloGroup.inside} of its ${inGroup} rows and ${soloGroup.outside} others on; a second left ${allAgain} off`);
}
await page.click("#panel-lagen .panel-tools button:nth-child(3)");   // Standaard
// A row under the pointer brings its layer forward; leaving the panel lets it go.
await rows.nth(0).hover();
const focused = await page.evaluate(() => window.__map.focus?.type);
await page.screenshot({ path: join(out, "layers-hover.png") });
await page.mouse.move(800, 400);
const unfocused = await page.evaluate(() => window.__map.focus);
if (focused !== "layer" || unfocused) problems.push(`a layer row under the pointer: focus ${focused}, after leaving ${JSON.stringify(unfocused)}`);
console.log(`layers: a drag turned ${dragged} off, a right-click left ${shownAfterSolo} on, a group's box switched ${inGroup} rows, a row under the pointer focused: ${focused}`);

// A levering's details, with its files, in the Leveringen tab.
await page.click("#tab-leveringen");
await page.locator("#panel-leveringen .drag-row").last().locator(".icon-button").first().click();
await page.waitForTimeout(600);
await page.screenshot({ path: join(out, "levering-info.png") });
if (!(await page.isVisible("#levering-detail .facts"))) problems.push("a levering's details did not open");
// A document of the levering, in the viewer: unpacked from its zip, which the page hands the
// engine again, shown, and saved. A levering whose records name no file shows no button, which
// is a problem; the synthetic example names files its zip does not hold, so for it only the
// viewer opens.
const docsButton = page.locator("#levering-detail .docs-open");
if (!(await docsButton.count())) {
  problems.push("a levering's details show no documents");
} else {
  await docsButton.click();
  await page.click("#docs .docs-tools .tool-button");   // Alles uitklappen
  // The list shows a title read from the file's name; the icon says what the file is.
  const pdf = page.locator("#docs .doc-item").filter({ has: page.locator(".doc-icon", { hasText: "PDF" }) }).filter({ hasNotText: "ontbreekt" }).first();
  if (!(await pdf.count())) {
    console.log("document of the levering: none of its PDFs is in its zip, the viewer opened");
  } else {
    await pdf.click();
    await page.waitForTimeout(600);
    const frame = await page.evaluate(() => document.querySelector("#docs .docs-frame")?.src ?? "");
    if (!frame.startsWith("blob:")) problems.push(`a PDF of the levering is not shown in the viewer: ${frame}`);
    await page.screenshot({ path: join(out, "documents.png") });
    const [d] = await Promise.all([page.waitForEvent("download", { timeout: 60_000 }), page.click("#docs .docs-save")]);
    const path = join(out, d.suggestedFilename());
    await d.saveAs(path);
    const head = readFileSync(path).subarray(0, 4).toString("latin1");
    if (head !== "%PDF") problems.push(`a document of the levering is not a PDF: ${JSON.stringify(head)}`);
    // Saved under the name it has in the levering, not under the title the viewer gives it.
    const title = await page.textContent("#docs .docs-view-head h3");
    if (!/\.pdf$/i.test(d.suggestedFilename()) || d.suggestedFilename() === title) problems.push(`a document titled "${title}" was saved as ${d.suggestedFilename()}`);
    console.log(`document of the levering: "${title}", saved as ${d.suggestedFilename()}, ${head}, shown in a frame`);
  }
  await page.keyboard.press("Escape");
  if (await page.evaluate(() => document.querySelector("#docs").open)) problems.push("Esc did not close the documents");
  // A click beside the viewer closes it too; one inside does not.
  await page.click("#docs-button");
  await page.waitForTimeout(300);
  await page.click("#docs .docs-head");
  if (!(await page.evaluate(() => document.querySelector("#docs").open))) problems.push("a click inside the documents closed them");
  await page.mouse.click(4, 4);
  await page.waitForTimeout(200);
  if (await page.evaluate(() => document.querySelector("#docs").open)) problems.push("a click beside the documents did not close them");
}

// Every download is what it says: QGIS zip, ArcGIS zip, shapefile zip, DXF, documents; and is
// named for today, by this machine's clock as the page's: `KLIC_2026-11-28_qgis.zip`.
const isGpkg = (b) => b.subarray(0, 16).toString("latin1") === "SQLite format 3\0";
const checks = {
  0: (b) => b.subarray(0, 2).toString("latin1") === "PK",
  1: (b) => b.subarray(0, 2).toString("latin1") === "PK",
  2: (b) => b.subarray(0, 2).toString("latin1") === "PK",
  3: (b) => b.toString("latin1", 0, 4000).includes("AC1018"),
  4: (b) => b.subarray(0, 2).toString("latin1") === "PK",
};
const today = (() => {
  const d = new Date(), two = (n) => String(n).padStart(2, "0");
  return `KLIC_${d.getFullYear()}-${two(d.getMonth() + 1)}-${two(d.getDate())}`;
})();
const named = ["_qgis.zip", "_arcgis.zip", "_shapefile.zip", ".dxf", "_documenten.zip"].map((ext) => today + ext);
const ORDER = ["qgis", "arcgis", "shapefile", "dxf", "documenten"];
/** The GeoPackage of a QGIS or ArcGIS zip, written beside it: its path. */
const gpkgOf = (zipPath) => {
  const files = readZip(readFileSync(zipPath));
  const name = [...files.keys()].find((n) => n.endsWith(".gpkg"));
  const path = `${zipPath}.gpkg`;
  writeFileSync(path, files.get(name).data());
  return path;
};
/** In the open download menu: choose `format`, then press Downloaden. */
const downloadAs = async (format) => {
  await page.click(`#download-menu .format-option[data-format=${format}]`);
  await page.click("#download-menu .download-go");
};
const saved = [];
for (let i = 0; i < Object.keys(checks).length; i++) {
  await openDownloads();
  const t0 = Date.now();
  const [download] = await Promise.all([
    page.waitForEvent("download", { timeout: 300_000 }),
    downloadAs(ORDER[i]),
  ]);
  const path = join(out, download.suggestedFilename());
  await download.saveAs(path);
  saved[i] = path;
  const bytes = readFileSync(path);
  if (!checks[i](bytes)) problems.push(`download ${download.suggestedFilename()} is not what it says`);
  if (download.suggestedFilename() !== named[i]) problems.push(`download ${download.suggestedFilename()} is not named ${named[i]}`);
  console.log(`download: ${download.suggestedFilename()}, ${(bytes.length / 1e6).toFixed(1)} MB in ${Date.now() - t0} ms`);
}
// Inside, the files are named as the download: the ArcGIS zip's GeoPackage and layer file, the
// layer file reading that GeoPackage, the shapefile zip's layer file.
{
  const arcgisFiles = readZip(readFileSync(saved[1]));
  const lyrx = arcgisFiles.get(`${today}.lyrx`)?.data().toString("utf8") ?? "";
  if (!arcgisFiles.has(`${today}.gpkg`) || !lyrx) problems.push(`the ArcGIS zip holds ${[...arcgisFiles.keys()].join(", ")}, not ${today}.gpkg and ${today}.lyrx`);
  else if (!lyrx.includes(`DATABASE=${today}.gpkg`)) problems.push(`the ArcGIS layer file does not read ${today}.gpkg`);
  const qgisFiles = readZip(readFileSync(saved[0]));
  const qgs = qgisFiles.get(`${today}.qgs`)?.data().toString("utf8") ?? "";
  if (!isGpkg(qgisFiles.get(`${today}.gpkg`)?.data() ?? Buffer.alloc(0)) || !qgs || !qgisFiles.has("LEESMIJ.txt")) problems.push(`the QGIS zip holds ${[...qgisFiles.keys()].join(", ")}`);
  else if (!qgs.includes(`./${today}.gpkg|layername=`) || !qgs.includes("<relation ")) problems.push("the QGIS project does not read its GeoPackage, or has no relations");
  const shpFiles = readZip(readFileSync(saved[2]));
  if (!shpFiles.has(`${today}.lyrx`)) problems.push(`the shapefile zip has no ${today}.lyrx`);
  console.log(`names: ${named.join(", ")}; in the ArcGIS zip ${[...arcgisFiles.keys()].join(", ")}`);
}
// The same GeoPackage in PMKL's look: another style in it, the same data.
{
  await openDownloads();
  // The look is offered for a format with a style, not for the documents alone.
  await page.click("#download-menu .format-option[data-format=qgis]");
  await page.click("#download-menu .segment[data-look=pmkl]");
  await page.screenshot({ path: join(out, "download-menu.png") });
  const [download] = await Promise.all([
    page.waitForEvent("download", { timeout: 300_000 }),
    downloadAs("qgis"),
  ]);
  const path = join(out, `pmkl-${download.suggestedFilename()}`);
  await download.saveAs(path);
  const pmkl = readFileSync(path);
  if (!isGpkg(readFileSync(gpkgOf(path))) || readFileSync(gpkgOf(path)).equals(readFileSync(gpkgOf(join(out, download.suggestedFilename()))))) problems.push("the GeoPackage in PMKL's look is not a GeoPackage of its own");
  console.log(`download in PMKL's look: ${download.suggestedFilename()}, ${(pmkl.length / 1e6).toFixed(1)} MB`);
  await openDownloads();
  await page.click("#download-menu .segment[data-look=clean]");
  await page.click("body");
}
// Maatvoering, annotaties and extra detailinformatie: not in the downloads at first, in them
// once ticked; nothing else changes.
{
  const DETAIL = /^(Maatvoering|Annotatie|ExtraDetailinfo)/;
  const layersOf = (file) => {
    const db = new DatabaseSync(file, { readOnly: true });
    const names = db.prepare("SELECT table_name FROM gpkg_contents WHERE data_type = 'features'").all().map((r) => r.table_name);
    db.close();
    return names;
  };
  const without = layersOf(gpkgOf(saved[0]));
  await openDownloads();
  await page.check("#download-menu input[data-details]");
  const [download] = await Promise.all([
    page.waitForEvent("download", { timeout: 300_000 }),
    downloadAs("qgis"),
  ]);
  const path = join(out, `details-${download.suggestedFilename()}`);
  await download.saveAs(path);
  const withDetails = layersOf(gpkgOf(path));
  const extra = withDetails.filter((n) => !without.includes(n));
  if (without.some((n) => DETAIL.test(n))) problems.push(`the GeoPackage at first holds ${without.filter((n) => DETAIL.test(n)).join(", ")}`);
  if (extra.some((n) => !DETAIL.test(n)) || withDetails.length < without.length) problems.push(`ticking the details added ${extra.join(", ")} to the GeoPackage`);
  console.log(`details: the GeoPackage at first ${without.length} layers, ticked ${withDetails.length} (${extra.join(", ") || "none in these leveringen"})`);
  await openDownloads();
  await page.uncheck("#download-menu input[data-details]");
  await page.click("body");
}
// A name typed for the download: the download and the files inside take it, cleaned for a file
// system (the colon cannot be in a Windows file name); the menu stays open after it and says
// what it saved; emptied, the name is the day's again.
{
  await openDownloads();
  await page.fill("#download-menu input[data-name]", "Project Noord: fase 1");
  const [download] = await Promise.all([
    page.waitForEvent("download", { timeout: 300_000 }),
    downloadAs("arcgis"),
  ]);
  const want = "Project Noord_ fase 1";
  const path = join(out, download.suggestedFilename());
  await download.saveAs(path);
  const inside = readZip(readFileSync(path));
  const lyrx = inside.get(`${want}.lyrx`)?.data().toString("utf8") ?? "";
  if (download.suggestedFilename() !== `${want}_arcgis.zip`) problems.push(`a download named "${want}" was saved as ${download.suggestedFilename()}`);
  if (!inside.has(`${want}.gpkg`) || !lyrx.includes(`DATABASE=${want}.gpkg`)) problems.push(`the download named "${want}" holds ${[...inside.keys()].join(", ")}`);
  await page.waitForSelector("#download-menu .download-file.saved");
  const open = await page.locator("#download-menu").isVisible();
  const said = await page.textContent("#download-menu .download-file");
  if (!open || !said.includes(`${want}_arcgis.zip`)) problems.push(`after a download the menu is ${open ? "open" : "closed"} and says "${said}"`);
  await page.screenshot({ path: join(out, "download-named.png") });
  await page.fill("#download-menu input[data-name]", "");
  const back = await page.textContent("#download-menu .download-file");
  if (back !== `${today}_arcgis.zip`) problems.push(`an emptied name gives ${back}`);
  console.log(`named: ${download.suggestedFilename()} holding ${[...inside.keys()].join(", ")}; the menu stayed open; emptied, ${back}`);
  await page.click("#download-menu .format-option[data-format=qgis]");
  await page.click("body");
}
// The documents: their own download (above), and beside the GeoPackage for QGIS and ArcGIS,
// organised and as in the levering. Every file in a download is the levering's own, byte for
// byte; every `pad` of the GeoPackage's documenten is a file of its zip; no .kkv_ helper and no
// XML is in any; what the leveringen name but do not hold is in the note.
{
  // Every file of every levering given, by "<levering>/<path>" in lower case (`99S0000001_1/...`).
  const given = new Map();
  for (const f of files) for (const [name, e] of readZip(readFileSync(f))) given.set(name.toLowerCase(), e);
  const own = readZip(readFileSync(saved[4]));
  const note = own.get("LEESMIJ.txt")?.data().toString("utf8") ?? "";
  const ownFiles = [...own.keys()].filter((n) => n !== "LEESMIJ.txt");
  if (!note) problems.push("the documents download has no LEESMIJ.txt");
  if (ownFiles.some((n) => /\.kkv_|\.xml$/i.test(n))) problems.push(`the documents download holds ${ownFiles.find((n) => /\.kkv_|\.xml$/i.test(n))}`);
  if (note.includes("Niet overgenomen")) problems.push(`the documents download left files out: ${note.split("Niet overgenomen")[1].slice(0, 300)}`);
  const take = async (label, format) => {
    const t0 = Date.now();
    const [d] = await Promise.all([
      page.waitForEvent("download", { timeout: 300_000 }),
      downloadAs(format),
    ]);
    const path = join(out, `${label}-${d.suggestedFilename()}`);
    await d.saveAs(path);
    return { name: d.suggestedFilename(), bytes: readFileSync(path), ms: Date.now() - t0 };
  };
  /** The zip's GeoPackage against the zip: each `pad` a file of it, equal to the levering's. */
  const compare = (zip, label) => {
    const gpkgName = [...zip.keys()].find((n) => /\.gpkg$/.test(n) && !n.includes("/"));
    if (!gpkgName) {
      problems.push(`${label}: no GeoPackage at the top of the zip`);
      return { rows: 0, equal: 0 };
    }
    const gpkgPath = join(out, `${label}-${gpkgName}`);
    writeFileSync(gpkgPath, zip.get(gpkgName).data());
    const db = new DatabaseSync(gpkgPath, { readOnly: true });
    const rows = db.prepare("SELECT levering, bestand, pad, in_levering FROM documenten").all();
    db.close();
    let equal = 0;
    for (const r of rows) {
      if (!r.pad) {
        if (r.in_levering !== "nee") problems.push(`${label}: ${r.bestand} is in the levering but not in the download`);
        continue;
      }
      const copy = zip.get(r.pad);
      if (!copy) {
        problems.push(`${label}: pad ${r.pad} is not in the zip`);
        continue;
      }
      const source = given.get(`${r.levering}/${r.bestand}`.toLowerCase());
      if (source && !copy.data().equals(source.data())) problems.push(`${label}: ${r.pad} differs from the levering's ${r.bestand}`);
      if (source) equal++;
    }
    if (![...zip.keys()].some((n) => n.endsWith("documenten/LEESMIJ.txt"))) problems.push(`${label}: no documenten/LEESMIJ.txt`);
    if ([...zip.keys()].some((n) => /\.kkv_/i.test(n))) problems.push(`${label}: a .kkv_ helper in the zip`);
    return { rows: rows.length, equal, withPad: rows.filter((r) => r.pad).length, missing: rows.filter((r) => r.in_levering === "nee").length };
  };
  await openDownloads();
  await page.click("#download-menu .format-option[data-format=qgis]");
  await page.check('#download-menu input[data-doc="with"]');
  // The tick sits under its GeoPackage, and the pointer on it shows what the download holds.
  {
    const under = await page.evaluate(() => document.querySelector('#download-menu input[data-doc="with"]')
      .closest(".format-sub")?.previousElementSibling?.dataset.format);
    await page.hover("#download-menu .format-sub .menu-check");
    const tree = (await page.locator(".download-preview").textContent({ timeout: 5000 }).catch(() => "")) ?? "";
    await page.screenshot({ path: join(out, "download-preview.png") });
    if (under !== "qgis" || !tree.includes(`${today}_qgis_documenten.zip`) || !tree.includes(`${today}.qgs`) || !tree.includes(`${today}.gpkg`) || !tree.includes("documenten/")) {
      problems.push(`"Met de documenten" sits under ${under}; the pointer on it shows "${tree}"`);
    }
    await page.mouse.move(700, 450);
    if (await page.locator(".download-preview").count()) problems.push("the preview of the documents stays after the pointer left");
    // Its info button shows how it works, step by step: the chosen program's first, the other a
    // tab away, every slide a picture that loads. Esc closes it, the menu stays open behind it.
    await page.click('#download-menu .demo-button[data-demo="qgis"]');
    const shown = async () => page.evaluate(() => {
      const img = document.querySelector("#demo[open] .demo-image");
      return img ? new Promise((r) => (img.complete ? r(img) : img.addEventListener("load", () => r(img), { once: true })))
        .then((i) => `${i.getAttribute("src").replace("img/documenten/", "")} ${i.naturalWidth}`) : "no dialog";
    });
    const seen = [await shown()];
    await page.screenshot({ path: join(out, "download-demo.png") });
    while (await page.locator('#demo [data-step="next"]:not([disabled])').count()) {
      await page.click('#demo [data-step="next"]');
      seen.push(await shown());
    }
    await page.click('#demo [data-demo="arcgis"]');
    seen.push(await shown());
    await page.keyboard.press("ArrowRight");
    seen.push(await shown());
    await page.keyboard.press("Escape");
    const menuOpen = await page.locator("#download-menu").isVisible();
    const want = "qgis-1.png 800,qgis-2.png 800,qgis-3.png 800,qgis-4.png 800,arcgis-1.png 800,arcgis-2.png 800";
    if (seen.join() !== want || await page.locator("#demo[open]").count() || !menuOpen) {
      problems.push(`the documents' slides: ${seen.join()}; menu open after Esc: ${menuOpen}`);
    }
  }
  const qgis = await take("docs", "qgis");
  const qgisZip = readZip(qgis.bytes);
  const q = compare(qgisZip, "QGIS with documents");
  if (qgis.name !== `${today}_qgis_documenten.zip`) problems.push(`QGIS with documents is named ${qgis.name}`);
  if (!qgisZip.has(`${today}.gpkg`) || !qgisZip.has(`${today}.qgs`)) problems.push(`QGIS with documents has no ${today}.gpkg and ${today}.qgs`);
  if (q.missing && !note.includes("Niet in de levering")) problems.push(`${q.missing} documents are not in their levering, and the note does not say so`);
  await openDownloads();
  await page.click('#download-menu [data-layout="levering"]');
  const arcgis = await take("levering-order", "arcgis");
  const arcgisZip = readZip(arcgis.bytes);
  const a = compare(arcgisZip, "ArcGIS with documents, as in the levering");
  if (arcgis.name !== `${today}_arcgis_documenten.zip`) problems.push(`ArcGIS with documents is named ${arcgis.name}`);
  if (!arcgisZip.has(`${today}.gpkg`) || !arcgisZip.has(`${today}.lyrx`)) problems.push(`ArcGIS with documents has no ${today}.gpkg and ${today}.lyrx`);
  for (const n of ["LEESMIJ.txt"]) if (!arcgisZip.has(n)) problems.push(`ArcGIS with documents: no ${n}`);
  if (![...arcgisZip.keys()].some((n) => n.endsWith(".lyrx"))) problems.push("ArcGIS with documents: no layer file");
  // As in the levering: each file at its path there.
  {
    const gpkgName = [...arcgisZip.keys()].find((n) => /\.gpkg$/.test(n));
    const gpkgPath = join(out, `order-${gpkgName}`);
    writeFileSync(gpkgPath, arcgisZip.get(gpkgName).data());
    const db = new DatabaseSync(gpkgPath, { readOnly: true });
    const off = db.prepare("SELECT bestand, pad FROM documenten WHERE pad IS NOT NULL").all()
      .filter((r) => !r.pad.toLowerCase().endsWith(r.bestand.toLowerCase()));
    db.close();
    if (off.length) problems.push(`as in the levering, ${off.length} files are elsewhere: ${off[0].bestand} at ${off[0].pad}`);
  }
  await openDownloads();
  await page.click('#download-menu [data-layout="organised"]');
  await page.uncheck('#download-menu input[data-doc="with"]');
  await page.click("body");
  const mb = (b) => (b.length / 1e6).toFixed(1);
  console.log(`documents: their own zip ${ownFiles.length} files, ${mb(readFileSync(saved[4]))} MB; QGIS with them ${qgis.name} ${mb(qgis.bytes)} MB in ${qgis.ms} ms, ${q.withPad} of ${q.rows} rows a file, ${q.equal} equal to the levering's; ArcGIS as in the levering ${arcgis.name} ${mb(arcgis.bytes)} MB in ${arcgis.ms} ms, ${a.equal} equal`);
}
// Two leveringen ticked: together, one GeoPackage that holds both; apart, a zip with a file each.
{
  await openDownloads();
  const ticks = page.locator("#download-menu .export-row input");
  const loaded = await ticks.count();
  if (loaded > 1) {
    if (await ticks.evaluateAll((all) => all.some((t) => !t.checked))) problems.push("not every levering was ticked for download at first");
    await page.locator("#download-menu .export-tools button").nth(1).click();   // Alles uit
    await ticks.nth(0).check();
    await ticks.nth(1).check();
    // A levering under the pointer stands out on the map, as in the panel.
    await page.locator("#download-menu .export-row").nth(1).hover();
    const hovered = await page.evaluate(() => window.__map.focus);
    if (hovered?.type !== "source" || hovered.index !== 1) problems.push(`a levering in the download menu under the pointer: focus ${JSON.stringify(hovered)}`);
    await page.screenshot({ path: join(out, "download-two.png") });
    const take = async (label) => {
      const [d] = await Promise.all([
        page.waitForEvent("download", { timeout: 300_000 }),
        downloadAs("qgis"),
      ]);
      const path = join(out, `${label}-${d.suggestedFilename()}`);
      await d.saveAs(path);
      return path;
    };
    const together = await take("two");
    if (!together.endsWith(`two-${today}_qgis.zip`)) problems.push(`two leveringen together were saved as ${together}`);
    const db = new DatabaseSync(gpkgOf(together), { readOnly: true });
    const meldingen = db.prepare("SELECT count(*) AS n FROM melding").get().n;
    db.close();
    if (meldingen !== 2) problems.push(`two leveringen together made a GeoPackage of ${meldingen} meldingen`);
    await openDownloads();
    await page.click("#download-menu .segment[data-mode=apart]");
    const apart = await take("apart");
    if (!apart.endsWith(`apart-${today}_apart_qgis.zip`)) problems.push(`two leveringen apart were saved as ${apart}`);
    const zip = readFileSync(apart);
    // Apart, each levering a folder named for its KLIC-meldnummer, its files named the same.
    const inside = [...readZip(zip).keys()];
    if (inside.some((n) => n.includes("KLIC_")) || inside.some((n) => !/^(\w+_\d+)\/(\1\.gpkg|\1\.qgs|LEESMIJ\.txt)$/.test(n))) problems.push(`two leveringen apart hold ${inside.join(", ")}`);
    // Each file's name is in the zip twice: its own header and the directory at the end.
    const files = zip.toString("latin1").split(".gpkg").length - 1;
    if (zip.subarray(0, 2).toString("latin1") !== "PK" || files !== 4) problems.push(`two leveringen apart made ${apart} with ${files / 2} GeoPackages`);
    console.log(`two leveringen: together ${meldingen} meldingen in one GeoPackage, apart ${files / 2} GeoPackages in ${apart.split(/[\\/]/).pop()} (${inside.join(", ")})`);
    // Back as it was: together, every levering.
    await openDownloads();
    await page.click("#download-menu .segment[data-mode=together]");
    await page.locator("#download-menu .export-tools button").nth(0).click();   // Alles aan
  }
  await page.click("body");
}

// The maps: the levering's own (Kadaster's GB_*.png) asks no one; PDOK's (on from the start,
// muted) is the one request out.
await page.click("#layers-button");
await page.screenshot({ path: join(out, "layers-menu.png") });
if (await page.locator("#basemap-options [data-map=levering]").count()) {
  await page.click("#basemap-options [data-map=levering]");
  await page.waitForTimeout(2500);
  await page.screenshot({ path: join(out, "levering-map.png") });
}
const requestsBefore = outside.length;
await page.click("#basemap-options [data-map=brtGrijs]");
await page.waitForTimeout(2500);
await page.screenshot({ path: join(out, "basemap.png") });
const toPdok = outside.slice(requestsBefore).filter(isPdok).length;

// A phone: the panel over the map, opened with its button.
await page.setViewportSize({ width: 390, height: 844 });
await page.waitForTimeout(500);
// The map first, as a phone opens a levering; the page was opened wide, so the panel is open.
if (await page.isVisible(".sidebar")) await page.click("#sidebar-toggle");
await page.screenshot({ path: join(out, "phone.png") });
const tooWide = await page.evaluate(() => [".topbar", "#viewer"].filter((s) => {
  const el = document.querySelector(s);
  return el.scrollWidth > el.clientWidth + 1;
}));
if (tooWide.length) problems.push(`on a phone ${tooWide.join(" and ")} are wider than the screen`);
await page.click("#sidebar-toggle");
await page.waitForTimeout(300);
if (!(await page.isVisible(".sidebar"))) problems.push("on a phone the panel button did not open the panel");
await page.screenshot({ path: join(out, "phone-panel.png") });
await page.click("#tab-leveringen");
await page.waitForTimeout(200);
await page.screenshot({ path: join(out, "phone-leveringen.png") });
if (await tabLines() !== 1) problems.push(`on a phone the tabs take ${await tabLines()} lines`);
await page.click("#tab-lagen");
// Back to a wide screen with the panel open.
await page.setViewportSize({ width: 1440, height: 900 });
await page.waitForTimeout(300);

// Closing a levering leaves the others.
await page.click("#tab-leveringen");
const open = await page.locator("#panel-leveringen .drag-row").count();
await page.click("body");
await page.locator("#panel-leveringen .drag-row .icon-button[aria-label]").nth(2).click();
await page.waitForTimeout(1000);
// The last one closed is the welcome page again.
const left = await page.isVisible("#welcome") ? 0 : await page.locator("#panel-leveringen .drag-row").count();
if (left !== open - 1) problems.push(`closing one of ${open} leveringen left ${left}`);
console.log(`closing: ${open} -> ${left} leveringen | page heap ${await heapMb()} MB | engine memory after the downloads ${Math.round((await page.evaluate(() => window.__engineMemory())) / 1e6)} MB`);

await browser.close();
server.close();
const elsewhere = outside.filter((u) => !isPdok(u));
if (elsewhere.length) problems.push(`${elsewhere.length} requests left the site for others than PDOK: ${elsewhere.slice(0, 3).join(", ")}`);
console.log(`basemap: ${toPdok} tile requests to PDOK; screenshots in ${out}`);
if (problems.length) {
  console.error(problems.join("\n"));
  process.exit(1);
}
