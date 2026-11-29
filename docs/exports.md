# The exports

What the downloads of the page, the Python package and `openklic-export` write. Every file is in
RD New (EPSG:28992), with NAP heights where the levering gives them (EPSG:7415). Nothing is
reprojected.

## One levering or many

Every export takes one levering or several:

- **together** (the default): one file. Every object keeps its `levering`, so the leveringen
  of a project travel together and each object still says where it came from;
- **apart**: a zip with a file per levering (`openklic_export::separately`).

The same leveringen always give the same bytes.

## File names

The page names a download for the day it is made, by the user's own clock: `KLIC_2026-11-28`
with the format's ending (`_qgis.zip`, `_arcgis.zip`, `_shapefile.zip`, `.dxf`,
`_documenten.zip`, `_qgis_documenten.zip`, `_arcgis_documenten.zip`; apart,
`_apart_qgis.zip` and so on). The files inside take the same name, so the QGIS zip holds
`KLIC_2026-11-28.gpkg` and `KLIC_2026-11-28.qgs`, the ArcGIS zip `KLIC_2026-11-28.gpkg` and
`KLIC_2026-11-28.lyrx`. Apart, each levering's file or folder in the zip keeps its
KLIC-meldnummer and leveringsvolgnummer (`99S0000001_1.gpkg`), so they stay told apart. Two
downloads on one day get the same name; the browser numbers the second. The group a GIS shows
the layers in, in the ArcGIS layer file and the QGIS project, is named for the leveringen
(`KLIC 99S0000001_1`, `3 KLIC-leveringen`), not for the day.

The name can be changed in the download menu, above its button, which says the file the
download will be saved as. A typed name is made one every file system takes: the characters
Windows, macOS or Linux forbid in a file name, and `;` (which would end the layer file's
connection string to the GeoPackage), become `_`; spaces and dots at its ends go; it is at
most 100 characters; a name Windows reserves for a device (`CON`, `NUL`) gets a `_`. An empty
name is the day's again. The menu stays open after a download, saying what it saved.

In the Python package, the files inside a zip are named for its leveringen: `99S0000001_1` for
one, `KLIC_<n>_leveringen` for several (`openklic_export::file_name`). In `openklic-export`, the
exports that name files inside a download (`qgis`, `arcgis`, `shapefile`, `Bundle::new`) take the name
from their caller, the page's date or `file_name`, so the engine never reads a clock and the
same leveringen under the same name give the same bytes.

## Maatvoering, annotaties and extra detailinformatie

The page's downloads leave out the netbeheerders' dimensions (`Maatvoering`), texts
(`Annotatie`) and the places a detail drawing belongs to (`ExtraDetailinfo`) unless the user
ticks them in the download menu; the map starts with them off too. The depths stay in. The
documents are not affected: `documenten` lists every document. A download with a `LEESMIJ.txt`
says what it left out. The Python package keeps everything; in `openklic-export` a `Source`
says what to leave out (`leave_out`, with `DETAILS` for these three).

## Two looks

The styled exports (QGIS, ArcGIS, shapefile, DXF) come in two looks. Both use PMKL's thema colours.

| look | what it draws |
|---|---|
| `clean` (default) | the page's look: lines in their thema colour, dashed by status; a mantelbuis as a soft band of its thema; areas lightly filled with their outline, the edge of an area with precaution requirements (EV) dashed |
| `pmkl` | Kadaster's PMKL: a mantelbuis as two lines, EV areas hatched |

## GeoPackage

GeoPackage 1.4, styled for QGIS through its `layer_styles` table, so each layer is styled when
it is dragged into QGIS. The page offers it in the QGIS download (below), beside a project; the
Python package and `openklic-export` write it alone too (`geopackage`).

**Layers.** There is one layer per IMKL class that has something to draw (`Elektriciteitskabel`,
`Kast`, `Maatvoering`). A class with points as well as lines or areas gets a layer per kind of
geometry (`Maatvoering_punt`, `Maatvoering_lijn`), because QGIS and ArcGIS take one kind per
layer. A cable's geometry is the lines of its UtilityLinks.

**Columns.** Each feature has `gml_id`, `levering`, `thema`, `netbeheerder`,
`netbeheerder_naam` and `status`, then every property of its record:

