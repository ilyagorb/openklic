// The welcome page's logo, played once across the top of the page: a small KLIC levering draws
// itself, a street with its cables, and the view zooms in on the junction where a gas main, a
// datatransport cable and a middenspanning cable cross beside the point a gas line turns at.
// Those become the logo, the point the o and the three cables the K. Then the name writes itself.
// Plain SVG drawn by this module, nothing fetched. The levering is laid out for the band's width,
// whatever the screen. With reduced motion the logo shows at once; a click on it plays it again.

const NS = "http://www.w3.org/2000/svg";
const H = 160;   // the band's height in stage units; its width follows the screen's
const SLOW = 2;  // the timeline below runs at half speed
const FONT = 'system-ui, -apple-system, "Segoe UI", Roboto, "Helvetica Neue", Arial, sans-serif';

// IMKL thema colours, as the map draws them (pmkl.js).
const C = {
  gas: "#ffd750", gasHoog: "#ffaf3c", data: "#00ff00", ls: "#960000", ms: "#c80000",
  water: "#0000ff", riool: "#ba38a8",
  orange: "#ea580c", ink: "#1f2328", edge: "#d0d7de",
};
// Dashes by status, in pixels, as the map's clean look: projected dashed, out of use dotted.
const PROJECTED = "7 4", OUT_OF_USE = "0.1 3.5";

// The logo, in its own 32 units (as favicon.svg).
const LOGO = {
  point: [10, 19.6], r: 5.4,
  leg: [[21.6, 15.2], [26.6, 24]],
  arm: [[19.2, 17.2], [26.2, 8.4]],
  stem: [[18.8, 8], [18.8, 24]],
  junction: [18.8, 17.2],
};
const ZOOM = 3.2;    // how far the view zooms in on the junction
const FONT_SIZE = 60, GAP = 22;   // the name, at full size

// The timeline in ms, before SLOW.
const T = { zoom: [1700, 3000], fade: [2300, 3000], morph: [2850, 3650], tile: [2950, 3650], word: [3500, 4300] };
const END = T.word[1];

const clamp01 = (x) => Math.max(0, Math.min(1, x));
const phase = (t, [a, b]) => clamp01((t - a) / (b - a));
const easeInOut = (x) => (x < 0.5 ? 4 * x * x * x : 1 - (-2 * x + 2) ** 3 / 2);
const easeOut = (x) => 1 - (1 - x) ** 3;
// A pen that starts and stops gently and never rushes: at its fastest half again its mean speed.
const pen = (x) => (1 - Math.cos(Math.PI * x)) / 2;
// Out past the end and back, a little: a point that pops up.
const popOut = (x) => 1 + 2.7 * (x - 1) ** 3 + 1.7 * (x - 1) ** 2;
const lerp = (a, b, e) => a + (b - a) * e;
const lerp2 = (a, b, e) => [lerp(a[0], b[0], e), lerp(a[1], b[1], e)];
const unit = ([x, y]) => { const d = Math.hypot(x, y); return [x / d, y / d]; };
const fmt = (v) => Math.round(v * 100) / 100;

/** Sets an attribute only when it changes: most of the drawing stands still most of the time,
 *  and an attribute set, even to its own value, can have the browser restyle the element. */
function set(node, name, value) {
  const v = String(value);
  const last = (node.__last ??= {});
  if (last[name] === v) return;
  last[name] = v;
  node.setAttribute(name, v);
}

function el(tag, attrs, parent) {
  const e = document.createElementNS(NS, tag);
  for (const [k, v] of Object.entries(attrs)) e.setAttribute(k, v);
  parent?.append(e);
  return e;
}

/** Piecewise linear through `[x, y]` knots, level before the first and after the last. */
function interp(knots, x) {
  if (x <= knots[0][0]) return knots[0][1];
  for (let i = 1; i < knots.length; i++) {
    const [ax, ay] = knots[i - 1], [bx, by] = knots[i];
    if (x <= bx) return bx === ax ? by : ay + ((by - ay) * (x - ax)) / (bx - ax);
  }
  return knots.at(-1)[1];
}

