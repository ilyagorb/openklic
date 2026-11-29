// What is open, and what the user turned off: shared by every part of the page.

import { STARTS_OFF } from "./map.js";

/** What is open: the workspace's overview, and what the user turned off, kept across changes of
 *  leveringen by key (a layer by kind, class and thema; a netbeheerder by code; a levering by id). */
export const state = {
  o: null,
  layerOn: new Map(),
  ownerOff: new Set(),
  sourceOff: new Set(),
  names: new Map(),       // levering id -> the file it came from
  files: new Map(),       // levering id -> how to read its zip again ({name, bytes()})
  selection: [],           // the selected features, in the order they were found
  current: -1,             // the one whose properties the right-hand panel shows
  leveringMaps: new Set(), // levering ids whose own map is loaded
  shownLevering: null,     // the levering whose details the Leveringen tab shows
  groupsClosed: new Set(), // layer groups (kinds) the user folded
  look: "clean",           // the downloads' look: the page's (clean) or Kadaster's (pmkl)
  exportFormat: "qgis",    // what the download menu will download (downloads.js CHOICES)
  exportName: null,        // the name the user typed for the downloads; none: the day's (KLIC_2026-11-28)
  exportOff: new Set(),    // levering ids left out of the downloads (all go in, by default)
  exportApart: false,      // the downloads a file per levering in a zip, or all in one file
  exportDetails: false,    // maatvoering, annotaties and extra detailinformatie in the downloads (off, as on the map)
  // The documents' files beside the GeoPackage for QGIS and ArcGIS (off by default), and laid
  // out as the documents viewer groups them rather than as the levering has them (on).
  docExport: { with: false, organised: true },
  docs: [],                // every document of the open leveringen (documents.js)
};

export const layerKey = (l) => `${l.kind}|${l.class}|${l.thema ?? ""}`;
export const ownerKey = (n) => n.code ?? n.naam ?? "?";
export const isLayerOn = (l) => state.layerOn.get(layerKey(l)) ?? !STARTS_OFF.includes(l.kind);
export const visibleLeveringen = () => (state.o?.leveringen ?? []).filter((l) => !state.sourceOff.has(l.id));

/** A levering as a list names it: its klicnummer, with its volgnummer past the first. */
export function leveringName(l) {
  const m = l.melding;
  if (!m.klicnummer) return state.names.get(l.id);
  return m.leveringsvolgnummer && m.leveringsvolgnummer !== "1" ? `${m.klicnummer} (${m.leveringsvolgnummer})` : m.klicnummer;
}

export function contactsOf(n) {
  const seen = new Set();
  return n.contacts.filter((c) => {
    const key = [c.naam, c.telefoon, c.email, c.storing].join("|");
    if (seen.has(key)) return false;
    seen.add(key);
    return true;
  });
}
