// The page: leveringen opened from the user's own disk, read by the engine in a worker, drawn on
// one map and explained in panels. Nothing leaves the browser; the only requests the page makes
// are for its own files, and for PDOK's tiles once a levering is open.

import { dragRow, dragScope, refreshScope } from "./drag.js";
import { MapView, STARTS_OFF, formatLength, layerColor } from "./map.js";
import { MIN_LEVEL, themaColor } from "./pmkl.js";
import { T, className, themaName } from "./strings.js";
import { DocumentsView, docTitle, documentsOf, groupsForFeature, mimeOf } from "./documents.js";
import { ask } from "./engine.js";
import { $, closeMenus, codeLabel, dateText, fmt, h, icon, iconButton, MENUS, note, put, rdFmt, rowName, save, showErrors, statusText, swatch, toggleMenu, textLabel, toolButton, tools, unitOf, webAddress } from "./ui.js";
import { contactsOf, isLayerOn, layerKey, leveringName, ownerKey, state, visibleLeveringen } from "./state.js";
import { renderDownloads } from "./downloads.js";

// ── the map ──────────────────────────────────────────────────────────────────

const map = new MapView($("#map"), {
  onClick: ({ candidates, sx, sy, shift }) => clickAt(candidates, sx, sy, shift),
  onBox: ({ indices, shift }) => {
    closeChooser();
    setSelection(shift ? [...new Set([...state.selection, ...indices])] : indices);
  },
  onDoubleClick: () => select(-1),
  onHover: (hover) => hoverFromMap(hover),
  onPointer: (x, y) => {
    $("#coords").textContent = `${T.rd}  x ${rdFmt.format(x)}   y ${rdFmt.format(y)}`;
  },
  onView: (v) => {
    updateScale(v.res);
    if (state.o) refreshZoomHints();
    // The chooser belongs to a spot on the map: it goes when the map moves.
    const at = chooser?.view;
    if (at && (at.cx !== v.cx || at.cy !== v.cy || at.res !== v.res)) closeChooser();
  },
  onBasemapError: () => note(T.mapFailed),
});
map.shownSource = (id) => !state.sourceOff.has(id);

function updateScale(res) {
  const target = res * 110;
  const p = 10 ** Math.floor(Math.log10(target));
  const step = [1, 2, 5, 10].map((k) => k * p).filter((x) => x <= target).pop() ?? p;
  $("#scalebar-bar").style.setProperty("width", `${step / res}px`);
  $("#scalebar-text").textContent = step >= 1000 ? `${fmt(step / 1000)} km` : step >= 1 ? `${fmt(step)} m` : `${fmt(step * 100)} cm`;
}


// ── opening leveringen ───────────────────────────────────────────────────────

function showLoading(text) {
  $("#loading-text").textContent = text;
  $("#loading").hidden = false;
}
function hideLoading() {
  $("#loading").hidden = true;
}


/** Opens these files ({name, bytes() → ArrayBuffer}) as leveringen, one after another, then
 *  builds the map once. A file that cannot be opened is reported and the rest still open. */
async function openAll(files) {
  if (!files.length) return;
  const failed = [];
  const added = [];
  const first = !state.o;
  // How long each step took, for tools/web-check.mjs.
  const timings = (window.__timings = { files: files.length, read: 0, add: 0 });
  try {
    for (let i = 0; i < files.length; i++) {
      const f = files[i];
      showLoading(files.length === 1 ? T.openingNamed(f.name) : T.openingCount(i + 1, files.length, f.name));
      if (!/\.zip$/i.test(f.name)) {
        failed.push({ name: f.name, kind: "zip", message: T.notAZip });
        continue;
      }
      try {
        let t = performance.now();
        const bytes = await f.bytes();
        timings.read += performance.now() - t;
        t = performance.now();
        const id = await ask("add", { bytes }, [bytes]);
        timings.add += performance.now() - t;
        state.names.set(id, f.name);
        state.files.set(id, f);
        added.push(id);
      } catch (e) {
        failed.push({ name: f.name, kind: e.kind, message: e.message });
      }
    }
    if (added.length) {
      showLoading(T.opening);
      let t = performance.now();
      const result = await ask("combine");
      timings.combine = performance.now() - t;
      t = performance.now();
      show(result, first);
      timings.show = performance.now() - t;
      ask("memory").then((bytes) => { timings.engineMb = Math.round(bytes / 1e6); });
      // Leveringen added to those on the map are brought into view.
      if (!first) {
        const box = result.overview.leveringen.filter((l) => added.includes(l.id))
          .map((l) => l.focus ?? l.bounds).filter(Boolean)
          .reduce((a, b) => (a ? [Math.min(a[0], b[0]), Math.min(a[1], b[1]), Math.max(a[2], b[2]), Math.max(a[3], b[3])] : b), null);
        map.fit(box);
      }
    }
  } catch (e) {
    failed.push({ name: null, kind: e.kind, message: e.message });
  } finally {
    hideLoading();
  }
  showErrors(failed);
}

const fromFile = (file) => ({ name: file.name, bytes: () => file.arrayBuffer() });

async function closeLevering(id) {
  if (state.shownLevering === id) state.shownLevering = null;
  state.sourceOff.delete(id);
  state.exportOff.delete(id);
  state.leveringMaps.delete(id);
  state.files.delete(id);
  map.setLeveringMap(id, null);
  show(await ask("close", { ids: [id] }), false);
}

/** The map opens on PDOK's topografie, muted to a faint ground (the slider's start in index.html),
 *  once: the first levering asks for it, and a later choice of the user's is kept. The welcome
 *  page asks no one. */
let startBasemap = "brt";

/** Takes what the worker made of the open leveringen. */
function show(result, first) {
  const o = result.overview;
  forgetFeatures();
  pinned = -1;   // the features are numbered anew
  if (!o.leveringen.length) {
    state.o = null;
    map.clear();
    document.body.classList.remove("has-levering", "has-detail");
    $("#viewer").hidden = true;
    $("#welcome").hidden = false;
    document.title = "OpenKLIC";
    return;
  }
  state.o = o;
  state.docs = documentsOf(o);
  docs.setDocuments(state.docs);
  state.selection = [];
  state.current = -1;
  document.body.classList.add("has-levering");
  $("#welcome").hidden = true;
  $("#viewer").hidden = false;
  map.setData(result, isLayerOn);
  // What the user turned off stays off.
  o.netbeheerders.forEach((n, i) => { if (state.ownerOff.has(ownerKey(n))) map.data.hiddenOwners.add(i); });
  o.leveringen.forEach((l, k) => { if (state.sourceOff.has(l.id)) map.data.hiddenSources.add(k); });
  if (first && matchMedia("(max-width: 760px)").matches) {
    // On a phone the map comes first; the panel opens with its button.
    document.body.classList.add("sidebar-closed");
  }
  map.resize();
  if (first) {
    // `#rd=x,y,level` in the address opens at that spot (RD metres, a PMKL level); else the
    // requests' polygons, else everything.
    const at = /rd=(-?[\d.]+),(-?[\d.]+)(?:,([\d.]+))?/.exec(location.hash);
    if (at) {
      map.view.cx = Number(at[1]);
      map.view.cy = Number(at[2]);
      map.view.res = 3440.64 / 2 ** Number(at[3] ?? 15);
      map.redraw();
    } else {
      map.fit(o.focus ?? o.bounds);
    }
  }
  if (!o.leveringen.some((l) => l.id === state.shownLevering)) state.shownLevering = null;
  renderTitle();
  renderLayers();
  renderNetbeheerders();
  renderLeveringen();
  if (first && startBasemap) {
    setBasemap(startBasemap);
    startBasemap = null;
  }
  renderBasemaps();
  renderDownloads();
  renderWarnings();
  if (first) showTab("lagen");
  select(-1);
}

function renderTitle() {
  const ls = state.o.leveringen;
  if (ls.length === 1) {
    const m = ls[0].melding;
    $("#levering-name").textContent = m.klicnummer ? T.leveringTitle(m.klicnummer) : state.names.get(ls[0].id);
    $("#levering-sub").textContent = m.adres ?? "";
  } else {
    $("#levering-name").textContent = T.leveringenTitle(ls.length);
    const on = visibleLeveringen().length;
    $("#levering-sub").textContent = on === ls.length ? "" : T.leveringenOn(on, ls.length);
  }
  document.title = `${$("#levering-name").textContent} · OpenKLIC`;
}

// ── the tabs ─────────────────────────────────────────────────────────────────

const TABS = ["lagen", "netbeheerders", "leveringen"];

