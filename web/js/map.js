// The map: leveringen drawn in RD New, as they give it. Nothing is reprojected: RD is the truth
// (docs/coordinates.md), and PDOK serves its basemaps in RD too, so even with a basemap on
// no coordinate is ever converted.
//
// Three canvases on top of each other, under the one that takes the pointer:
// - the basemap (Canvas 2D): white, PDOK's tiles or the leveringen's own maps;
// - the network (WebGL2, `gl.js`): every line and area, uploaded once, so that a frame while the
//   map moves costs the same whatever the number of features; the selection and the object under
//   the pointer on top, with a black casing;
// - what is drawn at points (Canvas 2D): markers, texts, arrowheads, the request's outline, the
//   annotations and dimensions, the measured distance. They show from street level, where a view
//   holds few of them; when a frame of them is slow, the layer is moved as a picture while the
//   map moves and drawn again when the hand rests.
// How each kind looks is `pmkl.js`. Without WebGL2 everything is drawn on the third canvas.
//
// The pointer works as in a CAD program: a click picks, a drag
// with the left button draws a selection box (left to right: what lies wholly inside; right to
// left: what it touches), the middle or right button, or the space bar, with a drag moves the map, the
// wheel zooms, a double click clears the selection. On a touch screen one finger moves and two
// zoom. What a click or a box found goes to the page (`onClick`, `onBox`), which decides.

import {
  BLACK, CASING, DRAW_ORDER, MIN_LEVEL, RD_LEVEL0, TOPO_GREY, arrowhead, detailInfoSymbol,
  labelAlign, levelOf, shapeStyle, themaColor,
} from "./pmkl.js";
import { DEPTH, drawShapes } from "./symbols.js";
import { GlLayer, buildGeometry, originOf, ringArea } from "./gl.js";

const POINT = 0;
const LINE = 1;
const OUTER = 2;
const INNER = 3;

/** PDOK's basemaps in RD (EPSG:28992), keyless; their deepest level from their capabilities. */
export const BASEMAPS = {
  brt: { max: 14, url: (z, x, y) => `https://service.pdok.nl/brt/achtergrondkaart/wmts/v2_0/standaard/EPSG:28992/${z}/${x}/${y}.png` },
  brtGrijs: { max: 14, url: (z, x, y) => `https://service.pdok.nl/brt/achtergrondkaart/wmts/v2_0/grijs/EPSG:28992/${z}/${x}/${y}.png` },
  brtPastel: { max: 14, url: (z, x, y) => `https://service.pdok.nl/brt/achtergrondkaart/wmts/v2_0/pastel/EPSG:28992/${z}/${x}/${y}.png` },
  bgt: { max: 16, url: (z, x, y) => `https://service.pdok.nl/lv/bgt/wmts/v1_0/standaardvisualisatie/EPSG:28992/${z}/${x}/${y}.png` },
  luchtfoto: { max: 19, url: (z, x, y) => `https://service.pdok.nl/hwh/luchtfotorgb/wmts/v1_0/Actueel_orthoHR/EPSG:28992/${z}/${x}/${y}.jpeg` },
};
/** The RD tiling's top left corner (PDOK's TileMatrixSet EPSG:28992). */
const TILE_ORIGIN_X = -285401.92;
const TILE_ORIGIN_Y = 903401.92;
const TILE_PX = 256;

const KIND_RANK = Object.fromEntries(DRAW_ORDER.map((k, i) => [k, i]));
export const STARTS_OFF = ["annotatie", "maatvoering", "extradetailinfo"];
/** Drawing that explains the network, picked after it. */
const DRAWING_KINDS = ["annotatie", "maatvoering"];
/** The kinds whose lines and areas the GPU draws; their points, and every other kind, are drawn
 *  on the canvas above it. The request's outline, the annotations and the dimensions stay there
 *  because they are drawn over the objects on the network. */
const GL_KINDS = new Set(["kabel", "koker", "overig", "mantelbuis", "extrageometrie",
  "eisvoorzorgsmaatregel", "eigentopografie", "extradetailinfo", "container"]);
/** A frame of the point layer slower than this is moved as a picture while the map moves. */
const OVERLAY_BUDGET_MS = 10;
/** How far from the pointer, in pixels, a click or a hover finds a feature. */
const REACH = 8;
/** How strongly what is not brought forward is drawn, when a layer, a netbeheerder or a
 *  levering is (hovering its row in the panel). */
const DIMMED = 0.12;

/** A canvas under `top`, filling the same box, that takes no pointer events. */
function layerUnder(top) {
  const c = document.createElement("canvas");
  c.setAttribute("aria-hidden", "true");
  c.style.cssText = "position:absolute;inset:0;width:100%;height:100%;pointer-events:none;transform-origin:0 0";
  top.parentNode.insertBefore(c, top);
  return c;
}

export class MapView {
  constructor(canvas, { onClick, onBox, onDoubleClick, onHover, onPointer, onView, onBasemapError } = {}) {
    // `canvas` takes the pointer and the keyboard; the drawing is on the layers under it.
    this.canvas = canvas;
    this.base = layerUnder(canvas);
    this.baseCtx = this.base.getContext("2d");
    this.gl = null;
    const glCanvas = layerUnder(canvas);
    try {
      this.gl = new GlLayer(glCanvas, { onLost: () => this.glLost(), onRestored: () => this.glRestored() });
    } catch (e) {
      console.warn("WebGL2 not available, drawing with Canvas 2D:", e.message);
      glCanvas.remove();
    }
    this.overlay = layerUnder(canvas);
    this.ctx = this.overlay.getContext("2d");
    // The selection box while it is drawn.
    this.boxEl = document.createElement("div");
    this.boxEl.className = "select-box";
    this.boxEl.hidden = true;
    canvas.parentNode.insertBefore(this.boxEl, canvas.nextSibling);
    this.overlayView = null;
    this.lastOverlayMs = 0;
    const none = () => {};
    this.onClick = onClick ?? none;
    this.onBox = onBox ?? none;
    this.onDoubleClick = onDoubleClick ?? none;
    this.onHover = onHover ?? none;
    this.onPointer = onPointer ?? none;
    this.onView = onView ?? none;
    this.onBasemapError = onBasemapError ?? none;
    this.view = { cx: 155000, cy: 463000, res: 100 };
    this.data = null;
    this.runs = [];
    this.selection = new Set();
    this.selRuns = [];
    this.hovered = -1;
    this.hoverRuns = [];
    this.focus = null;          // {type: "layer" | "owner" | "source" | "feature", index}
    this.focusRuns = [];
    this.mode = "select";       // or "measure"
    this.measure = { points: [], cursor: null, done: false };
    this.basemap = null;
    this.basemapOpacity = 1;
    this.leveringMaps = new Map();
    this.shownSource = null;
    this.tiles = new Map();
    this.tileFailures = 0;
    this.lastRenderMs = 0;
    this.pending = 0;
    this.idleTimer = 0;
    this.dpr = 1;
    this.resize();
    new ResizeObserver(() => this.resize()).observe(canvas);
    this.bindInput();
  }

  // ── data ──────────────────────────────────────────────────────────────────

