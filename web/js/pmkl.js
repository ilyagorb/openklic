// How a levering is drawn: a clean look (a line in the thema colour, a light area with a thin
// edge, a small marker), with the parts of Kadaster's
// PMKL 3.0 that make a map easier to read: the thema colours, the request's magenta outline,
// projected and out-of-use lines told apart, and annotations and dimensions in black with their
// texts. The rest of PMKL (patterns of squares, 30 px bands, double lines, a symbol per element)
// makes the map busy, so it is left to the PMKL look of the downloads.
//
// The rules are in one place, `shapeStyle`, which the GPU (map.js renderGl) and the Canvas
// fallback both draw from; points, symbols and texts are drawn in map.js.

/** PMKL's scale levels are the Dutch RD tiling: 3440.64 m per pixel at level 0, halving (2.1.2). */
export const RD_LEVEL0 = 3440.64;
export const levelOf = (metresPerPixel) => Math.log2(RD_LEVEL0 / metresPerPixel);

/** The thema colours (PMKL 2.2, as KLIC's style files give them). */
export const THEMA_COLOR = {
  water: "#0000ff",
  datatransport: "#00ff00",
  gasLageDruk: "#ffd750",
  gasHogeDruk: "#ffaf3c",
  buisleidingGevaarlijkeInhoud: "#ff7f00",
  laagspanning: "#960000",
  middenspanning: "#c80000",
  hoogspanning: "#ff0000",
  landelijkHoogspanningsnet: "#ff0000",
  petrochemie: "#b64a00",
  rioolVrijverval: "#ba38a8",
  rioolOnderOverOfOnderdruk: "#800080",
  warmte: "#008080",
  overig: "#6f5c10",
  wees: "#918a6f",
};
/** No thema, or one PMKL does not name. */
export const NO_THEMA_COLOR = "#828282";
export const BLACK = "#000000";
/** EigenTopografie is grey whatever its thema. */
export const TOPO_GREY = "#666666";
/** The request's polygons. */
export const MAGENTA = "#ff00ff";
/** The casing under a hovered or selected object. */
export const CASING = "rgba(0,0,0,0.9)";

export const themaColor = (t) => THEMA_COLOR[t] ?? NO_THEMA_COLOR;

/** A `#rrggbb` colour at an opacity, as CSS. */
export function withAlpha(hex, a) {
  const v = parseInt(hex.slice(1), 16);
  return `rgba(${(v >> 16) & 255},${(v >> 8) & 255},${v & 255},${a})`;
}

/** The order of drawing, bottom first: what lies around the network, the sleeves under the
 *  cables, the cables, the objects on them, then the drawing that explains them and the request's
 *  outline on top. */
export const DRAW_ORDER = [
  "eigentopografie", "extradetailinfo", "eisvoorzorgsmaatregel", "extrageometrie", "mantelbuis",
  "koker", "kabel", "overig", "container", "leidingelement", "diepte", "maatvoering",
  "annotatie", "aanvraag",
];

/** From which level a kind shows at all: the network always, the objects on it from street
 *  scale, the drawing that explains it (PMKL chapter 9) only up close. */
export const MIN_LEVEL = {
  kabel: 0, koker: 0, overig: 0, eisvoorzorgsmaatregel: 0, aanvraag: 0,
  extrageometrie: 11, mantelbuis: 13, container: 12, leidingelement: 14,
  eigentopografie: 13, extradetailinfo: 14,
  diepte: 15, maatvoering: 15, annotatie: 15,
};

/** A line's dashes by status, in pixels: in use solid, projected dashed, out of use dotted. */
export function statusDash(status) {
  if (status === 1) return [7, 4];
  if (status === 2) return [2, 3.5];
  return [];
}

/** A cable's width: 1.5 px from afar, 2 px at street scale, 3 px up close. */
export function lineWidth(level) {
  return level < 11 ? 1.5 : level < 16 ? 2 : 3;
}

/**
 * What a run of features of one kind draws of its lines and areas, by its colour, status and
 * level: `{fill, rings, lines}`, each null or `{color, width, dash}` (fill only `color`); `lines`
 * is a list, drawn in order. The GPU and the Canvas fallback both draw from this.
 */