/** An SVG path through `pts`, its corners rounded as a cable bends in its trench; a point with a
 *  third value `true` is a sharp corner. */
function rounded(pts, r) {
  let d = `M${fmt(pts[0][0])} ${fmt(pts[0][1])}`;
  for (let i = 1; i < pts.length - 1; i++) {
    const p = pts[i - 1], q = pts[i], n = pts[i + 1];
    const a = Math.hypot(q[0] - p[0], q[1] - p[1]), b = Math.hypot(n[0] - q[0], n[1] - q[1]);
    if (!a || !b) continue;
    if (q[2] === true) {
      d += ` L${fmt(q[0])} ${fmt(q[1])}`;
      continue;
    }
    const t = Math.min(r, a / 2, b / 2);
    d += ` L${fmt(q[0] - ((q[0] - p[0]) / a) * t)} ${fmt(q[1] - ((q[1] - p[1]) / a) * t)}` +
      ` Q${fmt(q[0])} ${fmt(q[1])} ${fmt(q[0] + ((n[0] - q[0]) / b) * t)} ${fmt(q[1] + ((n[1] - q[1]) / b) * t)}`;
  }
  const z = pts.at(-1);
  return `${d} L${fmt(z[0])} ${fmt(z[1])}`;
}

/** A number in [0, 1) fixed by two integers: the levering looks the same at every visit, and a
 *  part keeps its look when the band is wider or narrower (positions are taken from `J`). */
function hash(a, b) {
  let h = Math.imul(a ^ 0x9e3779b9, 0x85ebca6b) ^ Math.imul(b + 0x632be5ab, 0xc2b2ae35);
  h ^= h >>> 15; h = Math.imul(h, 0x2c1b3c6d);
  h ^= h >>> 12; h = Math.imul(h, 0x297a2d39);
  h ^= h >>> 15;
  return (h >>> 0) / 4294967296;
}

/**
 * The levering, in stage units (about 0.3 m each), for a band `W` wide, drawn after the streets
 * of a residential part of the corpus: a main street through the junction `J`, its cables in the
 * pavements on either side and two riolen and a gas hoge druk in the road, with side streets
 * every 205 units. `k` scales the street with the logo.
 *
 * What makes it look real, as the corpus has it: a cable is straight lines between the points it
 * was measured at, so it kinks a little now and then and moves over in its trench with a short
 * step, never in a smooth curve. Cables that share a trench lie almost on each other; a
 * datatransport cable lies in a kabelbed for stretches; the water main crosses the street once.
 * A riool runs straight from put to put. The points are where something is: a put where a riool
 * turns or a side street's riool joins it, a lamp post at the kerb on the lighting cable. Every
 * line comes in at one edge of the band and leaves at another, but a lamp post's. The houses'
 * connections, which a real street is full of, are left out: they made the picture busy.
 *
 * `ends` are where the K's cables and the point start, which cables of the street run into: the
 * south side's datatransport turns north-east (the K's arm), the north side's middenspanning
 * south-east (its leg), and the gas hoge druk in the road turns north at the point (the o). The
 * gas main across the street (the K's stem) is drawn apart.
 */