  /** Takes what the worker read: the positions, parts and per-feature tables, and the overview.
   *  `visible(layer)` says whether a layer starts on; by default all but those in STARTS_OFF. */
  setData(d, visible = (l) => !STARTS_OFF.includes(l.kind)) {
    const n = d.layers.length;
    const first = new Uint32Array(n + 1);
    const parts = d.parts;
    const bbox = new Float64Array(n * 4);
    for (let f = 0; f < n; f++) {
      bbox[f * 4] = Infinity;
      bbox[f * 4 + 1] = Infinity;
      bbox[f * 4 + 2] = -Infinity;
      bbox[f * 4 + 3] = -Infinity;
    }
    // Parts come in feature order: the first part of each feature is where the counts so far end.
    const count = new Uint32Array(n);
    for (let p = 0; p < parts.length; p += 4) count[parts[p]]++;
    for (let f = 0; f < n; f++) first[f + 1] = first[f] + count[f];
    for (let p = 0; p < parts.length; p += 4) {
      const f = parts[p];
      const s = parts[p + 2], c = parts[p + 3];
      for (let i = s; i < s + c; i++) {
        const x = d.coords[i * 2], y = d.coords[i * 2 + 1];
        if (x < bbox[f * 4]) bbox[f * 4] = x;
        if (y < bbox[f * 4 + 1]) bbox[f * 4 + 1] = y;
        if (x > bbox[f * 4 + 2]) bbox[f * 4 + 2] = x;
        if (y > bbox[f * 4 + 3]) bbox[f * 4 + 3] = y;
      }
    }
    const layers = d.overview.layers.map((l) => ({
      ...l, rank: KIND_RANK[l.kind] ?? 99, color: themaColor(l.thema), visible: visible(l),
    }));
    // Sorted once: by the order of drawing, then layer and status, so that a run draws alike.
    const order = Uint32Array.from({ length: n }, (_, i) => i);
    order.sort((a, b) => {
      const la = layers[d.layers[a]], lb = layers[d.layers[b]];
      return la.rank - lb.rank || d.layers[a] - d.layers[b] || d.statuses[a] - d.statuses[b];
    });
    const labels = new Map(d.labels.labels.map(([f, text, rot, h, v]) => [f, { text, rot, h, v }]));
    const rotations = new Map(d.labels.symbolRotations);
    this.data = {
      n, coords: d.coords, parts, first, bbox, layer: d.layers, status: d.statuses,
      subtype: d.subtypes, owner: d.owners, source: d.sources, layers, order, labels, rotations,
      subtypes: d.overview.subtypes, hiddenOwners: new Set(), hiddenSources: new Set(),
      owners: d.overview.netbeheerders.length, sources: d.overview.leveringen.length,
    };
    this.runs = [];
    if (this.drawsGl) this.uploadGl();
    this.data.overlayOrder = this.overlayOrderOf();
    this.grid = this.buildGrid();
    this.selection = new Set();
    this.selRuns = [];
    this.hovered = -1;
    this.hoverRuns = [];
    this.focus = null;
    this.focusRuns = [];
    this.redraw();
  }

  /** Whether the GPU draws the network now: the browser has WebGL2 and has not taken it away. */
  get drawsGl() {
    return Boolean(this.gl) && !this.gl.lost;
  }

  /** The network to the GPU: its lines and areas in drawing order, uploaded once. */
  uploadGl() {
    const d = this.data;
    this.runs = this.runsOf(d.order);
    this.origin = originOf(d.coords);
    const geo = buildGeometry(d, this.runs, this.origin);
    this.gl.setData(geo.segments, geo.vertices, this.origin, d.owners, d.sources);
    for (const run of this.runs) delete run.features;
    this.hiddenSig = null;
  }

  /** The features the Canvas above the GPU's layer draws: with the GPU drawing the network,
   *  only those that draw something there (a point, or a kind the GPU leaves to it); without
   *  it, every feature. */
  overlayOrderOf() {
    const d = this.data;
    if (!this.drawsGl) return d.order;
    const pointy = (f) => {
      for (let p = d.first[f]; p < d.first[f + 1]; p++) if (d.parts[p * 4 + 1] === POINT) return true;
      return false;
    };
    return d.order.filter((f) => !GL_KINDS.has(d.layers[d.layer[f]].kind) || pointy(f));
  }

  /** The browser took the GPU's context away: the Canvas draws the network until it is back,
   *  so that the map never stands without its cables and pipes. */
  glLost() {
    console.warn("WebGL2 context lost, drawing with Canvas 2D until it is back");
    this.selRuns = [];
    this.hoverRuns = [];
    this.focusRuns = [];
    if (this.data) this.data.overlayOrder = this.overlayOrderOf();
    this.overlayView = null;
    this.redraw();
  }

  /** The context is back, empty: the network, the selection and the hovered feature go up again. */
  glRestored() {
    this.gl.resize(this.w, this.h, this.dpr);
    if (this.data) {
      this.uploadGl();
      this.data.overlayOrder = this.overlayOrderOf();
      this.selRuns = this.highlightRuns("selection", [...this.selection]);
      this.hoverRuns = this.highlightRuns("hover", this.hovered >= 0 ? [this.hovered] : []);
      this.focusRuns = this.highlightRuns("focus", this.focus?.type === "feature" ? [this.focus.index] : []);
    }
    this.overlayView = null;
    this.redraw();
  }

  /** Features in drawing order as runs drawn alike: layer and status. */
  runsOf(order) {
    const d = this.data, runs = [];
    let key = -1;
    for (const f of order) {
      const k = d.layer[f] * 4 + d.status[f];
      if (k !== key) {
        runs.push({ layer: d.layer[f], status: d.status[f], features: [] });
        key = k;
      }
      runs.at(-1).features.push(f);
    }
    return runs;
  }

  /** No leveringen: an empty map. */
  clear() {
    this.data = null;
    this.runs = [];
    this.grid = null;
    this.selection = new Set();
    this.hovered = -1;
    this.leveringMaps.clear();
    this.redraw();
  }

  /** A grid over the features' boxes, for finding what was clicked. */
  buildGrid() {
    const { n, bbox } = this.data;
    let x0 = Infinity, y0 = Infinity, x1 = -Infinity, y1 = -Infinity;
    for (let f = 0; f < n; f++) {
      if (!(bbox[f * 4] <= bbox[f * 4 + 2])) continue;
      x0 = Math.min(x0, bbox[f * 4]); y0 = Math.min(y0, bbox[f * 4 + 1]);
      x1 = Math.max(x1, bbox[f * 4 + 2]); y1 = Math.max(y1, bbox[f * 4 + 3]);
    }
    if (!isFinite(x0)) return null;
    const size = Math.max((x1 - x0) / 256, (y1 - y0) / 256, 1);
    const cols = Math.max(1, Math.ceil((x1 - x0) / size) + 1);
    const rows = Math.max(1, Math.ceil((y1 - y0) / size) + 1);
    const cells = new Map();
    const wide = [];
    for (let f = 0; f < n; f++) {
      if (!(bbox[f * 4] <= bbox[f * 4 + 2])) continue;
      const c0 = Math.floor((bbox[f * 4] - x0) / size), c1 = Math.floor((bbox[f * 4 + 2] - x0) / size);
      const r0 = Math.floor((bbox[f * 4 + 1] - y0) / size), r1 = Math.floor((bbox[f * 4 + 3] - y0) / size);
      if ((c1 - c0 + 1) * (r1 - r0 + 1) > 256) {
        wide.push(f);
        continue;
      }
      for (let r = r0; r <= r1; r++) {
        for (let c = c0; c <= c1; c++) {
          const k = r * cols + c;
          let list = cells.get(k);
          if (!list) cells.set(k, (list = []));
          list.push(f);
        }
      }
    }
    return { x0, y0, size, cols, rows, cells, wide };
  }

  setLayerVisible(i, on) {
    this.data.layers[i].visible = on;
    this.redraw();
  }

