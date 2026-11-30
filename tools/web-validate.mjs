// Checks that the built page (dist/site) shows what the leveringen hold, in headless Chromium.
// Where web-check.mjs works the page's controls, this one compares what is on the map with
// the records, and opens leveringen made to go wrong (docs/verification.md):
//
//  1. Each levering given, one by one: the features and positions the page's map holds against
//     an expectation worked out here from the engine's JSON alone, which GDAL has checked
//     (tools/verify): the same features in the same order, every position the same number.
//  2. The crafted leveringen of tools/verify/make_crafted.py, wholly synthetic: an incomplete
//     graafmelding whose map lacks things must say so (the map what the levering lacks, the
//     reading report what was not drawn, each object a link to it on the map, brought forward
//     while hovered, as by its name and "Alleen dit object" in its panel), name whom to call,
//     show a status it does not know as the levering gives it, follow no address that is not a
//     web address, and warn of a mantelbuis whose heights were read as positions (Kadaster's
//     rules, checked again).
//  3. A lost WebGL context: the network is drawn on the Canvas until the context is back.
//
//   node tools/web-validate.mjs <engine json dir> <crafted dir> [levering.zip | folder of zips ...]
//
// The engine's JSON: `cargo run --release -p openklic-imkl --example read -- --json <dir> <zips>`.
// Playwright is found as in web-check.mjs (OPENKLIC_PLAYWRIGHT); screenshots go to
// OPENKLIC_WEB_OUT, by default the system's temp folder, never into the repository.

import { createReadStream, existsSync, mkdirSync, readdirSync, readFileSync, statSync, writeFileSync } from "node:fs";
import { createServer } from "node:http";
import { createRequire } from "node:module";
import { tmpdir } from "node:os";
import { basename, extname, join, resolve } from "node:path";
import { DatabaseSync } from "node:sqlite";
import { readZip } from "./zip-read.mjs";

const [jsonDir, craftedDir, ...paths] = process.argv.slice(2);
if (!jsonDir || !craftedDir) {
  console.error("usage: node tools/web-validate.mjs <engine json dir> <crafted dir> [levering.zip | folder ...]");
  process.exit(2);
}
const root = resolve(new URL("..", import.meta.url).pathname.replace(/^\/([A-Za-z]:)/, "$1"), "dist", "site");
const modules = process.env.OPENKLIC_PLAYWRIGHT;
if (!modules) {
  console.error("set OPENKLIC_PLAYWRIGHT to a node_modules folder that has playwright");
  process.exit(2);
}
const { chromium } = createRequire(join(modules, "noop.js"))("playwright");
const out = process.env.OPENKLIC_WEB_OUT ?? join(tmpdir(), "openklic-web-validate");
mkdirSync(out, { recursive: true });
const zips = paths.flatMap((p) => (statSync(p).isDirectory()
  ? readdirSync(p).filter((f) => f.toLowerCase().endsWith(".zip")).sort().map((f) => join(p, f)) : [p]));

const TYPES = { ".html": "text/html", ".js": "text/javascript", ".css": "text/css", ".wasm": "application/wasm", ".svg": "image/svg+xml" };
const server = createServer((req, res) => {
  const path = join(root, decodeURIComponent(new URL(req.url, "http://x").pathname));
  const file = existsSync(path) && statSync(path).isDirectory() ? join(path, "index.html") : path;
  if (!file.startsWith(root) || !existsSync(file)) return void res.writeHead(404).end();
  res.writeHead(200, { "content-type": TYPES[extname(file)] ?? "application/octet-stream" });
  createReadStream(file).pipe(res);
});
await new Promise((r) => server.listen(0, "127.0.0.1", r));
const site = `http://127.0.0.1:${server.address().port}/`;
const browser = await chromium.launch({ args: ["--enable-gpu", "--ignore-gpu-blocklist", "--enable-unsafe-swiftshader"] });
const problems = [];
const outside = [];
const isPdok = (u) => u.startsWith("https://service.pdok.nl/");
const must = (ok, what) => { if (!ok) problems.push(what); };