function showTab(id) {
  for (const b of document.querySelectorAll(".tabs [role=tab]")) {
    const on = b.dataset.tab === id;
    b.setAttribute("aria-selected", on ? "true" : "false");
    b.tabIndex = on ? 0 : -1;
  }
  // Each panel scrolls by itself, so a tab is where the user left it.
  for (const p of document.querySelectorAll(".panels [role=tabpanel]")) p.hidden = p.id !== `panel-${id}`;
}


/** Right-click on the only row that is on turns every row back on: the gesture undoes itself. */
function only(keys, all, isOn, setOn) {
  const lone = keys.length === 1 && isOn(keys[0]) && all.filter(isOn).length === 1;
  for (const k of all) setOn(k, lone || keys.includes(k));
}

// layers

/** A group per kind of object, in the order a reader of the map thinks of them: the network
 *  first, then what explains it, then the areas. */
const KIND_ORDER = [
  "kabel", "mantelbuis", "koker", "container", "leidingelement", "extrageometrie",
  "eisvoorzorgsmaatregel", "annotatie", "maatvoering", "diepte", "extradetailinfo",
  "eigentopografie", "aanvraag", "overig",
];
const NETWORK = ["kabel", "mantelbuis", "koker", "container", "leidingelement", "extrageometrie", "eisvoorzorgsmaatregel", "overig"];

function renderLayers() {
  const layers = state.o.layers.map((l, i) => ({ ...l, index: i, key: layerKey(l) }));
  const byKey = new Map(layers.map((l) => [l.key, l]));
  const panel = $("#panel-lagen");
  // A kind this page does not know yet still gets its group, after the others.
  const kinds = [...KIND_ORDER, ...new Set(layers.map((l) => l.kind).filter((k) => !KIND_ORDER.includes(k)))];
  const groups = [];
  for (const kind of kinds) {
    const mine = layers.filter((l) => l.kind === kind).sort((a, b) => b.count - a.count);
    if (!mine.length) continue;
    const network = NETWORK.includes(kind);
    const classes = new Set(mine.map((l) => l.class)).size;
    const list = h("ul", { class: "drag-list" }, mine.map((l) => {
      // Network rows are named by thema, with the class under it; the rest by class, or by the
      // thema of their net when they have one (annotations do).
      const byThema = network || Boolean(l.thema);
      return dragRow({
        key: l.key, on: isLayerOn(l),
        label: h("span", { class: "row-label" },
          swatch(layerColor(l), kind),
          rowName(byThema ? themaName(l.thema) : className(l.class),
            byThema && (network || classes > 1) ? className(l.class) : null),
          h("span", { class: "count" }, fmt(l.count))),
      });
    }));
    const name = T.kinds[kind] ?? kind;
    const box = h("button", {
      class: "group-box", role: "checkbox", title: T.groupToggle, "aria-label": `${name}: ${T.groupToggle}`,
      onclick: (e) => {
        // A click on the box switches the group; it does not fold it.
        e.preventDefault();
        const anyOn = mine.some(isLayerOn);
        for (const l of mine) setLayer(l, !anyOn);
        refresh();
      },
    });
    const group = h("details", { class: "layer-group", open: !state.groupsClosed.has(kind), dataset: { kind } },
      h("summary", {}, box, h("span", { class: "group-name" }, name),
        h("span", { class: "zoom-hint", title: T.zoomInTitle, dataset: { minLevel: MIN_LEVEL[kind] ?? 0 } }, T.zoomIn),
        h("span", { class: "count" }, fmt(mine.reduce((s, l) => s + l.count, 0)))),
      list);
    // Right-click on a group's heading keeps only that group on, as on a row; on the only group
    // that is on it turns every layer back on.
    group.querySelector("summary").addEventListener("contextmenu", (e) => {
      e.preventDefault();
      const lone = mine.every(isLayerOn) && layers.filter(isLayerOn).length === mine.length;
      for (const l of layers) setLayer(l, lone || l.kind === kind);
      refresh();
    });
    group.addEventListener("toggle", () => {
      if (group.open) state.groupsClosed.delete(kind);
      else state.groupsClosed.add(kind);
    });
    groups.push(group);
  }
  const startsOff = STARTS_OFF.filter((k) => layers.some((l) => l.kind === k)).map((k) => (T.kinds[k] ?? k).toLowerCase());
  put(panel,
    tools(
      toolButton(T.allOn, () => setLayers(() => true)),
      toolButton(T.allOff, () => setLayers(() => false)),
      toolButton(T.standard, () => setLayers((l) => !STARTS_OFF.includes(l.kind)), startsOff.length ? T.standardTitle(startsOff) : null)),
    h("p", { class: "help" }, T.dragHelp),
    groups);
  dragScope(panel, {
    onSet: (key, on) => {
      setLayer(byKey.get(key), on);
      refreshGroups();
    },
    onOnly: (keys) => {
      only(keys, layers.map((l) => l.key), (k) => isLayerOn(byKey.get(k)), (k, on) => setLayer(byKey.get(k), on));
      refresh();
    },
  });
  refreshGroups();

  function setLayers(on) {
    for (const l of layers) setLayer(l, on(l));
    refresh();
  }
  function refresh() {
    refreshScope(panel, (k) => isLayerOn(byKey.get(k)));
    refreshGroups();
  }
  /** Each group's box: on when all its layers are, mixed when some are. */
  function refreshGroups() {
    for (const g of panel.querySelectorAll(".layer-group")) {
      const mine = layers.filter((l) => l.kind === g.dataset.kind);
      const on = mine.filter(isLayerOn).length;
      g.querySelector(".group-box").setAttribute("aria-checked", !on ? "false" : on === mine.length ? "true" : "mixed");
      g.classList.toggle("all-off", !on);
    }
    refreshZoomHints();
  }
}

function setLayer(l, on) {
  state.layerOn.set(layerKey(l), on);
  map.setLayerVisible(l.index, on);
}

/** A group's "zoom in" shows while the map is too far out to draw it, unless the group is off. */
function refreshZoomHints() {
  const level = map.level;
  for (const el of document.querySelectorAll(".zoom-hint")) {
    el.hidden = level >= Number(el.dataset.minLevel) || el.closest(".layer-group")?.classList.contains("all-off");
  }
}

// netbeheerders

function telLink(number) {
  return number ? h("a", { href: `tel:${number.replace(/[^\d+]/g, "")}` }, number) : null;
}

function contactBlock(c) {
  return h("div", { class: "contact" },
    c.themas.length ? h("div", { class: "chips" }, c.themas.map((t) => h("span", { class: "chip" }, swatch(themaColor(t), "dot"), themaName(t)))) : null,
    h("dl", {},
      c.naam || c.telefoon || c.email ? [h("dt", {}, T.contactNet),
        h("dd", {}, [c.naam, " ", telLink(c.telefoon), c.email ? [" ", h("a", { href: `mailto:${c.email}` }, c.email)] : null])] : null,
      c.storing ? [h("dt", {}, T.contactStoring), h("dd", {}, telLink(c.storing))] : null));
}


function renderNetbeheerders() {
  const all = state.o.netbeheerders.map((n, i) => ({ ...n, i, key: ownerKey(n) }));
  all.sort((a, b) => (a.naam ?? "").localeCompare(b.naam ?? "", "nl"));
  const involved = all.filter((n) => n.betrokken);
  const out = all.filter((n) => !n.betrokken);
  const body = $("#panel-netbeheerders");
  const many = state.o.leveringen.length > 1;
  const list = h("ul", { class: "drag-list" });
  for (const n of involved) {
    const more = h("div", { class: "nb-more", hidden: true },
      many ? h("p", { class: "fine" }, T.inLeveringen(n.leveringen)) : null,
      n.nietGeleverd.length ? h("p", { class: "warn" }, T.nogNietGeleverd) : null,
      n.eisVoorzorgsmaatregel.length ? h("p", { class: "warn" }, T.eisVoorzorg) : null,
      contactsOf(n).map(contactBlock),
      ownDocs(n.i),
      n.website ? h("p", {}, webAddress(n.website)
        ? h("a", { href: n.website, target: "_blank", rel: "noopener noreferrer" }, T.website)
        : `${T.website}: ${n.website}`) : null);
    // What a reader must know before trusting the map is on the row itself, not behind it.
    const label = h("span", { class: "row-label" },
      rowName(n.naam ?? n.code ?? "?", n.code ?? ""),
      n.nietGeleverd.length ? h("span", { class: "badge badge-warn", title: T.nogNietGeleverd }, T.nietGeleverdBadge) : null,
      n.eisVoorzorgsmaatregel.length ? h("span", { class: "badge badge-warn", title: T.eisVoorzorg }, "EV") : null);
    const expand = iconButton(T.showDetails, icon.chevron(), () => {
      more.hidden = !more.hidden;
      expand.classList.toggle("open", !more.hidden);
    });
    const row = dragRow({ key: n.key, on: !state.ownerOff.has(n.key), label, extra: expand });
    list.append(row, h("li", { class: "nb-more-row" }, more));
  }
  put(body,
    involved.length ? tools(toolButton(T.allOn, () => setOwners(() => true)), toolButton(T.allOff, () => setOwners(() => false))) : null,
    h("p", { class: "panel-intro" }, T.netbeheerdersIntro(involved.length)),
    involved.length ? h("p", { class: "help" }, T.dragHelp) : null,
    list,
    out.length ? h("details", { class: "nb-out" }, h("summary", { title: T.notInvolvedTitle(many) }, T.notInvolved(out.length)),
      h("ul", { class: "plain" }, out.map((n) => h("li", {}, n.naam ?? n.code ?? "?", n.code ? h("small", {}, ` ${n.code}`) : null)))) : null);
  const byKey = new Map(involved.map((n) => [n.key, n]));
  dragScope(body, {
    onSet: (key, on) => setOwner(byKey.get(key), on),
    onOnly: (keys) => {
      only(keys, involved.map((n) => n.key), (k) => !state.ownerOff.has(k), (k, on) => setOwner(byKey.get(k), on));
      refreshScope(body, (k) => !state.ownerOff.has(k));
    },
  });

  function setOwners(on) {
    for (const n of involved) setOwner(n, on(n));
    refreshScope(body, (k) => !state.ownerOff.has(k));
  }
}

