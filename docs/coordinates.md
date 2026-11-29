# Coordinates

## The rule

Everything OpenKLIC exports, measures or compares is in **RD New (EPSG:28992)**, as the levering
gives it. The page draws in RD, and the basemaps it offers are PDOK's maps in EPSG:28992, so no
coordinate is ever transformed, with or without a basemap. A point clicked on the map is an RD
point.

The downloads are RD:

- the GeoPackage carries EPSG:28992, or 7415 for a layer with NAP heights;
- the DXF is in RD metres;
- the GeoJSON (from `openklic-export` and the Python package; the page does not offer it) is RD
  too, named in a `crs` member (`urn:ogc:def:crs:EPSG::28992`). RFC 7946 has
  GeoJSON in WGS84 unless the parties agree otherwise (its section 4). GDAL writes and reads the
  `crs` member, so GDAL and QGIS place the file correctly; a tool that assumes WGS84 does not.

Should a basemap ever be needed that exists only in Web Mercator, the transformation must be of
RDNAPTRANS quality (the official Dutch transformation), tested against the NSGI's own tool. The
7-parameter Helmert shift that common libraries use without grid files is off by about 0.3 m.

## Precision

Coordinates are kept as the levering gives them, in double precision. Any rounding for display is
a drawing concern and never reaches an export.

## Positions the levering cannot mean

The reader checks every position against the area RD New is defined for: the projected bounds of
EPSG:28992's area of use, "Netherlands - onshore and offshore" (x -46,786 to 284,183 m, y 306,606
to 869,003 m), with a margin of 25 km around it. The margin is there because that area ends some
6 km past the eastern border and at the tip of Limburg, and a net may run on across a border.

A position further out is kept and drawn as given. Its geometry is listed as doubtful in the
report, and the page says so on the map.

The same area catches heights read as positions. A `posList` of three numbers per position,
without `srsDimension="3"`, is read two at a time, which pairs a northing with a height (a
northing of a few metres). Such a line always has positions outside the area. When reading the
same numbers three at a time puts every position inside, the report says heights were read as
positions (`crates/imkl/src/rules.rs`).