async function open(files) {
  const page = await browser.newPage({ viewport: { width: 1440, height: 900 }, acceptDownloads: true });
  page.on("console", (m) => { if (m.type() === "error") problems.push(`console error: ${m.text()}`); });
  page.on("pageerror", (e) => problems.push(`page error: ${e.message}`));
  page.on("request", (r) => { if (!r.url().startsWith(site) && !/^(blob|data):/.test(r.url()) && !isPdok(r.url())) outside.push(r.url()); });
  await page.goto(site);
  await page.setInputFiles("#file", files);
  await page.waitForFunction(() => document.querySelector("#loading").hidden &&
    (!document.querySelector("#viewer").hidden || document.querySelector("#error").open), null, { timeout: 300_000 });
  await page.waitForTimeout(500);
  return page;
}
const text = (page, sel) => page.evaluate((s) => [...document.querySelectorAll(s)].map((e) => e.innerText.trim().replace(/\s+/g, " ")).filter(Boolean), sel);

// ── 1. the map against the records ────────────────────────────────────────────────────────

/** What the map should hold of a levering, from its JSON: per drawn feature its class and its
 *  parts (kind, positions). A feature that names UtilityLinks is their lines, then any geometry
 *  of its own; anything else its own geometries; a UtilityLink a cable names is not drawn by
 *  itself. Written from IMKL's rules, not from the layer crate's code. */
function expected(lev) {
  const byId = new Map(lev.features.filter((f) => f.id).map((f) => [f.id, f]));
  const shapes = (f) => {
    const found = [];
    const walk = (props) => { for (const p of props) { if (p.geometry) found.push(p.geometry); if (p.elements) walk(p.elements); } };
    walk(f.properties);
    return found;
  };
  const linked = new Set();
  for (const f of lev.features) for (const p of f.properties) if (p.name === "link" && p.href !== undefined) linked.add(p.href);
  const rows = [];
  for (const f of lev.features) {
    const links = f.properties.filter((p) => p.name === "link" && p.href !== undefined).map((p) => p.href);
    let gs;
    if (links.length) gs = [...links.flatMap((h) => (byId.has(h) ? shapes(byId.get(h)) : [])), ...shapes(f)];
    else if (f.class === "UtilityLink" && linked.has(f.id)) continue;
    else gs = shapes(f);
    if (!gs.length) continue;
    const parts = [];
    for (const g of gs) {
      const c = g.coordinates;
      if (g.type === "Point") parts.push([0, [c]]);
      else if (g.type === "MultiPoint") for (const p of c) parts.push([0, [p]]);
      else if (g.type === "LineString") parts.push([1, c]);
      else if (g.type === "MultiLineString") for (const l of c) parts.push([1, l]);
      else if (g.type === "Polygon") c.forEach((r, k) => parts.push([k ? 3 : 2, r]));
      else if (g.type === "MultiPolygon") for (const poly of c) poly.forEach((r, k) => parts.push([k ? 3 : 2, r]));
    }
    rows.push({ cls: f.class, parts });
  }
  return rows;
}

let totalFeatures = 0, totalPositions = 0;
for (const zip of zips) {
  const stem = basename(zip).replace(/\.zip$/i, "");
  const json = join(jsonDir, `${stem}.json`);
  if (!existsSync(json)) {
    problems.push(`${stem}: no engine JSON in ${jsonDir}`);
    continue;
  }
  const want = expected(JSON.parse(readFileSync(json, "utf8")));
  const page = await open([zip]);
  const got = await page.evaluate(() => {
    const d = window.__map.data;
    return { n: d.n, coords: Array.from(d.coords), parts: Array.from(d.parts), first: Array.from(d.first),
      layer: Array.from(d.layer), classes: d.layers.map((l) => l.class) };
  });
  let bad = 0, positions = 0;
  must(got.n === want.length, `${stem}: the map holds ${got.n} features, the records give ${want.length}`);
  for (let f = 0; f < Math.min(got.n, want.length); f++) {
    const w = want[f];
    const nParts = got.first[f + 1] - got.first[f];
    if (got.classes[got.layer[f]] !== w.cls || nParts !== w.parts.length) { bad++; continue; }
    for (let k = 0; k < nParts; k++) {
      const p = (got.first[f] + k) * 4;
      const [kind, pts] = w.parts[k];
      if (got.parts[p] !== f || got.parts[p + 1] !== kind || got.parts[p + 3] !== pts.length) { bad++; break; }
      const s = got.parts[p + 2];
      let same = true;
      for (let i = 0; i < pts.length && same; i++) {
        positions++;
        same = got.coords[(s + i) * 2] === pts[i][0] && got.coords[(s + i) * 2 + 1] === pts[i][1];
      }
      if (!same) { bad++; break; }
    }
  }
  must(!bad, `${stem}: ${bad} features differ between the map and the records`);
  console.log(`${stem}: ${got.n} features on the map (${want.length} in the records), ${positions} positions equal, ${bad} features different`);
  totalFeatures += got.n;
  totalPositions += positions;
  await page.close();
}
if (zips.length) console.log(`${zips.length} leveringen: ${totalFeatures} features and ${totalPositions} positions compared`);

