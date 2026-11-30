# How OpenKLIC is verified

The reader is checked against witnesses that share none of its code. A difference between the
reader and a witness is either fixed in the reader or explained, never left unexplained. The
scripts are in [`tools/verify/`](../tools/verify/README.md).

## The inputs

- **The corpus:** 12 real KLIC leveringen (IMKL 2.0, 181 MB of GML, 146,019 features) and four
  older test meldingen (one IMKL 1.5, two IMKL 1.2.1, one IMKL 2.0). Real leveringen carry names
  and contact details and are licensed to whoever requested them, so they are not in this
  repository; the scripts take their paths.
- **Synthetic leveringen**, made for what the corpus lacks: `crates/imkl/tests/data/` (by hand)
  and `tools/verify/make_crafted.py` (an incomplete graafmelding, missing documents, unreadable and
  misplaced geometry, a status outside the codelist).

**What the corpus does not show.** All twelve leveringen are complete oriëntatieverzoeken in which
every involved netbeheerder delivered. There is no graafmelding, no incomplete levering, no height
and no IMKL other than 2.0 in it. The crafted leveringen cover those cases.

## The results

| check | compared | result |
|---|---|---|
| 1. A plain count of the raw GML | 16 inputs: every element path, geometry, coordinate number, kept attribute and exact text | every count equal |
| 2. GDAL 3.12 | 15 GML files: 157,456 features, 112,422 geometries, 1.9 million values | features and geometries equal, largest deviation 0; values equal, or one of three explained GDAL behaviours |
| 3. Kadaster's overview PDF in each levering | 12 leveringen: 253 netbeheerders, 452 thema rows, the melding's facts | 1,694 facts equal; 18 differ only in how the PDF prints them; none different |
| 4. Damaged input | 1.3 million damaged synthetic leveringen, 600 damaged corpus ones | no crash, hang or runaway memory; every damaged input refused with a clear message, or reported |
| 5. The exports in their programs | the 12 leveringen as GeoPackage, ArcGIS layer file and DXF, one by one and together | GDAL: every position equal to the records; QGIS, ArcGIS Pro and AutoCAD open, style and audit them without error |
| 6. The page | the corpus opened at once, and the crafted leveringen | every feature and position on the map equal to the engine's; every download what it says; what the map lacks is said on the map |

## 1. Nothing silently lost

`count_elements.py` reads each GML with Python's ElementTree and no knowledge of IMKL. It counts
per element path, per geometry, per coordinate number, per attribute and per exact text. The
engine's records and report must account for every count. XML comments and namespace
declarations are not data and are not counted.

## 2. GDAL as an independent reader

`compare_gdal.py` reads each GML with GDAL's GML driver (strings only, no schema download) and
matches features by `gml:id`. Features per class, every geometry vertex for vertex, and every value
are compared. The differences are all GDAL's way of reading:

- GDAL drops the `uom` of an element marked nil; the records keep it, as the raw XML has it.
- GDAL skips whitespace before a text's first character; the records keep the text as written.
- GDAL turns a nested namespace declaration into a field.

## 3. Kadaster's own overview

`compare_li_pdf.py` reads each levering's `LI_<klicnummer>.pdf`, which Kadaster writes from its own
data, and compares what it states with the records:

- the melding: meldnummer, ordernummer, positienummer, referentie, whether the levering is
  complete and its date, the leveringsvolgnummer, the nearest address;
- the netbeheerders with a belang in the area, by code and name, and which are not involved;
- per involved netbeheerder its themas;
- per thema row, the contact for net information and the number for damage.

## 4. Damaged input

`crates/imkl/tests/robustness.rs` is a seeded mutation test on stable Rust. A synthetic levering
and zips built from it are damaged: bit flips, truncation, deletions, duplications, splices, XML
and zip tokens, overwritten zip header fields, nesting 200,000 deep. Each input is read on a
worker thread with a time limit; a counting allocator measures its peak memory; and roxmltree, an
XML parser that shares no code with the reader's, judges whether the GML was well-formed. Named
tests cover every truncation of a zip and of the GML, nesting a million deep, an 87 MB levering,
declared sizes that lie, and malformed XML case by case.

What the reader refuses: XML that is not well-formed (mismatched end tags, undefined entities,
forbidden characters, content outside the root), a zip whose headers claim sizes it does not
have, and a zip that unpacks to more than its limits allow. A damaged levering never crashes the
reader and never makes it hang.

## 5. The exports in their programs

| export | read by | result |
|---|---|---|
| GeoPackage | GDAL (`check_gpkg.py`) | every layer and position equal to the records |
| GeoPackage | QGIS 3.44, headless (`open_in_qgis.py`) | every layer styled, labels on annotations, dimensions and depths, relations found |
| GeoPackage and `.qgs` | QGIS 3.44 and 4.0, headless (`open_qgis_project.py`) | every layer and table found and styled, the project's CRS, every relation valid, every document's `pad` a file |
| GeoPackage and `.lyrx` | ArcGIS Pro 3.6, arcpy (`open_in_arcgis.py`) | every layer of the layer file found and styled, labels at their anchor and angle, relates kept |
| DXF | AutoCAD 2027 (`autocad_audit.ps1`) and ezdxf | AUDIT: 0 errors, also for all twelve leveringen in one file |
| every download | the page in headless Chromium (`check_exports.mjs`, `tools/web-check.mjs`) | each what it says |

## 6. The page

`tools/web-validate.mjs` opens leveringen in the built page and compares every feature and every
position on its map with the engine's JSON. It then opens the crafted leveringen and checks what
the page says about them: the warnings on the map, the netbeheerder that has not delivered,
whom to call, a pipe drawn short of a missing link (in the reading report, a link to it on the map that brings it forward while hovered, as its name and "Alleen dit object" in its panel do), the documents in the right groups, a missing
file named in the download's note, the phone numbers as the levering writes them. It also
loses the WebGL context on purpose, and the Canvas must draw the network until it is back.

## Speed

Over the 12-levering corpus on a laptop (Intel Core Ultra 7 255H): the engine reads all of it in
about 1.2 s, and Python gets every record as objects in 1.8 s. In the browser, a levering is on
the map 0.1 to 0.8 seconds after it is dropped (median of three cold runs per levering, Chromium).
`tools/kadaster-bench.mjs` measures the same zips in Kadaster's KLIC-viewer for comparison.
