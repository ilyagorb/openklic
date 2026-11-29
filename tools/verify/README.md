# Verifying the reading and the exports

Scripts for the checks in [docs/verification.md](../../docs/verification.md). Each compares the
engine's JSON (`crates/imkl`, `to_json`) or an export with something that shares none of its code.
They read real leveringen in place and never copy them into this repository; every result file is
written outside it (the scripts refuse a path inside the repository).

| script | check | needs |
|---|---|---|
| `count_elements.py` | nothing silently lost: a plain scan of the raw XML counts elements per path, geometry coordinate numbers, kept attributes and exact text, and the engine's JSON and report must account for every count | Python 3.9+, standard library only |
| `compare_gdal.py` | an independent reader: GDAL's GML driver against the engine, features per class, every vertex within 1 mm, every field value | pyogrio (GDAL with the GML driver) and shapely |
| `compare_li_pdf.py` | Kadaster's overview `LI_<klicnummer>.pdf` against the records: the melding's facts, the netbeheerders, their themas and contacts | pypdf |
| `check_gpkg.py` | the GeoPackage read back by GDAL: its layers, CRS, counts and every coordinate against the records, a row in `utiliteitsnetten` per net and in `documenten` per document; with the documents, every `pad` a file beside it | pyogrio and shapely |
| `check_exports.mjs` | the exports' attributes: every value and position of every drawn record is in its GeoJSON feature, and every GeoPackage cell equals the GeoJSON | Node 22.5+ (`node:sqlite`) |
| `make_crafted.py` | writes two synthetic leveringen for `tools/web-validate.mjs`: an incomplete graafmelding that lacks things (documents on a net, an EV area with a hole, a document the zip does not hold, phone numbers written in several ways, heights without `srsDimension`), and the same request complete | Python 3.9+, standard library only |
| `open_in_qgis.py` | the GeoPackage opened in QGIS: every layer styled from `layer_styles`, labels where they belong; renders a PNG on request | QGIS's own Python (`python-qgis-ltr.bat`) |
| `open_qgis_project.py` | the QGIS download's project opened in QGIS: every layer and table found and styled, the project's CRS, every relation valid, and each document's `pad` a file from the project's folder | QGIS's own Python (`python-qgis-ltr.bat`; QGIS 4's `python-qgis.bat`) |
| `open_in_arcgis.py` | the ArcGIS download opened in ArcGIS Pro: the geometry type per table, every layer of the `.lyrx` found and styled; renders a PNG on request | ArcGIS Pro's Python (arcpy) |
| `autocad_audit.ps1` | the DXF opened by AutoCAD's engine (accoreconsole): AUDIT without errors, layers, entities and texts counted, saved as DWG | AutoCAD |

The exports the last four open are written by `cargo run --release -p openklic-export --example
export -- <out> <zips>` (the QGIS download as `<name>_qgis.zip`; with `--documents` also the
documents download, and the GeoPackage, the QGIS and the ArcGIS download with their documents).

The damaged-input check is a Rust test, `crates/imkl/tests/robustness.rs`; its doc comment says
how to run it long and over a corpus.

## Running the count and GDAL checks

First write the engine's JSON for every input (from the repository root):

```bash
cargo run --release -p openklic-imkl --example read -- --json "$TMP/engine-json" "$OPENKLIC_CORPUS"
```

Then, with a Python that has pyogrio and shapely:

```bash
python tools/verify/count_elements.py --engine-json "$TMP/engine-json" --out "$TMP/count_elements.json"
python tools/verify/compare_gdal.py   --engine-json "$TMP/engine-json" --out "$TMP/compare_gdal.json"
```

- Inputs: every `*.zip` in `OPENKLIC_CORPUS`, and every folder in `OPENKLIC_MELDINGEN` (optional)
  that holds a `GI_*.xml` or `LI_*.xml`. The engine's JSON for each is `<zip stem or folder
  name>.json`. `--only NAME ...` runs a subset.
- Each prints a line per input and a summary table, and writes a result JSON with every count,
  every difference and examples of each kind.
- `compare_gdal.py` copies each GML into a scratch directory (`--work`, by default a new temporary
  one) and deletes the copy when done, so the `.gfs` schema GDAL writes never lands beside a
  levering. Every HTTP request GDAL might make goes to a closed local port; the summary says how
  many network attempts GDAL's log shows (it must be 0).

## Reading the results

The count check: every key is `match`, or `explained` with the reason beside it (points shared by
the segments of a `Curve`, rings the engine closed, content hidden by an `xlink:href` or
`xsi:nil`). A `DIFF` or `VALUES DIFFER` is a finding.

The GDAL check: differences are sorted into named kinds. Those that are GDAL's own way of reading
are named as such (GDAL reports an `xsi:nil` element as null and drops its attributes; it skips
whitespace before a value's first character; it turns a nested `xmlns:` declaration into a
field). `value differs`, `list length differs`, any geometry verdict other than `match`, or a
class count that differs is a finding.