// ── 2. the crafted leveringen ─────────────────────────────────────────────────────────────

{
  // An incomplete graafmelding: one netbeheerder has not delivered; a gas pipe names two links
  // of which one is not there; a kast cannot be read; a water pipe has a status of its own.
  const page = await open([join(craftedDir, "Levering_99G0000002_1.zip")]);
  await page.screenshot({ path: join(out, "incomplete.png") });
  const warnings = await text(page, "#map-warnings .map-warning");
  // The objects not (wholly) drawn are in the reading report, not on the map.
  must(warnings.length === 4 && /compleet/.test(warnings[0]) && /niet geleverd/.test(warnings[1])
    && /^Eén object staat mogelijk op een verkeerde plek/.test(warnings[2]) && /document ontbreekt/.test(warnings[3]),
    `an incomplete levering: the map's warnings are ${JSON.stringify(warnings)}`);
  await page.click("#tab-netbeheerders");
  const rows = await text(page, "#panel-netbeheerders .drag-row");
  must(rows.some((r) => /Stroomnet.*niet geleverd/.test(r)), `the netbeheerder that has not delivered is not marked on its row: ${JSON.stringify(rows)}`);
  for (const b of await page.locator("#panel-netbeheerders .drag-row .icon-button").all()) await b.click();
  const more = (await text(page, "#panel-netbeheerders .nb-more")).join(" || ");
  must(/0612345678/.test(more) && /\+31800123456/.test(more), `a graafmelding's netbeheerder has no one to call: ${more}`);
  // The panel shows the numbers as the levering writes them.
  must(/0880001111/.test(more) && /\+31-30-1234567/.test(more), `the panel does not show the numbers as the levering gives them: ${more}`);
  const hrefs = await page.evaluate(() => [...document.querySelectorAll("#panel-netbeheerders a")].map((a) => a.getAttribute("href")));
  must(hrefs.every((u) => /^(tel:|mailto:|https?:\/\/)/.test(u)), `a link from the levering that is not a web address: ${JSON.stringify(hrefs)}`);
  await page.click("#tab-leveringen");
  must(await page.evaluate(() => document.querySelector("#levering-detail details.report").open), "the reading report of a levering that lacks things is closed");
  const report = (await text(page, "#levering-detail details.report")).join(" ");
  must(/Kast/.test(report) && /EPSG:4258/.test(report) && /deel van hun ligging \(1\)/.test(report), `the report does not list the kast and the short pipe: ${report.slice(0, 400)}`);
  // The mantelbuis's link, heights read as positions: doubtful, with the engine's reason. The
  // table of Kadaster's other rules is in the records only, not on the page.
  const doubtful = (await text(page, "#levering-detail .report .doubtful")).join(" ");
  must(/verkeerde plek \(1\)/.test(doubtful) && /ul4/.test(doubtful) && /three numbers per position/.test(doubtful),
    `the report does not list the doubtful link: ${doubtful.slice(0, 400)}`);
  must(!/geometriecontroles/i.test(report), `the report shows the table of Kadaster's rules: ${report.slice(0, 400)}`);
  await page.screenshot({ path: join(out, "incomplete-report.png") });
  // The pipes' own panels: the gas pipe is drawn short and says so; the water pipe's status.
  await page.click("#tab-lagen");
  const spots = await page.evaluate(() => {
    const m = window.__map, d = m.data, found = [];
    for (let f = 0; f < d.n; f++) {
      const l = d.layers[d.layer[f]];
      if (l.kind !== "kabel") continue;
      const s = d.parts[d.first[f] * 4 + 2];
      const [sx, sy] = m.toScreen((d.coords[s * 2] + d.coords[s * 2 + 2]) / 2, (d.coords[s * 2 + 1] + d.coords[s * 2 + 3]) / 2);
      found.push({ thema: l.thema, sx, sy });
    }
    return found;
  });
  const box = await page.locator("#map").boundingBox();
  const panel = {};
  for (const s of spots) {
    await page.mouse.click(box.x + s.sx, box.y + s.sy);
    await page.waitForTimeout(500);
    panel[s.thema] = { chips: await text(page, "#detail .chips .chip"), warn: (await text(page, "#detail .warn")).join(" | "),
      docs: (await text(page, "#detail .detail-docs")).join(" ") };
    await page.keyboard.press("Escape");
  }
  // The gas pipe's documents: the drawing on its net, then its netbeheerder's letter and
  // precaution document; the letter of the other netbeheerder is not among them.
  const gasDocs = panel.gasHogeDruk?.docs ?? "";
  must(/Geleverd bij dit net \(1\) Profiel/.test(gasDocs) && /Van deze netbeheerder \(2\)/.test(gasDocs)
    && /Brief/.test(gasDocs) && /Graven bij gas hoge druk/.test(gasDocs) && !/ontbreekt/.test(gasDocs),
  `the gas pipe's documents: ${gasDocs}`);
  // The EV area: its precaution document is its own. A click in its hole does not take it.
  const at = (x, y) => page.evaluate(([x, y]) => window.__map.toScreen(x, y), [x, y]);
  const [ex, ey] = await at(120115, 487066);
  await page.mouse.click(box.x + ex, box.y + ey);
  await page.waitForTimeout(500);
  const evPanel = { head: (await text(page, "#detail .detail-head h2")).join(), docs: (await text(page, "#detail .detail-docs")).join(" ") };
  must(/Eis voorzorgsmaatregel/.test(evPanel.head) && /Bij dit object \(1\) Graven bij gas hoge druk/.test(evPanel.docs),
    `the EV area's panel: ${JSON.stringify(evPanel)}`);
  await page.keyboard.press("Escape");
  // The mantelbuis along that link: drawn as the levering gives it, its panel says so. Its first
  // position is where it was meant to be; clicked 2 m along its line from there.
  const [mx, my] = await at(120049.4, 487068.1);
  await page.mouse.click(box.x + mx, box.y + my);
  await page.waitForTimeout(500);
  const mantel = { head: (await text(page, "#detail .detail-head h2")).join(), warn: (await text(page, "#detail .doubtful-warning")).join() };
  must(/Mantelbuis/.test(mantel.head) && /kunnen niet kloppen/.test(mantel.warn), `the mantelbuis's panel: ${JSON.stringify(mantel)}`);
  await page.keyboard.press("Escape");
  const [hx, hy] = await at(120140, 487066.5);
  await page.mouse.click(box.x + hx, box.y + hy);
  await page.waitForTimeout(500);
  const inHole = await page.isVisible("#detail") ? (await text(page, "#detail .detail-head h2")).join() : "";
  must(!/Eis voorzorgsmaatregel/.test(inHole), `a click in the EV area's hole took the area: ${inHole}`);
  await page.keyboard.press("Escape");
  // The viewer, from the top bar: by netbeheerder; a file the zip lacks says so; one is saved.
  await page.click("#docs-button");
  await page.waitForTimeout(400);
  const owners = await text(page, "#docs .docs-owner > summary");
  must(owners.length === 3 && /^Bij de levering/.test(owners[0]) && /^Gasnet Voorbeeld 3/.test(owners[1]) && /^Stroomnet Voorbeeld 1/.test(owners[2]),
    `the viewer's groups: ${JSON.stringify(owners)}`);
  await page.click("#docs .docs-tools .tool-button");   // Alles uitklappen
  // The one the zip lacks: its title is a kind ("Algemene bijlage"), its line says it is missing.
  await page.locator("#docs .doc-item", { hasText: "ontbreekt" }).click();
  await page.waitForTimeout(300);
  must(/het zip-bestand bevat het niet/.test((await text(page, "#docs .docs-view")).join(" ")), "a document the zip lacks is not said to be missing");
  // The letter that is there: the other "Algemene bijlage".
  await page.locator("#docs .doc-item", { hasText: "Algemene bijlage" }).filter({ hasNotText: "ontbreekt" }).click();
  await page.waitForTimeout(600);
  const frame = await page.evaluate(() => document.querySelector("#docs .docs-frame")?.src ?? "");
  must(frame.startsWith("blob:"), `a PDF is not shown in a frame from a blob: URL: ${frame}`);
  const [download] = await Promise.all([page.waitForEvent("download"), page.click("#docs .docs-save")]);
  const saved = join(out, `doc-${download.suggestedFilename()}`);
  await download.saveAs(saved);
  must(readFileSync(saved).subarray(0, 5).toString("latin1") === "%PDF-" && download.suggestedFilename() === "brief.pdf",
    `the saved document is not the PDF: ${download.suggestedFilename()}`);
  await page.screenshot({ path: join(out, "documents.png") });
  await page.keyboard.press("Escape");
  must(!(await page.evaluate(() => document.querySelector("#docs").open)), "Esc did not close the documents");
  // A netbeheerder's documents, from its row.
  await page.click("#tab-netbeheerders");
  for (const b of await page.locator("#panel-netbeheerders .drag-row .icon-button:not(.open)").all()) await b.click();
  await page.locator("#panel-netbeheerders .docs-open", { hasText: "Documenten (3)" }).click();
  await page.waitForTimeout(300);
  const ownerView = { title: (await text(page, "#docs-title")).join(), count: (await text(page, "#docs .docs-head .fine")).join() };
  must(ownerView.title === "Documenten van Gasnet Voorbeeld" && ownerView.count === "3 documenten", `a netbeheerder's documents: ${JSON.stringify(ownerView)}`);
  await page.keyboard.press("Escape");
  // The documents as a download, organised as the viewer groups them; the letter the zip lacks
  // named in the note, never in the zip.
  // A download is named for the day it is made, by this machine's clock as the page's.
  const today = (() => {
    const d = new Date(), two = (n) => String(n).padStart(2, "0");
    return `KLIC_${d.getFullYear()}-${two(d.getMonth() + 1)}-${two(d.getDate())}`;
  })();
  const take = async (label, format) => {
    if (await page.locator("#download-menu").isHidden()) await page.click("#download-button");
    await page.click(`#download-menu .format-option[data-format=${format}]`);
    const [d] = await Promise.all([page.waitForEvent("download"), page.click("#download-menu .download-go")]);
    const path = join(out, `${label}-${d.suggestedFilename()}`);
    await d.saveAs(path);
    return { name: d.suggestedFilename(), zip: readZip(readFileSync(path)) };
  };
  const own = await take("organised", "documenten");
  const ownNames = [...own.zip.keys()].sort();
  must(own.name === `${today}_documenten.zip` && JSON.stringify(ownNames) === JSON.stringify([
    "Bij de levering/LI_99G0000002_1.pdf",
    "Gasnet Voorbeeld/Brieven en bijlagen/brief.pdf",
    "Gasnet Voorbeeld/Eisen voorzorgsmaatregelen/ev.pdf",
    "Gasnet Voorbeeld/Net Gas hoge druk/profiel.pdf",
    "LEESMIJ.txt",
  ]), `the documents download, organised: ${own.name} ${JSON.stringify(ownNames)}`);
  const ownNote = own.zip.get("LEESMIJ.txt")?.data().toString("utf8") ?? "";
  must(/Niet in de levering[\s\S]*- bronnen\/KL9002\/vergeten\.pdf \(Stroomnet Voorbeeld\)/.test(ownNote) && !/Niet overgenomen/.test(ownNote),
    `the note of the documents download: ${ownNote}`);
  must(own.zip.get("Gasnet Voorbeeld/Brieven en bijlagen/brief.pdf").data().subarray(0, 5).toString("latin1") === "%PDF-",
    "the letter in the documents download is not the levering's PDF");
  // The GeoPackage for QGIS with the documents, as in the levering: each file at its path there,
  // `pad` saying where; the missing letter without one.
  if (await page.locator("#download-menu").isHidden()) await page.click("#download-button");
  await page.click("#download-menu .format-option[data-format=qgis]");
  await page.check('#download-menu input[data-doc="with"]');
  await page.click('#download-menu [data-layout="levering"]');
  await page.click("body");
  const qgis = await take("as-levering", "qgis");
  const qgisNames = [...qgis.zip.keys()].sort();
  must(qgis.name === `${today}_qgis_documenten.zip` && JSON.stringify(qgisNames) === JSON.stringify([
    `${today}.gpkg`,
    `${today}.qgs`,
    "LEESMIJ.txt",
    "documenten/LEESMIJ.txt",
    "documenten/LI_99G0000002_1.pdf",
    "documenten/bronnen/KL9001/brief.pdf",
    "documenten/bronnen/KL9001/ev.pdf",
    "documenten/bronnen/KL9001/profiel.pdf",
  ]), `the GeoPackage with the documents, as in the levering: ${qgis.name} ${JSON.stringify(qgisNames)}`);
  const gpkgPath = join(out, "as-levering-99G0000002_1.gpkg");
  writeFileSync(gpkgPath, qgis.zip.get(`${today}.gpkg`).data());
  const db = new DatabaseSync(gpkgPath, { readOnly: true });
  const pads = Object.fromEntries(db.prepare("SELECT bestand, pad FROM documenten").all().map((r) => [r.bestand, r.pad]));
  db.close();
  must(pads["bronnen/KL9001/brief.pdf"] === "documenten/bronnen/KL9001/brief.pdf" && pads["bronnen/KL9002/vergeten.pdf"] === null
    && pads["LI_99G0000002_1.pdf"] === "documenten/LI_99G0000002_1.pdf", `the GeoPackage's pad: ${JSON.stringify(pads)}`);
  if (await page.locator("#download-menu").isHidden()) await page.click("#download-button");
  await page.click('#download-menu [data-layout="organised"]');
  await page.uncheck('#download-menu input[data-doc="with"]');
  await page.click("body");
  console.log(`documents download: ${own.name} ${JSON.stringify(ownNames)}; ${qgis.name} ${JSON.stringify(qgisNames)}`);
  await page.click("#tab-lagen");
  console.log(`documents: the pipe's panel "${gasDocs}"; the EV area's "${evPanel.docs}"; the viewer's groups ${JSON.stringify(owners)}`);
  must(/deel van de ligging ontbreekt/.test(panel.gasHogeDruk?.warn ?? ""), `the pipe drawn short of a link does not say so: ${JSON.stringify(panel.gasHogeDruk)}`);
  must(panel.gasHogeDruk?.chips.includes("in gebruik"), `a functional pipe is not "in gebruik": ${JSON.stringify(panel.gasHogeDruk)}`);
  must(panel.water?.chips.includes("verlaten") && !panel.water.chips.includes("in gebruik"), `a status the page does not know is not shown as it is: ${JSON.stringify(panel.water)}`);
  // The report's ⓘ says what the check is; its short pipe is a link to it on the map, brought
  // forward while the pointer is on it. The levering's ⓘ in the list is in the warnings' colours.
  await page.click("#tab-leveringen");
  must(await page.locator("#panel-leveringen .drag-row .icon-button.has-findings").count() === 1, "the ⓘ of a levering with findings is not marked");
  await page.click("#levering-detail .findings-head .icon-button");
  must(await page.isVisible("#levering-detail .report-about"), "the report's ⓘ does not open what the check is");
  const pipeLink = page.locator("#levering-detail .findings section").filter({ hasText: "deel van hun ligging" }).locator(".object-link").first();
  // Across the link, over its name and its id: each a child element the pointer enters.
  await pipeLink.scrollIntoViewIfNeeded();
  const linkBox = await pipeLink.boundingBox();
  await page.mouse.move(linkBox.x + 2, linkBox.y + linkBox.height / 2);
  await page.mouse.move(linkBox.x + linkBox.width - 2, linkBox.y + linkBox.height / 2, { steps: 12 });
  const lit = await page.evaluate(() => window.__map.focus);
  await page.mouse.move(5, 5);
  const unlit = await page.evaluate(() => window.__map.focus);
  must(lit?.type === "feature" && unlit === null, `the pipe in the report is not brought forward while hovered: ${JSON.stringify({ lit, unlit })}`);
  await pipeLink.click();
  await page.waitForTimeout(400);
  const shown = await page.evaluate(() => {
    const m = window.__map, [i] = [...m.selection];
    if (i == null) return null;
    const b = m.boxOf(i);
    const [sx, sy] = m.toScreen((b[0] + b[2]) / 2, (b[1] + b[3]) / 2);
    return { index: i, n: m.selection.size, x: sx / m.w, y: sy / m.h, thema: m.data.layers[m.data.layer[i]].thema };
  });
  must(shown?.n === 1 && /gas/i.test(shown.thema) && Math.abs(shown.x - 0.5) < 0.2 && Math.abs(shown.y - 0.5) < 0.2,
    `the short pipe's link in the report did not select it in the middle of the map: ${JSON.stringify(shown)}`);
  must(await page.isVisible("#detail"), "the short pipe's link did not open its details");
  await page.screenshot({ path: join(out, "incomplete-report-link.png") });
  // Its panel: the name brings it forward while hovered; "Alleen dit object" keeps it there,
  // past a hover elsewhere, until pressed again.
  await page.hover("#detail .detail-head h2");
  const byName = await page.evaluate(() => window.__map.focus?.index);
  await page.click("#detail .detail-actions .toggle-button:has-text('Alleen dit object')");
  await page.click("#tab-lagen");
  await page.hover("#panel-lagen .drag-row");
  await page.mouse.move(5, 5);
  const kept = await page.evaluate(() => window.__map.focus);
  await page.screenshot({ path: join(out, "incomplete-only-object.png") });
  await page.click("#detail .detail-actions .toggle-button:has-text('Alleen dit object')");
  const released = await page.evaluate(() => window.__map.focus);
  must(byName === shown.index && kept?.type === "feature" && kept.index === shown.index && released === null,
    `the object's name or "Alleen dit object" does not bring it forward: ${JSON.stringify({ byName, kept, released })}`);
  console.log(`incomplete graafmelding: warnings ${JSON.stringify(warnings)}; panels ${JSON.stringify(panel)}; the report's link ${JSON.stringify(shown)}`);
  await page.close();
}