  setOwnerVisible(i, on) {
    if (on) this.data.hiddenOwners.delete(i);
    else this.data.hiddenOwners.add(i);
    this.redraw();
  }

  /** Shows or hides a levering, by its index in the overview's `leveringen`. */
  setSourceVisible(k, on) {
    if (on) this.data.hiddenSources.delete(k);
    else this.data.hiddenSources.add(k);
    this.redraw();
  }

  /** Brings layers, a netbeheerder, a levering or one feature forward by dimming the rest:
   *  `{type: "layer", indices}`, `{type: "owner" | "source" | "feature", index}`, or null for none. */
  setFocus(focus) {
    const key = (f) => (f ? `${f.type}|${f.type === "layer" ? f.indices.join(",") : f.index}` : "");
    if (key(this.focus) === key(focus)) return;
    this.focus = focus && focus.type === "layer" ? { ...focus, layers: new Set(focus.indices) } : focus;
    // On the GPU a feature brought forward is drawn again over its dimmed run, as the selection is.
    this.focusRuns = this.highlightRuns("focus", focus?.type === "feature" ? [focus.index] : []);
    this.redraw();
  }

  /** Whether a layer is dimmed by a layer focus, or by one feature brought forward (all are). */
  layerDimmed(layer) {
    return (this.focus?.type === "layer" && !this.focus.layers.has(layer)) || this.focus?.type === "feature";
  }

  /** The selected features (indices). They are drawn with a casing on top. */
  setSelection(indices) {
    this.selection = new Set(indices);
    this.selRuns = this.highlightRuns("selection", [...this.selection]);
    this.redraw();
  }

  /** The feature under the pointer (or chosen in a list), drawn with a heavier casing; -1 none. */
  setHover(i) {
    if (i === this.hovered) return;
    this.hovered = i;
    this.hoverRuns = this.highlightRuns("hover", i >= 0 ? [i] : []);
    this.redraw();
  }

  /** Uploads a highlight set to the GPU, as runs by layer (for their colour). */
  highlightRuns(set, features) {
    if (!this.drawsGl || !this.data) return [];
    const d = this.data;
    const byLayer = new Map();
    for (const f of features) {
      if (f < 0 || f >= d.n) continue;
      if (!byLayer.has(d.layer[f])) byLayer.set(d.layer[f], []);
      byLayer.get(d.layer[f]).push(f);
    }
    const runs = [...byLayer].map(([layer, feats]) => ({ layer, features: feats }));
    const geo = buildGeometry(d, runs, this.origin);
    this.gl.upload(set, geo.segments, geo.vertices);
    for (const r of runs) r.count = r.features.length;
    return runs;
  }

  /** Whether a feature is drawn at this level, with its layer and owner on. */
  shown(f, level) {
    const d = this.data;
    const layer = d.layers[d.layer[f]];
    if (!layer.visible || level < (MIN_LEVEL[layer.kind] ?? 0)) return false;
    if (d.hiddenSources.size && d.hiddenSources.has(d.source[f])) return false;
    if (d.hiddenOwners.size && d.hiddenOwners.has(d.owner[f])) return false;
    return true;
  }

  /** How strongly a feature is drawn, with something brought forward. */
  focusAlpha(f) {
    const fo = this.focus, d = this.data;
    if (!fo) return 1;
    const on = fo.type === "layer" ? fo.layers.has(d.layer[f])
      : fo.type === "feature" ? f === fo.index
      : fo.type === "owner" ? d.owner[f] === fo.index : d.source[f] === fo.index;
    return on ? 1 : DIMMED;
  }

  // ── the view ──────────────────────────────────────────────────────────────

  resize() {
    const r = this.canvas.getBoundingClientRect();
    this.dpr = window.devicePixelRatio || 1;
    this.w = Math.max(1, r.width);
    this.h = Math.max(1, r.height);
    for (const c of [this.base, this.overlay]) {
      c.width = Math.round(this.w * this.dpr);
      c.height = Math.round(this.h * this.dpr);
    }
    this.gl?.resize(this.w, this.h, this.dpr);
    this.overlayView = null;
    this.redraw();
  }

  /** Shows an RD box [x0, y0, x1, y1], with a margin. */
  fit(b, margin = 0.08) {
    if (!b) return;
    const w = Math.max(b[2] - b[0], 1), h = Math.max(b[3] - b[1], 1);
    this.view.cx = (b[0] + b[2]) / 2;
    this.view.cy = (b[1] + b[3]) / 2;
    this.view.res = Math.max(w / this.w, h / this.h) * (1 + margin * 2);
    this.clampView();
    this.redraw();
  }

  clampView() {
    this.view.res = Math.min(Math.max(this.view.res, 0.004), 4000);
  }

  zoomAt(factor, sx = this.w / 2, sy = this.h / 2) {
    const [x, y] = this.toRd(sx, sy);
    this.view.res /= factor;
    this.clampView();
    this.view.cx = x - (sx - this.w / 2) * this.view.res;
    this.view.cy = y + (sy - this.h / 2) * this.view.res;
    this.interact();
  }

  toRd(sx, sy) {
    const v = this.view;
    return [v.cx + (sx - this.w / 2) * v.res, v.cy - (sy - this.h / 2) * v.res];
  }

  toScreen(x, y) {
    const v = this.view;
    return [(x - v.cx) / v.res + this.w / 2, this.h / 2 - (y - v.cy) / v.res];
  }

  get level() {
    return levelOf(this.view.res);
  }

  // ── frames ────────────────────────────────────────────────────────────────

  /** A full frame, soon. */
  redraw() {
    if (this.pending) return;
    this.pending = requestAnimationFrame(() => {
      this.pending = 0;
      this.render();
    });
  }

  /** The view moved: the basemap and the network are drawn on the next frame; the point layer
   *  too when it draws fast enough, else it is moved as a picture and drawn when the hand rests. */
  interact() {
    this.onView(this.view);
    if (this.lastOverlayMs < OVERLAY_BUDGET_MS || !this.overlayView) {
      this.redraw();
      return;
    }
    if (!this.pending) {
      this.pending = requestAnimationFrame(() => {
        this.pending = 0;
        this.render(false);
      });
    }
    clearTimeout(this.idleTimer);
    this.idleTimer = setTimeout(() => this.redraw(), 120);
  }

  /** Draws a frame; with `overlay` false the point layer is moved, not drawn. */
  render(overlay = true) {
    const t0 = performance.now();
    const base = this.baseCtx;
    base.setTransform(this.dpr, 0, 0, this.dpr, 0, 0);
    base.fillStyle = "#ffffff";
    base.fillRect(0, 0, this.w, this.h);
    if (this.basemap) this.drawBasemap(base);
    if (this.drawsGl) this.renderGl();
    if (overlay) {
      const t1 = performance.now();
      const ctx = this.ctx;
      ctx.setTransform(1, 0, 0, 1, 0, 0);
      ctx.clearRect(0, 0, this.overlay.width, this.overlay.height);
      ctx.setTransform(this.dpr, 0, 0, this.dpr, 0, 0);
      if (this.data) this.drawData(ctx);
      this.drawMeasure(ctx);
      this.overlay.style.transform = "";
      this.overlayView = { ...this.view };
      this.lastOverlayMs = performance.now() - t1;
    } else {
      this.moveOverlay();
    }
    this.lastRenderMs = performance.now() - t0;
    this.onView(this.view);
  }

