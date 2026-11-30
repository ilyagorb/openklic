// The network on the GPU: every line and area of the leveringen uploaded to WebGL2 once, so that a
// frame while the map moves is a few hundred draw calls with new numbers for the camera, whatever
// the number of features (WebGL2, so that every browser of the last years runs it). Canvas 2D
// strokes every path again on every frame, and the time goes to rasterising them: 50 ms a frame
// while dragging a large corpus at level 12, with stalls of 350 ms (tools/web-perf.mjs).
//
// What is drawn, and how, is `pmkl.js`'s `shapeStyle`; this module only knows segments, rings
// and styles. A line is a quad per segment, widened in the vertex shader and rounded and
// antialiased in the fragment shader; its dashes are measured along the line from the start of
// its part, as Canvas measures them. An area is filled with the stencil buffer, by the even-odd
// rule Canvas fills with, so no polygon is ever triangulated. Positions are metres from an origin
// in the middle of the data, as 32-bit floats: a few millimetres at 20 km, far below a pixel.
//
// Besides the leveringen (`main`), three small sets are uploaded when they change: the object
// brought forward, the selection and the object under the pointer, drawn on top with a casing. A netbeheerder or a levering can
// be brought forward by dimming the rest (`focus`), and a whole run by `dim`.

const SEGMENT_FLOATS = 7;   // ax, ay, bx, by, distance from the part's start, owner, source
const VERTEX_FLOATS = 4;    // x, y, owner, source

// What every vertex shader shares: hidden owners and sources collapse, and `vFocus` says how
// strongly a feature is drawn when one netbeheerder (1) or levering (2) is brought forward.
const COMMON_VS = `
uniform vec2 center;
uniform float res;
uniform vec2 halfSize;
uniform highp sampler2D hidden;
uniform int focusKind;
uniform float focusIndex;
uniform float focusDim;
out float vFocus;
bool isHidden(float owner, float source) {
  return texelFetch(hidden, ivec2(int(owner), 0), 0).r > 0.5 || texelFetch(hidden, ivec2(int(source), 1), 0).r > 0.5;
}
float focusOf(float owner, float source) {
  if (focusKind == 1 && abs(owner - focusIndex) > 0.5) return focusDim;
  if (focusKind == 2 && abs(source - focusIndex) > 0.5) return focusDim;
  return 1.0;
}`;

const LINE_VS = `#version 300 es
in vec2 corner;
in vec2 a;
in vec2 b;
in float dist0;
in float owner;
in float source;
uniform float halfWidth;
uniform float cap;
${COMMON_VS}
out vec2 vLocal;
out float vLen;
out float vDist;
void main() {
  if (isHidden(owner, source)) {
    gl_Position = vec4(2.0, 2.0, 2.0, 1.0);
    return;
  }
  vFocus = focusOf(owner, source);
  vec2 pa = (a - center) / res;
  vec2 pb = (b - center) / res;
  vec2 d = pb - pa;
  float len = length(d);
  vec2 t = len > 0.0 ? d / len : vec2(1.0, 0.0);
  vec2 n = vec2(-t.y, t.x);
  float along = corner.x * (len + 2.0 * cap) - cap;
  vec2 p = pa + t * along + n * (corner.y * halfWidth);
  gl_Position = vec4(p / halfSize, 0.0, 1.0);
  vLocal = vec2(along, corner.y * halfWidth);
  vLen = len;
  vDist = dist0 / res;
}`;

const LINE_FS = `#version 300 es
precision highp float;
in vec2 vLocal;
in float vLen;
in float vDist;
in float vFocus;
uniform vec4 color;
uniform float width;
uniform float dpr;
uniform float dim;
uniform vec4 dash;
uniform int round;
uniform int band;
out vec4 outColor;
void main() {
  float x = vLocal.x;
  float d;
  if (round == 1) {
    d = length(vec2(x - clamp(x, 0.0, vLen), vLocal.y));
  } else {
    if (x < 0.0 || x > vLen) discard;
    d = abs(vLocal.y);
  }
  float alpha = clamp((width * 0.5 - d) * dpr + 0.5, 0.0, 1.0);
  if (alpha <= 0.0) discard;
  // A translucent stroke is drawn in two bands (see stroke): its solid core, then its
  // antialiased edge.
  if (band == 1 && alpha < 1.0) discard;
  if (band == 2 && alpha >= 1.0) discard;
  if (dash.x > 0.0) {
    float total = dash.x + dash.y + dash.z + dash.w;
    float s = mod(vDist + x, total);
    bool on = s < dash.x || (s >= dash.x + dash.y && s < dash.x + dash.y + dash.z);
    if (!on) discard;
  }
  float a = color.a * alpha * dim * vFocus;
  outColor = vec4(color.rgb * a, a);
}`;

