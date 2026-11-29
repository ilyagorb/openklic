// PMKL 3.0's point symbols: the leidingelementen (7.2), the containers (5.2–5.6) and the depth
// markers (9.2, 9.3), redrawn from PMKL's figures and drawn on a canvas as paths.
//
// Shapes are in CSS pixels in the symbol's own box: 25 × 25 for a leidingelement or a container
// (centred on the object's point), 34 × 44 for a depth marker (its tip at the centre).

const STROKE = 1.6;
const C = [12.5, 12.5];

export const LEIDINGELEMENT = {
  aansluiting: [{ seg: [[7, 7], [18, 7]] }, { seg: [[12.5, 7], [12.5, 19]] }],
  aarding: [{ seg: [[7, 6.5], [18, 6.5]] }, { seg: [[8.5, 9.5], [16.5, 9.5]] },
    { seg: [[12.5, 6.5], [12.5, 19]] }],
  overlengte: [{ ring: [9, 12.5], r: 3.5 }, { ring: [16, 12.5], r: 3.5 }],
  afsluiter: [{ seg: [[12.5, 7], [12.5, 18]] }],
  anode: [{ ring: C, r: 6 }, { seg: [[10, 16], [12.5, 9]], w: 1.3 }, { seg: [[12.5, 9], [15, 16]], w: 1.3 },
    { seg: [[11, 13.5], [14, 13.5]], w: 1.3 }],
  blaasgat: [{ seg: [[7, 10], [18, 10]] }, { seg: [[8, 6.5], [12.5, 10]] }, { seg: [[17, 6.5], [12.5, 10]] },
    { seg: [[12.5, 10], [12.5, 19]] }],
  brandkraan: [{ ring: C, r: 8.5, ry: 5.5 }, { seg: [[8.5, 10], [8.5, 15]], w: 1.2 },
    { ring: [10, 11.2], r: 1.4, w: 1.1 }, { ring: [10, 13.8], r: 1.4, w: 1.1 },
    { seg: [[14, 10], [14, 15]], w: 1.2 }, { seg: [[14, 12.5], [16.5, 10]], w: 1.2 },
    { seg: [[14, 12.5], [16.5, 15]], w: 1.2 }],
  bron: [{ ring: C, r: 8.5, ry: 5.5 }, { seg: [[8.5, 10], [8.5, 15]], w: 1.2 },
    { ring: [10, 11.2], r: 1.4, w: 1.1 }, { ring: [10, 13.8], r: 1.4, w: 1.1 },
    { seg: [[14, 10], [14, 15]], w: 1.2 }, { ring: [15.2, 11.2], r: 1.3, w: 1.1 },
    { seg: [[14.5, 12.5], [16.6, 15]], w: 1.2 }],
  compensator: [{ poly: [[8, 6], [17, 6], [12.5, 12.5]] }, { poly: [[8, 19], [17, 19], [12.5, 12.5]] }],
  overgangsstuk: [{ seg: [[17, 6], [8, 12.5]] }, { seg: [[8, 12.5], [17, 19]] }, { seg: [[17, 19], [17, 6]] }],
  drukregelaar: [{ ring: C, r: 5 }, { seg: [[8, 18], [16.5, 7.5]] }, { poly: [[17.5, 5.5], [14.5, 7.5], [16.8, 9.5]] }],
  geulmof: [{ seg: [[9, 18], [16, 7]] }],
  infiltratievoorziening: [{ frame: [[7, 7], [18, 18]], dash: [], w: STROKE },
    { disc: [10.3, 10.3], r: 1.3 }, { disc: [14.7, 14.7], r: 1.3 }],
  kbmeetpunt: [{ ring: C, r: 5 }, { seg: [[8, 18], [16.5, 7.5]] }, { poly: [[17.5, 5.5], [14.5, 7.5], [16.8, 9.5]] },
    { seg: [[12.5, 17.5], [12.5, 21]] }],
  lasnok: [{ ring: [12.5, 15], r: 4 }, { seg: [[12.5, 6], [12.5, 11]] }],
  markering: [{ seg: [[12.5, 6], [9, 11]] }, { seg: [[9, 11], [16, 11]] }, { seg: [[16, 11], [12.5, 6]] },
    { seg: [[12.5, 11], [12.5, 19]] }],
  mof: [{ disc: C, r: 3.5 }],
  ontluchting: [{ seg: [[12.5, 19], [12.5, 6]] }, { seg: [[9, 10], [12.5, 6]] }, { seg: [[16, 10], [12.5, 6]] }],
  ontspanningselement: [{ seg: [[8, 8], [14, 8]] }, { seg: [[8, 17], [14, 17]] },
    { ring: [14, 12.5], r: 4.5, half: "right" }],
  pomp: [{ ring: C, r: 6 }, { seg: [[10.5, 9], [16, 12.5]], w: 1.3 }, { seg: [[16, 12.5], [10.5, 16]], w: 1.3 },
    { seg: [[10.5, 16], [10.5, 9]], w: 1.3 }],
  put: [{ frame: [[7, 7], [18, 18]], dash: [], w: STROKE }],
  sifon: [{ seg: [[9, 7], [9, 16]] }, { seg: [[9, 16], [16, 16]] }, { seg: [[16, 16], [16, 7]] },
    { rect: [[11, 16], [14, 19]] }],
  stootbeschermer: [{ disc: [12.5, 9.5], r: 1.4 }, { disc: [9.8, 14.5], r: 1.4 }, { disc: [15.2, 14.5], r: 1.4 }],
  straatlantaarn: [{ ring: C, r: 3.2 }, ...[0, 60, 120, 180, 240, 300].map((deg) => {
    const a = (deg * Math.PI) / 180;
    return { seg: [[12.5 + 4.6 * Math.cos(a), 12.5 + 4.6 * Math.sin(a)],
      [12.5 + 7.2 * Math.cos(a), 12.5 + 7.2 * Math.sin(a)]], w: 1.3 };
  })],
  tstuk: [{ ring: C, r: 6 }, { seg: [[8.5, 10], [16.5, 10]], w: 1.3 }, { seg: [[12.5, 10], [12.5, 18]], w: 1.3 }],
  overig: [{ ring: C, r: 5 }],
};

