# OpenKLIC

Open a Kadaster KLIC levering in your browser, see what is in it, and take it into QGIS, ArcGIS
Pro or CAD. Free, open source, and your levering never leaves your computer.

*Open een KLIC-levering in je browser, bekijk wat erin staat en neem het mee naar QGIS, ArcGIS
Pro of CAD. Gratis, open source, en je levering verlaat je computer niet.*

**Use it:** <https://ilyagorb.github.io/openklic/>

## What it does

Drop the zip files Kadaster sends you onto the page. One levering or a whole project's at once.

- **A map** of every cable and pipe, in the standard KLIC colours (PMKL). Point at a line to see
  whose it is; click it for everything the levering says about it.
- **The netbeheerders**, with whom to call for information and for damage.
- **The documents**: letters, precaution requirements and drawings, sorted by the object, the
  net and the netbeheerder they belong to.
- **Downloads** for QGIS, ArcGIS Pro, shapefiles and CAD (DXF), with the documents if you want
  them. In QGIS and ArcGIS Pro, each object then shows its own documents.
- **Warnings** when something is missing: an incomplete levering, a netbeheerder that has not
  delivered yet, a cable without a position.

Nothing is uploaded: the page is a set of files that runs in your browser, so no server ever
receives your levering. There is no account, no cookies and no tracking. Besides the page's own
files, the only request is the background map from PDOK, which sees which area you look at, never
your levering. Switch the background off and there is none.

## Python

```text
pip install openklic
```

Works on Windows, macOS and Linux with Python 3.10 or newer, including the Python that comes with
ArcGIS Pro. It needs no other packages.

```python
import openklic

lev = openklic.read("levering.zip")                  # everything in the levering
openklic.geopackage("levering.zip", "klic.gpkg")     # for QGIS
openklic.arcgis(["a.zip", "b.zip"], "klic.zip")      # for ArcGIS Pro, several leveringen in one
openklic.shapefile("levering.zip", "klic_shp.zip")   # shapefiles
openklic.dxf("levering.zip", "klic.dxf")             # for CAD
```

Or from the command line:

```text
python -m openklic levering.zip                  # what is in it
python -m openklic --gpkg-dir out/ leveringen/   # a GeoPackage for each levering in a folder
```

More in [crates/python/README.md](crates/python/README.md).

## Rust

The same engine is three Rust crates, used straight from this repository (they are not on
crates.io):

| crate | what it does |
|---|---|
| [`openklic-imkl`](crates/imkl/README.md) | reads a levering |
| [`openklic-layers`](crates/layers/README.md) | turns it into a map: what to draw, whose it is, which documents belong to what |
| [`openklic-export`](crates/export/README.md) | writes the downloads: GeoPackage with a QGIS project or ArcGIS layer file, shapefiles, DXF, GeoJSON and the documents |

```rust
let lev = openklic_imkl::read_zip(&bytes, &openklic_imkl::Limits::default())?;
let map = openklic_layers::map(&lev);
let sources = [openklic_export::Source { levering: &lev, map: &map, leave_out: &[] }];
let dxf = openklic_export::dxf::dxf(&sources, openklic_export::Look::Clean);
```

## Can you trust it?

It was checked on 12 real leveringen (146,019 objects) against other tools that share none of its
code:

- a plain count of everything in the files: nothing is lost;
- GDAL reading the same files: every position is exactly the same;
- Kadaster's own overview PDF in each levering: the same netbeheerders, themas and contacts;
- more than a million deliberately damaged files: it never crashes or hangs.

The downloads open without errors in QGIS 3.44, ArcGIS Pro 3.6 and AutoCAD 2027. It reads IMKL
2.0, what Kadaster delivers today, older leveringen in IMKL 1.2.1, and the delivery information
of IMKL 1.5. Details in [docs/verification.md](docs/verification.md).

## Speed

A levering is on the map 0.1 to 0.8 seconds after you drop it (12 leveringen of 1.4 to 18.8 MB,
on a 2025 laptop). Kadaster's KLIC-viewer took 10 to 16 seconds for the same files on the same
laptop. Measured with [`tools/kadaster-bench.mjs`](tools/kadaster-bench.mjs); your times will
differ.

## Documentation

| | |
|---|---|
| [docs/exports.md](docs/exports.md) | what each download holds |
| [docs/records.md](docs/records.md) | what `openklic.read` gives you |
| [docs/coordinates.md](docs/coordinates.md) | coordinates (RD New) |
| [docs/design.md](docs/design.md) | how it is built, and why |
| [docs/verification.md](docs/verification.md) | how it is checked |
| [CONTRIBUTING.md](CONTRIBUTING.md) | building, testing and contributing |

## Built on

OpenKLIC reads leveringen as the IMKL specification describes them. IMKL is Geonovum's
standard, developed in the open at
[Geonovum/imkl-werkomgeving](https://github.com/Geonovum/imkl-werkomgeving). The colours and
symbols follow Geonovum's PMKL 3.0, and the background maps are PDOK's. OpenKLIC is not a
product of Kadaster.

## Licence

MIT, see [LICENSE](LICENSE). To cite OpenKLIC, see [CITATION.cff](CITATION.cff).