const FILL_VS = `#version 300 es
in vec2 pos;
in float owner;
in float source;
${COMMON_VS}
void main() {
  if (isHidden(owner, source)) {
    gl_Position = vec4(2.0, 2.0, 2.0, 1.0);
    return;
  }
  vFocus = focusOf(owner, source);
  gl_Position = vec4((pos - center) / res / halfSize, 0.0, 1.0);
}`;

const FILL_FS = `#version 300 es
precision highp float;
in float vFocus;
uniform vec4 color;
uniform float dim;
out vec4 outColor;
void main() {
  float a = color.a * dim * vFocus;
  outColor = vec4(color.rgb * a, a);
}`;

function compile(gl, vs, fs) {
  const prog = gl.createProgram();
  for (const [type, src] of [[gl.VERTEX_SHADER, vs], [gl.FRAGMENT_SHADER, fs]]) {
    const s = gl.createShader(type);
    gl.shaderSource(s, src);
    gl.compileShader(s);
    if (!gl.getShaderParameter(s, gl.COMPILE_STATUS)) throw new Error(gl.getShaderInfoLog(s));
    gl.attachShader(prog, s);
  }
  gl.linkProgram(prog);
  if (!gl.getProgramParameter(prog, gl.LINK_STATUS)) throw new Error(gl.getProgramInfoLog(prog));
  const loc = {};
  const n = gl.getProgramParameter(prog, gl.ACTIVE_UNIFORMS);
  for (let i = 0; i < n; i++) {
    const u = gl.getActiveUniform(prog, i);
    loc[u.name] = gl.getUniformLocation(prog, u.name);
  }
  const attrs = gl.getProgramParameter(prog, gl.ACTIVE_ATTRIBUTES);
  for (let i = 0; i < attrs; i++) {
    const a = gl.getActiveAttrib(prog, i);
    loc[a.name] = gl.getAttribLocation(prog, a.name);
  }
  return { prog, loc };
}

const colorCache = new Map();
/** A CSS colour (`#rrggbb` or `rgba(r, g, b, a)`) as RGBA in 0..1. */
export function rgba(css) {
  let c = colorCache.get(css);
  if (c) return c;
  if (css.startsWith("#")) {
    const v = parseInt(css.slice(1), 16);
    c = [((v >> 16) & 255) / 255, ((v >> 8) & 255) / 255, (v & 255) / 255, 1];
  } else {
    const m = css.match(/[\d.]+/g).map(Number);
    c = [m[0] / 255, m[1] / 255, m[2] / 255, m[3] ?? 1];
  }
  colorCache.set(css, c);
  return c;
}

export class GlLayer {
  /** WebGL2 on `canvas`, or throws when the browser has none. A browser may take the context
   *  away (the GPU's driver restarts, the laptop sleeps, too many pages draw): `onLost` is called
   *  then, and `onRestored` once it is given back and this layer has made its programs and
   *  buffers again, empty. Until then `lost` is true and nothing is drawn here: the map draws
   *  the network on its Canvas instead, so the map never goes on without its cables and pipes. */
  constructor(canvas, { onLost, onRestored } = {}) {
    const gl = canvas.getContext("webgl2", { antialias: true, stencil: true, premultipliedAlpha: true, alpha: true });
    if (!gl) throw new Error("no WebGL2");
    this.gl = gl;
    this.canvas = canvas;
    this.origin = [0, 0];
    this.w = canvas.width;
    this.h = canvas.height;
    this.dpr = 1;
    this.focus = { kind: 0, index: 0 };
    this.lost = false;
    this.init();
    canvas.addEventListener("webglcontextlost", (e) => {
      // Without this the browser never gives the context back.
      e.preventDefault();
      this.lost = true;
      this.ready = false;
      onLost?.();
    });
    canvas.addEventListener("webglcontextrestored", () => {
      try {
        this.init();
      } catch (err) {
        // Still no GPU to draw with: the Canvas goes on drawing the network.
        console.warn("WebGL2 came back unusable, drawing with Canvas 2D:", err.message);
        return;
      }
      this.lost = false;
      onRestored?.();
    });
  }