/** A netbeheerder's documents, as a button to the viewer: none when it delivered none. */
function ownDocs(owner) {
  const n = state.docs.filter((d) => d.owner === owner).length;
  return n ? h("p", {}, h("button", { class: "small secondary docs-open", onclick: () => docs.open({ type: "owner", owner }) }, T.docsOfOwner(n))) : null;
}

function setOwner(n, on) {
  if (on) state.ownerOff.delete(n.key);
  else state.ownerOff.add(n.key);
  map.setOwnerVisible(n.i, on);
}

// leveringen: the list, and below it the details of one (its melding, files and reading report)

function renderLeveringen() {
  const ls = state.o.leveringen;
  const panel = $("#panel-leveringen");
  const list = h("ul", { class: "drag-list" });
  for (const l of ls) {
    const m = l.melding;
    const label = h("span", { class: "row-label" },
      rowName(m.klicnummer ? `${m.klicnummer}${m.leveringsvolgnummer && m.leveringsvolgnummer !== "1" ? ` (${m.leveringsvolgnummer})` : ""}` : state.names.get(l.id),
        m.adres ?? dateText(m.datumLevering) ?? ""),
      h("span", { class: "count" }, fmt(l.drawn)));
    // In the map warnings' colours when the check found something in it.
    const info = iconButton(found(l) ? T.leveringInfoFindings : T.leveringInfo, icon.info(), () => showLevering(l.id));
    if (found(l)) info.classList.add("has-findings");
    list.append(dragRow({
      key: String(l.id), on: !state.sourceOff.has(l.id), label,
      extra: [
        info,
        iconButton(T.zoomToLevering, icon.target(), () => map.fit(l.focus ?? l.bounds)),
        iconButton(T.closeLevering, icon.close(), () => closeLevering(l.id)),
      ],
    }));
  }
  // A long list scrolls by itself, so that the details below it stay in reach.
  list.classList.toggle("long", ls.length > 7);
  put(panel,
    ls.length > 1 ? tools(toolButton(T.allOn, () => setAllSources(true)), toolButton(T.allOff, () => setAllSources(false))) : null,
    ls.length > 1 ? h("p", { class: "help" }, T.dragHelp) : null,
    list,
    h("div", { id: "levering-detail", class: "levering-detail" }));
  dragScope(panel, {
    onSet: (key, on) => setSource(Number(key), on),
    onOnly: (keys) => {
      only(keys.map(Number), ls.map((l) => l.id), (id) => !state.sourceOff.has(id), setSource);
      refreshScope(panel, (key) => !state.sourceOff.has(Number(key)));
    },
  });
  renderLevering();
}

function setSource(id, on) {
  if (on) state.sourceOff.delete(id);
  else state.sourceOff.add(id);
  const k = state.o.leveringen.findIndex((l) => l.id === id);
  if (k >= 0) map.setSourceVisible(k, on);
  renderTitle();
  renderDownloads();
}

function setAllSources(on) {
  for (const l of state.o.leveringen) setSource(l.id, on);
  refreshScope($("#panel-leveringen"), () => on);
}

/** Shows a levering's details in the Leveringen tab: from its ⓘ, or from a feature's KLIC chip. */
function showLevering(id) {
  state.shownLevering = id;
  showTab("leveringen");
  if (matchMedia("(max-width: 760px)").matches) {
    // On a phone the panel lies over the map, and the feature's sheet over the panel.
    document.body.classList.remove("sidebar-closed");
    select(-1);
  }
  renderLevering();
  $("#levering-detail").scrollIntoView({ block: "start", behavior: "smooth" });
}

/** A file of a levering's zip, read again from the file the user chose. */
async function entryBlob(id, name) {
  const zip = await state.files.get(id).bytes();
  const bytes = await ask("entry", { zip, name }, [zip]);
  return new Blob([bytes], { type: mimeOf(name) });
}

// ── documents ────────────────────────────────────────────────────────────────

const ownerName = (i) => {
  const n = state.o?.netbeheerders[i];
  return n ? n.naam ?? n.code ?? "?" : "?";
};

const docs = new DocumentsView($("#docs"), {
  h, put, save,
  blob: (d) => entryBlob(d.levering, d.entry),
  ownerName,
  many: () => (state.o?.leveringen.length ?? 0) > 1,
  leveringName: (id) => {
    const l = state.o?.leveringen.find((x) => x.id === id);
    return l ? leveringName(l) : String(id);
  },
});

/** A short list of documents, each opening the viewer at itself in `scope`; at most `max`. */
function docList(items, scope, max = 4) {
  return h("ul", { class: "doc-short" },
    items.slice(0, max).map((d) => h("li", {},
      h("button", { class: "text-button doc-link", title: d.location, onclick: () => docs.open(scope, d.key) },
        docTitle(d)),
      d.entry ? null : h("small", { class: "warn" }, ` ${T.docsMissingShort}`))),
    items.length > max ? h("li", { class: "fine" }, T.docsMoreInGroup(items.length - max)) : null);
}

/** The documents section of an object's panel: the three groups of how far they reach. */
function featureDocuments(f) {
  const owner = map.data.owner[f.index];
  const scope = { type: "feature", f, owner: owner === 0xffffffff ? -1 : owner, title: className(f.class).toLowerCase() };
  const groups = groupsForFeature(state.docs, f, scope.owner);
  const total = groups.reduce((s, g) => s + g.items.length, 0);
  return h("section", { class: "detail-docs" }, h("h3", {}, T.docsSection),
    total ? groups.map((g) => [h("h4", {}, `${T.docScopes[g.scope]} (${g.items.length})`),
      docList(g.items, scope)]) : h("p", { class: "fine" }, T.docsNoneForFeature),
    total ? h("button", { class: "small secondary docs-open", onclick: () => docs.open(scope) }, T.docsMore(total)) : null);
}

function countTable(obj) {
  const entries = Object.entries(obj).sort((a, b) => b[1] - a[1]);
  return h("table", { class: "counts" }, h("tbody", {},
    entries.map(([k, v]) => h("tr", {}, h("td", {}, k), h("td", { class: "num" }, fmt(v))))));
}