/** PMKL 7.2's table: which symbol an appurtenanceType code takes (codes lower-cased); anything
 *  else is "overig of onbekend". */
const LEIDINGELEMENT_CODES = {
  aansluiting: ["deliverypoint", "connection", "waterdischargepoint", "waterexhaustpoint",
    "waterservicepoint", "hogbouwkoppelpunt", "hoogbouwkoppelpunt", "puntvanlevering"],
  aarding: ["aarding"],
  afsluiter: ["cleanout", "checkvalve", "controlvalve", "afsluiter"],
  anode: ["anode", "kbinstallatie"],
  blaasgat: ["blaasgat"],
  brandkraan: ["firehydrant"],
  bron: ["well", "bron"],
  compensator: ["compensator"],
  geulmof: ["geulmof"],
  infiltratievoorziening: ["infiltratievoorziening"],
  kbmeetpunt: ["kbmeetpunt", "lekdetectiemeetpunt"],
  lasnok: ["lasnok"],
  markering: ["marker"],
  mof: ["mof"],
  ontluchting: ["ontluchting"],
  ontspanningselement: ["ontspanningselement"],
  overgangsstuk: ["overgangsstuk", "verloopstuk", "diameterovergang", "materiaalovergang"],
  overlengte: ["overlengte"],
  pomp: ["pump", "gemaal", "pomp"],
  put: ["kolk", "overstort", "reservoir", "uitlaatconstructie", "inspectieput", "handhole", "put",
    "junction"],
  sifon: ["sifon"],
  stootbeschermer: ["thrustprotection"],
  straatlantaarn: ["streetlight"],
  tstuk: ["tstuk"],
};
const SYMBOL_OF_CODE = new Map();
for (const [symbol, codes] of Object.entries(LEIDINGELEMENT_CODES)) {
  for (const c of codes) SYMBOL_OF_CODE.set(c, symbol);
}

/** The symbol of an appurtenanceType code (PMKL 7.2). */
export function leidingelementSymbol(code) {
  return SYMBOL_OF_CODE.get((code ?? "").toLowerCase()) ?? "overig";
}