  /** Everything a context holds, made anew: the programs, the buffers, the texture. */
  init() {
    const gl = this.gl;
    this.line = compile(gl, LINE_VS, LINE_FS);
    this.fill = compile(gl, FILL_VS, FILL_FS);
    // The quad every segment is drawn as: along 0..1, across -1..1.
    this.corner = gl.createBuffer();
    gl.bindBuffer(gl.ARRAY_BUFFER, this.corner);
    gl.bufferData(gl.ARRAY_BUFFER, new Float32Array([0, -1, 0, 1, 1, -1, 1, 1]), gl.STATIC_DRAW);
    this.sets = {};
    for (const name of ["main", "focus", "selection", "hover"]) {
      this.sets[name] = { segments: gl.createBuffer(), vertices: gl.createBuffer() };
    }
    this.hiddenTex = gl.createTexture();
    this.lineVao = gl.createVertexArray();
    this.fillVao = gl.createVertexArray();
    this.ready = false;
  }

  /** Uploads one set of geometry: `segments` (SEGMENT_FLOATS per segment) and `vertices`
   *  (VERTEX_FLOATS per fan vertex, three a triangle), in metres from the origin. */
  upload(name, segments, vertices) {
    const gl = this.gl, set = this.sets[name];
    gl.bindBuffer(gl.ARRAY_BUFFER, set.segments);
    gl.bufferData(gl.ARRAY_BUFFER, segments.length ? segments : new Float32Array(SEGMENT_FLOATS), gl.STATIC_DRAW);
    gl.bindBuffer(gl.ARRAY_BUFFER, set.vertices);
    gl.bufferData(gl.ARRAY_BUFFER, vertices.length ? vertices : new Float32Array(VERTEX_FLOATS), gl.STATIC_DRAW);
  }

  /** The leveringen: their geometry, the origin it is relative to, and how many netbeheerders
   *  and leveringen there are (for the hidden ones). */
  setData(segments, vertices, origin, owners, sources) {
    const gl = this.gl;
    this.origin = origin;
    this.upload("main", segments, vertices);
    this.upload("focus", new Float32Array(0), new Float32Array(0));
    this.upload("selection", new Float32Array(0), new Float32Array(0));
    this.upload("hover", new Float32Array(0), new Float32Array(0));
    // Which netbeheerders (row 0, index 0 for none) and leveringen (row 1) are hidden.
    this.hiddenWidth = Math.max(1, owners + 1, sources);
    this.hiddenRows = new Uint8Array(this.hiddenWidth * 2);
    gl.bindTexture(gl.TEXTURE_2D, this.hiddenTex);
    gl.texParameteri(gl.TEXTURE_2D, gl.TEXTURE_MIN_FILTER, gl.NEAREST);
    gl.texParameteri(gl.TEXTURE_2D, gl.TEXTURE_MAG_FILTER, gl.NEAREST);
    gl.pixelStorei(gl.UNPACK_ALIGNMENT, 1);
    gl.texImage2D(gl.TEXTURE_2D, 0, gl.R8, this.hiddenWidth, 2, 0, gl.RED, gl.UNSIGNED_BYTE, this.hiddenRows);
    this.ready = true;
  }

  /** Sets which owners (by their index + 1; 0 is none) and sources are hidden. */
  setHidden(owners, sources) {
    if (!this.ready) return;
    const row = this.hiddenRows, w = this.hiddenWidth;
    row.fill(0);
    for (const o of owners) if (o + 1 < w) row[o + 1] = 255;
    for (const s of sources) if (s < w) row[w + s] = 255;
    const gl = this.gl;
    gl.bindTexture(gl.TEXTURE_2D, this.hiddenTex);
    gl.texSubImage2D(gl.TEXTURE_2D, 0, 0, 0, w, 2, gl.RED, gl.UNSIGNED_BYTE, row);
  }