- a codelist value as its code;
- a reference as the id it names;
- a unit in a `…_uom` column beside its value;
- nested properties joined with `_`;
- a repeated property numbered (`link`, `link_2`).

**Tables without geometry.**

| table | a row per |
|---|---|
| `melding` | levering: the melding's facts |
| `netbeheerders` | belang of a netbeheerder: whom to call for net information and for damage |
| `utiliteitsnetten` | net: thema, netbeheerder, standard depth, disclaimer, number of documents |
| `documenten` | letter, precaution document or drawing: whose, on which net, which objects name it, its place in the levering (`bestand`), and in a download with the documents, where its file is, seen from the GeoPackage (`pad`) |
| `documenten_per_object` | document and object it names (`documenten` lists a document's objects in one text), with the document's name and `pad`, and `document`, its row in `documenten` |

**Relations.** A layer with `inNetwork` refers to `utiliteitsnetten`, and so does `documenten`,
by foreign keys on `levering` and the net's `gml_id`. With the GeoPackage alone in QGIS,
*Project Properties → Relations → Discover* adds them, and a feature's form then reaches its
net and the net's documents; the QGIS download's project links every object to its documents
itself (below). A key is declared only when it holds (every net unique, every net named
present), because QGIS refuses edits under a key it cannot check.

## QGIS

The QGIS download is a zip with the GeoPackage, a project (`.qgs`) beside it, and a
`LEESMIJ.txt`. Unzip it and open the project. It holds a group with every layer, styled as the
GeoPackage's `layer_styles` styles them, in the order the ArcGIS layer file lists them, and a
group `Tabellen` with the tables, read-only. The layers' sources are relative
(`./<name>.gpkg|layername=<table>`), so the two files move together.

**An object's documents** are relations in the project, which QGIS shows at the foot of the
object's form: `Bij dit object` (to `documenten_per_object`, on `levering` and the object's
`gml_id`, for a layer whose objects a document names), `Geleverd bij dit net` (to `documenten`,
on `levering` and the net column) and `Alle documenten van deze netbeheerder` (on `levering` and
`netbeheerder`). A relation matches equal values only, which is why `documenten_per_object`
exists. A form lists a layer's relations by their id, so the ids carry that order
(`<layer>_documenten_1_object`, `_2_net`, `_3_netbeheerder`). Which document lands in which
list is the netbeheerder's choice in the levering, and it differs between them; the third list
holds them all. In the corpus a cable rarely names a document itself; its net's list holds the
profile sketches of drillings, its netbeheerder's the letters and eisen voorzorgsmaatregelen
too. The columns the relations match on (`levering`, `netbeheerder`, `net`, `object`) are
shown as text in a document's form: QGIS would otherwise show each as a reference to one
parent, the first relation's.

**Opening them**, in a download with the documents: in a document's own form `pad` is a link to
its file, relative to the project's folder, so it holds wherever the zip was unpacked (in a
table and in Identify Results it is text).

Each download's `LEESMIJ.txt` is short: the steps to open it and to reach an object's documents,
with QGIS's and ArcGIS's tools and menus named in English, as the sector runs them. The page's
info button beside "Met de documenten" shows the same steps as slides. The project is written
by `crates/export/src/qgs.rs`; `tools/verify/open_qgis_project.py` opens one in QGIS and checks
every layer, relation and `pad`.

A coordinate system is written as its WKT, and the project says `ProjectionsEnabled`: QGIS 3.44
reads no project CRS without either.

## ArcGIS Pro

ArcGIS reads no style from a GeoPackage, so the ArcGIS download is a zip with the GeoPackage, a
layer file (`.lyrx`) beside it, and a `LEESMIJ.txt`. Unzip it and drag the `.lyrx` onto a map.

The layer file holds a group layer whose layers point at the GeoPackage, each with a unique value
renderer on `thema` and `status` and label classes for the texts.

**An object's documents** are in its pop-up, below its fields, in the page's three groups: those
that name the object, those on its net, and the rest of its netbeheerder's, each with where its
file is. An Arcade expression in the layer file reads them from `documenten` in the GeoPackage
(`crates/export/src/documents.arcade`). ArcGIS Pro reads no relationship class from a
GeoPackage, and a pop-up cannot link to a file beside it (Pro builds the pop-up in a temporary
folder), so the files are named, not linked.