function levering(W, J, k, ends) {
  const paths = [], marks = [];
  const L = -20, R = W + 20, TOP = -10, BOTTOM = H + 10;
  // Each line with its extent, which says when it draws (build()).
  const add = (colour, pts, o = {}) => {
    const xs = pts.map((p) => p[0]), ys = pts.map((p) => p[1]);
    paths.push({ colour, d: rounded(pts, o.r ?? 2.5), x0: Math.min(...xs), x1: Math.max(...xs), y0: Math.min(...ys), y1: Math.max(...ys), ...o });
    return pts;
  };
  // A lamp post's cable: drawn after the street's, from its upper end down, as the sweep over
  // the street goes.
  const branch = (colour, pts) => add(colour, pts[0][1] <= pts.at(-1)[1] ? pts : [...pts].reverse(), { stub: true, r: 0.5 });
  const mark = ([x, y], colour, r = 1.7) => marks.push({ x, y, colour, r });
  const o = (v) => v * k;   // across the street, at the logo's scale
  const rel = (x) => Math.round(x - J[0]);
  const rnd = (salt, x) => hash(salt, rel(x));

  // The main street: straight stretches with a slight bend between them, level through the junction.
  const street = [[J[0] - 720, 4], [J[0] - 380, 12], [J[0] - 170, 0], [J[0] + 200, 0], [J[0] + 430, -9], [J[0] + 780, -2]];
  const mid = (x) => J[1] + interp(street, x);
  const on = (x, off) => [x, mid(x) + off];

  // Side streets, none quite square to the main one: `lean` is how far one moves across per unit.
  const sides = [];
  for (let s = J[0] - 215; s > 40; s -= 205) sides.push(s);
  for (let s = J[0] + 215; s < W - 40; s += 205) sides.push(s);
  const leans = new Map(sides.map((s) => [s, [0.12, -0.16, 0.07, -0.1][Math.abs(Math.round((s - J[0]) / 205)) % 4]]));
  const sideTo = (s, dx, y) => [s + dx + leans.get(s) * (y - mid(s)), y];
  const sideAt = (s, dx, off) => sideTo(s, dx, mid(s) + off);
  const west = sides.filter((s) => s < J[0]).sort((a, b) => b - a)[0];
  const east = sides.filter((s) => s > J[0]).sort((a, b) => a - b)[0];
  const free = (x, d = 24) => sides.every((s) => Math.abs(s - x) > d) && Math.abs(x - J[0]) > 60 && x > 6 && x < W - 6;

  /**
   * A cable along the main street from x0 to x1, `off` from its middle (north negative): a vertex
   * every 50 to 120 units, each a little off the line, as a cable is measured; and at each of
   * `jogs` ([x, new off, length]) a step over in its trench, short unless a length is given (a
   * cable crossing the street). Its ends are exactly at `off`.
   */
  const run = (x0, x1, off, { jogs = [], salt = 1, wobble = 0.9 } = {}) => {
    const offs = [[x0, off]];
    for (const [x, to, length = 5] of jogs) offs.push([x, offs.at(-1)[1]], [x + length, to]);
    const xs = new Set([x0, x1]);
    for (const [x] of [...street, ...offs]) if (x > x0 && x < x1) xs.add(x);
    const wob = new Map();
    for (let x = x0 + 30 + 50 * rnd(salt, x0); x < x1 - 20; x += 50 + 70 * rnd(salt + 1, x)) {
      if (Math.abs(x - J[0]) < 40 || offs.some(([ox]) => Math.abs(ox - x) < 12)) continue;
      xs.add(x);
      wob.set(x, (rnd(salt + 2, x) - 0.5) * 2 * wobble * k);
    }
    return [...xs].sort((a, b) => a - b).map((x) => [x, mid(x) + interp(offs, x) + (wob.get(x) ?? 0)]);
  };
  const yOn = (pts, x) => interp(pts, x);

  // The junction's cables first: they draw first, and the point appears on its gas line.
  const P = ends.point, hd = P[1] - J[1];
  const gasHd = run(L, P[0], hd, { salt: 11, wobble: 0.4 });
  add(C.gasHoog, [...gasHd.slice(0, -1), [P[0], P[1], true], [P[0], TOP]]);
  const dA = unit(ends.armDir), A = ends.arm;
  const ta = (A[1] - mid(J[0]) - o(10)) / dA[1];
  add(C.data, [...run(L, A[0] - dA[0] * ta, o(10), { jogs: [[J[0] - 300, o(9)]], salt: 21 }), A], { r: 2 });
  const dB = unit(ends.legDir), B = ends.leg;
  const tb = (B[1] - mid(J[0]) + o(17)) / dB[1];
  add(C.ms, [...run(L, B[0] - dB[0] * tb, o(-17), { salt: 31 }), B], { r: 2 });


  // Two riolen down the road, straight from put to put: the foul sewer, with a put at each side
  // street, whose riool joins it there, and one between, a little off the middle and never at
  // the junction; and the rainwater sewer beside it, its putten a few metres from the other's.
  const putten = sides.map((s) => sideAt(s, 0, o(-5))[0]);
  const between = [...putten, L - 100, R + 100].sort((a, b) => a - b);
  for (let i = 1; i < between.length; i++) {
    const a = between[i - 1], b = between[i];
    if (b - a < 140) continue;
    let x = (a + b) / 2 + (rnd(41, a) - 0.5) * 50;
    if (Math.abs(x - J[0]) < 70) x = J[0] - 75;
    if (x > 8 && x < W - 8) putten.push(x);
  }
  putten.sort((a, b) => a - b);
  const sewer = (xs, off, salt) => {
    const at = (x) => [x, mid(x) + o(off) + (sides.some((s) => Math.abs(sideAt(s, 0, o(off))[0] - x) < 1) ? 0 : (rnd(salt, x) - 0.5) * 2.4 * k), true];
    add(C.riool, [[L, mid(L) + o(off)], ...xs.map(at), [R, mid(R) + o(off)]], { r: 0 });
    for (const x of xs) mark(at(x), C.riool, 2.1);
  };
  sewer(putten, -5, 43);
  sewer(putten.map((x) => x + 7 + 9 * rnd(45, x)), -1.5, 47);

  // The north pavement, from the gardens to the kerb (o(-9)). Cables that share a trench lie
  // close together, as they do in the corpus: the datatransport and the low voltage by the
  // gardens, a second low voltage cable beside them that turns into the east side street.
  add(C.data, run(L, R, o(-30), { jogs: [[J[0] + 290, o(-29.4)]], salt: 51 }));
  add(C.ls, run(L, R, o(-28.6), { jogs: [[J[0] - 260, o(-28)], [J[0] + 130, o(-28.8)]], salt: 61 }));
  if (east) {
    const a = sideAt(east, -12, o(-27.2));
    add(C.ls, [...run(L, a[0], o(-27.2), { salt: 63 }), sideTo(east, -12, TOP)]);
  }
  add(C.gas, run(L, R, o(-23), { jogs: [[J[0] + 360, o(-22)]], salt: 71 }));
  const ovl = add(C.ls, run(L, R, o(-12), { salt: 81, wobble: 0.5 }));   // the street lighting
  // A kabelbed along stretches of the datatransport cable: where it lies in a bed of its own.
  const bed = (x0, x1) => { if (x1 - x0 > 40) add(C.data, run(x0, x1, o(-30.6), { salt: 51 }), { band: true }); };
  bed(Math.max(L, (west ?? -1e4) + 30), J[0] - 90);
  bed(J[0] + 80, Math.min(R, (east ?? 1e4) - 30));

  // The south one, from the kerb (o(8)) to the gardens: the water main, which crosses to the
  // north side past the east side street, beside the old one left in the ground; the low voltage
  // and the datatransport in one trench; the gas.
  add(C.water, run(L, R, o(13.5), { jogs: [[J[0] - 410, o(12.5)], [J[0] + 160, o(14.2)], [J[0] + 505, o(-25.6), 34]], salt: 91 }));
  add(C.water, run(L, R, o(15.2), { salt: 101, wobble: 0.5 }), { dash: OUT_OF_USE });
  add(C.ls, run(L, R, o(21), { jogs: [[J[0] - 200, o(21.8)]], salt: 111 }));
  add(C.data, run(L, R, o(22.3), { jogs: [[J[0] - 90, o(23)]], salt: 131 }));
  add(C.gas, run(L, R, o(26.5), { salt: 121 }));

  // Cables that turn a corner into the nearest side streets: a datatransport cable still to be
  // laid (dashed) and a middenspanning cable on the east, a datatransport cable on the west.
  if (east) {
    const a = sideAt(east, -5, o(-19)), b = sideAt(east, 14, o(7));
    add(C.data, [sideTo(east, -5, TOP), a, ...run(a[0], R, o(-19), { salt: 141 }).slice(1)], { dash: PROJECTED });
    add(C.ms, [sideTo(east, 14, BOTTOM), b, ...run(b[0], R, o(7), { salt: 151 }).slice(1)]);
  }
  if (west) {
    const a = sideAt(west, 4, o(-14));
    add(C.data, [...run(L, a[0], o(-14), { salt: 161 }), sideTo(west, 4, TOP)]);
  }

  // The side streets: the riool down the middle, from put to put, and cables across the main
  // street, each with a vertex now and then a little off its line.
  const across = (s, dx, salt, wobble = 0.8) => {
    const pts = [sideTo(s, dx, TOP)];
    for (let y = TOP + 25 + 40 * hash(salt, rel(s)); y < BOTTOM - 20; y += 45 + 50 * hash(salt + 1, Math.round(y))) {
      if (Math.abs(y - mid(s)) < 36) continue;
      pts.push(sideTo(s, dx + (hash(salt + 2, Math.round(y) + rel(s)) - 0.5) * 2 * wobble * k, y));
    }
    pts.push(sideTo(s, dx, BOTTOM));
    return pts;
  };
  sides.forEach((s, i) => {
    const ys = [mid(s) - 78, mid(s) + o(-5), mid(s) + 74].filter((y) => y > 5 && y < H - 5);
    add(C.riool, [sideTo(s, 0, TOP), ...ys.map((y) => [...sideTo(s, (hash(171, Math.round(y)) - 0.5) * 2, y), true]), sideTo(s, 0, BOTTOM)], { r: 0 });
    for (const y of ys) if (Math.abs(y - mid(s) - o(-5)) > 1) mark(sideTo(s, 0, y), C.riool, 2.1);
    add(C.ls, across(s, -9, 181 + i));
    add(C.data, across(s, 9, 191 + i));
    if (i % 2) add(C.water, across(s, -14, 201 + i, 0.4));
    if (!(i % 2)) add(C.gas, across(s, 13, 211 + i));
    // Where a cable crosses the road, a mantelbuis around it.
    if (s === west) add(C.data, [sideAt(s, 9, o(-10)), sideAt(s, 9, o(8))], { band: true });
    if (s === east) add(C.ls, [sideAt(s, -9, o(-10)), sideAt(s, -9, o(8))], { band: true });
  });

  // The lamp posts at the north kerb, on the lighting cable, 35 to 45 metres apart.
  for (let x = 30 + 60 * hash(500, 0); x < W - 10; x += 115 + 30 * rnd(501, x)) {
    if (!free(x, 16)) continue;
    const from = [x, yOn(ovl, x)], to = [x + 0.5, mid(x) + o(-7)];
    branch(C.ls, [from, to]);
    mark(to, C.ls, 1.8);
  }

  return { paths, marks };
}