// Containers: the symbol up and to the left of the point, as Kadaster's viewer shows them.
export const CONTAINERS = ["Kast", "Mangat", "Mast", "TechnischGebouw", "Toren"];
export const CONTAINER = {
  Kast: [{ rect: [[2.5, 1.6], [10.5, 2.5]] }, { rect: [[3, 2.5], [10, 8.6]] }],
  Mangat: [{ ring: [6.5, 5], r: 4.2, ry: 2.6, w: 1 }, { seg: [[4.2, 5], [8.8, 5]], w: 1.2 }],
  Mast: [{ seg: [[4.2, 9], [6.5, 1.5]], w: 0.9 }, { seg: [[6.5, 1.5], [8.8, 9]], w: 0.9 },
    { seg: [[5.2, 5.6], [7.8, 5.6]], w: 0.8 }, { seg: [[4.8, 7.4], [8.2, 7.4]], w: 0.8 }],
  TechnischGebouw: [{ rect: [[2.2, 1.6], [10.8, 2.7]] }, { rect: [[3.4, 2.7], [9.6, 8.8]] }],
  Toren: [{ poly: [[5, 3], [6.5, 1.2], [8, 3], [8, 9.5], [5, 9.5]] }],
};
/** The black ring at the object's point (aangrijpingspunt), 3 px. */
export const ANCHOR_RING = { ring: [12.5, 12.5], r: 1.5, w: 0.9 };
/** 5.2: the frame's dashes by status at levels 15–16 (index 0 in gebruik: none), and the
 *  square's outline at 11–14. */
export const CONTAINER_FRAME = [null, [1.5, 1.5], [4, 1, 1, 1]];
export const SQUARE_OUTLINE = [[], [1, 1], [4, 2, 2, 2]];

const DEPTH_BASE = [{ seg: [[10.5, 6], [34, 6]], w: 1.4 }, { seg: [[10.5, 6], [17, 21.5]], w: 1.4 },
  { seg: [[23.5, 6], [17, 21.5]], w: 1.4 }];
export const DEPTH = {
  nap: [...DEPTH_BASE, { disc: [25, 2], r: 1 }],
  maaiveld: [...DEPTH_BASE, { disc: [26.5, 13], r: 1 }],
};

/** Draws shapes in `color`, the box's point (`ox`, `oy` in box units) at screen (x, y), turned
 *  `degrees` clockwise around it. */
export function drawShapes(ctx, shapes, color, x, y, ox, oy, degrees = 0) {
  ctx.save();
  ctx.translate(x, y);
  if (degrees) ctx.rotate((degrees * Math.PI) / 180);
  ctx.translate(-ox, -oy);
  ctx.strokeStyle = color;
  ctx.fillStyle = color;
  ctx.lineCap = "butt";
  for (const s of shapes) {
    ctx.beginPath();
    if (s.seg) {
      ctx.moveTo(s.seg[0][0], s.seg[0][1]);
      ctx.lineTo(s.seg[1][0], s.seg[1][1]);
      ctx.lineWidth = s.w ?? STROKE;
      ctx.stroke();
    } else if (s.ring) {
      const [a0, a1] = s.half === "right" ? [-Math.PI / 2, Math.PI / 2] : [0, Math.PI * 2];
      ctx.ellipse(s.ring[0], s.ring[1], s.r, s.ry ?? s.r, 0, a0, a1);
      ctx.lineWidth = s.w ?? STROKE;
      ctx.stroke();
    } else if (s.disc) {
      ctx.ellipse(s.disc[0], s.disc[1], s.r, s.ry ?? s.r, 0, 0, Math.PI * 2);
      ctx.fill();
    } else if (s.poly) {
      s.poly.forEach(([px, py], i) => (i ? ctx.lineTo(px, py) : ctx.moveTo(px, py)));
      ctx.closePath();
      ctx.fill();
    } else if (s.rect) {
      const [[x0, y0], [x1, y1]] = s.rect;
      ctx.fillRect(x0, y0, x1 - x0, y1 - y0);
    } else if (s.frame) {
      const [[x0, y0], [x1, y1]] = s.frame;
      ctx.setLineDash(s.dash ?? []);
      ctx.lineWidth = s.w ?? 1;
      ctx.strokeRect(x0, y0, x1 - x0, y1 - y0);
      ctx.setLineDash([]);
    }
  }
  ctx.restore();
}