  /** The point layer as drawn for `overlayView`, moved and scaled to the view (a CSS transform:
   *  nothing is drawn). */
  moveOverlay() {
    const s = this.overlayView, v = this.view;
    if (!s) return;
    const k = s.res / v.res;
    const dx = (s.cx - v.cx) / v.res + (this.w * (1 - k)) / 2;
    const dy = -(s.cy - v.cy) / v.res + (this.h * (1 - k)) / 2;
    this.overlay.style.transform = `translate(${dx}px, ${dy}px) scale(${k})`;
  }

  /** The network on the GPU, by `shapeStyle`; then the selection and the hovered feature with a
   *  casing. */
  renderGl() {
    const gl = this.gl;
    const d = this.data;
    const fo = this.focus;
    const glFocus = fo?.type === "owner" ? { kind: 1, index: fo.index === 0xffffffff ? 0 : fo.index + 1 }
      : fo?.type === "source" ? { kind: 2, index: fo.index } : { kind: 0, index: 0 };
    gl.begin(this.view, glFocus);
    if (!d || !gl.ready) return;
    // Hidden owners and sources, also when the page set them directly.
    const sig = `${[...d.hiddenOwners].join(",")}|${[...d.hiddenSources].join(",")}`;
    if (sig !== this.hiddenSig) {
      gl.setHidden(d.hiddenOwners, d.hiddenSources);
      this.hiddenSig = sig;
    }
    const level = this.level;
    for (const run of this.runs) {
      const layer = d.layers[run.layer];
      const kind = layer.kind;
      if (!GL_KINDS.has(kind) || !layer.visible || level < (MIN_LEVEL[kind] ?? 0)) continue;
      const s = shapeStyle(kind, layer.class, layer.color, run.status, level);
      const dim = this.layerDimmed(run.layer) ? DIMMED : 1;
      const o = { dim };
      if (s.fill) gl.fillAreas(run.fans[0], run.fans[1], s.fill.color, o);
      if (s.rings) gl.stroke(run.rings[0], run.rings[1], s.rings.color, s.rings.width, s.rings.dash, o);
      for (const l of s.lines) gl.stroke(run.lines[0], run.lines[1], l.color, l.width, l.dash, o);
    }
    // The feature brought forward, the selection, then the hovered feature, over everything: a black casing with the feature's own colour on it, heavier for the hovered one.
    for (const [set, runs, casing, width] of [["focus", this.focusRuns, 6, 3], ["selection", this.selRuns, 6, 3], ["hover", this.hoverRuns, 8, 4]]) {
      for (const run of runs) {
        const layer = d.layers[run.layer];
        // A hidden layer takes its selection with it, as a hidden netbeheerder or levering does
        // (those the shader drops).
        if (!layer.visible || level < (MIN_LEVEL[layer.kind] ?? 0)) continue;
        const color = layerColor(layer);
        const o = { set, focus: false };
        gl.stroke(run.rings[0], run.rings[1], CASING, casing - 1, [], o);
        gl.stroke(run.lines[0], run.lines[1], CASING, casing, [], o);
        gl.stroke(run.rings[0], run.rings[1], color, width - 1, [], o);
        gl.stroke(run.lines[0], run.lines[1], color, width, [], o);
      }
    }
  }

  drawData(ctx) {
    const d = this.data, v = this.view, level = this.level;
    const half = { w: (this.w / 2) * v.res, h: (this.h / 2) * v.res };
    const pad = 40 * v.res;   // markers and labels reach past their point
    const vx0 = v.cx - half.w - pad, vx1 = v.cx + half.w + pad;
    const vy0 = v.cy - half.h - pad, vy1 = v.cy + half.h + pad;
    this.sx = (x) => (x - v.cx) / v.res + this.w / 2;
    this.sy = (y) => this.h / 2 - (y - v.cy) / v.res;
    // With the GPU drawing the network, only the features that draw something here. With a
    // netbeheerder or levering brought forward, the rest first and faint, then it.
    const order = d.overlayOrder;
    const passes = this.focus && this.focus.type !== "layer" ? [DIMMED, 1] : [null];
    for (const pass of passes) {
      let run = [];
      let runKey = -1;
      const flush = () => {
        if (run.length) {
          const layerIndex = d.layer[run[0]];
          ctx.globalAlpha = pass ?? (this.layerDimmed(layerIndex) ? DIMMED : 1);
          this.drawRun(ctx, run, level);
          ctx.globalAlpha = 1;
        }
        run = [];
      };
      for (let i = 0; i < order.length; i++) {
        const f = order[i];
        if (!this.shown(f, level)) continue;
        if (pass !== null && this.focusAlpha(f) !== pass) continue;
        const b = f * 4;
        if (d.bbox[b] > vx1 || d.bbox[b + 2] < vx0 || d.bbox[b + 1] > vy1 || d.bbox[b + 3] < vy0) continue;
        const key = d.layer[f] * 4 + d.status[f];
        if (key !== runKey) {
          flush();
          runKey = key;
        }
        run.push(f);
      }
      flush();
    }
    // Without the GPU the selection and the hovered feature are drawn here, as on the GPU.
    if (!this.drawsGl) {
      if (this.focus?.type === "feature" && this.shown(this.focus.index, level)) this.casing(ctx, this.focus.index, 6, 3);
      for (const f of this.selection) if (this.shown(f, level)) this.casing(ctx, f, 6, 3);
      if (this.hovered >= 0 && this.shown(this.hovered, level)) this.casing(ctx, this.hovered, 8, 4);
    }
    // A selected or hovered point gets a black ring.
    for (const f of [...this.selection, this.hovered]) {
      if (f < 0 || !this.shown(f, level)) continue;
      this.eachPoint(f, (x, y) => {
        ctx.beginPath();
        ctx.arc(x, y, f === this.hovered ? 9 : 8, 0, Math.PI * 2);
        ctx.strokeStyle = CASING;
        ctx.lineWidth = f === this.hovered ? 3 : 2.5;
        ctx.stroke();
      });
    }
  }

  /** A feature's lines with a black casing and its own colour on top (no GPU). */
  casing(ctx, f, casing, width) {
    const color = layerColor(this.data.layers[this.data.layer[f]]);
    for (const [style, w] of [[CASING, casing], [color, width]]) {
      ctx.beginPath();
      if (!this.trace(ctx, f, [LINE, OUTER, INNER])) return;
      ctx.strokeStyle = style;
      ctx.lineWidth = w;
      ctx.lineJoin = "round";
      ctx.lineCap = "round";
      ctx.stroke();
    }
  }

  /** Adds a feature's parts of these kinds to the current path; returns whether any was added. */
  trace(ctx, f, kinds) {
    const d = this.data, sx = this.sx, sy = this.sy;
    let any = false;
    for (let p = d.first[f]; p < d.first[f + 1]; p++) {
      const kind = d.parts[p * 4 + 1];
      if (!kinds.includes(kind)) continue;
      const s = d.parts[p * 4 + 2], c = d.parts[p * 4 + 3];
      if (kind === POINT) continue;
      if (kind === LINE) {
        ctx.moveTo(sx(d.coords[s * 2]), sy(d.coords[s * 2 + 1]));
        for (let k = 1; k < c; k++) ctx.lineTo(sx(d.coords[(s + k) * 2]), sy(d.coords[(s + k) * 2 + 1]));
      } else {
        // Outer rings one way round and holes the other, for the non-zero fill (as gl.js).
        const back = (kind === OUTER) !== (ringArea(d.coords, s, c) > 0);
        const at = (k) => s + (back ? c - 1 - k : k);
        ctx.moveTo(sx(d.coords[at(0) * 2]), sy(d.coords[at(0) * 2 + 1]));
        for (let k = 1; k < c; k++) ctx.lineTo(sx(d.coords[at(k) * 2]), sy(d.coords[at(k) * 2 + 1]));
        ctx.closePath();
      }
      any = true;
    }
    return any;
  }