/** Builds the drawing into `svg` for its present size, and returns `render(t)`. */
function build(svg) {
  svg.replaceChildren();
  const box = svg.getBoundingClientRect();
  const W = Math.max(240, Math.round(H * (box.width / Math.max(1, box.height))));
  svg.setAttribute("viewBox", `0 0 ${W} ${H}`);

  // The name first, to measure it: the logo and the name are centred together, and shrink
  // together on a narrow screen.
  const word = el("text", { "font-family": FONT, "font-size": FONT_SIZE, fill: C.ink, opacity: 0 }, svg);
  word.append("Open");
  el("tspan", { fill: C.orange, "font-weight": 700 }, word).append("KLIC");
  const measured = word.getComputedTextLength() || 275;
  const k = Math.min(1, (W - 24) / (128 + GAP + measured));
  const unitSize = 4 * k, gap = GAP * k, wordWidth = measured * k;
  word.setAttribute("font-size", FONT_SIZE * k);
  const x0 = (W - (32 * unitSize + gap + wordWidth)) / 2, y0 = (H - 32 * unitSize) / 2;
  const L = (p) => [x0 + p[0] * unitSize, y0 + p[1] * unitSize];
  const jEnd = L(LOGO.junction);

  // The junction in the levering, a little right of where the logo ends, so that the zoom
  // also travels; the cables that become the K pass through it.
  const J = [Math.min(W - 60, jEnd[0] + Math.max(40, W * 0.12)), 82];
  const toScene = (p) => [J[0] + ((p[0] - LOGO.junction[0]) * unitSize) / ZOOM, J[1] + ((p[1] - LOGO.junction[1]) * unitSize) / ZOOM];
  const along = (from, dir, length) => {
    const d = unit(dir);
    return [from[0] + d[0] * length, from[1] + d[1] * length];
  };
  const armDir = [7, -8.8], legDir = [5, 8.8];
  const kCables = {
    leg: { colour: C.ms, from: toScene(LOGO.leg[0]), to: along(toScene(LOGO.leg[0]), legDir, 100) },
    arm: { colour: C.data, from: toScene(LOGO.arm[0]), to: along(toScene(LOGO.arm[0]), armDir, 112) },
    stem: { colour: C.gas, from: [J[0], -5], to: [J[0], H + 5] },
  };
  const pointScene = toScene(LOGO.point);
  const lev = levering(W, J, k, { point: pointScene, arm: kCables.arm.from, armDir, leg: kCables.leg.from, legDir });

  // The levering, in a group the zoom moves; its lines keep their width, as on a map.
  const scene = el("g", {}, svg);
  const line = { "vector-effect": "non-scaling-stroke", fill: "none", "stroke-linecap": "round", "stroke-linejoin": "round" };
  const defs = el("defs", {}, svg);
  // Stage units to a screen pixel, as long as the scene is not zoomed.
  const perPixel = W / Math.max(1, box.width);
  // When the drawing reaches (x, y): one sweep over the street, west to east and north to south,
  // behind the cables, which the lamp posts, the bands and the points follow.
  const sweep = (x, y) => 900 + 480 * clamp01(x / W) + 120 * clamp01(y / H);
  // Under the cables, as the map draws them: the mantelbuizen and the kabelbedden.
  const bands = lev.paths.filter((p) => p.band).map((p) => ({ start: sweep(p.x0, p.y0) - 150, node: el("path", {
    ...line, d: p.d, stroke: p.colour, "stroke-opacity": 0.25, "stroke-width": 7, "stroke-linecap": "butt", opacity: 0,
  }, scene) }));
  // The cables: first the junction's three (levering() adds them first), then the main street's
  // from north to south, each west to east, and the side streets' from west to east, each from
  // the top down; then the lamp posts' as the sweep reaches them. A line takes longer the longer
  // it is, so the pen moves at much the same speed over each, and every one is drawn before the
  // zoom begins.
  const lines = lev.paths.filter((p) => !p.band && !p.stub), stubs = lev.paths.filter((p) => p.stub);
  const across = lines.slice(3).filter((p) => p.x1 - p.x0 >= p.y1 - p.y0).sort((a, b) => a.y0 + a.y1 - b.y0 - b.y1);
  const span = (p, most) => Math.min(most, 350 + 0.5 * Math.max(p.x1 - p.x0, p.y1 - p.y0));
  const timed = [
    ...lines.slice(0, 3).map((p, i) => ({ p, start: 200 + i * 70, length: span(p, 900) })),
    ...across.map((p, i) => ({ p, start: 300 + (i / across.length) * 380, length: span(p, 950) })),
    ...lines.slice(3).filter((p) => !across.includes(p))
      .map((p) => ({ p, start: 300 + 480 * clamp01((p.x0 + p.x1) / 2 / W), length: span(p, 800) })),
    ...stubs.map((p) => ({ p, start: sweep(p.x0, p.y0), length: 180 })),
  ];
  const drawn = timed.map(({ p, start, length }, i) => {
    const width = p.stub ? 1.3 : 1.8;
    // While it draws, a solid line is an ordinary stroke as wide as the non-scaling one it becomes
    // once drawn: a non-scaling stroke measures its dashes on the screen and pathLength on the
    // path, so its dash ran out at 69 % of the line on a 1440 px window and the rest appeared at
    // once at the end.
    const node = el("path", { ...line, d: p.d, stroke: p.colour, "stroke-width": width, opacity: 0,
      ...(p.dash ? { "stroke-dasharray": p.dash }
        : { "vector-effect": "none", "stroke-width": width * perPixel, pathLength: 1, "stroke-dasharray": "1 1", "stroke-dashoffset": 1 }) }, scene);
    // A dashed line keeps its own dashes, so it draws in through a mask, a solid stroke that
    // draws as the others do. Not non-scaling, so its dash runs the whole path.
    let reveal = null;
    if (p.dash) {
      const mask = el("mask", { id: `intro-draw-${i}`, maskUnits: "userSpaceOnUse", x: -100, y: -100, width: W + 200, height: H + 200 }, defs);
      reveal = el("path", { d: p.d, fill: "none", stroke: "#fff", "stroke-width": 8, pathLength: 1, "stroke-dasharray": "1 1", "stroke-dashoffset": 1 }, mask);
      node.setAttribute("mask", `url(#intro-draw-${i})`);
    }
    return { start, length, node, reveal, width };
  });
  // The putten and the lamp posts, each a dot in its thema's colour,
  // that pops up as the sweep reaches it.
  const marks = lev.marks.map((m) => ({ start: sweep(m.x, m.y) + 90, r: m.r,
    node: el("circle", { cx: m.x, cy: m.y, r: 0, opacity: 0, fill: m.colour, stroke: "#fff", "stroke-width": 0.6 }, scene) }));

  // The logo's parts, outside the group: their geometry is worked out per frame.
  const corner = L([0.5, 0.5]);
  const tile = el("rect", { x: corner[0], y: corner[1], width: 31 * unitSize, height: 31 * unitSize, rx: 7 * unitSize, fill: "#fff", stroke: C.edge, "stroke-width": unitSize, opacity: 0 }, svg);
  const cables = Object.fromEntries(["leg", "arm", "stem"].map((key) => [key, el("line", {
    stroke: kCables[key].colour, "stroke-linecap": "round", pathLength: 1, "stroke-dasharray": "1 1",
  }, svg)]));
  const point = el("circle", { fill: C.orange, stroke: "#fff" }, svg);
  svg.append(word);   // on top
  const clip = el("clipPath", { id: "intro-reveal" }, svg);
  const wordX = x0 + 32 * unitSize + gap;
  const clipRect = el("rect", { x: wordX - 6, y: 0, height: H, width: 0 }, clip);
  word.setAttribute("x", wordX);
  word.setAttribute("y", y0 + 16 * unitSize + 21 * k);
  word.setAttribute("clip-path", "url(#intro-reveal)");

  const camera = (z) => {
    const s = ZOOM ** z;   // even on a log scale, as a map zooms
    const c = lerp2(J, jEnd, z);
    return { s, c, at: (p) => [c[0] + (p[0] - J[0]) * s, c[1] + (p[1] - J[1]) * s] };
  };

  return (time) => {
    const t = time / SLOW;
    // 1. The levering draws itself, line after line.
    for (const { node, reveal, start, length, width } of drawn) {
      const e = pen(clamp01((t - start) / length));
      // Not yet started: nothing at all. The dash offset alone leaves slivers of a round cap.
      set(node, "opacity", e > 0 ? 1 : 0);
      if (reveal) {
        set(reveal, "stroke-dashoffset", 1 - e);
        // Drawn: no mask left for the zoom to work out anew each frame.
        if (e >= 1) node.removeAttribute("mask");
      } else {
        const done = e >= 1;
        set(node, "stroke-dashoffset", 1 - e);
        // Drawn: no dash left, and the stroke non-scaling, so the zoom keeps its width.
        set(node, "stroke-dasharray", done ? "none" : "1 1");
        set(node, "vector-effect", done ? "non-scaling-stroke" : "none");
        set(node, "stroke-width", done ? width : width * perPixel);
      }
    }
    for (const b of bands) set(b.node, "opacity", easeOut(clamp01((t - b.start) / 400)));
    for (const m of marks) {
      const e = clamp01((t - m.start) / 280);
      set(m.node, "opacity", e > 0 ? 1 : 0);
      set(m.node, "r", fmt(m.r * popOut(e)));
    }

    // 2. The view zooms in on the junction; the rest of the levering fades.
    const z = easeInOut(phase(t, T.zoom));
    const cam = camera(z);
    scene.setAttribute("transform", `translate(${cam.c[0]} ${cam.c[1]}) scale(${cam.s}) translate(${-J[0]} ${-J[1]})`);
    scene.setAttribute("opacity", 1 - phase(t, T.fade));

    // 3. The three cables become the K, the point the o, on the tile.
    const m = easeOut(phase(t, T.morph));
    for (const [key, node] of Object.entries(cables)) {
      const cab = kCables[key];
      const a = lerp2(cam.at(cab.from), L(LOGO[key][0]), m);
      const b = lerp2(cam.at(cab.to), L(LOGO[key][1]), m);
      node.setAttribute("x1", a[0]); node.setAttribute("y1", a[1]);
      node.setAttribute("x2", b[0]); node.setAttribute("y2", b[1]);
      node.setAttribute("stroke-width", lerp(1.6, 3.2 * unitSize, m));
      const drawing = easeOut(clamp01((t - 300) / 900));
      node.setAttribute("stroke-dashoffset", 1 - drawing);
      node.setAttribute("opacity", drawing > 0 ? 1 : 0);
    }
    const pc = lerp2(cam.at(pointScene), L(LOGO.point), m);
    point.setAttribute("cx", pc[0]);
    point.setAttribute("cy", pc[1]);
    point.setAttribute("r", lerp(2.4 * Math.sqrt(cam.s), LOGO.r * unitSize, m));
    point.setAttribute("stroke-width", lerp(1, 0, m));
    point.setAttribute("opacity", clamp01((t - 900) / 250));
    const tl = easeOut(phase(t, T.tile));
    const tc = L([16, 16]);
    tile.setAttribute("opacity", tl);
    tile.setAttribute("transform", `translate(${tc[0]} ${tc[1]}) scale(${lerp(0.9, 1, tl)}) translate(${-tc[0]} ${-tc[1]})`);

    // 4. The name writes itself beside it.
    const w = easeOut(phase(t, T.word));
    word.setAttribute("opacity", w > 0 ? 1 : 0);
    clipRect.setAttribute("width", w * (wordWidth + 12));
  };
}

