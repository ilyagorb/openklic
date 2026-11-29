// The engine's worker: the leveringen are read here, on their own thread, so that the page's
// main thread only draws. It holds one workspace with every levering the user opened
// and answers the page's questions about them. Nothing is sent anywhere: the WebAssembly is
// loaded from this site, and the leveringen stay in this worker's memory.

import init, { Workspace, entry } from "../pkg/openklic_wasm.js";

const ready = init();
let ws = null;
/** A download with the documents' files, while it is being written (one at a time). */
let download = null;
/** The engine's memory, for measuring: WebAssembly's grows and is never given back. */
let memory = null;
ready.then((w) => { memory = w.memory; });

/** What the map draws of all open leveringen, with the buffers to hand over. */
function drawing() {
  ws.combine();
  const result = {
    overview: JSON.parse(ws.overview()),
    coords: ws.coords(),
    parts: ws.parts(),
    layers: ws.layers(),
    statuses: ws.statuses(),
    subtypes: ws.subtypes(),
    owners: ws.owners(),
    sources: ws.sources(),
    labels: JSON.parse(ws.labels()),
  };
  const transfer = ["coords", "parts", "layers", "statuses", "subtypes", "owners", "sources"]
    .map((k) => result[k].buffer);
  return [result, transfer];
}

const kindOf = (err) => (err && typeof err === "object" && "kind" in err ? err.kind : null);

async function handle(type, args) {
  await ready;
  ws ??= new Workspace();
  switch (type) {
    // One levering in; the page asks for `combine` once every file of a batch is in, so that the
    // map is built once.
    case "add":
      return [ws.open(new Uint8Array(args.bytes)), []];
    case "combine":
      return drawing();
    case "close":
      for (const id of args.ids) ws.close(id);
      return drawing();
    case "memory":
      return [memory?.buffer.byteLength ?? 0, []];
    case "feature":
      return [JSON.parse(ws.feature(args.index)), []];
    case "records":
      return [ws.records(args.id), []];
    case "export": {
      const ids = Uint32Array.from(args.ids ?? []);
      // Apart: a zip with a file per levering, each named as its levering. Together: one file
      // in the look (clean or pmkl); the QGIS, ArcGIS and shapefile zips name the files in them as
      // the download (`name`). Without `details`, the maatvoering, annotaties and extra
      // detailinformatie stay out.
      const details = Boolean(args.details);
      const look = args.look ?? "clean";
      const made = args.apart ? ws.separately(ids, args.format, look, details)
        : ["qgis", "arcgis", "shapefile"].includes(args.format) ? ws[args.format](ids, look, details, args.name)
          : ws[args.format](ids, look, details);
      return [{ parts: [made] }, [made.buffer]];
    }
    // A download with the documents' files, in steps: the workspace keeps no zips, so the page
    // hands each levering's zip in turn and takes the download in parts of about a megabyte.
    case "documents-start": {
      download?.free();
      download = null;
      download = ws.documents_download(Uint32Array.from(args.ids ?? []), args.contents,
        args.look ?? "clean", Boolean(args.apart), args.organised !== false, Boolean(args.details), args.name);
      const parts = [...download.take()];
      return [{ parts, ids: [...download.ids()] }, parts.map((p) => p.buffer)];
    }
    case "documents-add": {
      // `levering`, not `id`: the message's own id would be overwritten.
      const parts = [...download.add(args.levering, new Uint8Array(args.zip))];
      return [parts, parts.map((p) => p.buffer)];
    }
    case "documents-finish": {
      const parts = [...download.finish()];
      download.free();
      download = null;
      return [parts, parts.map((p) => p.buffer)];
    }
    case "entry": {
      const bytes = entry(new Uint8Array(args.zip), args.name);
      return [bytes, [bytes.buffer]];
    }
    case "image": {
      // Kadaster's background map is up to 45 megapixels: decoded here, at most `max` pixels
      // a side, so that the page's thread neither decodes it nor holds it at full size.
      // A PNG gives its size in its header (IHDR, bytes 16 to 24), so the image is decoded once,
      // straight to the size wanted: decoding the largest at full size first failed.
      const bytes = entry(new Uint8Array(args.zip), args.name);
      const view = new DataView(bytes.buffer, bytes.byteOffset, bytes.byteLength);
      const png = bytes.length > 24 && view.getUint32(0) === 0x89504e47;
      const w = png ? view.getUint32(16) : 0, h = png ? view.getUint32(20) : 0;
      const blob = new Blob([bytes], { type: "image/png" });
      const k = w && h ? Math.min(1, args.max / Math.max(w, h)) : 1;
      const bitmap = k < 1
        ? await createImageBitmap(blob, {
          resizeWidth: Math.round(w * k), resizeHeight: Math.round(h * k), resizeQuality: "high",
        })
        : await createImageBitmap(blob);
      return [bitmap, [bitmap]];
    }
    default:
      throw new Error(`unknown request ${type}`);
  }
}

self.onmessage = async (e) => {
  const { id, type, ...args } = e.data;
  try {
    const [result, transfer] = await handle(type, args);
    self.postMessage({ id, ok: true, result }, transfer);
  } catch (err) {
    self.postMessage({ id, ok: false, error: { message: String(err?.message ?? err), kind: kindOf(err) } });
  }
};