  /** Calls `fn(x, y)` in screen pixels for each of a feature's points. */
  eachPoint(f, fn) {
    const d = this.data;
    for (let p = d.first[f]; p < d.first[f + 1]; p++) {
      if (d.parts[p * 4 + 1] !== POINT) continue;
      const s = d.parts[p * 4 + 2];
      fn(this.sx(d.coords[s * 2]), this.sy(d.coords[s * 2 + 1]));
    }
  }

  /** The last segment's direction of a feature's line, in degrees clockwise from east. */
  endDirection(f) {
    const d = this.data;
    for (let p = d.first[f + 1] - 1; p >= d.first[f]; p--) {
      if (d.parts[p * 4 + 1] !== LINE) continue;
      const s = d.parts[p * 4 + 2], c = d.parts[p * 4 + 3];
      if (c < 2) continue;
      const a = s + c - 2, b = s + c - 1;
      const x0 = this.sx(d.coords[a * 2]), y0 = this.sy(d.coords[a * 2 + 1]);
      const x1 = this.sx(d.coords[b * 2]), y1 = this.sy(d.coords[b * 2 + 1]);
      return { x: x1, y: y1, deg: (Math.atan2(y1 - y0, x1 - x0) * 180) / Math.PI };
    }
    return null;
  }

  /** A run's lines and areas on Canvas 2D by `shapeStyle` (what the GPU does not draw), then
   *  its markers, arrowheads and texts. */
  drawRun(ctx, run, level) {
    const d = this.data;
    const layer = d.layers[d.layer[run[0]]];
    const status = d.status[run[0]];
    const color = layer.color;
    if (!(this.drawsGl && GL_KINDS.has(layer.kind))) {
      const s = shapeStyle(layer.kind, layer.class, color, status, level);
      const path = (kinds) => {
        ctx.beginPath();
        let any = false;
        for (const f of run) any = this.trace(ctx, f, kinds) || any;
        return any;
      };
      const stroke = (st) => {
        ctx.strokeStyle = st.color;
        ctx.lineWidth = st.width;
        ctx.setLineDash(st.dash);
        ctx.lineJoin = "round";
        ctx.lineCap = st.dash.length ? "butt" : "round";
        ctx.stroke();
        ctx.setLineDash([]);
      };
      if (s.fill && path([OUTER, INNER])) {
        ctx.fillStyle = s.fill.color;
        // Non-zero: overlapping areas of a run are one area, not stripes where they cross.
        ctx.fill("nonzero");
      }
      if (s.rings && path([OUTER, INNER])) stroke(s.rings);
      for (const l of s.lines) if (path([LINE])) stroke(l);
    }
    const rotation = (f) => d.rotations.get(f) ?? 0;
    // Planned or out of use: white inside its colour, as the downloads draw it, so a point shows
    // its status as a line does by its dashes.
    const hollow = Boolean(status);
    switch (layer.kind) {
      case "kabel":
      case "koker":
      case "overig":
      case "extrageometrie":
        this.points(run, (x, y) => this.marker(ctx, "circle", x, y, 3.5, color, 0, hollow));
        break;
      // A kast, put, gebouw, toren or mast: a square in the thema colour.
      case "container": {
        const size = level >= 16 ? 12 : level >= 14 ? 10 : 8;
        this.points(run, (x, y, f) => this.marker(ctx, "square", x, y, size, color, rotation(f), hollow));
        break;
      }
      // An element on the line (a mof, an afsluiter): a circle in the thema colour.
      case "leidingelement":
        this.points(run, (x, y) => this.marker(ctx, "circle", x, y, level >= 16 ? 5 : 4, color, 0, hollow));
        break;
      // A depth: PMKL's black marker, its dieptePeil beside it.
      case "diepte": {
        const shapes = DEPTH[layer.class === "DiepteNAP" ? "nap" : "maaiveld"];
        this.points(run, (x, y, f) => drawShapes(ctx, shapes, BLACK, x, y, 14, 18, rotation(f)));
        this.labels(ctx, run, { dx: 14, dy: -11, align: "left", rotate: rotation });
        break;
      }
      case "eigentopografie":
        this.points(run, (x, y) => {
          ctx.beginPath();
          ctx.arc(x, y, 3.5, 0, Math.PI * 2);
          ctx.strokeStyle = TOPO_GREY;
          ctx.lineWidth = 1;
          ctx.stroke();
        });
        break;
      case "extradetailinfo":
        this.points(run, (x, y) => detailInfoSymbol(ctx, x, y, 13));
        break;
      // Annotations and dimensions: black, their texts, arrowheads at their points (PMKL ch. 9).
      case "maatvoering":
      case "annotatie": {
        const subtype = (f) => d.subtypes[d.subtype[f]] ?? "";
        const head = (f) => subtype(f).includes("pijlpunt");
        this.points(run, (x, y, f) => {
          if (head(f)) arrowhead(ctx, x, y, d.labels.get(f)?.rot ?? 0);
        });
        for (const f of run) {
          if (subtype(f) === "annotatiepijlEnkelgericht") {
            const e = this.endDirection(f);
            if (e) arrowhead(ctx, e.x - 5 * Math.cos((e.deg * Math.PI) / 180),
              e.y - 5 * Math.sin((e.deg * Math.PI) / 180), e.deg);
          }
        }
        this.labels(ctx, run.filter((f) => !head(f)));
        break;
      }
    }
  }

  points(run, fn) {
    for (const f of run) this.eachPoint(f, (x, y) => fn(x, y, f));
  }

  /** A marker: filled in the colour, with a white edge. */
  marker(ctx, shape, x, y, size, color, rotation = 0, hollow = false) {
    ctx.beginPath();
    if (shape === "square") {
      ctx.save();
      ctx.translate(x, y);
      if (rotation) ctx.rotate((rotation * Math.PI) / 180);
      ctx.rect(-size / 2, -size / 2, size, size);
      ctx.restore();
    } else {
      ctx.arc(x, y, size, 0, Math.PI * 2);
    }
    ctx.fillStyle = hollow ? "#ffffff" : color;
    ctx.fill();
    ctx.strokeStyle = hollow ? color : "#ffffff";
    ctx.lineWidth = 1.5;
    ctx.stroke();
  }

  labels(ctx, run, fixed) {
    const d = this.data;
    ctx.font = '13px "Liberation Sans", Arial, Helvetica, sans-serif';
    ctx.fillStyle = BLACK;
    for (const f of run) {
      const l = d.labels.get(f);
      if (!l) continue;
      this.eachPoint(f, (x, y) => {
        ctx.save();
        ctx.translate(x, y);
        if (fixed) {
          const r = fixed.rotate ? fixed.rotate(f) : 0;
          if (r) ctx.rotate((r * Math.PI) / 180);
          ctx.textAlign = fixed.align;
          ctx.textBaseline = "middle";
          ctx.fillText(l.text, fixed.dx, fixed.dy);
        } else {
          if (l.rot) ctx.rotate((l.rot * Math.PI) / 180);
          const a = labelAlign(l.h, l.v);
          ctx.textAlign = a.textAlign;
          ctx.textBaseline = a.textBaseline;
          ctx.fillText(l.text, 0, 0);
        }
        ctx.restore();
      });
    }
  }

  // ── measuring ─────────────────────────────────────────────────────────────