/** The details below the list: of the only levering, or of the one chosen with its ⓘ. */
function renderLevering() {
  const box = $("#levering-detail");
  const ls = state.o.leveringen;
  const l = ls.length === 1 ? ls[0] : ls.find((x) => x.id === state.shownLevering);
  for (const row of $("#panel-leveringen").querySelectorAll(".drag-row")) {
    const on = ls.length > 1 && Number(row.dataset.dragKey) === l?.id;
    row.classList.toggle("chosen", on);
    row.querySelector(".icon-button").setAttribute("aria-pressed", on ? "true" : "false");
  }
  if (!l) {
    put(box, h("p", { class: "help pick" }, T.leveringPick));
    return;
  }
  const id = l.id;
  const m = l.melding, F = T.meldingFields;
  const facts = [
    ["aanvraagSoort", T.aanvraagSoorten[m.aanvraagSoort] ?? m.aanvraagSoort],
    ["soortWerkzaamheden", m.soortWerkzaamheden?.join(", ")],
    ["omschrijvingWerkzaamheden", m.omschrijvingWerkzaamheden],
    ["adres", m.adres],
    ["aanvrager", m.aanvrager],
    ["referentie", m.referentie],
    ["ordernummer", m.ordernummer && `${m.ordernummer}${m.positienummer ? " / " + Number(m.positienummer) : ""}`],
    ["aanvraagDatum", dateText(m.aanvraagDatum)],
    ["datumLevering", dateText(m.datumLevering)],
    ["compleet", m.compleet == null ? null : m.compleet ? T.yes : T.no],
  ];
  const mine = state.docs.filter((d) => d.levering === id);
  const missing = mine.filter((d) => !d.entry).length;
  const r = l.report;
  const notKept = { ...r.attributesNotKept, ...r.elementsNotKept, ...r.textNotKept, ...r.rootElementsNotRead };
  // An object the report names: a link to it on the map when the map draws it.
  const object = (cls, oid) => {
    const name = [h("b", {}, className(cls)), " ", h("code", {}, oid ?? "")];
    const at = oid == null ? undefined : l.located?.[oid];
    return at == null ? name
      : h("button", { class: "link object-link", title: T.reportShowOnMap, onclick: () => showOnMap(at),
        onmouseenter: () => spotlight(at), onmouseleave: () => spotlight(-1) }, name);
  };
  const finding = (title, text, list, cls) => h("section", { class: cls }, h("h4", {}, title), text ? h("p", {}, text) : null, list);
  const findings = [
    r.issuesTotal ? finding(`${T.reportIssues} (${fmt(r.issuesTotal)})`, T.reportIssuesText,
      h("ul", { class: "issues" }, r.issues.map((i) => h("li", {}, object(i.class, i.id), h("br"), i.message)))) : null,
    // Of Kadaster's geometry rules, checked again by the engine, the page shows only the three
    // that say an object may lie elsewhere. The others (no srsDimension, a ring's direction…)
    // change nothing on the map; they stay in the records (docs/records.md).
    r.doubtfulPositionsTotal ? finding(`${T.reportDoubtful} (${fmt(r.doubtfulPositionsTotal)})`, T.reportDoubtfulText,
      h("ul", { class: "issues" }, r.doubtfulPositions.map((i) => h("li", {}, object(i.class, i.id), h("br"),
        h("span", { class: "fine" }, i.message)))), "doubtful") : null,
    r.unresolvedReferencesTotal ? finding(`${T.reportUnresolved} (${fmt(r.unresolvedReferencesTotal)})`, T.reportUnresolvedText,
      h("ul", { class: "issues" }, r.unresolvedReferences.map((u) => h("li", {}, object(u.class, u.id), h("br"), `${u.property} → `, h("code", {}, u.href || '""'))))) : null,
    l.withoutLine.length ? finding(`${T.reportWithoutLine} (${fmt(l.withoutLine.length)})`, T.reportWithoutLineText,
      h("ul", { class: "issues" }, l.withoutLine.map((w) => h("li", {}, object(w.class, w.id))))) : null,
    l.partialLine.length ? finding(`${T.reportPartialLine} (${fmt(l.partialLine.length)})`, T.reportPartialLineText,
      h("ul", { class: "issues" }, l.partialLine.map((w) => h("li", {}, object(w.class, w.id))))) : null,
    Object.keys(r.duplicateIds).length ? finding(T.reportDuplicates, null, countTable(r.duplicateIds)) : null,
  ].filter(Boolean);
  const about = h("div", { class: "report-about", hidden: true }, T.reportAbout.map((p) => h("p", {}, p)));
  const aboutButton = iconButton(T.reportAboutTitle, icon.info(), () => {
    about.hidden = !about.hidden;
    aboutButton.setAttribute("aria-expanded", String(!about.hidden));
  });
  aboutButton.setAttribute("aria-expanded", "false");
  const base = m.klicnummer ? `${m.klicnummer}_${m.leveringsvolgnummer ?? 1}` : "levering";
  put(box,
    h("div", { class: "detail-head" },
      h("h2", {}, m.klicnummer ? T.leveringTitle(m.klicnummer) : state.names.get(id)),
      m.leveringsvolgnummer ? h("p", { class: "fine" }, T.leveringNumber(m.leveringsvolgnummer)) : null),
    h("dl", { class: "facts" }, facts.filter(([, v]) => v).map(([k, v]) => [h("dt", {}, F[k]), h("dd", {}, v)])),
    mine.length ? h("section", {}, h("h3", {}, T.filesTitle), h("p", { class: "fine" }, T.filesIntro),
      h("p", { class: missing ? "warn" : "" }, T.docsOfLevering(mine.length, missing)),
      h("button", { class: "small secondary docs-open", onclick: () => docs.open({ type: "levering", id }) }, T.docsView)) : null,
    h("section", {}, h("h3", {}, T.recordsTitle), h("p", { class: "fine" }, T.recordsText),
      h("button", { class: "small secondary", onclick: async (e) => {
        e.target.textContent = T.preparing;
        const text = await ask("records", { id });
        save(`${base}.json`, new Blob([text], { type: "application/json" }));
        e.target.textContent = T.save;
      } }, T.save)),
    // Open when the map lacks something of the levering: that is not for a reader to go looking for.
    h("details", { class: "report", open: notDrawn(l) > 0 || r.doubtfulPositionsTotal > 0 }, h("summary", {}, T.reportTitle),
      h("section", { class: "findings" },
        h("div", { class: "findings-head" }, h("h3", {}, found(l) ? T.reportFindingsCount(found(l)) : T.reportFindings), aboutButton),
        about,
        findings.length ? findings : h("p", { class: "ok" }, T.reportClean)),
      h("section", {}, h("h3", {}, T.reportRead),
        h("dl", { class: "facts" },
          h("dt", {}, T.reportVersion), h("dd", {}, r.imklVersion ?? "?"),
          h("dt", {}, T.reportFeatures), h("dd", {}, fmt(l.features)),
          h("dt", {}, T.reportDrawn), h("dd", {}, fmt(l.drawn))),
        Object.keys(notKept).length ? [h("h4", {}, T.reportNotKept), h("p", {}, T.reportNotKeptText), countTable(notKept)] : null,
        r.notes.length ? [h("h4", {}, T.reportNotes), h("ul", {}, r.notes.map((n) => h("li", {}, n)))] : null,
        h("h4", {}, T.reportClasses), countTable(r.classCounts))));
}

/** From the reading report: the object on the map. Its layer, netbeheerder and levering are
 *  switched on if they were off; the map zooms to it and selects it. */
function showOnMap(i) {
  const d = map.data;
  const layer = allLayers()[d.layer[i]];
  if (!isLayerOn(layer)) {
    setLayer(layer, true);
    renderLayers();
  }
  const owner = involvedOwners().find((n) => n.i === d.owner[i]);
  if (owner && state.ownerOff.has(owner.key)) {
    setOwner(owner, true);
    renderNetbeheerders();
  }
  const l = state.o.leveringen[d.source[i]];
  if (state.sourceOff.has(l.id)) {
    setSource(l.id, true);
    refreshScope($("#panel-leveringen"), (key) => !state.sourceOff.has(Number(key)));
  }
  // A point's box has no size: at least a street's width around it.
  const [x0, y0, x1, y1] = map.boxOf(i);
  const rx = Math.max(x1 - x0, 40) / 2, ry = Math.max(y1 - y0, 40) / 2;
  const cx = (x0 + x1) / 2, cy = (y0 + y1) / 2;
  map.fit([cx - rx, cy - ry, cx + rx, cy + ry], 0.15);
  refreshZoomHints();
  // On a phone the panel lies over the map: out of the way, so the object is seen.
  if (matchMedia("(max-width: 760px)").matches) document.body.classList.add("sidebar-closed");
  select(i);
}

// ── what the map lacks ───────────────────────────────────────────────────────

/** How many things the check found in a levering: what its reading report lists first. */
const found = (l) => l.report.issuesTotal + l.report.doubtfulPositionsTotal + l.report.unresolvedReferencesTotal +
  l.withoutLine.length + l.partialLine.length + Object.keys(l.report.duplicateIds).length;

/** How many objects of a levering are not on the map, or not wholly: those that could not be
 *  read, the cables without a line, and the cables drawn short of a part of theirs. */
const notDrawn = (l) => l.report.issuesTotal + l.withoutLine.length + l.partialLine.length;