export function shapeStyle(kind, cls, color, status, level) {
  const w = lineWidth(level);
  const dash = statusDash(status);
  switch (kind) {
    case "kabel":
    case "koker":
    case "overig":
      return {
        fill: { color: withAlpha(color, 0.12) },
        rings: { color, width: 1.5, dash },
        lines: [{ color, width: w, dash }],
      };
    // A sleeve: a soft band in the thema colour under the cables it carries.
    case "mantelbuis":
      return {
        fill: null, rings: null,
        lines: [{ color: withAlpha(color, status ? 0.12 : 0.25), width: level >= 16 ? 10 : 7, dash: [] }],
      };
    case "extrageometrie":
    case "container":
      return {
        fill: { color: withAlpha(color, 0.12) },
        rings: { color, width: 1.5, dash },
        lines: [{ color, width: 1.5, dash }],
      };
    // An area that asks for precautions: a light fill, its edge dashed.
    case "eisvoorzorgsmaatregel":
      return {
        fill: { color: withAlpha(color, 0.15) },
        rings: { color, width: 1.5, dash: [7, 4] },
        lines: [{ color, width: 1.5, dash: [7, 4] }],
      };
    case "eigentopografie":
      return {
        fill: null,
        rings: { color: TOPO_GREY, width: 1, dash: status === 1 ? [4, 4] : [] },
        lines: [{ color: TOPO_GREY, width: 1, dash: status === 1 ? [4, 4] : [] }],
      };
    // Where a detail drawing applies: a thin dashed black edge, a faint grey area.
    case "extradetailinfo":
      return {
        fill: { color: "rgba(0,0,0,0.06)" },
        rings: { color: BLACK, width: 1, dash: [5, 3] },
        lines: [{ color: BLACK, width: 1.5, dash: [5, 3] }],
      };
    case "aanvraag":
      return cls === "Informatiepolygoon"
        ? { fill: { color: "rgba(255,0,255,0.08)" }, rings: { color: MAGENTA, width: 1, dash: [] }, lines: [] }
        : { fill: null, rings: { color: MAGENTA, width: 2.5, dash: [14, 6] }, lines: [] };
    case "annotatie":
    case "maatvoering":
      return { fill: null, rings: { color: BLACK, width: 1, dash: [] }, lines: [{ color: BLACK, width: 1, dash: [] }] };
    default:
      return { fill: null, rings: { color, width: 1, dash: [] }, lines: [{ color, width: 1, dash: [] }] };
  }
}

/** An arrowhead, 10 px long and 8 across, its tip at (0, 0) pointing along +x (PMKL 9.5–9.10). */
export function arrowhead(ctx, x, y, degrees) {
  ctx.save();
  ctx.translate(x, y);
  ctx.rotate((degrees * Math.PI) / 180);
  ctx.beginPath();
  ctx.moveTo(5, 0);
  ctx.lineTo(-5, -4);
  ctx.lineTo(-5, 4);
  ctx.closePath();
  ctx.fillStyle = BLACK;
  ctx.fill();
  ctx.restore();
}

/** Where a detail drawing applies, as a point: a small black diamond with a white "i". */
export function detailInfoSymbol(ctx, x, y, size) {
  const h = size / 2;
  ctx.beginPath();
  ctx.moveTo(x, y - h);
  ctx.lineTo(x + h, y);
  ctx.lineTo(x, y + h);
  ctx.lineTo(x - h, y);
  ctx.closePath();
  ctx.fillStyle = BLACK;
  ctx.fill();
  ctx.fillStyle = "#ffffff";
  const u = size / 25;
  ctx.beginPath();
  ctx.arc(x, y - 3.5 * u, 1.75 * u, 0, Math.PI * 2);
  ctx.fill();
  ctx.fillRect(x - 1.5 * u, y - 0.5 * u, 3 * u, 7 * u);
}

/** Where a label hangs: IMKL's aangrijpingHorizontaal and -Verticaal are 0, 0.5 or 1 across
 *  (left to right) and up (bottom to top); a missing code is SLD's default (0, 0.5). */
export function labelAlign(h, v) {
  const across = h === "0.5" ? "center" : h === "1" ? "right" : "left";
  const up = v === "0" ? "bottom" : v === "1" ? "top" : "middle";
  return { textAlign: across, textBaseline: up === "middle" ? "middle" : up === "top" ? "top" : "bottom" };
}