  /** `select` (the default) or `measure`: clicks add points, a double click ends the line. */
  setMode(mode) {
    this.mode = mode;
    this.measure = { points: [], cursor: null, done: false };
    this.canvas.classList.toggle("measuring", mode === "measure");
    this.redraw();
  }

  /** The measured length so far, in metres, with the stretch to the pointer. */
  measured() {
    const m = this.measure;
    const pts = m.done || !m.cursor ? m.points : [...m.points, m.cursor];
    let total = 0;
    for (let i = 1; i < pts.length; i++) total += Math.hypot(pts[i][0] - pts[i - 1][0], pts[i][1] - pts[i - 1][1]);
    return total;
  }

  drawMeasure(ctx) {
    const m = this.measure;
    if (this.mode !== "measure" || !m.points.length) return;
    const pts = m.done || !m.cursor ? m.points : [...m.points, m.cursor];
    const scr = pts.map(([x, y]) => this.toScreen(x, y));
    ctx.lineJoin = "round";
    ctx.lineCap = "round";
    for (const [style, w] of [["#ffffff", 5], ["#ea580c", 2.5]]) {
      ctx.beginPath();
      scr.forEach(([x, y], i) => (i ? ctx.lineTo(x, y) : ctx.moveTo(x, y)));
      ctx.strokeStyle = style;
      ctx.lineWidth = w;
      ctx.stroke();
    }
    for (const [x, y] of scr) {
      ctx.beginPath();
      ctx.arc(x, y, 4, 0, Math.PI * 2);
      ctx.fillStyle = "#ffffff";
      ctx.fill();
      ctx.strokeStyle = "#ea580c";
      ctx.lineWidth = 2;
      ctx.stroke();
    }
    // The total at the last point.
    const [lx, ly] = scr.at(-1);
    const text = formatLength(this.measured());
    ctx.font = '600 13px system-ui, "Segoe UI", Arial, sans-serif';
    const tw = ctx.measureText(text).width;
    ctx.fillStyle = "rgba(255,255,255,0.95)";
    ctx.strokeStyle = "#ea580c";
    ctx.lineWidth = 1;
    ctx.beginPath();
    ctx.roundRect(lx + 10, ly - 24, tw + 14, 22, 6);
    ctx.fill();
    ctx.stroke();
    ctx.fillStyle = "#1f2328";
    ctx.textAlign = "left";
    ctx.textBaseline = "middle";
    ctx.fillText(text, lx + 17, ly - 13);
  }

  // ── the basemap ───────────────────────────────────────────────────────────

  setBasemap(id) {
    this.basemap = id && (BASEMAPS[id] || id === "levering") ? id : null;
    this.tileFailures = 0;
    this.redraw();
  }

  /** A levering's own background map: an image and the RD box it covers, by the levering's id. */
  setLeveringMap(id, bitmap, bounds) {
    if (bitmap) this.leveringMaps.set(id, { bitmap, bounds });
    else this.leveringMaps.delete(id);
    this.redraw();
  }

  setBasemapOpacity(o) {
    this.basemapOpacity = o;
    this.redraw();
  }

  drawBasemap(ctx) {
    const v = this.view;
    if (this.basemap === "levering") {
      // Each levering's map, for the leveringen that are on (`shownSource` is set by the page).
      ctx.save();
      ctx.globalAlpha = this.basemapOpacity;
      ctx.imageSmoothingQuality = "high";
      for (const [id, m] of this.leveringMaps) {
        if (this.shownSource && !this.shownSource(id)) continue;
        const [x0, y0, x1, y1] = m.bounds;
        ctx.drawImage(m.bitmap, (x0 - v.cx) / v.res + this.w / 2, this.h / 2 - (y1 - v.cy) / v.res,
          (x1 - x0) / v.res, (y1 - y0) / v.res);
      }
      ctx.restore();
      return;
    }
    const src = BASEMAPS[this.basemap];
    // The level whose tiles are at least as sharp as the screen, up to the service's deepest.
    const z = Math.max(0, Math.min(src.max, Math.ceil(this.level - 0.25)));
    const tileM = (TILE_PX * RD_LEVEL0) / 2 ** z;
    const [x0, y1] = this.toRd(0, 0);
    const [x1, y0] = this.toRd(this.w, this.h);
    const c0 = Math.floor((x0 - TILE_ORIGIN_X) / tileM), c1 = Math.floor((x1 - TILE_ORIGIN_X) / tileM);
    const r0 = Math.floor((TILE_ORIGIN_Y - y1) / tileM), r1 = Math.floor((TILE_ORIGIN_Y - y0) / tileM);
    const px = tileM / v.res;
    ctx.save();
    ctx.globalAlpha = this.basemapOpacity;
    for (let r = r0; r <= r1; r++) {
      for (let c = c0; c <= c1; c++) {
        if (r < 0 || c < 0 || r >= 2 ** z || c >= 2 ** z) continue;
        const img = this.tile(src.url(z, c, r));
        if (!img) continue;
        const sx = (TILE_ORIGIN_X + c * tileM - v.cx) / v.res + this.w / 2;
        const sy = this.h / 2 - (TILE_ORIGIN_Y - r * tileM - v.cy) / v.res;
        ctx.drawImage(img, sx, sy, px + 0.5, px + 0.5);
      }
    }
    ctx.restore();
  }

  /** A loaded tile, or null while it loads (a frame follows when it does). */
  tile(url) {
    let t = this.tiles.get(url);
    if (!t) {
      const img = new Image();
      t = { img, ok: false };
      img.decoding = "async";
      img.referrerPolicy = "no-referrer";
      img.onload = () => {
        t.ok = true;
        this.redraw();
      };
      img.onerror = () => {
        this.tileFailures++;
        if (this.tileFailures === 3) this.onBasemapError();
      };
      img.src = url;
      this.tiles.set(url, t);
      if (this.tiles.size > 600) {
        // The oldest tiles go first.
        const drop = [...this.tiles.keys()].slice(0, 200);
        for (const k of drop) this.tiles.delete(k);
      }
    }
    return t.ok ? t.img : null;
  }

  // ── picking ───────────────────────────────────────────────────────────────

  /** Candidates in the grid around an RD box. */
  candidates(x0, y0, x1, y1) {
    const g = this.grid;
    const cands = new Set(g.wide);
    const c0 = Math.floor((x0 - g.x0) / g.size), c1 = Math.floor((x1 - g.x0) / g.size);
    const r0 = Math.floor((y0 - g.y0) / g.size), r1 = Math.floor((y1 - g.y0) / g.size);
    for (let r = Math.max(0, r0); r <= Math.min(g.rows - 1, r1); r++) {
      for (let c = Math.max(0, c0); c <= Math.min(g.cols - 1, c1); c++) {
        for (const f of g.cells.get(r * g.cols + c) ?? []) cands.add(f);
      }
    }
    return cands;
  }

