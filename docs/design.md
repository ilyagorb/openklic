# How OpenKLIC is built, and why

OpenKLIC turns a Kadaster KLIC levering into something you can look at and use. It is meant to
run for years without anyone looking after it, so most choices below favour what keeps working
when nobody is watching.

## One engine, three faces

There is one engine, written in Rust, and three ways to use it:

- **the web page**: the engine compiled to WebAssembly, running in a worker in your browser;
- **the Python package** `openklic`: the same engine as a native extension, one wheel per platform;
- **the Rust crates**, for your own program.

The page you try and the library you build on give the same answer, because they are the same
code. There is no hosted API: running one would cost money and would mean receiving other
people's leveringen, which is exactly what this tool avoids.

The engine is three crates:

| crate | job |
|---|---|
| `openklic-imkl` (`crates/imkl`) | reads a levering into records, as IMKL has them, and reports what it saw but did not keep |
| `openklic-layers` (`crates/layers`) | joins the records into what a map draws: per feature its kind, thema, netbeheerder, status and geometry; the netbeheerders and their contacts; the documents and what they belong to |
| `openklic-export` (`crates/export`) | writes the GeoPackage with a QGIS project or an ArcGIS Pro layer file, shapefiles, DXF, GeoJSON and the documents |

`crates/python` and `crates/wasm` are thin layers over these that turn their results into Python
objects and JavaScript values.

Rust was chosen because the reader must stream (a levering's GML can be hundreds of megabytes),
must survive damaged input without crashing, and must run unchanged natively and in a browser.

## The levering never leaves the user's machine

- The page uploads nothing. It has no server side, no analytics and no cookies, and it loads
  no fonts or scripts from elsewhere. Every dependency is bundled.
- The welcome page makes no request outside its own site. Once a levering is open, the map shows
  PDOK's topografie, muted, as a faint background. PDOK then sees which area is being looked at,
  never the levering. Every other basemap is the user's choice, and "Geen" turns it off.
- A content security policy in the page allows only its own files, PDOK's images, and frames
  from `blob:` (a PDF from the levering).

## Maps are keyless

Only basemaps that need no key and no account are offered: PDOK's maps in RD, and the background
map Kadaster puts in the levering itself (drawn without any request). A basemap that fails to
load is a note on the map, never a broken page. A tile service that needs a key can turn into
"API KEY REQUIRED" images without warning, so none is used.

## RD is the truth

Everything exported, measured or compared is in RD New (EPSG:28992), as the levering gives it.
The page draws in RD, and PDOK serves its basemaps in RD, so no coordinate is ever transformed.
See [coordinates.md](coordinates.md).

## Honest data

Nothing the levering says is dropped silently. What the engine does not understand (an IMKL
version, an element, a code) is kept as it is written, or listed and counted in the reading
report. Unknown depth is empty, never zero. What the levering lacks (an incomplete levering, a
netbeheerder that has not delivered, a missing document, an object that may lie elsewhere) is said
on the map. Objects not drawn, or drawn short, are listed in the levering's reading report, which
then opens by itself, each a link to what the map shows of it; a warning on the map about them was
taken for a fault of the page. A cable drawn short also says so in its own panel.

The page shows a codelist value by its Dutch label, from lists bundled with it
(`web/js/codelists.js`, made from Geonovum's register by `tools/codelists.mjs`), so nothing is
looked up online; an unknown code shows as itself. The records and the exports keep the code as
the levering writes it.

## The page

- **No map library.** The page has its own renderer in RD (`web/js/map.js`). A project is a few
  kilometres across, and RD is a flat metric grid, so drawing needs no projection. A library such
  as MapLibre would bring Web Mercator, a style language, a build step and a dependency that
  changes every year.
- **WebGL2 for the network, Canvas 2D for the rest.** Lines and areas are uploaded to the GPU
  once (`web/js/gl.js`), so a frame while the map moves costs the same whatever the number of
  features. Points, symbols and texts are drawn with Canvas 2D on a layer above it, where a view
  holds few of them. Without WebGL2, Canvas 2D draws everything.
- **The engine in a worker.** The worker holds every open levering (`crates/wasm`,
  `web/js/worker.js`) and hands the main thread all positions once, as typed arrays. The main
  thread only draws, so opening a large levering never freezes the page. The engine keeps no zip:
  the page holds the files the user chose and hands one over again when a document is opened.
- **One WebAssembly module**, with SQLite and every export in it. The exports work on the
  leveringen already read, so nothing is read twice.
- **No framework, no bundler, no CDN.** Plain ES modules, served as they are. Every word the page
  shows is in `web/js/strings.js`, so a translation is one file.
- **The look.** A line is its thema colour (Geonovum's PMKL 3.0 colours), dashed when it is planned
  or out of use, and a point is then white inside its colour. A mantelbuis is a soft band of its
  thema under the cables it carries. An area is
  lightly filled with its outline. From PMKL the page also takes when each kind shows (by
  zoom level), the drawing order, and the symbols for depths, dimensions and annotations. The
  downloads for QGIS, ArcGIS and CAD carry the same look, or PMKL's own if the user picks it.
- **Light theme.** An orange accent on white with neutral greys, and the system's own fonts.
- **Dutch.** The interface is Dutch, the language of the sector it serves. Code, comments and
  documentation are English.

## The documents

A levering holds letters, precaution documents (eisen voorzorgsmaatregelen) and drawings. Each
belongs to one of three things: an object that names it, the net the object lies in, or the
netbeheerder as a whole. The page shows a feature's documents in those three groups. The
downloads can include the files, laid out the same way or as in the levering, with a
`LEESMIJ.txt` that names any document the levering refers to but does not contain. Kadaster's
`.kkv_` files are helpers for its own viewer and are never read or copied.

## Built on

OpenKLIC reads leveringen as the IMKL specification describes them. IMKL is Geonovum's
standard, developed in the open at
[Geonovum/imkl-werkomgeving](https://github.com/Geonovum/imkl-werkomgeving). The drawing follows
Geonovum's PMKL 3.0, the codelists' labels come from Geonovum's register, and the basemaps are
PDOK's. OpenKLIC is not a product of Kadaster.