/** On the map, for as long as it holds: a levering that is not complete, netbeheerders that have
 *  not delivered, objects that may lie elsewhere, documents that are missing. A map that looks
 *  whole and is not is the one thing this page must never show, so these do not wait in a tab
 *  to be found. Objects not (wholly) drawn are not among them: read on a map, that warning was
 *  taken for a fault of the page. The levering's reading report lists them and opens by itself,
 *  and a cable drawn short says so in its own panel. */
function renderWarnings() {
  const ls = state.o.leveringen;
  const incomplete = ls.filter((l) => l.melding.compleet === false);
  const late = state.o.netbeheerders.filter((n) => n.nietGeleverd.length);
  const doubtful = ls.filter((l) => l.report.doubtfulPositionsTotal > 0);
  const absent = state.docs.filter((d) => !d.entry);
  const line = (text, onclick) => h("button", { class: "map-warning", onclick }, text);
  const lines = [
    incomplete.length ? line(T.warnIncomplete(incomplete.length, ls.length), () => showLevering(incomplete[0].id)) : null,
    late.length ? line(T.warnNotDelivered(late.length), () => {
      document.body.classList.remove("sidebar-closed");
      showTab("netbeheerders");
    }) : null,
    // Drawn, but where the levering cannot mean them (Kadaster's rules, checked again).
    doubtful.length ? line(T.warnDoubtful(doubtful.reduce((s, l) => s + l.report.doubtfulPositionsTotal, 0)), () => showLevering(doubtful[0].id)) : null,
    absent.length ? line(T.warnMissingDocs(absent.length), () => docs.open({ type: "all" }, absent[0].key)) : null,
  ].filter(Boolean);
  const box = $("#map-warnings");
  put(box, lines);
  box.hidden = !lines.length;
}

// ── the map layers menu ──────────────────────────────────────────────────────

function renderBasemaps() {
  const box = $("#basemap-options");
  const hasOwn = state.o.leveringen.some((l) => l.backgroundMap);
  const options = [["", T.mapNone], ...Object.entries(T.maps), ...(hasOwn ? [["levering", T.mapLevering]] : [])];
  const current = map.basemap ?? "";
  if (current === "levering") {
    // Gone with the last levering that had one; or a levering added since, whose map is loaded.
    if (!hasOwn) setBasemap("");
    else setBasemap("levering");
  }
  put(box, options.map(([id, label]) => h("button", {
    class: `menu-option${(map.basemap ?? "") === id ? " on" : ""}`, role: "radio",
    "aria-checked": (map.basemap ?? "") === id ? "true" : "false", dataset: { map: id },
    onclick: () => setBasemap(id),
  }, label)));
}

async function setBasemap(id) {
  $("#map-note").hidden = true;
  // The choice shows at once; the levering's own maps appear one by one as they are decoded.
  map.setBasemap(id || null);
  for (const b of document.querySelectorAll("#basemap-options [data-map]")) {
    const on = b.dataset.map === id;
    b.classList.toggle("on", on);
    b.setAttribute("aria-checked", on ? "true" : "false");
  }
  // The slider is for a map that is on; the note about PDOK for PDOK's maps.
  $("#opacity").disabled = !id;
  $("#map-source").hidden = !id || id === "levering";
  if (id !== "levering") return;
  // Each levering's own map, decoded in the worker at most `max` pixels a side: with many
  // leveringen smaller, so that they fit in memory together.
  const ls = state.o.leveringen.filter((l) => l.backgroundMap && !state.leveringMaps.has(l.id));
  const max = Math.max(1024, Math.round(4096 / Math.sqrt(Math.max(1, state.o.leveringen.length))));
  for (const l of ls) {
    state.leveringMaps.add(l.id);
    try {
      const zip = await state.files.get(l.id).bytes();
      const bitmap = await ask("image", { zip, name: l.backgroundMap.entry, max }, [zip]);
      if (state.files.has(l.id)) map.setLeveringMap(l.id, bitmap, l.backgroundMap.bounds);
    } catch (e) {
      state.leveringMaps.delete(l.id);
      console.warn("levering map:", e.message);
      note(T.leveringMapFailed);
    }
  }
}

// ── selecting: a click, a box, the chooser, the hover card ───────────────────
//
// The object under the pointer gets a casing, and after a
// moment of rest a card with its summary (its netbeheerder first). A click takes what is under
// it, or, with several objects within reach, a list at the click to choose from: an entry under
// the pointer lights its object and shows its card beside the list. A box selects many; the
// right-hand panel lists them, and shows one in full.

/** The feature JSON the worker gives, kept for a while: the hover card asks often. A feature's
 *  index is its place among all open leveringen, so closing or adding one renumbers them: `show`
 *  empties the cache, and an answer asked for before that is not kept. */
const featureCache = new Map();
let featureGeneration = 0;
function forgetFeatures() {
  featureCache.clear();
  featureGeneration++;
}
async function featureOf(i) {
  if (featureCache.has(i)) return featureCache.get(i);
  const generation = featureGeneration;
  const f = await ask("feature", { index: i });
  if (generation !== featureGeneration) return f;
  featureCache.set(i, f);
  if (featureCache.size > 300) featureCache.delete(featureCache.keys().next().value);
  return f;
}

/** A feature's line in a list: its class, then what tells it apart (thema or label, netbeheerder). */
function featureLabel(i) {
  const d = map.data;
  const layer = d.layers[d.layer[i]];
  const owner = state.o.netbeheerders[d.owner[i]];
  const label = d.labels.get(i)?.text;
  return [className(layer.class), label ?? (layer.thema ? themaName(layer.thema) : null), owner?.naam ?? owner?.code]
    .filter(Boolean).join(" · ");
}

/** Shows `list` as the selection; `current` (one of them) in full in the right-hand panel. */
function setSelection(list, current = list.length === 1 ? list[0] : -1) {
  // The pinned object goes with the selection it was pinned in.
  if (pinned >= 0 && !list.includes(pinned)) pin(-1);
  state.selection = list;
  state.current = current;
  map.setSelection(list);
  renderSelection();
}

/** The object "Alleen dit object" keeps forward on the map, or -1. */
let pinned = -1;

/** Brings something forward on the map (`map.setFocus`); with nothing, the pinned object if
 *  there is one, so that a row's hover ending does not let it go. */
function setMapFocus(focus) {
  map.setFocus(focus ?? (pinned >= 0 ? { type: "feature", index: pinned } : null));
}

/** One object forward on the map, the rest dimmed, while its name is under the pointer; -1 ends it. */
function spotlight(i) {
  setMapFocus(i >= 0 ? { type: "feature", index: i } : null);
}

function pin(i) {
  pinned = i;
  setMapFocus(null);
}

/** Clears the selection with -1 (what the double click, Esc and the panel's × do); else selects
 *  the one feature. */
function select(i) {
  closeChooser();
  setSelection(i < 0 ? [] : [i]);
}

/** A click on the map found `candidates` (best first). */
function clickAt(candidates, sx, sy, shift) {
  closeChooser();
  hideCard();
  if (!candidates.length) {
    if (!shift) select(-1);
    return;
  }
  if (candidates.length === 1) pick(candidates[0], shift);
  else openChooser(candidates, sx, sy, shift);
}

/** Takes a feature: alone, or with Shift added to the selection (or taken out of it). */
function pick(i, shift) {
  if (!shift) {
    setSelection([i]);
    return;
  }
  const has = state.selection.includes(i);
  const list = has ? state.selection.filter((x) => x !== i) : [...state.selection, i];
  setSelection(list, has ? (list.length === 1 ? list[0] : -1) : i);
}

// the chooser

let chooser = null;   // {el, view, timer, hover: where the pointer rested, when that opened it}
const CHOOSER_MAX = 30;
const HOVER_REACH = 28;   // px the pointer may stray from where a list opened by resting

function closeChooser() {
  if (!chooser) return;
  clearTimeout(chooser.timer);
  chooser.el.remove();
  chooser = null;
  rest.index = -1;   // where the pointer is now starts a rest of its own
  map.setHover(-1);
  hideCard();
}

/** The list of what lies within reach of a point: opened by a click, or by the pointer resting
 *  over several lines or points (`byHover`), which closes again when the pointer leaves it. */
