// The documents of the open leveringen: a viewer with the list on the left, grouped by
// netbeheerder and within one by net and kind, each group folded or open; the chosen document
// shown on the right. Opened for everything, for one levering, one netbeheerder, or one object.
//
// What a document belongs to is the engine's (`crates/layers/src/documents.rs`): only the links
// IMKL defines. For one object the groups say how far each reaches: a drawing the object names, or an EV area's precaution
// document, belongs to it; a drawing on its net belongs to the net, not provably to this one
// cable; a letter of its netbeheerder belongs to no object. Flattening them into "documents of
// this cable" would present a covering letter as a drawing of it.
//
// A PDF is shown in a frame from a blob: URL (the page's policy allows frames from blob: only);
// an image as an image; a web page of the levering is never opened in the page, since it would
// run as this site, only saved.

import { T, themaName } from "./strings.js";

const PDF = /\.pdf$/i;
const IMAGE = /\.(png|jpe?g|gif|webp|bmp)$/i;
const MIME = { pdf: "application/pdf", png: "image/png", jpg: "image/jpeg", jpeg: "image/jpeg", gif: "image/gif", webp: "image/webp", bmp: "image/bmp" };
export const mimeOf = (name) => MIME[name.toLowerCase().split(".").pop()] ?? "application/octet-stream";

/** Every document of the open leveringen, from the overview: each with its levering and the
 *  title the viewer shows, in the order of those titles. */
export function documentsOf(overview) {
  const out = [];
  for (const l of overview.leveringen) {
    const mine = (l.documents ?? []).map((d, n) => {
      const doc = { ...d, key: `${l.id}|${n}`, levering: l.id, klic: l.melding.klicnummer, nets: l.nets ?? {} };
      doc.title = d.description || readableName(doc);
      return doc;
    });
    // Titles that come out the same (KL1297 sends ten profielschetsen told apart only by a UUID)
    // are numbered within their netbeheerder, in the levering's order, so each can be told apart.
    const same = new Map();
    for (const d of mine) {
      const k = `${d.owner ?? ""}|${d.title}`;
      same.set(k, [...(same.get(k) ?? []), d]);
    }
    for (const list of same.values()) if (list.length > 1) list.forEach((d, i) => { d.title += ` (${i + 1})`; });
    mine.sort((a, b) => byTitle.compare(a.title, b.title));
    out.push(...mine);
  }
  return out;
}

const byTitle = new Intl.Collator("nl", { numeric: true, sensitivity: "base" });

/** A document's title: what its record says of it, else a reading of its file's name. */
export const docTitle = (d) => d.title ?? (d.description || d.name);

const UUID = /[_-]?[0-9a-f]{8}[_-][0-9a-f]{4}[_-][0-9a-f]{4}[_-][0-9a-f]{4}[_-][0-9a-f]{12}/gi;

/** A file's name as a reader would say it. Kadaster files a netbeheerder's document as
 *  `nl.imkl-<code>[_<KLIC-nummer>].<the netbeheerder's own name>.<ext>`: the part before the
 *  first dot after the code is the NEN 3610 namespace and the netbeheerder, which the viewer
 *  already shows; the rest is free text, often with the KLIC-nummer or a UUID in it. Only the
 *  title changes: the file keeps its name when saved, and the viewer shows it under the title.
 *  Kadaster's own files of the levering get their names: the overview (`LI_`), the background
 *  map (`GB_`, the `kaartreferentie` of the levering's Achtergrondkaart) and the start page. */
export function readableName(d) {
  const file = d.name.replace(/\.[a-z0-9]{2,4}$/i, "");
  if (d.owner == null) {
    if (/^LI_/i.test(file)) return T.docNames.overzicht;
    if (/^GB_/i.test(file)) return T.docNames.achtergrond;
    if (/^_?Startpagina$/i.test(file)) return T.docNames.startpagina;
  }
  let s = file.replace(/^nl\.imkl-[A-Za-z0-9]+(?:_[0-9A-Za-z]+)?\./, "").replace(UUID, "");
  // The KLIC-nummer, with the leveringsvolgnummer and dot some put after it (`99S00000011.`).
  if (d.klic) s = s.replace(new RegExp(`${d.klic.replace(/[^0-9A-Za-z]/g, "")}(\\d*\\.)?`, "g"), "_");
  s = s.replace(/(?:^|_)KL\d{4}(?=_|$)/g, "_")       // the netbeheerder's own code, again
    .replace(/\.(pdf|png|jpe?g|tiff?)$/i, "")         // a second extension (`.PDF.pdf`)
    .replace(/_+/g, " ");
  // A name whose spaces were URL-encoded and lost their `%` (`anthony20fokkerweg2049`): a "20"
  // against a letter is a space. Only when it happens twice or more, so a real 20 (`20kV`) stays.
  // Before a space it is one too (`297020_20deloitte`: 2970, a dash, Deloitte).
  if ((s.match(/(?<=[a-z])20|20(?=[a-z])/gi) ?? []).length >= 2) s = s.replace(/(?<=[a-z])20|20(?=[a-z\s])/gi, " ");
  s = s
    .replace(/\s+/g, " ")
    .replace(/^[\s.-]+|[\s.-]+$/g, "");
  // Words run together are left so (AlgemeneBrief): splitting them breaks names (ProRail,
  // TenneT). A first word in lower case gets its capital; a code (gb1031281) does not.
  if (!s) return d.name;
  return /^[a-z]+(\s|-|$)/.test(s) ? s[0].toUpperCase() + s.slice(1) : s;
}

