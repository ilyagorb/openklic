# openklic-imkl: the reading crate

Reads a Kadaster KLIC levering into records as IMKL has them. OpenKLIC's map, exports, web page
and Python package all read these records, and each makes of them what it needs. Licence MIT.

## What it does, and what it leaves alone

- **Finds the delivery files.** `GI_*.xml` is the GML; when a levering from the IMKL 1.2 to 2.0
  transition holds both `GI_…_1.xml` and `GI_…_1_V2.xml`, the `_V2` file (IMKL 2.0) is read and the
  other is named in the report's notes. With no `GI_*.xml`, a lone XML file is the delivery (IMKL
  3.0 may rename it). `LI_*.xml`, the leveringsinformatie, is read too; a levering from before 2019
  (IMKL 1.5) holds nothing else. Kadaster's `.kkv_` viewer helpers are never read or listed.
- **Refuses a hostile zip before unpacking anything** (`Limits`): too many entries, too large a
  total once unpacked, or a large entry compressed more than 200:1. The defaults are the limits
  generous for any real levering.
- **Reads the GML in one streaming pass**, one feature at a time, into `Feature` records: the
  class (local name), the `gml:id`, and every child element in document order.
- **Interprets nothing but geometry.** A codelist value stays its URL, a reference stays the id
  it names (`#` removed), a measure keeps its `uom` as written, `xsi:nil` stays nil, an empty
  element stays empty text. Nothing is renamed, joined or dropped. Geometry is parsed: Point,
  LineString, Curve (every segment), Polygon (rings kept closed), MultiSurface, MultiCurve,
  MultiPoint, Envelope, and the polygon IMKL 1.5 writes without `gml:Polygon`, in EPSG:28992 or EPSG:7415 (with NAP heights). Arcs and circles are refused
  with a message, because IMKL forbids them. So is a line or ring that gives positions in a way
  the reader does not read (`pointProperty`, `pointRep`, `coordinates`) or gives them twice (a
  `posList` beside `pos`): read without them it would be short of points, and look like any other.
  A refused geometry keeps its feature, as `unreadable` with the reason, and is an issue.
- **Reports** what it read and what it did not: features per class, attributes not kept, GML
  metadata inside geometries not kept, root elements not read, every problem (a geometry it could not read keeps its feature, and the
  property says why; a nil element or a reference that holds content all the same, which is not
  read), text and attributes on a feature element itself, and the choices it made.
- **Checks the geometry again as Kadaster checks netbeheerders' uploads** (its "Toelichting
  controles netinformatie KLIC"; `src/rules.rs`): the
  `srsName` and `srsDimension`, at most 5000 points and 3 decimals, the rings' direction, rings
  that cross themselves, holes outside their polygon, identical rings, rings not closed, curve
  segments that do not meet. A breach is counted per rule and class (`geometryRules`, explained
  in [docs/records.md](../../docs/records.md)); nothing is repaired or dropped for it. Three say a position may not be where the netbeheerder meant
  it, and those geometries are listed one by one (`doubtfulPositions`): positions more than 25 km
  outside the area RD New is defined for (EPSG:28992's area of use, the Netherlands onshore and
  offshore),
  three numbers a position read two at a time because no `srsDimension` said 3 (heights read
  as positions), and an `srsDimension` its `srsName` contradicts. Over the corpus: no doubtful
  position; 160 geometries with an exterior ring clockwise (108 of them EV areas), 5 with a hole
  counter-clockwise, 51,599 without `srsDimension`, 89 without `srsName`; nothing else.

What a cable's geometry is (its `UtilityLink`s), who owns a net (`Belanghebbende` through
`geraaktBelangBij…`), which labels a code has: that is for the reader of the records.

## Speed

Over a corpus of 12 real leveringen (IMKL 2.0, 181 MB of GML), on a Windows laptop, the best of
five runs: from the zips to the JSON text in **1.5 s**, and handed to Python as dicts and lists
(`openklic.read`) in **1.8 s**. The largest levering (300,000 elements, a 15 MB zip) takes 0.27 s
and 0.36 s. The crate decompresses the zip itself, checks a hostile zip before unpacking it, and
streams the GML a feature at a time.

## The Rust API

```rust
let lev = openklic_imkl::read_zip(&bytes, &Limits::default())?;   // or read_zip_from(file), read_dir(path), read_gml(text)
let index = lev.index();                                            // gml:id -> &Feature, for joins
for cable in lev.of_class("Elektriciteitskabel") {
    let net = cable.get("inNetwork").and_then(Property::href);
    let links: Vec<&str> = cable.all("link").filter_map(Property::href).collect();
    let name = cable.path(&["inspireId", "Identifier", "localId"]).and_then(Property::text);
}
```

`ReadError::kind()` gives a stable code (`too_many_entries`, `suspicious_compression`, …) for
callers that translate the message.

## The JSON (`to_json`): what the Python package and the command hand out

Stable: fields may be added, never renamed or removed without changing `format`.

```text
{ "format": "openklic-imkl/1",
  "packageRoot": "99S0000001_1/",            directory of the delivery files, "" at the root
  "entries": ["99S0000001_1/bronnen/...", …], every file, "/"-separated, no .kkv_
  "boundedBy": shape | null,
  "leveringsinformatie": feature | null,     the LI_*.xml root as one record
  "features": [feature, …],                  document order
  "report": { "imklVersion", "schemaLocation", "collectionId", "gmlFile", "liFile",
              "classCounts": {class: n}, "attributesNotKept": {"element@attr": n},
              "elementsNotKept": {"geometry/element": n},
              "textNotKept": {element: n},           text beside child elements
              "rootElementsNotRead": {name: n}, "issues": [{class, id, message}],
              "issuesTotal",
              "unresolvedReferences": [{class, id, property, href}],  hrefs to no gml:id
              "unresolvedReferencesTotal", "duplicateIds": {id: n},
              "geometryRules": {rule: {class: n}},  Kadaster's rules broken, src/rules.rs
              "doubtfulPositions": [{class, id, message}],  positions that cannot be meant
              "doubtfulPositionsTotal",
              "notes": [..] } }

feature  = { "class": "Waterleiding", "id"?: "nl.imkl-KL1.w1", "properties": [property, …] }
property = { "name": "pipeDiameter", "id"?: …, "uom"?: "urn:ogc:def:uom:OGC::mm",
             and exactly one of:
             "text": "110" | "href": "http://…/functional" | "nil": "unknown" or null
             | "geometry": shape | "unreadable": "why" | "elements": [property, …] }
shape    = { "type": "Point" | "LineString" | "Polygon" | "MultiPoint" | "MultiLineString"
                     | "MultiPolygon" | "Envelope",
             "coordinates": GeoJSON nesting of [x, y] or [x, y, z]
                            (Envelope: [lower, upper]),
             "epsg": 28992 | 7415 | null }
```

Coordinates are the delivery's RD New, never reprojected ([docs/coordinates.md](../../docs/coordinates.md)).

## Trying it

```bash
cargo run --release -p openklic-imkl --example read -- "$OPENKLIC_CORPUS"            # summary
cargo run --release -p openklic-imkl --example read -- --json out/ "$OPENKLIC_CORPUS" # and JSON
```