function openChooser(candidates, sx, sy, shift, { byHover = false } = {}) {
  closeChooser();
  const wrap = $(".map-wrap");
  const later = (ms) => {
    clearTimeout(chooser.timer);
    chooser.timer = setTimeout(closeChooser, ms);
  };
  const el = h("div", { class: "chooser", role: "menu", onmouseenter: () => clearTimeout(chooser?.timer), onmouseleave: () => {
    later(chooser.hover ? 400 : 8000);
    map.setHover(-1);
    scheduleHideCard();
  } },
  h("p", { class: "chooser-title" }, T.chooserTitle(candidates.length)),
  // Zoomed out, a click reaches a whole street's network; a long list helps no one there.
  h("div", { class: "chooser-list" }, candidates.slice(0, CHOOSER_MAX).map((i) => h("button", {
    class: "chooser-item", role: "menuitem",
    onmouseenter: (e) => {
      map.setHover(i);
      showCard(i, { beside: chooser?.el, item: e.currentTarget });
    },
    onclick: (e) => {
      closeChooser();
      pick(i, shift || e.shiftKey);
    },
  }, swatch(layerColor(map.data.layers[map.data.layer[i]]), "dot"), h("span", {}, featureLabel(i))))),
  candidates.length > CHOOSER_MAX ? h("p", { class: "chooser-title" }, T.chooserMore(candidates.length - CHOOSER_MAX)) : null);
  wrap.append(el);
  // At the point, kept inside the map; opened by resting, close enough to reach in a moment.
  const gap = byHover ? 6 : 12;
  const W = wrap.clientWidth, H = wrap.clientHeight;
  const left = Math.min(sx + gap, W - el.offsetWidth - 8);
  const top = Math.min(sy + gap, H - el.offsetHeight - 8);
  el.style.left = `${Math.max(8, left)}px`;
  el.style.top = `${Math.max(8, top)}px`;
  chooser = { el, view: { ...map.view }, timer: 0, hover: byHover ? [sx, sy] : null };
  later(8000);
}

// the hover card, and the list when the pointer rests over several

const HOVER_DELAY = 450;       // ms of rest before it opens: a pointer passing by shows nothing
const HOVER_HIDE_DELAY = 220;  // grace to move from the object onto the card
let card = { el: null, index: -1, hideTimer: 0, token: 0 };
/** The rest the pointer is taking: over which feature (the best under it), since when. */
let rest = { index: -1, timer: 0, last: null };

function hideCard() {
  clearTimeout(rest.timer);
  clearTimeout(card.hideTimer);
  card.el?.remove();
  card = { el: null, index: -1, hideTimer: 0, token: card.token + 1 };
}

function scheduleHideCard() {
  clearTimeout(card.hideTimer);
  card.hideTimer = setTimeout(hideCard, HOVER_HIDE_DELAY);
}

/** What the map says is under the pointer: the lines and points within reach, best first. */
function hoverFromMap(hover) {
  if (map.mode !== "select") return;
  const { index, candidates, sx, sy } = hover;
  if (chooser) {
    // A list a click opened stays; one the pointer's rest opened lets go when the pointer
    // strays from where it rested, or leaves the map other than into the list.
    if (!chooser.hover) return;
    if (sx === undefined) {
      clearTimeout(chooser.timer);
      chooser.timer = setTimeout(closeChooser, 400);
      return;
    }
    if (Math.hypot(sx - chooser.hover[0], sy - chooser.hover[1]) <= HOVER_REACH) return;
    closeChooser();
  }
  map.setHover(index);
  if (index < 0) {
    clearTimeout(rest.timer);
    rest.index = -1;
    scheduleHideCard();
    return;
  }
  rest.last = hover;
  if (index === rest.index) {
    clearTimeout(card.hideTimer);
    return;
  }
  hideCard();
  rest.index = index;
  rest.timer = setTimeout(() => {
    const { candidates: all, sx: x, sy: y } = rest.last;
    if (all.length > 1) openChooser(all, x, y, false, { byHover: true });
    else showCard(all[0], { at: [x, y] });
  }, HOVER_DELAY);
}

/** Opens the card of feature `i`: at a point of the map, or beside the chooser. The pointer on
 *  the card keeps it, and the chooser it stands beside; leaving the card lets both go as leaving
 *  the chooser does. */
async function showCard(i, { at = null, beside = null }) {
  clearTimeout(card.hideTimer);
  const token = ++card.token;
  const f = await featureOf(i);
  if (token !== card.token) return;
  card.el?.remove();
  const el = h("div", {
    class: "hover-card",
    onmouseenter: () => {
      clearTimeout(card.hideTimer);
      clearTimeout(chooser?.timer);
      map.setHover(i);
    },
    onmouseleave: () => {
      map.setHover(-1);
      scheduleHideCard();
      if (chooser) chooser.timer = setTimeout(closeChooser, chooser.hover ? 400 : 8000);
    },
  }, summary(f, (e) => openFromCard(i, e.shiftKey)));
  const wrap = $(".map-wrap");
  wrap.append(el);
  const W = wrap.clientWidth, H = wrap.clientHeight, w = el.offsetWidth, hh = el.offsetHeight;
  let x, y;
  if (beside) {
    // Against the list, sharing its edge: a gap would be map, and the pointer crossing it to
    // the card would close a list that resting opened.
    const pr = beside.getBoundingClientRect(), wr = wrap.getBoundingClientRect();
    x = pr.right - wr.left - 1;
    if (x + w > W - 8) x = pr.left - wr.left - w + 1;
    y = pr.top - wr.top;
  } else {
    x = at[0] + 18;
    if (x + w > W - 8) x = at[0] - w - 18;
    y = at[1] - 12;
  }
  el.style.left = `${Math.max(8, x)}px`;
  el.style.top = `${Math.max(8, Math.min(y, H - hh - 8))}px`;
  card.el = el;
  card.index = i;
}

/** The card's head or foot clicked: its feature taken as a click on the map takes it, shown in
 *  full in the right-hand panel; the card and the chooser have done their work. */
function openFromCard(i, shift) {
  closeChooser();
  hideCard();
  pick(i, shift);
}

/** A property's value as a short text: a code for a codelist, the text with its unit. */
function shortValue(p) {
  if ("text" in p && /^\d{4}-\d\d-\d\d(T|$)/.test(p.text)) return dateText(p.text.slice(0, 10));
  if ("text" in p) return p.text ? `${textLabel(p)}${p.uom ? ` ${unitOf(p.uom)}` : ""}` : null;
  if ("href" in p && /^https?:/.test(p.href)) return codeLabel(p.href);
  return null;
}

/** The card's content: what a feature is and whose (the netbeheerder first), then the
 *  attributes that tell it apart. Its head and its foot are buttons that `open` the details. */
function summary(f, open) {
  const rows = [];
  const nb = f.netbeheerder;
  if (nb) rows.push([T.netbeheerder, `${nb.naam ?? nb.code}${nb.naam && nb.code ? ` (${nb.code})` : ""}`]);
  if (state.o.leveringen.length > 1 && f.klicnummer) rows.push([T.levering, f.klicnummer]);
  if (f.thema) rows.push([T.thema, themaName(f.thema)]);
  if (["kabel", "mantelbuis", "koker", "container", "leidingelement"].includes(f.kind)) rows.push([T.statusLabel, statusText(f)]);
  const props = new Map();
  const walk = (list) => {
    for (const p of list) {
      if ("elements" in p) walk(p.elements);
      else if (T.attributes[p.name] && !props.has(p.name)) {
        const v = shortValue(p);
        if (v) props.set(p.name, v);
      }
    }
  };
  walk(f.record.properties);
  for (const name of Object.keys(T.attributes)) if (props.has(name)) rows.push([T.attributes[name], props.get(name)]);
  return [
    h("button", { class: "card-head", onclick: open }, swatch(f.thema ? themaColor(f.thema) : "#828282", "dot"), h("b", {}, className(f.class))),
    nb?.eisVoorzorgsmaatregel ? h("p", { class: "warn" }, T.eisVoorzorg) : null,
    f.missingLinks.length ? h("p", { class: "warn" }, T.partialLineWarning(f.missingLinks.length)) : null,
    f.doubtful.length ? h("p", { class: "warn" }, T.doubtfulWarning) : null,
    h("dl", { class: "card-rows" }, rows.map(([k, v]) => [h("dt", {}, k), h("dd", {}, v)])),
    h("button", { class: "card-foot", onclick: open }, T.hoverMore),
  ];
}

// the right-hand panel: one feature in full, or the list of a selection

function openDetail() {
  $("#detail").hidden = false;
  document.body.classList.add("has-detail");
  $("#detail").scrollTop = 0;
}

function closeDetail() {
  $("#detail").hidden = true;
  document.body.classList.remove("has-detail");
}