/** The documents of one drawn feature, in the three groups of how far they reach: those that
 *  name it (`object`), those on its net (`net`), the rest of its netbeheerder's (`owner`). */
export function groupsForFeature(docs, f, owner) {
  const mine = docs.filter((d) => d.levering === f.levering);
  const seen = new Set();
  const take = (list) => list.filter((d) => !seen.has(d.key) && seen.add(d.key));
  const object = take(mine.filter((d) => d.objects.includes(f.index)));
  const net = f.net?.id ? take(mine.filter((d) => d.net === f.net.id)) : [];
  const own = owner >= 0 ? take(mine.filter((d) => d.owner === owner)) : [];
  return [
    { scope: "object", items: object },
    { scope: "net", items: net },
    { scope: "owner", items: own },
  ].filter((g) => g.items.length);
}

export class DocumentsView {
  /**
   * `dialog` is the page's `<dialog id="docs">`. `env` gives what the page knows: `h` and `put`
   * (its element helpers), `blob(d)` (the file, read again from the user's zip), `save(name,
   * blob)`, `ownerName(i)`, `many()` (whether several leveringen are open) and `leveringName(id)`.
   */
  constructor(dialog, env) {
    this.dialog = dialog;
    this.env = env;
    this.docs = [];
    this.scope = { type: "all" };
    this.current = null;
    this.url = null;
    this.token = 0;
    this.query = "";
    this.levering = "";
    dialog.addEventListener("close", () => this.release());
    // A click beside the viewer, on the dimmed page around it, closes it. The backdrop's clicks
    // reach the dialog itself, so the click must also lie outside the dialog's box; and it must
    // have started there, so that selecting text inside and letting go outside keeps it open.
    let pressedOutside = false;
    const outside = (e) => {
      const r = dialog.getBoundingClientRect();
      return e.target === dialog && (e.clientX < r.left || e.clientX > r.right || e.clientY < r.top || e.clientY > r.bottom);
    };
    dialog.addEventListener("pointerdown", (e) => { pressedOutside = outside(e); });
    dialog.addEventListener("click", (e) => {
      if (pressedOutside && outside(e)) this.close();
      pressedOutside = false;
    });
  }

  setDocuments(docs) {
    this.docs = docs;
    if (this.dialog.open) this.close();
  }

  /** Opens the viewer: `scope` is `{type: "all"}`, `{type: "levering", id}`, `{type: "owner",
   *  owner}` or `{type: "feature", f, owner}`; `at` the key of the document to show first. */
  open(scope = { type: "all" }, at = null) {
    this.scope = scope;
    this.query = "";
    this.levering = scope.type === "levering" ? String(scope.id) : "";
    this.render();
    if (!this.dialog.open) this.dialog.showModal();
    const first = (at && this.docs.find((d) => d.key === at)) ?? this.visible()[0] ?? null;
    this.show(first);
  }

  close() {
    if (this.dialog.open) this.dialog.close();
  }

  release() {
    this.token++;
    if (this.url) URL.revokeObjectURL(this.url);
    this.url = null;
  }

  /** The documents the scope and the filters let through. */
  visible() {
    const s = this.scope, q = this.query.trim().toLowerCase();
    let list = this.docs;
    if (s.type === "feature") list = groupsForFeature(list, s.f, s.owner).flatMap((g) => g.items);
    if (s.type === "owner") list = list.filter((d) => d.owner === s.owner);
    if (this.levering) list = list.filter((d) => String(d.levering) === this.levering);
    if (q) {
      list = list.filter((d) => [d.title, d.name, d.description, d.location, d.subtype, d.eis, d.klic,
        d.owner != null ? this.env.ownerName(d.owner) : "", d.thema ? themaName(d.thema) : ""]
        .some((v) => v && String(v).toLowerCase().includes(q)));
    }
    return list;
  }