  resize(w, h, dpr) {
    this.w = w;
    this.h = h;
    this.dpr = dpr;
    this.canvas.width = Math.round(w * dpr);
    this.canvas.height = Math.round(h * dpr);
  }

  /** Starts a frame for a view `{cx, cy, res}`; `focus` brings one netbeheerder (`{kind: 1,
   *  index: owner + 1}`) or levering (`{kind: 2, index}`) forward, or none (`kind: 0`). */
  begin(view, focus = { kind: 0, index: 0 }) {
    const gl = this.gl;
    gl.viewport(0, 0, this.canvas.width, this.canvas.height);
    gl.clearColor(0, 0, 0, 0);
    gl.clearStencil(0);
    gl.clear(gl.COLOR_BUFFER_BIT | gl.STENCIL_BUFFER_BIT);
    gl.enable(gl.BLEND);
    gl.blendFunc(gl.ONE, gl.ONE_MINUS_SRC_ALPHA);
    this.center = [view.cx - this.origin[0], view.cy - this.origin[1]];
    this.res = view.res;
    this.focus = focus;
    this.drawCalls = 0;
  }

  common(p, dim, focus) {
    const gl = this.gl, l = p.loc;
    gl.uniform2f(l.center, this.center[0], this.center[1]);
    gl.uniform1f(l.res, this.res);
    gl.uniform2f(l.halfSize, this.w / 2, this.h / 2);
    gl.uniform1f(l.dim, dim);
    gl.uniform1i(l.focusKind, focus ? this.focus.kind : 0);
    gl.uniform1f(l.focusIndex, this.focus.index);
    gl.uniform1f(l.focusDim, 0.12);
    if (l.dpr) gl.uniform1f(l.dpr, this.dpr);
    gl.activeTexture(gl.TEXTURE0);
    gl.bindTexture(gl.TEXTURE_2D, this.hiddenTex);
    gl.uniform1i(l.hidden, 0);
  }

  /** Strokes segments `[first, first + count)` of a set: a CSS colour, `width` px wide, `dash`
   *  (px, up to four numbers, none for solid). `dim` lowers a whole run; `focus` false draws it
   *  whatever is brought forward (the selection and the hover). */
  stroke(first, count, color, width, dash = [], { set = "main", dim = 1, focus = true } = {}) {
    if (!count) return;
    const gl = this.gl, p = this.line, l = p.loc;
    gl.useProgram(p.prog);
    this.common(p, dim, focus);
    gl.bindVertexArray(this.lineVao);
    gl.bindBuffer(gl.ARRAY_BUFFER, this.corner);
    gl.enableVertexAttribArray(l.corner);
    gl.vertexAttribPointer(l.corner, 2, gl.FLOAT, false, 0, 0);
    gl.vertexAttribDivisor(l.corner, 0);
    gl.bindBuffer(gl.ARRAY_BUFFER, this.sets[set].segments);
    const stride = SEGMENT_FLOATS * 4, base = first * stride;
    for (const [name, size, offset] of [["a", 2, 0], ["b", 2, 8], ["dist0", 1, 16], ["owner", 1, 20], ["source", 1, 24]]) {
      gl.enableVertexAttribArray(l[name]);
      gl.vertexAttribPointer(l[name], size, gl.FLOAT, false, stride, base + offset);
      gl.vertexAttribDivisor(l[name], 1);
    }
    const c = rgba(color);
    gl.uniform4f(l.color, c[0], c[1], c[2], c[3]);
    gl.uniform1f(l.width, width);
    const solid = !dash.length;
    gl.uniform1f(l.halfWidth, width / 2 + 1 / this.dpr);
    gl.uniform1f(l.cap, solid ? width / 2 + 1 / this.dpr : 0);
    gl.uniform1i(l.round, solid ? 1 : 0);
    const d = dash.length === 2 ? [dash[0], dash[1], 0, 0] : dash.length ? dash : [0, 0, 0, 0];
    gl.uniform4f(l.dash, d[0], d[1], d[2], d[3]);
    const draw = (band) => {
      gl.uniform1i(l.band, band);
      gl.drawArraysInstanced(gl.TRIANGLE_STRIP, 0, 4, count);
      this.drawCalls++;
    };
    // Opaque, a pixel painted twice looks the same. Translucent, the round caps of two segments
    // overlap at every vertex and two features of the run overlap where they cross, and each
    // overlap would show darker (a mantelbuis's band dotted at its vertices). So every sample is
    // coloured once by the stencil: the solid cores first, then the antialiased edges where no
    // core is, then the stencil cleared for the next draw.
    if (c[3] * dim >= 1 && !(focus && this.focus.kind)) {
      draw(0);
      return;
    }
    gl.enable(gl.STENCIL_TEST);
    gl.stencilMask(0xff);
    gl.stencilFunc(gl.EQUAL, 0, 0xff);
    gl.stencilOp(gl.KEEP, gl.KEEP, gl.INCR);
    draw(1);
    draw(2);
    gl.colorMask(false, false, false, false);
    gl.stencilFunc(gl.ALWAYS, 0, 0xff);
    gl.stencilOp(gl.KEEP, gl.KEEP, gl.ZERO);
    draw(0);
    gl.colorMask(true, true, true, true);
    gl.disable(gl.STENCIL_TEST);
  }

