# openklic-export

One or more KLIC leveringen as files other programs open. Licence MIT.

| function | writes |
|---|---|
| `geopackage` | a GeoPackage styled for QGIS |
| `qgis` | a zip with the GeoPackage, a QGIS project (`.qgs`) that links each object to its documents, and a `LEESMIJ.txt` |
| `arcgis` | a zip with the GeoPackage, an ArcGIS Pro layer file (`.lyrx`) and a `LEESMIJ.txt` |
| `shapefile` | a zip with a shapefile per layer, a QGIS style (`.qml`) beside each and one ArcGIS Pro layer file |
| `dxf::dxf` | DXF R2004 for CAD |
| `geojson::geojson` | GeoJSON in RD, with a `crs` member |
| `separately` | any of the above, a file per levering, in one zip |
| `Bundle` | the documents' files, alone or with the GeoPackage or the QGIS or ArcGIS download, written in steps into any writer |

Each takes a slice of `Source { levering, map, leave_out }` (the records from `openklic-imkl`,
their map from `openklic-layers`, and the kinds of object to leave out of the layers), so several
leveringen go into one file. `leave_out: &[]` keeps everything; `DETAILS` leaves out the
maatvoering, annotaties and extra detailinformatie, as the page does unless asked. The styled
ones take a `Look`: `Clean` (the page's look, the default) or `Pmkl` (Kadaster's). Everything is
in RD New as the leveringen give it; nothing is reprojected. `qgis`, `arcgis`, `shapefile` and
`Bundle::new` also take the download's name, which the files inside take (`<name>.gpkg`,
`<name>.lyrx`); `file_name` gives the leveringen's own (`99S0000001_1`, `KLIC_<n>_leveringen`).

```rust
let map = openklic_layers::map(&lev);
let sources = [openklic_export::Source { levering: &lev, map: &map, leave_out: &[] }];
let gpkg = openklic_export::geopackage(&sources, openklic_export::Look::Clean)?;
let dxf = openklic_export::dxf::dxf(&sources, openklic_export::Look::Pmkl);
```

What each file holds (layers, columns, tables, relations, the documents' layouts) is in
[docs/exports.md](../../docs/exports.md).

Two examples measure on real leveringen and write outside the repository:

```bash
cargo run --release -p openklic-export --example export -- <out dir> <zips>   # every export
cargo run --release -p openklic-export --example memory -- <zips>             # memory per levering
```
