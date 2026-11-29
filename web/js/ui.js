// What every part of the page draws with: elements, numbers and dates in Dutch, icons, the
// menus, the note on the map, and the dialog that says what failed.

import { CODELISTS } from "./codelists.js";
import { T } from "./strings.js";
import { state } from "./state.js";

export const $ = (sel) => document.querySelector(sel);

/** An element: `h("a", {href, class}, "text", child)`. Text is always set as text. */
export function h(tag, attrs = {}, ...children) {
  const el = document.createElement(tag);
  for (const [k, v] of Object.entries(attrs)) {
    if (v === undefined || v === null || v === false) continue;
    if (k === "class") el.className = v;
    else if (k.startsWith("on")) el.addEventListener(k.slice(2), v);
    else if (k === "dataset") Object.assign(el.dataset, v);
    else el.setAttribute(k, v === true ? "" : v);
  }
  for (const c of children.flat(Infinity)) {
    if (c === undefined || c === null || c === false) continue;
    el.append(c instanceof Node ? c : document.createTextNode(String(c)));
  }
  return el;
}

/** Replaces an element's children, leaving out what is absent (DOM would write "null"). */
export function put(el, ...children) {
  el.replaceChildren(...children.flat(Infinity).filter((c) => c !== null && c !== undefined && c !== false));
}

export const nf = new Intl.NumberFormat("nl-NL");
export const fmt = (n) => nf.format(n);
export const rdFmt = new Intl.NumberFormat("nl-NL", { minimumFractionDigits: 2, maximumFractionDigits: 2 });
/** A codelist value in words: its Dutch label from the bundled lists (codelists.js), or its code
 *  when the lists do not know it. The exports keep the code; only the page shows the label. */
export function codeLabel(href) {
  const parts = href.split("/");
  return CODELISTS[parts.at(-2)]?.[parts.at(-1)] ?? parts.at(-1);
}
/** Properties whose text is a value of an INSPIRE enumeration rather than a codelist URL. */
const ENUMERATIONS = { verticalPosition: "VerticalPositionValue" };
/** A property's text in words: the label of an enumeration's value, or the text as written. */
export const textLabel = (p) => CODELISTS[ENUMERATIONS[p.name]]?.[p.text] ?? p.text;
/** An address from a levering as a link's target: a web address only. A levering is a file from
 *  outside; anything else it puts there (`javascript:`, `data:`) is shown as text, not followed. */
export const webAddress = (url) => (/^https?:\/\//i.test(url ?? "") ? url : null);

/** A feature's status in words: PMKL's three states for the codes the page knows, any other
 *  code as the levering gives it, and for a feature without one that it gives none. The map
 *  draws both of the last as in use, as PMKL does; the words must not say more than the levering. */
export function statusText(f) {
  if (!f.statusCode) return T.statusNone;
  const known = T.statusCodes[f.statusCode];
  return known ? T.status[known] : f.statusCode;
}
export const unitOf = (uom) => (uom ? uom.slice(uom.lastIndexOf(":") + 1) : "");

export function dateText(s) {
  if (!s) return null;
  const d = new Date(s);
  return isNaN(d) ? s : d.toLocaleString("nl-NL", { dateStyle: "long", timeStyle: s.length > 10 ? "short" : undefined });
}

export function save(name, blob) {
  const url = URL.createObjectURL(blob);
  // The click stays on the link: bubbling to the page, it would close the menu it came from.
  const a = h("a", { href: url, download: name, onclick: (e) => e.stopPropagation() });
  document.body.append(a);
  a.click();
  a.remove();
  setTimeout(() => URL.revokeObjectURL(url), 60_000);
}

export function swatch(color, kind) {
  const s = h("span", { class: `swatch swatch-${kind}`, "aria-hidden": "true" });
  s.style.setProperty("--c", color);
  return s;
}

export const icon = {
  info: () => svg('<circle cx="12" cy="12" r="9" fill="none" stroke="currentColor" stroke-width="2"/><path d="M12 11v6M12 7.5v.01" stroke="currentColor" stroke-width="2.4" stroke-linecap="round"/>'),
  target: () => svg('<circle cx="12" cy="12" r="7" fill="none" stroke="currentColor" stroke-width="2"/><path d="M12 2v4M12 18v4M2 12h4M18 12h4" stroke="currentColor" stroke-width="2" stroke-linecap="round"/>'),
  close: () => svg('<path d="M6 6l12 12M18 6 6 18" stroke="currentColor" stroke-width="2.2" stroke-linecap="round"/>'),
  chevron: () => svg('<path d="m9 6 6 6-6 6" fill="none" stroke="currentColor" stroke-width="2.2" stroke-linecap="round" stroke-linejoin="round"/>'),
};
export function svg(inner) {
  const s = document.createElementNS("http://www.w3.org/2000/svg", "svg");
  s.setAttribute("viewBox", "0 0 24 24");
  s.setAttribute("width", "16");
  s.setAttribute("height", "16");
  s.setAttribute("aria-hidden", "true");
  s.innerHTML = inner;
  return s;
}

/** A row's name, with a second line under it; the title holds both whole, for when they are cut. */
export function rowName(main, sub) {
  return h("span", { class: "row-name", title: sub ? `${main}\n${sub}` : main },
    h("span", {}, main), sub !== null ? h("small", {}, sub) : null);
}

export function iconButton(title, glyph, onclick) {
  return h("button", { class: "icon-button", title, "aria-label": title, onclick: (e) => { e.stopPropagation(); onclick(e); } }, glyph);
}

/** A panel's first line: buttons that switch every row of it at once. */
export const tools = (...buttons) => h("div", { class: "panel-tools" }, buttons);
export const toolButton = (text, onclick, title) => h("button", { class: "tool-button", title, onclick }, text);

export function note(text) {
  const n = $("#map-note");
  n.textContent = text;
  n.hidden = false;
  clearTimeout(note.timer);
  note.timer = setTimeout(() => { n.hidden = true; }, 8000);
}

/** Shows what could not be opened: `[{name, kind, message}]`. */
/** Says what failed: files that could not be opened, or with `title` something else (a
 *  download). */
export function showErrors(failed, title = null) {
  if (!failed.length) return;
  $("#error-title").textContent = title ?? (failed.length === 1 && !state.o ? T.errorTitle : T.errorTitleSome(failed.length));
  put($("#error-list"), failed.map((f) => h("li", {}, f.name ? h("b", {}, f.name, ": ") : null, T.errors[f.kind] ?? T.errors.io)));
  $("#error-detail").textContent = failed.map((f) => `${f.name ?? ""} ${f.kind ?? ""}: ${f.message}`).join("\n");
  $("#error").showModal();
}

export function toggleMenu(button, menu) {
  const open = menu.hidden;
  closeMenus();
  menu.hidden = !open;
  button.setAttribute("aria-expanded", open ? "true" : "false");
}

export const MENUS = [["#download-button", "#download-menu"], ["#layers-button", "#layers-menu"]];

export function closeMenus() {
  // A preview beside a menu goes with it (downloads.js).
  for (const p of document.querySelectorAll(".download-preview")) p.remove();
  for (const [b, m] of MENUS) {
    $(m).hidden = true;
    $(b).setAttribute("aria-expanded", "false");
  }
}