  /** The features under a screen point, best first: a point symbol, then a line, then an area;
   *  annotations and dimensions after anything else within reach. The request's own areas count by their
   *  outline only, so that a click on the empty map inside them finds nothing. With `areas`
   *  false, only lines and points count (what the pointer's rest shows). */
  pick(sx, sy, { areas = true } = {}) {
    if (!this.data || !this.grid) return [];
    const d = this.data, level = this.level, v = this.view;
    const [x, y] = this.toRd(sx, sy);
    const tol = REACH * v.res;
    const scores = new Map();
    for (const f of this.candidates(x - tol, y - tol, x + tol, y + tol)) {
      if (!this.shown(f, level)) continue;
      const kind = d.layers[d.layer[f]].kind;
      const behind = DRAWING_KINDS.includes(kind) ? 50 : 0;
      for (let p = d.first[f]; p < d.first[f + 1]; p++) {
        const part = d.parts[p * 4 + 1], s = d.parts[p * 4 + 2], c = d.parts[p * 4 + 3];
        if (!areas && part !== POINT && part !== LINE) continue;
        let score = Infinity;
        if (part === POINT) {
          const dist = Math.hypot(d.coords[s * 2] - x, d.coords[s * 2 + 1] - y);
          if (dist <= tol * 1.4) score = dist / v.res;
        } else {
          let dist = Infinity;
          for (let k = 0; k + 1 < c; k++) {
            dist = Math.min(dist, segDist(x, y, d.coords[(s + k) * 2], d.coords[(s + k) * 2 + 1],
              d.coords[(s + k + 1) * 2], d.coords[(s + k + 1) * 2 + 1]));
          }
          if (dist <= tol) score = 10 + dist / v.res;
          else if (part === OUTER && kind !== "aanvraag" && this.insideArea(f, p, x, y)) {
            // An area: the smallest one wins, under every line and point.
            const b = f * 4;
            score = 100 + Math.log1p(((d.bbox[b + 2] - d.bbox[b]) * (d.bbox[b + 3] - d.bbox[b + 1])) / v.res ** 2);
          }
        }
        if (score < Infinity && score + behind < (scores.get(f) ?? Infinity)) scores.set(f, score + behind);
      }
    }
    const all = [...scores].sort((a, b) => a[1] - b[1]);
    // The lines and points within reach, else the areas the click falls in: a click on a cable
    // inside a large area would otherwise always ask which of the two was meant.
    const near = all.filter(([, s]) => s < 100);
    return (near.length ? near : all).map(([f]) => f);
  }

  /** The features a selection box between two screen points finds: wholly inside it, or with
   *  `crossing` everything it touches (AutoCAD's window and crossing selection). */
  pickBox(ax, ay, bx, by, crossing) {
    if (!this.data || !this.grid) return [];
    const d = this.data, level = this.level;
    const [x0, y1] = this.toRd(Math.min(ax, bx), Math.min(ay, by));
    const [x1, y0] = this.toRd(Math.max(ax, bx), Math.max(ay, by));
    const out = [];
    for (const f of this.candidates(x0, y0, x1, y1)) {
      if (!this.shown(f, level)) continue;
      const b = f * 4;
      if (d.bbox[b] > x1 || d.bbox[b + 2] < x0 || d.bbox[b + 1] > y1 || d.bbox[b + 3] < y0) continue;
      const within = d.bbox[b] >= x0 && d.bbox[b + 2] <= x1 && d.bbox[b + 1] >= y0 && d.bbox[b + 3] <= y1;
      if (within || (crossing && this.touches(f, x0, y0, x1, y1))) out.push(f);
    }
    // In the order of drawing, so that the list reads by kind.
    const rank = (f) => d.layers[d.layer[f]].rank;
    return out.sort((a, b) => rank(a) - rank(b) || d.layer[a] - d.layer[b] || a - b);
  }

  /** Whether a feature's geometry touches an RD box. */
  touches(f, x0, y0, x1, y1) {
    const d = this.data;
    const inBox = (x, y) => x >= x0 && x <= x1 && y >= y0 && y <= y1;
    for (let p = d.first[f]; p < d.first[f + 1]; p++) {
      const part = d.parts[p * 4 + 1], s = d.parts[p * 4 + 2], c = d.parts[p * 4 + 3];
      for (let k = 0; k < c; k++) if (inBox(d.coords[(s + k) * 2], d.coords[(s + k) * 2 + 1])) return true;
      for (let k = 0; k + 1 < c; k++) {
        if (segmentHitsBox(d.coords[(s + k) * 2], d.coords[(s + k) * 2 + 1],
          d.coords[(s + k + 1) * 2], d.coords[(s + k + 1) * 2 + 1], x0, y0, x1, y1)) return true;
      }
      // A box wholly inside an area (and not wholly inside one of its holes).
      if (part === OUTER && this.insideArea(f, p, x0, y0)) return true;
    }
    return false;
  }

  /** Whether an RD point lies in the area whose outer ring is part `p` of feature `f`: inside
   *  that ring and in none of its holes, the inner rings that follow it. A click in a hole is a
   *  click on what lies under the area, not on the area (the request's own areas are picked
   *  by their outline only). */
  insideArea(f, p, x, y) {
    const d = this.data;
    if (!inside(x, y, d.coords, d.parts[p * 4 + 2], d.parts[p * 4 + 3])) return false;
    for (let q = p + 1; q < d.first[f + 1] && d.parts[q * 4 + 1] === INNER; q++) {
      if (inside(x, y, d.coords, d.parts[q * 4 + 2], d.parts[q * 4 + 3])) return false;
    }
    return true;
  }

  /** The box of a feature, in RD. */
  boxOf(f) {
    const b = this.data.bbox;
    return [b[f * 4], b[f * 4 + 1], b[f * 4 + 2], b[f * 4 + 3]];
  }

  /** The box of several features, in RD. */
  boxOfAll(features) {
    const b = [Infinity, Infinity, -Infinity, -Infinity];
    for (const f of features) {
      const r = this.boxOf(f);
      b[0] = Math.min(b[0], r[0]); b[1] = Math.min(b[1], r[1]);
      b[2] = Math.max(b[2], r[2]); b[3] = Math.max(b[3], r[3]);
    }
    return isFinite(b[0]) ? b : null;
  }

  // ── input ─────────────────────────────────────────────────────────────────