{
  // The same request, whole: nothing to warn of.
  const page = await open([join(craftedDir, "Levering_99O0000003_1.zip")]);
  must(await page.evaluate(() => document.querySelector("#map-warnings").hidden), "a whole levering shows warnings on the map");
  await page.click("#tab-leveringen");
  must(!(await page.evaluate(() => document.querySelector("#levering-detail details.report").open)), "the reading report of a whole levering is open");

  // ── 3. a lost WebGL context ─────────────────────────────────────────────────────────────
  await page.click("#tab-lagen");
  // How much each layer has drawn: the network on the GPU's canvas, and the Canvas above it.
  const ink = () => page.evaluate(() => {
    const m = window.__map;
    m.render();
    const count = (px) => { let n = 0; for (let i = 3; i < px.length; i += 4) if (px[i]) n++; return n; };
    const c = m.gl.canvas, gl = c.getContext("webgl2");
    const px = new Uint8Array(c.width * c.height * 4);
    gl.readPixels(0, 0, c.width, c.height, gl.RGBA, gl.UNSIGNED_BYTE, px);
    const o = m.overlay;
    return { gpu: count(px), canvas: count(o.getContext("2d").getImageData(0, 0, o.width, o.height).data) };
  });
  const canLose = await page.evaluate(() => {
    window.__lose = window.__map.gl?.canvas.getContext("webgl2").getExtension("WEBGL_lose_context");
    return Boolean(window.__lose);
  });
  if (canLose) {
    const before = await ink();
    await page.evaluate(() => window.__lose.loseContext());
    await page.waitForTimeout(600);
    const during = await ink();
    await page.screenshot({ path: join(out, "context-lost.png") });
    await page.evaluate(() => window.__lose.restoreContext());
    await page.waitForTimeout(1000);
    const after = await ink();
    must(before.gpu > 0, "the GPU drew nothing of the network to begin with");
    must(during.canvas > before.canvas, `with the WebGL context lost the Canvas does not draw the network: ${JSON.stringify({ before, during })}`);
    must(after.gpu > 0 && Math.abs(after.gpu - before.gpu) <= before.gpu * 0.05 && Math.abs(after.canvas - before.canvas) <= before.canvas * 0.05,
      `with the WebGL context back the map is not as before: ${JSON.stringify({ before, after })}`);
    console.log(`lost WebGL context: pixels drawn ${JSON.stringify({ before, during, after })}`);
  } else {
    console.log("lost WebGL context: this browser has no WebGL2 to lose, not checked");
  }
  await page.close();
}

await browser.close();
server.close();
must(!outside.length, `${outside.length} requests left the site: ${outside.slice(0, 3).join(", ")}`);
console.log(`screenshots in ${out}`);
if (problems.length) {
  console.error(problems.join("\n"));
  process.exit(1);
}
console.log("no problems");
