// The download menu: what to download, which leveringen, the choices that apply to it, and one
// button; and the files it writes (the engine makes them in the worker).

import { ask } from "./engine.js";
import { leveringName, state } from "./state.js";
import { T } from "./strings.js";
import { $, h, icon, iconButton, note, put, save, showErrors, toolButton } from "./ui.js";

const EXPORTS = {
  qgis: { ext: "_qgis.zip", type: "application/zip" },
  arcgis: { ext: "_arcgis.zip", type: "application/zip" },
  shapefile: { ext: "_shapefile.zip", type: "application/zip" },
  dxf: { ext: ".dxf", type: "application/dxf" },
};
export const FORMATS = Object.keys(EXPORTS);

/** What the menu offers, in its order: the formats, then the documents alone. */
const CHOICES = [...FORMATS, "documenten"];

/** The formats that can carry the documents beside their GeoPackage. */
const WITH_DOCUMENTS = ["qgis", "arcgis"];

/** How a download with the documents works in each program: slides made from a fabricated
 *  levering (`tools/demo`), 800 by 560 pixels, a picture per step of `T.docDemo`. */
const DEMOS = ["qgis", "arcgis"];
const slide = (id, n) => `img/documenten/${id}-${n + 1}.png`;

/** What a file apart is called in the zip's name: `KLIC_2026-11-28_apart_gpkg.zip`. */
export const SHORT = { qgis: "qgis", arcgis: "arcgis", shapefile: "shp", dxf: "dxf" };

/** A download's name: `KLIC_` and the day it is made, by the user's own clock
 *  (`KLIC_2026-11-28`). The files inside a download together take it too (the GeoPackage and
 *  layer file in the ArcGIS zip); apart, each levering's file keeps its KLIC-meldnummer. Two
 *  downloads on one day get the same name, and the browser numbers the second. */
export function downloadName(now = new Date()) {
  const two = (n) => String(n).padStart(2, "0");
  return `KLIC_${now.getFullYear()}-${two(now.getMonth() + 1)}-${two(now.getDate())}`;
}

/** A name the user typed, as one a file can take on Windows, macOS and Linux: the characters
 *  none of them allow (and `;`, which would end the ArcGIS layer file's connection string to
 *  the GeoPackage) become `_`, spaces and dots at the ends go (Windows drops them), at most 100
 *  characters, and a name Windows reserves for a device (`CON`, `NUL`, `COM1`) gets a `_`.
 *  Empty when nothing usable is left. */