  bindInput() {
    const c = this.canvas;
    const pointers = new Map();
    let gesture = null;     // {type: "pan" | "box" | "click", ...}
    let space = false;
    let hoverRaf = 0, hoverAt = null;
    const pos = (e) => {
      const r = c.getBoundingClientRect();
      return [e.clientX - r.left, e.clientY - r.top];
    };
    window.addEventListener("keydown", (e) => {
      if (e.key === " " && !e.repeat && (document.activeElement === c || c.matches(":hover"))) {
        space = true;
        c.classList.add("can-pan");
        e.preventDefault();
      }
    });
    window.addEventListener("keyup", (e) => {
      if (e.key === " ") {
        space = false;
        c.classList.remove("can-pan");
      }
    });
    c.addEventListener("contextmenu", (e) => e.preventDefault());
    c.addEventListener("pointerdown", (e) => {
      c.focus({ preventScroll: true });
      const [x, y] = pos(e);
      pointers.set(e.pointerId, { x, y });
      c.setPointerCapture(e.pointerId);
      if (pointers.size === 2) {
        // Two fingers: zoom (and move) together.
        const [a, b] = [...pointers.values()];
        gesture = { type: "pinch", dist: Math.max(1, Math.hypot(a.x - b.x, a.y - b.y)), res: this.view.res };
        this.boxEl.hidden = true;
        return;
      }
      // The middle or the right button moves the map, as do space with the left and a finger;
      // the left button selects.
      const pan = e.button === 1 || e.button === 2 || (e.button === 0 && space) || e.pointerType === "touch";
      if (pan) {
        e.preventDefault();
        gesture = { type: "pan", x, y, cx: this.view.cx, cy: this.view.cy, moved: false, touch: e.pointerType === "touch" };
        c.classList.add("dragging");
      } else if (e.button === 0) {
        gesture = { type: "click", x, y, shift: e.shiftKey || e.ctrlKey || e.metaKey };
      }
      this.setHoverFromPointer(null);
    });
    c.addEventListener("pointermove", (e) => {
      const [x, y] = pos(e);
      const [rx, ry] = this.toRd(x, y);
      this.onPointer(rx, ry);
      if (pointers.has(e.pointerId)) pointers.set(e.pointerId, { x, y });
      if (this.mode === "measure" && this.measure.points.length && !this.measure.done) {
        this.measure.cursor = [rx, ry];
        this.redraw();
      }
      if (!gesture) {
        // Nothing pressed: what is under the pointer, once a frame.
        hoverAt = [x, y];
        if (!hoverRaf) {
          hoverRaf = requestAnimationFrame(() => {
            hoverRaf = 0;
            if (hoverAt) this.setHoverFromPointer(hoverAt);
          });
        }
        return;
      }
      if (gesture.type === "pinch" && pointers.size === 2) {
        const [a, b] = [...pointers.values()];
        const k = Math.hypot(a.x - b.x, a.y - b.y) / gesture.dist;
        this.view.res = gesture.res / k;
        this.clampView();
        this.interact();
        return;
      }
      if (gesture.type === "pan") {
        const dx = x - gesture.x, dy = y - gesture.y;
        if (!gesture.moved && Math.hypot(dx, dy) < 4) return;
        gesture.moved = true;
        this.view.cx = gesture.cx - dx * this.view.res;
        this.view.cy = gesture.cy + dy * this.view.res;
        this.interact();
        return;
      }
      if (gesture.type === "click" && this.mode === "select" && Math.hypot(x - gesture.x, y - gesture.y) >= 5) {
        gesture.type = "box";
      }
      if (gesture.type === "box") {
        // Left to right: a window (solid); right to left: crossing (dashed), as in AutoCAD.
        const crossing = x < gesture.x;
        const el = this.boxEl;
        el.hidden = false;
        el.classList.toggle("crossing", crossing);
        el.style.left = `${Math.min(x, gesture.x)}px`;
        el.style.top = `${Math.min(y, gesture.y)}px`;
        el.style.width = `${Math.abs(x - gesture.x)}px`;
        el.style.height = `${Math.abs(y - gesture.y)}px`;
      }
    });
    const end = (e) => {
      const [x, y] = pos(e);
      pointers.delete(e.pointerId);
      c.classList.remove("dragging");
      const g = gesture;
      if (pointers.size === 0) gesture = null;
      if (!g || e.type !== "pointerup") {
        this.boxEl.hidden = true;
        return;
      }
      if (g.type === "box") {
        this.boxEl.hidden = true;
        this.onBox({ indices: this.pickBox(g.x, g.y, x, y, x < g.x), shift: g.shift });
      } else if (g.type === "click") {
        if (this.mode === "measure") {
          if (this.measure.done) this.measure = { points: [], cursor: null, done: false };
          this.measure.points.push(this.toRd(x, y));
          this.redraw();
        } else {
          this.onClick({ candidates: this.pick(x, y), sx: x, sy: y, shift: g.shift });
        }
      } else if (g.type === "pan" && g.touch && !g.moved) {
        // A tap on a touch screen picks.
        this.onClick({ candidates: this.pick(x, y), sx: x, sy: y, shift: false });
      }
    };
    c.addEventListener("pointerup", end);
    c.addEventListener("pointercancel", end);
    c.addEventListener("pointerleave", () => {
      if (!gesture) {
        hoverAt = null;
        this.setHoverFromPointer(null);
      }
    });
    c.addEventListener("dblclick", (e) => {
      e.preventDefault();
      if (this.mode === "measure") {
        // The double click's own two clicks added the same point twice.
        const m = this.measure;
        if (m.points.length > 1) m.points.pop();
        m.done = true;
        m.cursor = null;
        this.redraw();
        return;
      }
      this.onDoubleClick();
    });
    c.addEventListener("wheel", (e) => {
      e.preventDefault();
      const [x, y] = pos(e);
      const unit = e.deltaMode === 1 ? 16 : e.deltaMode === 2 ? this.h : 1;
      this.zoomAt(2 ** (-(e.deltaY * unit) / 400), x, y);
    }, { passive: false });
    c.addEventListener("keydown", (e) => {
      const step = 80 * this.view.res;
      const keys = {
        "+": () => this.zoomAt(2), "=": () => this.zoomAt(2), "-": () => this.zoomAt(0.5),
        ArrowLeft: () => { this.view.cx -= step; }, ArrowRight: () => { this.view.cx += step; },
        ArrowUp: () => { this.view.cy += step; }, ArrowDown: () => { this.view.cy -= step; },
      };
      if (keys[e.key]) {
        e.preventDefault();
        keys[e.key]();
        this.interact();
      }
    });
  }

  /** What the pointer rests on, for the page: the best feature and how many there are. */
  setHoverFromPointer(at) {
    if (!at || this.mode !== "select") {
      this.onHover({ index: -1, count: 0 });
      return;
    }
    // Lines and points only: an area under the pointer is most of the map, and would show its
    // card wherever the pointer rests.
    const all = this.pick(at[0], at[1], { areas: false });
    this.canvas.classList.toggle("over-feature", all.length > 0);
    this.onHover({ index: all.length ? all[0] : -1, count: all.length, candidates: all, sx: at[0], sy: at[1] });
  }
}

/** The colour a layer is drawn in, for highlights: black for the drawing, magenta for the
 *  request, grey for topography, else the thema's. */
export function layerColor(l) {
  if (["annotatie", "maatvoering", "diepte", "extradetailinfo"].includes(l.kind)) return BLACK;
  if (l.kind === "eigentopografie") return TOPO_GREY;
  if (l.kind === "aanvraag") return "#ff00ff";
  return themaColor(l.thema);
}

/** A length in metres, as the measure shows it. */
export function formatLength(m) {
  const nf = new Intl.NumberFormat("nl-NL", { maximumFractionDigits: m < 100 ? 2 : 1 });
  return m >= 1000 ? `${new Intl.NumberFormat("nl-NL", { maximumFractionDigits: 3 }).format(m / 1000)} km` : `${nf.format(m)} m`;
}

function segDist(px, py, ax, ay, bx, by) {
  const dx = bx - ax, dy = by - ay;
  const l = dx * dx + dy * dy;
  let t = l ? ((px - ax) * dx + (py - ay) * dy) / l : 0;
  t = Math.max(0, Math.min(1, t));
  return Math.hypot(px - (ax + t * dx), py - (ay + t * dy));
}

function inside(x, y, coords, s, c) {
  let ins = false;
  for (let i = 0, j = c - 1; i < c; j = i++) {
    const xi = coords[(s + i) * 2], yi = coords[(s + i) * 2 + 1];
    const xj = coords[(s + j) * 2], yj = coords[(s + j) * 2 + 1];
    if ((yi > y) !== (yj > y) && x < ((xj - xi) * (y - yi)) / (yj - yi) + xi) ins = !ins;
  }
  return ins;
}

/** Whether a segment crosses an axis-aligned box (Liang–Barsky clipping). */
function segmentHitsBox(ax, ay, bx, by, x0, y0, x1, y1) {
  let t0 = 0, t1 = 1;
  const dx = bx - ax, dy = by - ay;
  for (const [p, q] of [[-dx, ax - x0], [dx, x1 - ax], [-dy, ay - y0], [dy, y1 - ay]]) {
    if (p === 0) {
      if (q < 0) return false;
    } else {
      const r = q / p;
      if (p < 0) { if (r > t1) return false; if (r > t0) t0 = r; } else { if (r < t0) return false; if (r < t1) t1 = r; }
    }
  }
  return t0 <= t1;
}