function start() {
  const svg = document.getElementById("intro");
  const welcome = document.getElementById("welcome");
  if (!svg || !welcome) return;
  const still = matchMedia("(prefers-reduced-motion: reduce)").matches;
  let frame = 0, done = false;
  const play = () => {
    cancelAnimationFrame(frame);
    done = false;
    const render = build(svg);
    if (still) {
      render(END * SLOW);
      done = true;
      return;
    }
    // The first frame is empty and is set before the browser paints: build() adds every part in
    // its default state (the dashed cables drawn whole, the logo's parts at the corner), which
    // would show for a moment until the first animation frame.
    render(0);
    // The clock starts at the first frame drawn, so a slow first frame does not cost the opening.
    let t0 = null;
    const tick = (now) => {
      t0 ??= now;
      // A levering opened meanwhile: the welcome page is gone, so is the reason to draw.
      const t = welcome.hidden ? END * SLOW : now - t0;
      render(Math.min(t, END * SLOW));
      if (t < END * SLOW) frame = requestAnimationFrame(tick);
      else done = true;
    };
    frame = requestAnimationFrame(tick);
  };
  svg.addEventListener("click", play);
  // The band follows the window's width: once played, the logo is laid out anew for it.
  let last = svg.getBoundingClientRect().width;
  new ResizeObserver(() => {
    const width = svg.getBoundingClientRect().width;
    if (!done || !width || Math.abs(width - last) < 1) return;
    last = width;
    build(svg)(END * SLOW);
  }).observe(svg);
  play();
}

start();