  render() {
    const { h, put } = this.env;
    const s = this.scope;
    const list = this.visible();
    const title = s.type === "feature" ? T.docsForFeature(s.title)
      : s.type === "owner" ? T.docsForOwner(this.env.ownerName(s.owner))
        : s.type === "levering" ? T.docsForLevering(this.env.leveringName(s.id)) : T.docsTitle;
    const leveringen = [...new Set(this.docs.map((d) => d.levering))];
    const head = h("div", { class: "docs-head" },
      h("div", { class: "docs-title" },
        h("h2", { id: "docs-title" }, title),
        h("button", { class: "detail-close", "aria-label": T.close, title: T.close, onclick: () => this.close() }, "×")),
      h("p", { class: "fine" }, T.docsCount(list.length)),
      s.type !== "all" ? h("button", { class: "text-button", onclick: () => this.open({ type: "all" }, this.current?.key) }, T.docsAll) : null,
      h("div", { class: "docs-filters" },
        h("input", { type: "search", class: "docs-search", placeholder: T.docsSearch, "aria-label": T.docsSearch, value: this.query,
          oninput: (e) => { this.query = e.target.value; this.renderList(); } }),
        leveringen.length > 1 && s.type !== "feature" ? h("select", { class: "docs-levering", "aria-label": T.docsLevering,
          onchange: (e) => {
            // The title and the count follow the filter: a levering's documents become another
            // levering's, or all of them.
            this.levering = e.target.value;
            if (s.type === "levering") {
              const id = leveringen.find((l) => String(l) === this.levering);
              this.scope = id === undefined ? { type: "all" } : { type: "levering", id };
            }
            this.render();
          } },
        h("option", { value: "" }, T.docsAllLeveringen),
        leveringen.map((id) => h("option", { value: String(id), selected: String(id) === this.levering }, this.env.leveringName(id)))) : null),
      h("div", { class: "docs-tools" },
        h("button", { class: "tool-button", onclick: () => this.fold(true) }, T.docsOpenAll),
        h("button", { class: "tool-button", onclick: () => this.fold(false) }, T.docsCloseAll)));
    this.listEl = h("div", { class: "docs-list" });
    this.viewEl ??= h("section", { class: "docs-view", "aria-live": "polite" });
    put(this.dialog, h("div", { class: "docs-side" }, head, this.listEl), this.viewEl);
    this.renderList();
  }

  /** Opens or folds every group of the list. */
  fold(open) {
    for (const d of this.listEl.querySelectorAll("details")) d.open = open;
  }

  renderList() {
    const { h, put } = this.env;
    const list = this.visible();
    this.dialog.querySelector(".docs-head .fine").textContent = T.docsCount(list.length);
    const searching = Boolean(this.query.trim());
    const item = (d) => h("li", {},
      h("button", { class: `doc-item${this.current?.key === d.key ? " on" : ""}`, dataset: { key: d.key }, onclick: () => this.show(d) },
        h("span", { class: "doc-icon", "aria-hidden": "true" }, PDF.test(d.name) ? "PDF" : IMAGE.test(d.name) ? "IMG" : "…"),
        h("span", { class: "doc-text" },
          h("span", { class: "doc-name" }, docTitle(d)),
          h("small", {}, [this.kindText(d), this.env.many() ? d.klic : null, d.entry ? null : T.docsMissingShort].filter(Boolean).join(" · ")))));
    const group = (title, items, { open, note = null, cls = "" } = {}) => h("details", { class: `docs-group ${cls}`, open: open || searching },
      h("summary", {}, h("span", {}, title), h("span", { class: "count" }, items.length)),
      note ? h("p", { class: "help" }, note) : null,
      h("ul", { class: "docs-items" }, items.map(item)));
    if (!list.length) {
      put(this.listEl, h("p", { class: "help" }, this.docs.length ? T.docsNoneFound : T.docsNone));
      return;
    }
    if (this.scope.type === "feature") {
      // How far each group reaches, as for the object's panel.
      put(this.listEl, groupsForFeature(this.docs, this.scope.f, this.scope.owner).map((g) => {
        const items = g.items.filter((d) => list.includes(d));
        return items.length ? group(T.docScopes[g.scope], items, { open: true }) : null;
      }));
      return;
    }
    // By netbeheerder (the levering's own files first), then within one by kind and by net.
    const byOwner = new Map();
    for (const d of list) {
      const k = d.owner ?? -1;
      if (!byOwner.has(k)) byOwner.set(k, []);
      byOwner.get(k).push(d);
    }
    const owners = [...byOwner.keys()].sort((a, b) => (a < 0 ? -1 : b < 0 ? 1
      : this.env.ownerName(a).localeCompare(this.env.ownerName(b), "nl")));
    const one = owners.length === 1;
    put(this.listEl, owners.map((o) => {
      const items = byOwner.get(o);
      if (o < 0) return group(T.docsLeveringGroup, items, { open: one || list.length <= 12, cls: "docs-owner" });
      const ev = items.filter((d) => d.kind === "eisVoorzorgsmaatregel");
      const letters = items.filter((d) => d.kind === "bijlage" || d.kind === "levering");
      const byNet = new Map();
      for (const d of items.filter((x) => x.kind === "extraDetailinfo")) {
        const k = d.net ?? "";
        if (!byNet.has(k)) byNet.set(k, []);
        byNet.get(k).push(d);
      }
      const nets = [...byNet].map(([net, docs]) => ({ net, docs, title: net ? `${T.docsNet}: ${this.netName(docs[0], net)}` : T.docsNoNet }))
        .sort((a, b) => a.title.localeCompare(b.title, "nl"));
      const few = items.length <= 8;
      return h("details", { class: "docs-group docs-owner", open: one || searching },
        h("summary", {}, h("span", {}, this.env.ownerName(o)), h("span", { class: "count" }, items.length)),
        ev.length ? group(T.docsEv, ev, { open: true, cls: "docs-sub" }) : null,
        letters.length ? group(T.docsLetters, letters, { open: few, cls: "docs-sub" }) : null,
        nets.map((n) => group(n.title, n.docs, { open: few, cls: "docs-sub" })));
    }));
  }