Each layer also relates to its net, that net's documents and its netbeheerder's documents:
select objects, then *Related Data* in the attribute table's menu or on the Data tab. ArcGIS
opens the related table the first time and afterwards only changes its selection; most nets
have no documents of their own (76 of 399 in the corpus), so a net's documents are often none.
A relate takes one field, so in a file of several leveringen it also finds those of the other
leveringen that hold the same net or netbeheerder; the column `levering` tells them apart. The
`LEESMIJ.txt` names Related Data in one line and says the column `levering` when there are several
leveringen; the pop-up is the easier way in.

Attachments, which ArcGIS Online shows as clickable documents, are not made. They need a file
geodatabase, which the page cannot write. Attached to each object, a document is stored once per
object: on twelve real leveringen the documents (146 MB) would grow to 4.9 GB with only those
that name an object and its net's, and to 31.5 GB with all of a netbeheerder's, as the pop-up
lists them. Stored once and linked, they would add a step for little over the pop-up.

## Shapefile

A zip with a shapefile per layer of the GeoPackage (`.shp`, `.shx`, `.dbf`, `.prj` in RD New,
`.cpg` saying UTF-8), the same columns in the same order, and a `LEESMIJ.txt`.

- **QGIS**: a `.qml` beside each shapefile holds its style, which QGIS applies when it opens the
  layer.
- **ArcGIS Pro**: one layer file (`.lyrx`) adds every layer, styled, as the ArcGIS download does.
- **Field names** are at most 10 characters (dBASE). The joins get names of their own
  (`nb_code`, `nb_naam`); a longer column is cut to 10 and numbered where that
  would name two. Both styles give every field its full name as its alias.
- **What a shapefile cannot hold**, which the note counts: a text longer than 254 bytes is cut;
  spaces at a text's start or end are not read back; an empty text and an absent value are the
  same; a layer has at most 255 columns; and there are no tables without geometry, so the
  netbeheerders, nets and documents are in the GeoPackage only.

## DXF (CAD)

DXF R2004 (`AC1018`) in RD metres.

- **Layers** are named for what a CAD user switches: `KLIC Laagspanning`, `KLIC Laagspanning
  mantelbuis`, with `(geprojecteerd)` and `(buiten gebruik)` variants dashed, and a layer per
  kind without a thema colour (`KLIC Annotatie`, `KLIC Diepte`, the request's areas).
- Lines are LWPOLYLINEs, areas closed LWPOLYLINEs, texts TEXT at the levering's anchor and angle.
- Black is colour 7, which CAD shows white on its dark background.
- The attributes are not in the DXF; they are in the GeoPackage.

## GeoJSON

Written by `openklic-export` (`geojson::geojson`) and the Python package (`openklic.geojson`),
not offered by the page: a web tool that expects WGS84 misplaces it, and the GeoPackage serves
every GIS better.

One FeatureCollection, a feature per row of the GeoPackage's layers, with the same properties plus
`laag` and `klasse`. The coordinates are RD New, and the file says so in a `crs` member
(`urn:ogc:def:crs:EPSG::28992`), as GDAL writes and reads it. RFC 7946 assumes WGS84, so a tool
that ignores the `crs` member places the data wrongly.

## The documents

The letters, precaution documents and drawings, and the levering's own files (its overview
`LI_*.pdf`, Kadaster's start page and background map). They come as a zip of their own, or as a
folder `documenten` beside the GeoPackage of the QGIS and ArcGIS downloads ("met de documenten").

Two layouts:

- **geordend** (the default), as the page's document viewer groups them: a folder per
  netbeheerder with `Eisen voorzorgsmaatregelen`, `Brieven en bijlagen` and a folder per net,
  and the levering's own files in `Bij de levering`. Kadaster's prefix
  `nl.imkl-<code>_<klicnummer>.` is taken off the file names;
- **zoals in de levering**: each file at its path in the levering.

File names are ones Windows can create and short enough to unpack; none overwrites another. Each
file is copied as the levering's zip holds it, still compressed, with its checksum. A
`LEESMIJ.txt` explains the layout and names every document the levering refers to but does not
contain. Kadaster's `.kkv_` viewer helpers and the levering's XML are never included.