async function renderSelection() {
  const list = state.selection, cur = state.current;
  if (!state.o || !list.length) {
    closeDetail();
    return;
  }
  if (cur >= 0) {
    const f = await featureOf(cur);
    if (state.current !== cur) return;   // another choice came first
    renderDetail(f, list.length > 1);
    openDetail();
    return;
  }
  // Several: grouped by class, each line lighting its object on the map.
  const d = map.data;
  const byClass = new Map();
  for (const i of list) {
    const c = d.layers[d.layer[i]].class;
    if (!byClass.has(c)) byClass.set(c, []);
    byClass.get(c).push(i);
  }
  const MAX = 400;
  let shown = 0;
  const groups = [...byClass].map(([c, items]) => h("section", { class: "sel-group" },
    h("h3", {}, `${className(c)} (${fmt(items.length)})`),
    h("ul", { class: "sel-list" }, items.filter(() => shown++ < MAX).map((i) => h("li", {},
      h("button", {
        class: "sel-item",
        onmouseenter: () => {
          map.setHover(i);
          spotlight(i);
        },
        onmouseleave: () => {
          map.setHover(-1);
          spotlight(-1);
        },
        onclick: () => {
          state.current = i;
          map.setHover(-1);
          spotlight(-1);
          renderSelection();
        },
      }, swatch(layerColor(d.layers[d.layer[i]]), "dot"), h("span", {}, featureLabel(i))))))));
  put($("#detail-body"),
    h("div", { class: "detail-head" },
      h("h2", {}, T.selectionTitle(list.length)),
      h("div", { class: "detail-id" },
        h("button", { class: "text-button", onclick: () => map.fit(map.boxOfAll(list), 0.15) }, T.selectionZoom),
        h("button", { class: "text-button", onclick: () => select(-1) }, T.selectionClear))),
    groups,
    list.length > MAX ? h("p", { class: "fine" }, T.selectionMore(list.length - MAX)) : null);
  openDetail();
}

function valueOf(p) {
  if ("text" in p) {
    if (p.text === "") return h("i", {}, T.empty);
    const label = textLabel(p);
    return label !== p.text ? h("span", { title: p.text }, label) : [p.text, p.uom ? ` ${unitOf(p.uom)}` : ""];
  }
  if ("href" in p) {
    // The label, with the code and its list's URL on hovering, as the levering writes them.
    if (/^https?:/.test(p.href)) return h("span", { title: p.href }, codeLabel(p.href));
    return h("code", { title: p.href }, p.href);
  }
  if ("nil" in p) return h("i", {}, p.nil ? T.nilWithReason(p.nil) : T.nil);
  if ("geometry" in p) return T.geometryOf(p.geometry.type, countPositions(p.geometry.coordinates));
  if ("unreadable" in p) return h("span", { class: "warn" }, p.unreadable);
  return null;
}

function countPositions(c) {
  return typeof c[0] === "number" ? 1 : c.reduce((s, x) => s + countPositions(x), 0);
}

const indent = (depth) => (depth ? h("span", { class: `indent indent-${Math.min(depth, 4)}` }) : null);

function propertyRows(props, depth = 0) {
  const rows = [];
  for (const p of props) {
    if ("elements" in p) {
      // An IMKL object wrapper (organisatie/Organisatie) shows once, with its children below.
      const inner = p.elements.length === 1 && "elements" in p.elements[0] ? p.elements[0].elements : p.elements;
      rows.push(h("tr", { class: "group" }, h("th", { colspan: 2 }, indent(depth), p.name)));
      rows.push(...propertyRows(inner, depth + 1));
    } else {
      rows.push(h("tr", {}, h("th", {}, indent(depth), p.name), h("td", {}, valueOf(p))));
    }
  }
  return rows;
}

/** Shows only this feature's layer, or hides it; the same for its netbeheerder. */
const allLayers = () => state.o.layers.map((l, k) => ({ ...l, index: k }));
const involvedOwners = () => state.o.netbeheerders.map((n, k) => ({ ...n, i: k, key: ownerKey(n) })).filter((n) => n.betrokken);

function layerAction(i, only) {
  const idx = map.data.layer[i];
  for (const l of allLayers()) if (only || l.index === idx) setLayer(l, only ? l.index === idx : false);
  renderLayers();
}

function ownerAction(i, only) {
  const idx = map.data.owner[i];
  for (const n of involvedOwners()) if (only || n.i === idx) setOwner(n, only ? n.i === idx : false);
  renderNetbeheerders();
}

/** Which layers and netbeheerders are on now (by layer index, by netbeheerder key), and
 *  turning some of them back. */
const layerState = () => new Map(allLayers().map((l) => [l.index, isLayerOn(l)]));
function restoreLayers(changes) {
  for (const l of allLayers()) if (changes.has(l.index)) setLayer(l, changes.get(l.index));
  renderLayers();
}
const ownerState = () => new Map(involvedOwners().map((n) => [n.key, !state.ownerOff.has(n.key)]));
function restoreOwners(changes) {
  for (const n of involvedOwners()) if (changes.has(n.key)) setOwner(n, changes.get(n.key));
  renderNetbeheerders();
}

/** A pair of toggles that act on the map: pressed, a button stays lit, and pressing it again
 *  turns back what it changed. Only what the press changed: a row switched in the panel since
 *  then stays as it is. Pressing the other button of the pair takes over, so at most one is lit
 *  and turning it off goes back to the state before either was pressed. */
function undoablePair(save, restore, actions) {
  let before = null, after = null, pressed = null;
  const press = (b, on) => b.setAttribute("aria-pressed", on ? "true" : "false");
  const buttons = actions.map(([text, act]) => {
    const b = h("button", { class: "tool-button toggle-button", "aria-pressed": "false", onclick: () => {
      if (pressed === b) {
        const now = save();
        // What the press changed, and nothing has changed again since.
        const back = new Map([...before].filter(([k, v]) => after.get(k) !== v && now.get(k) === after.get(k)));
        restore(back);
        before = after = pressed = null;
        press(b, false);
        return;
      }
      if (pressed) press(pressed, false);
      else before = save();
      act();
      after = save();
      pressed = b;
      press(b, true);
    } }, text);
    return b;
  });
  return buttons;
}

function renderDetail(f, inSelection) {
  const r = f.record;
  const nb = f.netbeheerder;
  const many = state.o.leveringen.length > 1;
  put($("#detail-body"),
    inSelection ? h("button", { class: "text-button back", onclick: () => {
      state.current = -1;
      renderSelection();
    } }, `← ${T.selectionBack(state.selection.length)}`) : null,
    h("div", { class: "detail-head" },
      h("h2", { class: "spot-name", onmouseenter: () => spotlight(f.index), onmouseleave: () => spotlight(-1) }, className(f.class)),
      h("div", { class: "chips" },
        f.thema ? h("span", { class: "chip" }, swatch(themaColor(f.thema), "dot"), themaName(f.thema)) : null,
        // Coloured as the map draws it only for a status the page knows.
        ["kabel", "mantelbuis", "koker", "container", "leidingelement"].includes(f.kind)
          ? h("span", { class: `chip${T.statusCodes[f.statusCode] ? ` status-${f.status}` : ""}` }, statusText(f)) : null,
        f.subtype ? h("span", { class: "chip" }, f.subtype) : null,
        many && f.klicnummer ? h("button", { class: "chip chip-button", onclick: () => showLevering(f.levering) }, `KLIC ${f.klicnummer}`) : null),
      h("div", { class: "detail-id" }, h("code", {}, r.id ?? ""),
        r.id ? h("button", { class: "text-button", onclick: async (e) => {
          await navigator.clipboard?.writeText(r.id);
          e.target.textContent = T.copied;
        } }, T.copyId) : null,
        h("button", { class: "text-button", onclick: () => map.fit(map.boxOf(f.index), 1.5) }, T.zoomTo)),
      h("div", { class: "detail-actions" },
        undoablePair(layerState, restoreLayers, [
          [T.onlyLayer, () => layerAction(f.index, true)],
          [T.hideLayer, () => layerAction(f.index, false)]]),
        nb ? undoablePair(ownerState, restoreOwners, [
          [T.onlyOwner, () => ownerAction(f.index, true)],
          [T.hideOwner, () => ownerAction(f.index, false)]]) : null,
        h("button", { class: "tool-button toggle-button", title: T.onlyObjectTitle, "aria-pressed": String(pinned === f.index),
          onclick: (e) => {
            pin(pinned === f.index ? -1 : f.index);
            e.currentTarget.setAttribute("aria-pressed", String(pinned === f.index));
          } }, T.onlyObject))),
    // A line drawn short of a part the levering does not hold: said where the line is read.
    f.missingLinks.length ? h("p", { class: "warn" }, T.partialLineWarning(f.missingLinks.length)) : null,
    f.doubtful.length ? h("p", { class: "warn doubtful-warning" }, T.doubtfulWarning) : null,
    nb ? h("section", { class: "detail-nb" }, h("h3", {}, T.netbeheerder),
      h("p", {}, h("b", {}, nb.naam ?? nb.code), nb.code ? ` (${nb.code})` : ""),
      nb.eisVoorzorgsmaatregel ? h("p", { class: "warn" }, T.eisVoorzorg) : null,
      bestContact(nb, f.thema)) : null,
    h("section", {}, h("h3", {}, T.properties),
      h("table", { class: "props" }, h("tbody", {}, propertyRows(r.properties)))),
    f.links.length ? h("section", {}, h("h3", {}, T.linksTitle),
      f.links.map((l) => h("table", { class: "props" }, h("tbody", {}, propertyRows(l.properties))))) : null,
    f.net ? h("section", {}, h("h3", {}, T.netTitle),
      h("table", { class: "props" }, h("tbody", {}, propertyRows(f.net.properties)))) : null,
    // Last: the properties are what a click on the map is for, the documents are reached from here.
    featureDocuments(f));
}