  /** Fills the fans `[first, first + count)` (triangles) of a set by the even-odd rule. */
  fillAreas(first, count, color, { set = "main", dim = 1, focus = true } = {}) {
    if (!count) return;
    const gl = this.gl, p = this.fill, l = p.loc;
    gl.useProgram(p.prog);
    this.common(p, dim, focus);
    gl.bindVertexArray(this.fillVao);
    gl.bindBuffer(gl.ARRAY_BUFFER, this.sets[set].vertices);
    const stride = VERTEX_FLOATS * 4;
    for (const [name, size, offset] of [["pos", 2, 0], ["owner", 1, 8], ["source", 1, 12]]) {
      gl.enableVertexAttribArray(l[name]);
      gl.vertexAttribPointer(l[name], size, gl.FLOAT, false, stride, offset);
    }
    const c = rgba(color);
    gl.uniform4f(l.color, c[0], c[1], c[2], c[3]);
    gl.enable(gl.STENCIL_TEST);
    // Pass 1: the winding number of every pixel, an outer ring counting one way and a hole the
    // other (buildGeometry turns them so). The even-odd rule cancelled the overlap of two areas
    // into stripes; with the non-zero rule they are one area, a hole still a hole.
    gl.colorMask(false, false, false, false);
    gl.stencilMask(0xff);
    gl.stencilFunc(gl.ALWAYS, 0, 0xff);
    gl.stencilOpSeparate(gl.FRONT, gl.KEEP, gl.KEEP, gl.INCR_WRAP);
    gl.stencilOpSeparate(gl.BACK, gl.KEEP, gl.KEEP, gl.DECR_WRAP);
    gl.drawArrays(gl.TRIANGLES, first * 3, count * 3);
    // Pass 2: colour where it is not 0, once, and clear it again for the next fill.
    gl.colorMask(true, true, true, true);
    gl.stencilFunc(gl.NOTEQUAL, 0, 0xff);
    gl.stencilOp(gl.ZERO, gl.ZERO, gl.ZERO);
    gl.drawArrays(gl.TRIANGLES, first * 3, count * 3);
    gl.disable(gl.STENCIL_TEST);
    this.drawCalls += 2;
  }
}

/** Twice a ring's signed area: positive when it runs anticlockwise (RD's y up). */
export function ringArea(coords, s, c) {
  let a = 0;
  for (let k = 0, j = c - 1; k < c; j = k++) {
    a += (coords[(s + j) * 2] - coords[(s + k) * 2]) * (coords[(s + j) * 2 + 1] + coords[(s + k) * 2 + 1]);
  }
  return a;
}

/** The centre of the data's positions: the origin the buffers are relative to. */
export function originOf(coords) {
  let x0 = Infinity, y0 = Infinity, x1 = -Infinity, y1 = -Infinity;
  for (let i = 0; i < coords.length; i += 2) {
    const x = coords[i], y = coords[i + 1];
    if (x < x0) x0 = x; if (x > x1) x1 = x;
    if (y < y0) y0 = y; if (y > y1) y1 = y;
  }
  return isFinite(x0) ? [(x0 + x1) / 2, (y0 + y1) / 2] : [0, 0];
}

