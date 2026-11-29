# The records format

What `openklic.read` (Python), `openklic_imkl::to_json` (Rust) and the page's "Alle gegevens
(JSON)" give: every feature of a levering as IMKL has it, and a report of what the reader saw.

The format is called `openklic-imkl/1`. Fields may be added; none is renamed or removed without a
new format name.

## A feature

Every feature of the GML is kept: its class, its `gml:id`, and every child element in document
order. Nothing is renamed, joined or dropped.

```json
{"class": "Elektriciteitskabel", "id": "nl.imkl-KL1031.cable1",
 "properties": [
   {"name": "inNetwork", "href": "nl.imkl-KL1031.net1"},
   {"name": "currentStatus", "href": "http://inspire.ec.europa.eu/codelist/ConditionOfFacilityValue/functional"},
   {"name": "validFrom", "nil": "unknown"},
   {"name": "nominalVoltage", "uom": "urn:ogc:def:uom:OGC::V", "text": "230"}]}
```

A property has a `name` and exactly one of:

| field | holds |
|---|---|
| `text` | the text, exactly as written (whitespace included) |
| `href` | a codelist URL, or the `gml:id` of another feature |
| `nil` | the `nilReason` of an element marked `xsi:nil` |
| `geometry` | a geometry (below) |
| `unreadable` | why a geometry could not be read |
| `elements` | nested properties |

and, when the element has them, `uom` (unit of measure) and `id`.

## Geometry

Geometry is the one thing interpreted. It is shaped like GeoJSON (`Point`, `LineString`,
`Polygon`, `Multi…`), in the levering's own RD New coordinates, with `epsg` 28992, or 7415 where
it carries NAP heights. A geometry without any `srsName` has `epsg` null: its coordinates are RD
like the rest, but the reader does not guess what the levering left out.

## The report

The report lists what the reader saw and did not keep:

- features per class;
- attributes and elements it does not keep, with how often;
- geometries it could not read, and why;
- references to an id the levering does not hold;
- ids that occur twice;
- the checks Kadaster applies to geometry, run again, with the rules this levering breaks and
  how often (`geometryRules`, below);
- positions that cannot be meant: far outside the area RD is defined for, or heights read as
  positions (`doubtfulPositions`, below, and [coordinates.md](coordinates.md));
- the choices it made, as notes.

## Kadaster's geometry checks

Kadaster checks the geometry netbeheerders upload against the rules in its *Toelichting controles
netinformatie KLIC* (section *Geometrie*), but some breaches still get through. The reader checks
every geometry against the same rules again and counts each breach per rule and class in
`geometryRules`, as `{rule: {class: n}}`. It repairs nothing and drops nothing because of a
breach.

| key | the geometry |
|---|---|
| `srsNameMissing` | has no `srsName`; RD New is assumed |
| `srsNameSpelling` | spells its `srsName` other than `urn:ogc:def:crs:EPSG::28992` or `epsg:28992` |
| `srsDimensionMissing` | has no `srsDimension`; two numbers per position are assumed under 28992 |
| `srsDimensionContradicts` | has an `srsDimension` its `srsName` contradicts (3 under 28992, 2 under 7415) |
| `outsideRd` | has positions more than 25 km outside the area RD New is defined for |
| `heightsAsPositions` | has three numbers per position, it seems, read two at a time |
| `morePointsThan5000` | has more than 5000 positions |
| `moreDecimalsThan3` | has a number with more than three decimals |
| `ringNotClosed` | has a ring that does not end where it starts (closed by the reader) |
| `curveGap` | has a curve segment that does not start where the one before ends (joined) |
| `exteriorClockwise` | has an exterior ring that runs clockwise, seen from above (ISO 19107 wants counter-clockwise) |
| `interiorCounterClockwise` | has a hole that runs counter-clockwise |
| `ringSelfIntersects` | has a ring that crosses or touches itself |
| `interiorOutsideExterior` | has a hole with a corner outside its exterior ring |
| `identicalRings` | has two rings with the same corners |

Only three of these rules say an object may lie somewhere other than where the netbeheerder
meant it: `outsideRd`, `heightsAsPositions` and `srsDimensionContradicts`. A geometry that breaks
one of them is also listed by itself in `doubtfulPositions`, with the reason, and the page's
report lists it under "Mogelijk op een verkeerde plek" and warns on the map.

The other rules are about how the GML is written, and change nothing on the map. A missing
`srsDimension` is harmless whenever the positions come out inside RD's area: had heights been
left out of the count, `heightsAsPositions` would have caught them. A ring's direction does not
change the area it covers. These are common: over the test corpus, 51,599 geometries have no
`srsDimension` and 160 have a clockwise exterior ring (108 of them EV areas). The page leaves
them out, so that they do not alarm anyone; they stay in the records.

## IMKL versions

The reader handles IMKL 2.0 (what Kadaster delivers today), the older IMKL 1.2.1, and the
leveringsinformatie of IMKL 1.5. An IMKL version it does not know is read as far as it goes, and
the report says so.

## What a reader of the records should know

- **The background map in the levering** (`GB_<klicnummer>_<n>.png`) has no georeference: no
  world file and nothing in the GML. In every levering seen so far it covers the GML's `boundedBy`
  envelope exactly, at 1/14 m per pixel. The page draws it there.
- **A geometry far from the rest** is kept as the levering gives it, and drawn there. Anything
  that frames all of a levering's geometry frames it too.
- **XML comments** (some netbeheerders write CAD layer names in them) and namespace declarations
  are not data and are not kept.