function bestContact(nb, thema) {
  const c = nb.contacts.find((x) => x.themas.includes(thema)) ?? nb.contacts[0];
  return c ? contactBlock({ ...c, themas: [] }) : null;
}

// ── the measure on the map ───────────────────────────────────────────────────

function setMeasuring(on) {
  closeChooser();
  hideCard();
  map.setHover(-1);
  map.setMode(on ? "measure" : "select");
  $("#measure-button").setAttribute("aria-pressed", on ? "true" : "false");
  if (on) note(T.measureHint);
  else if ($("#map-note").textContent === T.measureHint) $("#map-note").hidden = true;
}

// ── wiring ───────────────────────────────────────────────────────────────────

function wire() {
  const input = $("#file");
  input.addEventListener("change", () => {
    openAll([...input.files].map(fromFile));
    input.value = "";
  });
  for (const b of document.querySelectorAll("[data-action=open]")) b.addEventListener("click", () => input.click());
  // Leveringen dropped anywhere on the page.
  let depth = 0;
  window.addEventListener("dragenter", (e) => {
    if (!e.dataTransfer?.types?.includes("Files")) return;
    e.preventDefault();
    depth++;
    document.body.classList.add("dropping");
  });
  window.addEventListener("dragleave", () => {
    depth = Math.max(0, depth - 1);
    if (!depth) document.body.classList.remove("dropping");
  });
  window.addEventListener("dragover", (e) => e.preventDefault());
  window.addEventListener("drop", (e) => {
    e.preventDefault();
    depth = 0;
    document.body.classList.remove("dropping");
    openAll([...(e.dataTransfer?.files ?? [])].map(fromFile));
  });
  // The tabs: a click, or the arrow keys between them (the WAI-ARIA tabs pattern).
  const tabs = [...document.querySelectorAll(".tabs [role=tab]")];
  for (const b of tabs) {
    b.addEventListener("click", () => showTab(b.dataset.tab));
    b.addEventListener("keydown", (e) => {
      const step = { ArrowRight: 1, ArrowLeft: -1, Home: -TABS.length, End: TABS.length }[e.key];
      if (!step) return;
      e.preventDefault();
      const i = Math.max(0, Math.min(TABS.length - 1, TABS.indexOf(b.dataset.tab) + step));
      showTab(TABS[i]);
      tabs[i].focus();
    });
  }
  $("#detail-close").addEventListener("click", () => select(-1));
  $("#docs-button").addEventListener("click", () => docs.open({ type: "all" }));
  $("#zoom-in").addEventListener("click", () => map.zoomAt(2));
  $("#zoom-out").addEventListener("click", () => map.zoomAt(0.5));
  // The requested area, as when the leveringen opened: a position far off would frame a country.
  $("#zoom-fit").addEventListener("click", () => map.fit(state.o?.focus ?? state.o?.bounds));
  $("#download-button").addEventListener("click", (e) => {
    e.stopPropagation();
    toggleMenu($("#download-button"), $("#download-menu"));
  });
  for (const [b, m] of MENUS.slice(1)) {
    $(b).addEventListener("click", (e) => {
      e.stopPropagation();
      toggleMenu($(b), $(m));
    });
  }
  for (const [, m] of MENUS) $(m).addEventListener("click", (e) => e.stopPropagation());
  // The demo opens from the download menu, which stays open behind it; a click beside the
  // dialog closes it.
  $("#demo").addEventListener("click", (e) => {
    e.stopPropagation();
    if (e.target === e.currentTarget) e.currentTarget.close();
  });
  document.addEventListener("click", closeMenus);
  $("#measure-button").addEventListener("click", () => setMeasuring(map.mode !== "measure"));
  // A row of a panel under the pointer brings its layers, netbeheerder or levering forward on
  // the map; not while a drag over the rows switches them, and not for a finger. Only when the
  // row under the pointer changes: elsewhere in the panel (a levering's reading report) an
  // object the pointer is on is brought forward by its own link, which a pointerover on every
  // child element would otherwise undo at once.
  const focusOnHover = (panel, focusOf, rows = ".drag-row, .layer-group > summary") => {
    let last;
    panel.addEventListener("pointerover", (e) => {
      if (e.buttons || e.pointerType === "touch" || !state.o) return;
      const row = e.target.closest(rows);
      if (row === last) return;
      last = row;
      setMapFocus(row ? focusOf(row) : null);
    });
    panel.addEventListener("pointerleave", () => {
      last = undefined;
      setMapFocus(null);
    });
  };
  focusOnHover($("#panel-lagen"), (row) => {
    const layers = state.o.layers;
    const kind = row.matches("summary") ? row.parentElement.dataset.kind : null;
    const indices = [];
    layers.forEach((l, i) => { if (kind ? l.kind === kind : layerKey(l) === row.dataset.dragKey) indices.push(i); });
    return indices.length ? { type: "layer", indices } : null;
  });
  focusOnHover($("#panel-netbeheerders"), (row) => {
    const index = state.o.netbeheerders.findIndex((n) => ownerKey(n) === row.dataset.dragKey);
    return index >= 0 ? { type: "owner", index } : null;
  });
  focusOnHover($("#panel-leveringen"), (row) => {
    const index = state.o.leveringen.findIndex((l) => String(l.id) === row.dataset.dragKey);
    return index >= 0 && state.o.leveringen.length > 1 ? { type: "source", index } : null;
  });
  // The download menu's leveringen, as the panel's: the one under the pointer stands out.
  focusOnHover($("#download-menu"), (row) => {
    const index = state.o.leveringen.findIndex((l) => String(l.id) === row.querySelector("input").dataset.id);
    return index >= 0 ? { type: "source", index } : null;
  }, ".export-row");
  // Doorzichtigheid: 0 is the map as it is, 90 nearly gone.
  const opacity = $("#opacity");
  const muted = () => map.setBasemapOpacity(1 - Number(opacity.value) / 100);
  opacity.addEventListener("input", muted);
  muted();
  $("#error-close").addEventListener("click", () => $("#error").close());
  $("#sidebar-toggle").addEventListener("click", () => document.body.classList.toggle("sidebar-closed"));
  // Esc closes one thing at a time, the nearest first: the chooser, a menu, the measurement, the
  // measure tool, the selection. The card goes too, but takes no Esc of its own: it shows
  // wherever the pointer rests, and an Esc meant for the selection would close only the card.
  document.addEventListener("keydown", (e) => {
    // A dialog closes itself on Esc.
    if (e.key !== "Escape" || $("#error").open || $("#docs").open || $("#demo").open) return;
    hideCard();
    if (chooser) closeChooser();
    else if (MENUS.some(([, m]) => !$(m).hidden)) {
      closeMenus();
      // A hidden menu sends no pointerleave: a row's focus would outlive it.
      setMapFocus(null);
    }
    else if (map.mode === "measure") {
      if (map.measure.points.length) map.setMode("measure");
      else setMeasuring(false);
    } else if (state.selection.length) select(-1);
  });
  // The words of the static page come from strings.js too.
  const lookup = (path) => path.split(".").reduce((o, k) => o?.[k], T);
  for (const el of document.querySelectorAll("[data-t]")) {
    const v = lookup(el.dataset.t);
    if (typeof v === "string") el.textContent = v;
  }
  for (const el of document.querySelectorAll("[data-t-title]")) {
    const v = lookup(el.dataset.tTitle);
    if (typeof v === "string") {
      el.title = v;
      el.setAttribute("aria-label", v);
    }
  }
  $("#repository-link").href = T.repository;
}

wire();
// For tools/web-check.mjs: the engine's memory, in bytes.
window.__engineMemory = () => ask("memory");
// For tools/web-perf.mjs: the map, to time its frames.
window.__map = map;