/** Builds the buffers for `runs` (each `{features}` in drawing order) from the map's data,
 *  relative to `origin`: per run the ranges of its line segments, its ring segments and its fan
 *  triangles. */
export function buildGeometry(d, runs, origin) {
  const POINT = 0, LINE = 1, OUTER = 2;
  // Counted first, so that each buffer is allocated once.
  let nSeg = 0, nTri = 0;
  for (const run of runs) {
    for (const f of run.features) {
      for (let p = d.first[f]; p < d.first[f + 1]; p++) {
        const kind = d.parts[p * 4 + 1], c = d.parts[p * 4 + 3];
        if (kind === POINT) continue;
        nSeg += Math.max(0, c - 1);
        if (kind !== LINE) nTri += Math.max(0, c - 2);
      }
    }
  }
  const seg = new Float32Array(nSeg * SEGMENT_FLOATS);
  const tri = new Float32Array(nTri * 3 * VERTEX_FLOATS);
  let si = 0, ti = 0;
  const ownerOf = (f) => (d.owner[f] === 0xffffffff ? 0 : d.owner[f] + 1);
  const addSegments = (f, kinds) => {
    const owner = ownerOf(f), source = d.source[f];
    for (let p = d.first[f]; p < d.first[f + 1]; p++) {
      const kind = d.parts[p * 4 + 1];
      if (!kinds(kind)) continue;
      const s = d.parts[p * 4 + 2], c = d.parts[p * 4 + 3];
      let dist = 0;
      for (let k = 0; k + 1 < c; k++) {
        const ax = d.coords[(s + k) * 2] - origin[0], ay = d.coords[(s + k) * 2 + 1] - origin[1];
        const bx = d.coords[(s + k + 1) * 2] - origin[0], by = d.coords[(s + k + 1) * 2 + 1] - origin[1];
        const o = si * SEGMENT_FLOATS;
        seg[o] = ax; seg[o + 1] = ay; seg[o + 2] = bx; seg[o + 3] = by;
        seg[o + 4] = dist; seg[o + 5] = owner; seg[o + 6] = source;
        dist += Math.hypot(bx - ax, by - ay);
        si++;
      }
    }
  };
  for (const run of runs) {
    run.lines = [si, 0];
    for (const f of run.features) addSegments(f, (k) => k === LINE);
    run.lines[1] = si - run.lines[0];
    run.rings = [si, 0];
    for (const f of run.features) addSegments(f, (k) => k !== LINE && k !== POINT);
    run.rings[1] = si - run.rings[0];
    run.fans = [ti, 0];
    for (const f of run.features) {
      const owner = ownerOf(f), source = d.source[f];
      for (let p = d.first[f]; p < d.first[f + 1]; p++) {
        const kind = d.parts[p * 4 + 1];
        if (kind === POINT || kind === LINE) continue;
        const s = d.parts[p * 4 + 2], c = d.parts[p * 4 + 3];
        const vx = d.coords[s * 2] - origin[0], vy = d.coords[s * 2 + 1] - origin[1];
        // Outer rings anticlockwise and holes clockwise, whichever way the levering runs them,
        // for the non-zero fill: a ring the wrong way round has each fan triangle turned.
        const turn = (kind === OUTER) !== (ringArea(d.coords, s, c) > 0);
        for (let k = 1; k + 1 < c; k++) {
          const o = ti * 3 * VERTEX_FLOATS;
          const b = turn ? k + 1 : k, e = turn ? k : k + 1;
          tri[o] = vx; tri[o + 1] = vy; tri[o + 2] = owner; tri[o + 3] = source;
          tri[o + 4] = d.coords[(s + b) * 2] - origin[0]; tri[o + 5] = d.coords[(s + b) * 2 + 1] - origin[1];
          tri[o + 6] = owner; tri[o + 7] = source;
          tri[o + 8] = d.coords[(s + e) * 2] - origin[0]; tri[o + 9] = d.coords[(s + e) * 2 + 1] - origin[1];
          tri[o + 10] = owner; tri[o + 11] = source;
          ti++;
        }
      }
    }
    run.fans[1] = ti - run.fans[0];
  }
  return { segments: seg.subarray(0, si * SEGMENT_FLOATS), vertices: tri.subarray(0, ti * 3 * VERTEX_FLOATS) };
}
