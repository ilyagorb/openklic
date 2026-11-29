// The exports' attributes, which the GDAL read-back (check_gpkg.py) does not compare:
//  1. GeoJSON: every value a drawn record holds (text, code, reference, unit) is among its
//     feature's properties, and every position of the record is in its geometry;
//  2. GeoPackage: every row's columns equal the GeoJSON feature of the same layer and gml_id;
//  3. what the records hold that no export layer carries (features without geometry), counted.
// The expectation is worked out here from the engine's JSON, without the export crate's code.
//
//   cargo run --release -p openklic-imkl --example read -- --json <json dir> <zips>
//   cargo run --release -p openklic-export --example export -- <export dir> <zips>
//   node tools/verify/check_exports.mjs <json dir> <export dir>
//
// Both folders are outside the repository: they hold what real leveringen say.

import fs from "node:fs";
import path from "node:path";
import { DatabaseSync } from "node:sqlite";

const [jsonDir, exportDir] = process.argv.slice(2);
const code = (h) => h.slice(h.lastIndexOf("/") + 1);
const uom = (u) => u.slice(u.lastIndexOf(":") + 1);
let problems = 0;
const say = (m) => { if (problems++ < 25) console.log(`  PROBLEM ${m}`); };
const notExported = new Map();
const totals = { features: 0, values: 0, positions: 0, rows: 0, cells: 0 };

for (const file of fs.readdirSync(jsonDir).filter((f) => f.endsWith(".json")).sort()) {
  const lev = JSON.parse(fs.readFileSync(path.join(jsonDir, file), "utf8"));
  const name = file.replace(/^Levering_/, "").replace(/\.json$/, "");
  const gj = JSON.parse(fs.readFileSync(path.join(exportDir, `${name}.geojson`), "utf8"));
  const byId = new Map(lev.features.filter((f) => f.id).map((f) => [f.id, f]));
  // The GeoJSON's features by gml_id (a feature with points and lines is in two layers).
  const out = new Map();
  for (const f of gj.features) {
    const id = f.properties.gml_id;
    if (!out.has(id)) out.set(id, []);
    out.get(id).push(f);
  }
  const flatPos = (c, acc) => { if (typeof c[0] === "number") acc.push(`${c[0]},${c[1]}${c.length > 2 ? "," + c[2] : ""}`); else for (const x of c) flatPos(x, acc); return acc; };
  const linked = new Set();
  for (const f of lev.features) for (const p of f.properties) if (p.name === "link" && p.href !== undefined) linked.add(p.href);
  for (const f of lev.features) {
    const geoms = [];
    const leaves = [];
    const walk = (props) => {
      for (const p of props) {
        if (p.geometry) geoms.push(p.geometry);
        else if (p.elements) walk(p.elements);
        else if ("text" in p) { if (p.text !== "") leaves.push(p.text); if (p.uom) leaves.push(uom(p.uom)); }
        else if ("href" in p) leaves.push(p.href.includes("://") ? code(p.href) : p.href);
      }
    };
    walk(f.properties);
    const links = f.properties.filter((p) => p.name === "link" && p.href !== undefined).map((p) => p.href);
    // A feature that names UtilityLinks is drawn along their lines, then any geometry of its own.
    const drawn = links.length
      ? [...links.flatMap((h) => (byId.get(h)?.properties ?? []).filter((p) => p.geometry).map((p) => p.geometry)), ...geoms]
      : f.class === "UtilityLink" && linked.has(f.id) ? [] : geoms;
    const got = out.get(f.id);
    if (!drawn.length) {
      if (!(f.class === "UtilityLink" && linked.has(f.id))) notExported.set(f.class, (notExported.get(f.class) ?? 0) + 1);
      if (got) say(`${name} ${f.id}: exported without a geometry in the records`);
      continue;
    }
    totals.features++;
    if (!got) { say(`${name} ${f.class} ${f.id}: drawn in the records, missing from the GeoJSON`); continue; }
    // Every value of the record is among the properties (of the first of its features).
    const values = new Map();
    for (const v of Object.values(got[0].properties)) if (v !== null) values.set(v, (values.get(v) ?? 0) + 1);
    for (const v of leaves) {
      totals.values++;
      const n = values.get(v);
      if (!n) say(`${name} ${f.class} ${f.id}: value ${JSON.stringify(v).slice(0, 60)} is not in the GeoJSON`);
      else values.set(v, n - 1);
    }
    // Every position of the record is in the geometries, as many times.
    const want = drawn.flatMap((g) => flatPos(g.coordinates, [])).sort();
    const have = got.flatMap((g) => flatPos(g.geometry.coordinates, [])).sort();
    totals.positions += want.length;
    if (want.length !== have.length || want.some((p, i) => p !== have[i])) say(`${name} ${f.class} ${f.id}: positions differ (${want.length} in the records, ${have.length} exported)`);
  }
  // The GeoPackage against the GeoJSON, cell by cell.
  const db = new DatabaseSync(path.join(exportDir, `${name}.gpkg`), { readOnly: true });
  const layers = db.prepare("SELECT table_name FROM gpkg_contents WHERE data_type = 'features'").all().map((r) => r.table_name);
  const gjByLayer = new Map();
  for (const f of gj.features) {
    const k = `${f.properties.laag}|${f.properties.gml_id}`;
    if (gjByLayer.has(k)) say(`${name}: ${k} twice in the GeoJSON`);
    gjByLayer.set(k, f.properties);
  }
  let rows = 0;
  for (const layer of layers) {
    for (const row of db.prepare(`SELECT * FROM "${layer.replace(/"/g, '""')}"`).all()) {
      rows++;
      const props = gjByLayer.get(`${layer}|${row.gml_id}`);
      if (!props) { say(`${name} ${layer} ${row.gml_id}: in the GeoPackage, not in the GeoJSON`); continue; }
      const lower = new Map(Object.entries(props).map(([k, v]) => [k.toLowerCase(), v]));
      for (const [col, v] of Object.entries(row)) {
        if (col === "fid" || col === "geom") continue;
        totals.cells++;
        const w = lower.get(col.toLowerCase()) ?? null;
        if (w !== v) say(`${name} ${layer} ${row.gml_id}: column ${col} is ${JSON.stringify(v)} in the GeoPackage, ${JSON.stringify(w)} in the GeoJSON`);
      }
      // And the other way: every GeoJSON property is a column.
      for (const k of Object.keys(props)) if (k !== "laag" && k !== "klasse" && !(k in row) && !Object.keys(row).some((c) => c.toLowerCase() === k.toLowerCase())) say(`${name} ${layer}: property ${k} has no column`);
    }
  }
  if (rows !== gj.features.length) say(`${name}: ${rows} rows in the GeoPackage, ${gj.features.length} features in the GeoJSON`);
  totals.rows += rows;
  db.close();
  console.log(`${name}: ${gj.features.length} GeoJSON features, ${rows} GeoPackage rows in ${layers.length} layers`);
}
console.log(`\ndrawn records ${totals.features}, values looked up ${totals.values}, positions ${totals.positions}, GeoPackage rows ${totals.rows}, cells ${totals.cells}; problems ${problems}`);
console.log("records with no geometry, in no export layer:", Object.fromEntries([...notExported].sort((a, b) => b[1] - a[1])));
if (problems) process.exit(1);