export function cleanName(typed) {
  let s = (typed ?? "").replace(/[<>:"/\\|?*;\u0000-\u001f]/g, "_").replace(/\s+/g, " ")
    .replace(/^[\s.]+|[\s.]+$/g, "").slice(0, 100).replace(/[\s.]+$/, "");
  if (/^(con|prn|aux|nul|com\d|lpt\d)$/i.test(s)) s += "_";
  return s;
}

/** The name the next download takes: the one typed, else the day's. */
const chosenName = () => cleanName(state.exportName) || downloadName();

/** The file the last download was saved as, said under the button until something changes. */
let lastSaved = null;

/** The file a download is saved as: its name, then what it holds. */
function fileName(name, format, apart, withDocuments) {
  const a = apart ? "_apart" : "";
  if (format === "documenten") return `${name}${a}_documenten.zip`;
  if (withDocuments) return `${name}${a}_${SHORT[format]}_documenten.zip`;
  if (apart) return `${name}_apart_${SHORT[format]}.zip`;
  return name + EXPORTS[format].ext;
}

/** What a download with the documents holds, as folders and files, for the preview beside the
 *  menu: the same names and layout the engine writes (`crates/export/src/documents.rs`,
 *  `bundle.rs`), with a netbeheerder, a net and a levering standing in for the real ones. Each
 *  entry is `[name, children]`, a folder when it has children. */
function contentsTree(name, format, apart, withGeoPackage, organised, many) {
  const T2 = T.downloadTree;
  const files = organised
    ? [[`${T2.owner}/`, [[`${T2.letters}/`], [`${T2.ev}/`], [`${T2.net}/`]]], [`${T2.levering}/`]]
    : [[`LI_${T2.leveringId}.pdf`], ["bronnen/", [[`${T2.code}/`]]]];
  // Several leveringen in one folder of documents: each first in a folder of its own.
  const docs = many && !apart ? [[`${T2.leveringId}/`, files], ["…"]] : files;
  const one = (base) => withGeoPackage
    ? [[`${base}.gpkg`], [format === "arcgis" ? `${base}.lyrx` : `${base}.qgs`], ["LEESMIJ.txt"],
      ["documenten/", [...docs, ["LEESMIJ.txt"]]]].filter(Boolean)
    : [...docs, ["LEESMIJ.txt"]];
  const root = fileName(name, format, apart, withGeoPackage);
  return [[root, apart ? [[`${T2.leveringId}/`, one(T2.leveringId)], ["…"]] : one(name)]];
}

/** The tree as nested lists. */
const treeList = (entries) => h("ul", {}, entries.map(([label, children]) => h("li", {},
  h("span", { class: children || label.endsWith("/") ? "tree-folder" : "tree-file" }, label), children ? treeList(children) : null)));

/** Shows what `make()` returns beside the menu while the pointer is on `el` or it has focus. */
function showsOnHover(el, make) {
  let box = null;
  const show = () => {
    if (box) return;
    const menu = $("#download-menu").getBoundingClientRect();
    const at = el.getBoundingClientRect();
    box = h("div", { class: "download-preview", role: "tooltip" }, h("p", {}, T.downloadTree.title), treeList(make()));
    document.body.append(box);
    box.style.right = `${window.innerWidth - menu.left + 8}px`;
    box.style.top = `${Math.max(8, Math.min(at.top, window.innerHeight - box.offsetHeight - 8))}px`;
  };
  const hide = () => {
    box?.remove();
    box = null;
  };
  el.addEventListener("mouseenter", show);
  el.addEventListener("mouseleave", hide);
  el.addEventListener("focusin", show);
  el.addEventListener("focusout", hide);
  // A new menu replaces the row without a mouseleave.
  hidePreview = hide;
}
let hidePreview = () => {};

/** The dialog that shows how a download with the documents works, in QGIS and in ArcGIS Pro:
 *  a tab per program, `format`'s first, and its steps as slides, a picture and what to do. The
 *  arrow keys go through them too. */
function showDemo(format) {
  const dialog = $("#demo");
  let id = format;
  let n = 0;
  const show = () => {
    const [name, texts] = T.docDemo[id];
    const go = (to) => { n = to; show(); };
    // Drawn anew, the dialog keeps the focus where it was (a button the same), so the arrow keys
    // and Tab go on from there.
    const was = document.activeElement?.closest?.("#demo [data-step], #demo [data-demo]");
    const again = was && (was.dataset.step ? `[data-step="${was.dataset.step}"]` : `[data-demo="${was.dataset.demo}"]`);
    put(dialog,
      h("div", { class: "demo-head" },
        h("h2", { id: "demo-title" }, T.docDemo.title),
        iconButton(T.close, icon.close(), () => dialog.close())),
      h("div", { class: "segmented", role: "tablist" }, DEMOS.map((k) => h("button", {
        class: `segment${k === id ? " on" : ""}`, role: "tab", "aria-selected": k === id ? "true" : "false",
        dataset: { demo: k }, onclick: () => { id = k; go(0); },
      }, T.docDemo[k][0]))),
      h("img", { class: "demo-image", src: slide(id, n), alt: `${name}: ${texts[n]}`, width: 800, height: 560 }),
      h("div", { class: "demo-step" },
        h("button", { class: "tool-button", dataset: { step: "prev" }, disabled: n === 0, onclick: () => go(n - 1) }, T.docDemo.prev),
        h("p", { "aria-live": "polite" }, h("b", {}, T.docDemo.step(n + 1, texts.length)), " ", texts[n]),
        h("button", { class: "tool-button", dataset: { step: "next" }, disabled: n === texts.length - 1, onclick: () => go(n + 1) }, T.docDemo.next)));
    const focus = again && dialog.querySelector(again);
    if (focus && !focus.disabled) focus.focus();
    else if (dialog.open) dialog.focus();
    // The next pictures ready before they are asked for.
    for (let k = 0; k < texts.length; k++) new Image().src = slide(id, k);
  };
  dialog.onkeydown = (e) => {
    const last = T.docDemo[id][1].length - 1;
    if (e.key === "ArrowRight" && n < last) { n++; show(); }
    else if (e.key === "ArrowLeft" && n > 0) { n--; show(); }
  };
  show();
  if (!dialog.open) dialog.showModal();
}

/** The menu reads top to bottom as a user decides: what to download; with several leveringen
 *  open, which go in and whether together or apart; only the choices that apply to what was
 *  chosen; then one button, which names the file it will save. */
export function renderDownloads() {
  hidePreview();
  const ls = state.o.leveringen;
  const ids = ls.filter((l) => !state.exportOff.has(l.id)).map((l) => l.id);
  const apart = state.exportApart && ids.length > 1;
  const format = state.exportFormat;
  const documentsOnly = format === "documenten";
  const withDocuments = WITH_DOCUMENTS.includes(format) && state.docExport.with;
  const change = (f) => () => {
    f();
    lastSaved = null;
    renderDownloads();
  };

  // What to download: one of the formats, or the documents alone. Under the chosen GeoPackage,
  // whether its documents come along: a choice of that download, so it sits with it, and the
  // pointer on it shows the folders it makes.
  const choice = (id) => {
    const on = id === format;
    const [title, text] = T.downloads[id];
    const button = h("button", {
      class: `format-option${on ? " on" : ""}`, role: "radio", "aria-checked": on ? "true" : "false",
      dataset: { format: id }, onclick: change(() => { state.exportFormat = id; }),
    }, h("span", { class: "radio-dot", "aria-hidden": "true" }), h("span", {}, h("b", {}, title), h("small", {}, text)));
    if (!on || !WITH_DOCUMENTS.includes(id)) return button;
    const withDocs = check(state.docExport.with, T.docExportWith[id], (v) => { state.docExport.with = v; }, { doc: "with" });
    showsOnHover(withDocs, () => contentsTree(chosenName(), id, apart, true, state.docExport.organised, ids.length > 1));
    // Beside it, how it works in QGIS and in ArcGIS Pro.
    const info = iconButton(T.docDemo.open, icon.info(), () => showDemo(id));
    info.classList.add("demo-button");
    info.dataset.demo = id;
    return [button, h("div", { class: "format-sub" }, withDocs, info)];
  };

  /** A choice of two side by side, the chosen one's explanation beneath. */
  const pair = (label, options, chosen, pick, key, dim = false) => h("div", { class: `menu-field${dim ? " dim" : ""}` },
    h("p", { class: "menu-heading" }, label),
    h("div", { class: "segmented", role: "radiogroup", "aria-label": label }, options.map(([id, [title]]) => h("button", {
      class: `segment${id === chosen ? " on" : ""}`, role: "radio", "aria-checked": id === chosen ? "true" : "false",
      dataset: { [key]: id }, onclick: change(() => pick(id)),
    }, title))),
    h("p", { class: "menu-hint" }, options.find(([id]) => id === chosen)[1][1]));

  function check(on, [title, text], set, data) {
    return h("label", { class: "menu-check" },
    h("input", { type: "checkbox", checked: on, dataset: data, onchange: (e) => {
      set(e.target.checked);
      lastSaved = null;
      renderDownloads();
    } }),
    h("span", {}, h("b", {}, title), text ? h("small", {}, text) : null));
  }

  // With several leveringen open: a tick for each, and together or apart.
  const which = ls.length > 1 ? [
    h("div", { class: "menu-field" },
      h("p", { class: "menu-heading" }, T.downloadWhich),
      h("div", { class: "export-list" }, ls.map((l) => h("label", { class: "export-row" },
        h("input", { type: "checkbox", checked: !state.exportOff.has(l.id), dataset: { id: l.id }, onchange: (e) => {
          if (e.target.checked) state.exportOff.delete(l.id);
          else state.exportOff.add(l.id);
          lastSaved = null;
          renderDownloads();
        } }),
        h("span", { class: "export-name" }, leveringName(l)),
        h("small", {}, l.melding.adres ?? "")))),
      h("div", { class: "export-tools" },
        toolButton(T.allOn, change(() => state.exportOff.clear())),
        toolButton(T.allOff, change(() => { for (const l of ls) state.exportOff.add(l.id); })))),
    pair(T.downloadModeHeading, Object.entries(T.downloadModes), apart ? "apart" : "together",
      (id) => { state.exportApart = id === "apart"; }, "mode", ids.length < 2),
  ] : null;

  // Only what applies to the chosen download.
  const checks = [
    documentsOnly ? null : check(state.exportDetails, T.downloadDetails, (on) => { state.exportDetails = on; }, { details: "" }),
  ].filter(Boolean);
  const options = [
    checks.length ? h("div", { class: "menu-checks" }, checks) : null,
    documentsOnly || withDocuments ? pair(T.docLayoutHeading, Object.entries(T.docLayouts),
      state.docExport.organised ? "organised" : "levering", (id) => { state.docExport.organised = id === "organised"; }, "layout") : null,
    documentsOnly ? null : pair(T.lookHeading, Object.entries(T.looks), state.look, (id) => { state.look = id; }, "look"),
  ];

  // The name, the day's unless the user types one; the one button; and the file it will save,
  // or the one it just saved. The menu stays open after a download, for the next one.
  const fileOf = () => fileName(chosenName(), format, apart, withDocuments);
  const target = h("small", { class: `download-file${lastSaved ? " saved" : ""}` },
    !ids.length ? T.downloadNone : lastSaved ? T.downloadSaved(lastSaved) : fileOf());
  const go = h("button", { class: "download-go", disabled: !ids.length, onclick: async () => {
    go.disabled = true;
    go.textContent = T.preparing;
    const name = chosenName();
    try {
      lastSaved = await run(format, ids, apart, withDocuments, name);
    } finally {
      renderDownloads();
    }
  } }, T.download);
  // Typing changes no choice, so it only updates the file named under the button: a new menu
  // on every key would take the field's focus away.
  const nameField = h("label", { class: "download-name" }, T.downloadNameLabel,
    h("input", {
      type: "text", value: state.exportName ?? downloadName(), placeholder: downloadName(), spellcheck: "false",
      autocomplete: "off", dataset: { name: "" },
      oninput: (e) => {
        state.exportName = e.target.value;
        lastSaved = null;
        target.classList.remove("saved");
        if (ids.length) target.textContent = fileOf();
      },
      onkeydown: (e) => { if (e.key === "Enter" && !go.disabled) go.click(); },
    }));

  put($("#download-menu"),
    h("div", { class: "menu-field" },
      h("p", { class: "menu-heading" }, T.downloadWhat),
      h("div", { class: "format-options", role: "radiogroup", "aria-label": T.downloadWhat }, CHOICES.map(choice))),
    which,
    options,
    h("div", { class: "menu-foot" }, nameField, go, target));
}

/** Makes the chosen download under `name` and saves it: the file it was saved as, or null. */
async function run(format, ids, apart, withDocuments, name) {
  try {
    if (format === "documenten" || withDocuments) return await downloadWithDocuments(format, ids, apart, name);
    const { parts } = await ask("export", { format, ids, look: state.look, apart, details: state.exportDetails, name });
    const file = fileName(name, format, apart, false);
    save(file, new Blob(parts, { type: apart ? "application/zip" : EXPORTS[format].type }));
    return file;
  } catch (err) {
    showErrors([{ name: T.downloads[format][0], kind: err.kind ?? "io", message: err.message }], T.downloadFailed);
    return null;
  }
}

/** Whether a download with the documents is being written: the engine writes one at a time. */
export let documentsBusy = false;

/** A download with the documents' files: the documents alone (`format` "documenten"), or the
 *  GeoPackage for QGIS or ArcGIS with a folder of them beside it. The engine keeps no levering's
 *  zip, so it writes the download in steps: each zip is read again from the file the user chose,
 *  one at a time, and the download comes back in parts, never whole in the engine. A zip that
 *  cannot be read again (the file moved since it was opened) is said here, and its files are
 *  named in the download's LEESMIJ.txt as not copied. The file it was saved as, or null when
 *  another such download is still being written. */
export async function downloadWithDocuments(format, ids, apart, name) {
  if (documentsBusy) {
    note(T.documentsBusy);
    return null;
  }
  documentsBusy = true;
  try {
    const { parts, ids: order } = await ask("documents-start", {
      contents: format, ids, look: state.look, apart, organised: state.docExport.organised, details: state.exportDetails, name,
    });
    const unread = [];
    for (const id of order) {
      let zip;
      try {
        zip = await state.files.get(id).bytes();
      } catch (e) {
        const l = state.o?.leveringen.find((x) => x.id === id);
        unread.push({ name: l ? leveringName(l) : String(id), kind: "io", message: e.message });
        continue;
      }
      parts.push(...await ask("documents-add", { levering: id, zip }, [zip]));
    }
    parts.push(...await ask("documents-finish"));
    const file = fileName(name, format, apart, format !== "documenten");
    save(file, new Blob(parts, { type: "application/zip" }));
    if (unread.length) showErrors(unread, T.downloadIncomplete);
    return file;
  } finally {
    documentsBusy = false;
  }
}