  /** A net's name: its thema, and its own name when it gives one. */
  netName(d, net) {
    const n = d.nets[net] ?? {};
    return `${themaName(n.thema ?? d.thema)}${n.name ? ` · ${n.name}` : ""}`;
  }

  kindText(d) {
    if (d.kind === "eisVoorzorgsmaatregel") return [T.docKinds.eisVoorzorgsmaatregel, d.thema ? themaName(d.thema) : null, d.eis].filter(Boolean).join(" ");
    if (d.kind === "extraDetailinfo") return T.extraInfoTypes[d.subtype] ?? (d.subtype ? `${T.docKinds.extraDetailinfo} (${d.subtype})` : T.docKinds.extraDetailinfo);
    if (d.kind === "bijlage") return T.bijlageTypes[d.subtype] ?? (d.subtype ? `${T.docKinds.bijlage} (${d.subtype})` : T.docKinds.bijlage);
    return T.docKinds.levering;
  }

  /** Shows one document on the right. */
  async show(d) {
    const { h, put } = this.env;
    this.current = d;
    for (const b of this.listEl?.querySelectorAll(".doc-item") ?? []) b.classList.toggle("on", b.dataset.key === d?.key);
    this.release();
    const token = this.token;
    if (!d) {
      put(this.viewEl, h("p", { class: "docs-empty" }, T.docsPick));
      return;
    }
    const facts = [
      [T.netbeheerder, d.owner != null ? this.env.ownerName(d.owner) : null],
      [T.docsKind, this.kindText(d)],
      [T.thema, d.thema ? themaName(d.thema) : null],
      [T.docsNet, d.net ? this.netName(d, d.net) : null],
      [T.levering, this.env.many() ? d.klic : null],
      [T.docsFile, d.location],
    ].filter(([, v]) => v);
    const body = h("div", { class: "docs-preview" }, h("p", { class: "docs-empty" }, T.preparing));
    const actions = h("div", { class: "docs-actions" });
    put(this.viewEl,
      h("div", { class: "docs-view-head" },
        h("h3", {}, docTitle(d)),
        docTitle(d) !== d.name ? h("p", { class: "fine" }, d.name) : null,
        h("dl", { class: "docs-facts" }, facts.map(([k, v]) => [h("dt", {}, k), h("dd", {}, v)])),
        actions),
      body);
    if (!d.entry) {
      put(body, h("p", { class: "docs-empty warn" }, T.docsMissing));
      return;
    }
    let blob;
    try {
      blob = await this.env.blob(d);
    } catch (e) {
      if (token === this.token) put(body, h("p", { class: "docs-empty warn" }, `${T.docsUnreadable} ${e.message ?? ""}`));
      return;
    }
    if (token !== this.token) return;
    const url = (this.url = URL.createObjectURL(blob));
    const inline = PDF.test(d.name) || IMAGE.test(d.name);
    put(actions,
      inline ? h("button", { class: "small secondary", onclick: () => window.open(url, "_blank", "noopener") }, T.docsNewTab) : null,
      h("button", { class: "small secondary docs-save", onclick: () => this.env.save(d.name, blob) }, T.save));
    if (PDF.test(d.name)) {
      put(body, h("iframe", { class: "docs-frame", src: url, title: docTitle(d) }));
    } else if (IMAGE.test(d.name)) {
      put(body, h("div", { class: "docs-image" }, h("img", { src: url, alt: docTitle(d) })));
    } else {
      put(body, h("p", { class: "docs-empty" }, /\.html?$/i.test(d.name) ? T.docsHtml : T.docsNoPreview));
    }
  }
}
