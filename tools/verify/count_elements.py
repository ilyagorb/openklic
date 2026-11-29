"""The count check of docs/verification.md: nothing silently lost.

A deliberately dumb scan of the raw GML, with no IMKL knowledge, counts what is there; the same
counts are then computed from the engine's JSON, and every count must match or be explained to
the exact number. The scan knows only XML and the handful of GML geometry element names below,
so a mistake in the engine's reading cannot be repeated here by sharing its logic.

What is counted, per levering (the GML `GI_*.xml`, and the leveringsinformatie `LI_*.xml` read as
one record whose class is its root element):

- features per class (each child of a `featureMember`/`featureMembers` under the root);
- every element below a feature, keyed by its path of local names from the feature
  (`Waterleiding/inspireId/Identifier/localId`), until a GML geometry element is reached: that
  element itself is counted (`.../ligging/Point`), and inside it only the number of coordinate
  numbers in every `pos`/`posList`/`lowerCorner`/`upperCorner`;
- the attributes the engine keeps on a property (`gml:id`, `xlink:href`, `xsi:nil`, `nilReason`,
  `uom`), per path, with a checksum of their values, and every other attribute keyed
  `element@attr` as the engine's report keys `attributesNotKept`;
- the text of every leaf, per path, as a count and a checksum of the exact value (the engine keeps
  a leaf's text exactly as written);
- inside a geometry, every element that is not part of GML's coordinate structure
  (`GML_STRUCTURE`; e.g. `gml:name`, `gml:metaDataProperty`), keyed `<geometry>/<element>` as the
  engine's report keys `elementsNotKept`.

An element that holds `gml:exterior` itself is a polygon written without a `gml:Polygon` element
(IMKL 1.5's leveringsinformatie writes its `Locatie` so); it is counted as a Polygon geometry.

The engine keeps a geometry as GeoJSON: only its type survives, not the element name, so a
geometry key is written with the GeoJSON type the element becomes (`Curve` -> `LineString`,
`Surface` -> `Polygon`, `MultiCurve` -> `MultiLineString`, `MultiSurface` -> `MultiPolygon`); the
raw element names behind each key are listed beside it.

Two differences are expected and counted in the raw scan so that they can be explained exactly:
a `Curve` whose consecutive `LineStringSegment`s share an end point is one line in the engine,
the shared point kept once ((N-1) x dims numbers fewer for N segments that all join); and a ring
delivered unclosed is closed by the engine (dims numbers more). Everything else must match.

Usage (Git Bash, from the repository root; any Python 3.9+ with only the standard library):

    python tools/verify/count_elements.py --engine-json DIR [--out FILE] [--only NAME ...]

The corpus is found through OPENKLIC_CORPUS, the unpacked meldingen through OPENKLIC_MELDINGEN.
Real deliveries are read in place and never copied; the result JSON must be written outside
this repository.
"""

import argparse
import hashlib
import json
import os
import sys
import tempfile
import time
import xml.etree.ElementTree as ET
import zipfile
from collections import Counter, defaultdict


# GML geometry elements: once one is reached, only coordinate numbers are counted below it.
GEOMETRY = {
    "Point", "LineString", "Curve", "Polygon", "Surface", "MultiSurface", "MultiPolygon",
    "MultiCurve", "MultiLineString", "MultiPoint", "Envelope",
}
# What each becomes in the engine's GeoJSON-shaped output (it keeps the type, not the element).
GEOJSON_TYPE = {
    "Point": "Point", "LineString": "LineString", "Curve": "LineString",
    "Polygon": "Polygon", "Surface": "Polygon", "MultiSurface": "MultiPolygon",
    "MultiPolygon": "MultiPolygon", "MultiCurve": "MultiLineString",
    "MultiLineString": "MultiLineString", "MultiPoint": "MultiPoint", "Envelope": "Envelope",
}
COORDINATES = {"pos", "posList", "lowerCorner", "upperCorner"}
# The elements GML builds a geometry's coordinates from. Anything else met inside a geometry
# (gml:name, gml:description, gml:metaDataProperty, ...) is not coordinates, and is counted as
# `<geometry element>/<element>` against the engine's report key `elementsNotKept`.
GML_STRUCTURE = GEOMETRY | COORDINATES | {
    "segments", "LineStringSegment", "exterior", "interior", "LinearRing", "Ring",
    "curveMember", "curveMembers", "surfaceMember", "surfaceMembers", "polygonMember",
    "lineStringMember", "pointMember", "pointMembers", "patches", "PolygonPatch",
}
# Attributes that only describe a geometry's coordinates; inside a geometry they are not counted.
GEOMETRY_ATTRS = {"srsName", "srsDimension", "axisLabels", "uomLabels", "count"}

GML_PREFIX = "http://www.opengis.net/gml"  # 3.1 and 3.2 both start so
XLINK = "http://www.w3.org/1999/xlink"
XSI = "http://www.w3.org/2001/XMLSchema-instance"


def split(tag):
    """(namespace, local name) of an ElementTree tag or attribute key."""
    if tag[:1] == "{":
        ns, _, local = tag[1:].partition("}")
        return ns, local
    return "", tag


def local(tag):
    return split(tag)[1]


def h64(key, value):
    """A 64-bit hash of a keyed value; per-key sums of these compare two multisets of values."""
    d = hashlib.blake2b(f"{key}\x00{value}".encode("utf-8", "surrogatepass"), digest_size=8)
    return int.from_bytes(d.digest(), "little")


MASK = (1 << 64) - 1


class Tally:
    """Counts by key, and per-key sums of value hashes."""

    def __init__(self):
        self.n = Counter()
        self.hsum = defaultdict(int)

    def add(self, key, value=None, k=1):
        self.n[key] += k
        if value is not None:
            self.hsum[key] = (self.hsum[key] + h64(key, value)) & MASK


def dims_from(attrib, inherited):
    """How many numbers a position has: srsDimension if given, else 3 for EPSG:7415 (RD + NAP).
    Only needed to tell where one position ends, for the join and ring-closure accounting."""
    d = attrib.get("srsDimension")
    if d in ("2", "3"):
        return int(d)
    srs = attrib.get("srsName")
    if srs is not None:
        return 3 if srs.rstrip().endswith("7415") else 2
    return inherited


# --- the raw scan -------------------------------------------------------------------------------


class Frame:
    __slots__ = ("local", "path", "geom", "dims", "shadow", "href", "nil", "nil_reason",
                 "numbers", "parts", "attrib", "srs_attrs", "implicit", "foreign")

    def __init__(self, local_name, path, geom=None, dims=2, shadow=False, attrib=None):
        self.local = local_name
        self.attrib = attrib or {}
        self.srs_attrs = None     # srsName/srsDimension on an element outside a geometry
        # The geometry key of an element that holds gml:exterior itself: a polygon written as
        # the property, without a gml:Polygon element (IMKL 1.5's leveringsinformatie does so).
        self.implicit = None
        self.foreign = False      # inside a geometry, below an element that is not coordinates
        self.path = path
        self.geom = geom          # the geometry key this element is inside, or None
        self.dims = dims
        self.shadow = shadow      # below an element whose href or nil hides its content
        self.href = False
        self.nil = False
        self.nil_reason = None
        self.numbers = None       # coordinate numbers collected for joins and rings
        self.parts = None         # LineStringSegment number lists of a Curve


class RawScan:
    """Walks one XML document and tallies it. `record_root` reads the whole document as one
    record (the leveringsinformatie); otherwise the root is a feature collection."""

    def __init__(self):
        self.t = Tally()
        self.not_kept = Counter()           # element@attr outside geometries
        self.not_kept_paths = Counter()     # path@attr, for the detail
        self.geom_attrs = Counter()         # element@attr inside geometries (not compared)
        self.geom_names = Counter()         # raw element name behind each geometry key
        self.inner = Counter()              # element names met inside geometries
        self.root_attrs = Counter()
        self.root_children = Counter()
        self.member_attrs = Counter()
        self.empty_members = 0
        self.shadow = Counter()             # keys hidden by href/nil on an ancestor
        self.lost = Counter()               # things the engine cannot keep, by kind@path
        self.comments = 0
        self.joins = Counter()              # numbers a Curve's shared end points account for
        self.unclosed = Counter()           # numbers the engine adds when it closes a ring
        self.curves = Counter()             # Curves by segment count
        self.segment_gaps = 0               # consecutive segments that do not share a point
        # srsName/srsDimension outside a geometry: on a property wrapping one geometry (the
        # engine reads it as that geometry's srs) or elsewhere (where the engine reads it into a
        # field it then drops).
        self.padded = Counter()             # leaf texts with leading/trailing whitespace
        self.geom_elements_not_coords = Counter()  # `<geometry>/<element>`, see GML_STRUCTURE
        self.implicit_polygons = Counter()  # paths of elements that hold gml:exterior directly
        self.srs_wrap = Counter()
        self.srs_drop = Counter()
        self.srs_drop_paths = Counter()
        self.features = 0

    def add(self, key, value=None, k=1, shadow=False):
        """Counts a key; when an ancestor's href or nil hides it from the engine, notes that too,
        so the expected engine count is exact."""
        self.t.add(key, value, k)
        if shadow:
            self.shadow[key] += k

    # Attributes of an element outside geometries.
    def _attributes(self, el, fr):
        sh = fr.shadow
        for k, v in el.attrib.items():
            ns, name = split(k)
            if name == "id" and ns.startswith(GML_PREFIX):
                self.add(f"A {fr.path}@id", v, shadow=sh)
            elif name == "href" and ns == XLINK:
                fr.href = True
                # The engine removes one leading '#' from a local reference (documented).
                self.add(f"A {fr.path}@href", v[1:] if v.startswith("#") else v, shadow=sh)
                if v.startswith("#"):
                    self.lost[f"info: href with leading # (removed by design)@{fr.path}"] += 1
            elif name == "nil" and ns == XSI:
                if v in ("true", "1"):
                    fr.nil = True
                    self.add(f"A {fr.path}@nil", shadow=sh)
                else:
                    # xsi:nil="false" says nothing; the engine lists it as not kept
                    self.not_kept[f"{fr.local}@nil"] += 1
                    self.not_kept_paths[f"{fr.path}@nil"] += 1
            elif name == "nilReason" and ns == "":
                fr.nil_reason = v
            elif name == "uom" and ns == "":
                self.add(f"A {fr.path}@uom", v, shadow=sh)
            elif name in ("srsName", "srsDimension") and ns == "":
                # Decided at the element's end, when it is known whether it wraps a geometry.
                fr.srs_attrs = (fr.srs_attrs or []) + [name]
            else:
                self.not_kept[f"{fr.local}@{name}"] += 1
                self.not_kept_paths[f"{fr.path}@{name}"] += 1
        if fr.nil_reason is not None:
            if fr.nil:
                self.add(f"A {fr.path}@nilReason", fr.nil_reason, shadow=sh)
            else:
                # a nilReason on a value that is not nil: listed by the engine as not kept
                self.not_kept[f"{fr.local}@nilReason"] += 1
                self.not_kept_paths[f"{fr.path}@nilReason"] += 1
        if fr.nil and fr.href:
            self.lost[f"xsi:nil and xlink:href together (href hidden)@{fr.path}"] += 1

    def scan(self, stream, record_root=False):
        """Reads one document. With `record_root`, the root element is the one record (the
        leveringsinformatie); otherwise every child of a featureMember(s) is a record."""
        stack = []          # Frames of the current record, outermost first
        depth = 0           # element depth in the document: root = 1
        skip_until = None   # depth of a root child that is not read
        root = None
        in_member = False
        for ev, el in ET.iterparse(stream, events=("start", "end", "comment")):
            if ev == "comment":
                self.comments += 1
                continue
            if ev == "start":
                depth += 1
                if skip_until is not None:
                    continue
                if depth == 1:
                    root = el
                    for k in el.attrib:
                        self.root_attrs[local(k)] += 1
                    if record_root:
                        self._record(el, stack)
                    continue
                if record_root:
                    self._start(el, stack)
                elif depth == 2:
                    name = local(el.tag)
                    self.root_children[name] += 1
                    if name in ("featureMember", "featureMembers"):
                        in_member = True
                        for k in el.attrib:
                            self.member_attrs[f"{name}@{local(k)}"] += 1
                    elif name == "boundedBy":
                        fr = Frame("boundedBy", "(root)/boundedBy", attrib=el.attrib)
                        self.add(f"E {fr.path}")
                        self._attributes(el, fr)
                        stack.append(fr)
                    else:
                        skip_until = depth
                elif depth == 3 and in_member:
                    self._record(el, stack)
                else:
                    self._start(el, stack)
            else:
                if skip_until is not None:
                    if depth == skip_until:
                        skip_until = None
                    depth -= 1
                    continue
                if record_root or depth >= 3 or (depth == 2 and stack):
                    self._end(el, stack)
                if not record_root and depth == 2:
                    if local(el.tag) in ("featureMember", "featureMembers") and len(el) == 0:
                        self.empty_members += 1
                    in_member = False
                    # Nothing of a finished member is needed again: keep memory flat.
                    root.clear()
                depth -= 1

    def _record(self, el, stack):
        """A feature, or the leveringsinformatie's root: the start of a record."""
        self.features += 1
        fr = Frame(local(el.tag), local(el.tag), attrib=el.attrib)
        self.add(f"C {fr.path}")
        self._attributes(el, fr)
        stack.append(fr)

    def _geometry_attributes(self, el, name):
        for k, v in el.attrib.items():
            ns, a = split(k)
            if a in GEOMETRY_ATTRS or (a == "id" and ns.startswith(GML_PREFIX)):
                self.geom_attrs[f"{name}@{a}"] += 1
            else:
                # Anything else inside a geometry is listed with its value, for a person to judge.
                self.geom_attrs[f"{name}@{a}={v}"] += 1

    def _start(self, el, stack):
        parent = stack[-1]
        name = local(el.tag)
        shadow = parent.shadow or parent.href or parent.nil
        if parent.geom is not None and (parent.foreign or name not in GML_STRUCTURE):
            # Inside a geometry but not coordinates: the outermost such element is counted.
            if not parent.foreign:
                self.geom_elements_not_coords[f"{parent.local}/{name}"] += 1
            fr = Frame(name, parent.path, geom=parent.geom, dims=parent.dims, shadow=shadow)
            fr.foreign = True
            stack.append(fr)
            return
        if (parent.geom is None and parent.implicit is None and name == "exterior"
                and split(el.tag)[0].startswith(GML_PREFIX)):
            # A gml:exterior directly in a property: the property is itself the polygon.
            parent.implicit = f"{parent.path}/Polygon"
            self.add(f"G {parent.implicit}", shadow=shadow)
            self.geom_names[f"{parent.path} (holds gml:exterior itself)"] += 1
            self.implicit_polygons[parent.path] += 1
        if parent.geom is None and parent.implicit is not None:
            # A child of a property that is itself a polygon: inside that geometry.
            self.inner[name] += 1
            self._geometry_attributes(el, name)
            fr = Frame(name, parent.path, geom=parent.implicit,
                       dims=dims_from(el.attrib, dims_from(parent.attrib, 2)), shadow=shadow)
            if name == "LinearRing":
                fr.numbers = []
            stack.append(fr)
            return
        if parent.geom is not None:
            # Inside a geometry: only structure names and coordinate numbers.
            self.inner[name] += 1
            self._geometry_attributes(el, name)
            fr = Frame(name, parent.path, geom=parent.geom,
                       dims=dims_from(el.attrib, parent.dims), shadow=shadow)
            if name in ("LineStringSegment", "LinearRing"):
                fr.numbers = []
            elif name == "Curve":
                fr.parts = []
            stack.append(fr)
            return
        if name in GEOMETRY:
            gkey = f"{parent.path}/{GEOJSON_TYPE[name]}"
            self.add(f"G {gkey}", shadow=shadow)
            self.geom_names[f"{parent.path}/{name}"] += 1
            self._geometry_attributes(el, name)
            # A srsName on the wrapping property applies to the geometry inside it.
            inherited = dims_from(parent.attrib, 2)
            fr = Frame(name, parent.path, geom=gkey, dims=dims_from(el.attrib, inherited),
                       shadow=shadow)
            if name == "Curve":
                fr.parts = []
            stack.append(fr)
            return
        path = f"{parent.path}/{name}"
        fr = Frame(name, path, shadow=shadow, attrib=el.attrib)
        self.add(f"E {path}", shadow=shadow)
        self._attributes(el, fr)
        stack.append(fr)

    def _end(self, el, stack):
        fr = stack.pop()
        name = fr.local
        if fr.foreign:
            return
        if fr.geom is not None:
            if name in COORDINATES:
                nums = (el.text or "").split()
                self.add(f"N {fr.geom}", k=len(nums), shadow=fr.shadow)
                # Hand the numbers up to the segment or ring that holds them.
                parent = stack[-1] if stack else None
                if parent is not None and parent.numbers is not None:
                    try:
                        parent.numbers.extend(float(x) for x in nums)
                    except ValueError:
                        self.lost[f"not a number in {name}@{fr.path}"] += 1
            elif name == "LineStringSegment":
                curve = next((f for f in reversed(stack) if f.parts is not None), None)
                if curve is not None:
                    curve.parts.append((fr.numbers, fr.dims))
            elif name == "LinearRing":
                nums, d = fr.numbers, fr.dims
                if len(nums) >= 2 * d and nums[:d] != nums[-d:]:
                    self.unclosed[fr.geom] += d
            elif name == "Curve":
                parts = fr.parts
                self.curves[len(parts)] += 1
                for (a, da), (b, _db) in zip(parts, parts[1:]):
                    if len(a) >= da and len(b) >= da and a[-da:] == b[:da]:
                        self.joins[fr.geom] += da
                    else:
                        self.segment_gaps += 1
            elif name == "Ring":
                self.lost[f"gml:Ring (curve members; join not accounted)@{fr.path}"] += 1
            if len(el) == 0 and name not in COORDINATES and (el.text or "").strip():
                self.lost[f"text in geometry element {name}@{fr.path}"] += 1
            return
        if fr.srs_attrs:
            wraps = (len(el) == 1 and local(el[0].tag) in GEOMETRY) or fr.implicit is not None
            for a in fr.srs_attrs:
                if wraps:
                    self.srs_wrap[f"{name}@{a}"] += 1
                else:
                    self.srs_drop[f"{name}@{a}"] += 1
                    self.srs_drop_paths[f"{fr.path}@{a}"] += 1
        # Outside geometries: leaves have text; elements with children must not.
        if len(el) > 0:
            if (el.text or "").strip() or any((c.tail or "").strip() for c in el):
                self.lost[f"text beside child elements (mixed content)@{fr.path}"] += 1
            if fr.href:
                self.lost[f"xlink:href with child elements (children hidden)@{fr.path}"] += 1
            elif fr.nil:
                self.lost[f"xsi:nil with child elements (children hidden)@{fr.path}"] += 1
        else:
            # The engine keeps a leaf's text exactly as written, so the exact text is compared;
            # T0 holds leaves with no visible text (empty or only whitespace).
            text = el.text or ""
            if fr.href or fr.nil:
                if text.strip():
                    kind = "xsi:nil" if fr.nil else "xlink:href"
                    self.lost[f"{kind} with text (text hidden)@{fr.path}"] += 1
            else:
                if text != text.strip():
                    self.padded[fr.path] += 1
                self.add(f"{'T' if text.strip() else 'T0'} {fr.path}", text, shadow=fr.shadow)



# --- the engine's JSON, tallied the same way ----------------------------------------------------


def count_numbers(coords):
    if isinstance(coords, (int, float)):
        return 1
    return sum(count_numbers(c) for c in coords)


class EngineTally:
    def __init__(self):
        self.t = Tally()
        self.geom_ids = 0
        self.padded = Counter()
        self.epsg = Counter()
        self.features = 0

    def record(self, rec):
        self.features += 1
        path = rec["class"]
        self.t.add(f"C {path}")
        if "id" in rec:
            self.t.add(f"A {path}@id", rec["id"])
        self.props(rec.get("properties", []), path)

    def props(self, props, path):
        for p in props:
            name = p["name"]
            if "geometry" in p or "unreadable" in p:
                if name in GEOMETRY:
                    # The property is the geometry element itself.
                    base = path
                    if "id" in p:
                        self.geom_ids += 1
                else:
                    base = f"{path}/{name}"
                    self.t.add(f"E {base}")
                    if "id" in p:
                        self.t.add(f"A {base}@id", p["id"])
                    if "uom" in p:
                        self.t.add(f"A {base}@uom", p["uom"])
                if "geometry" in p:
                    g = p["geometry"]
                    gkey = f"{base}/{g['type']}"
                    self.t.add(f"G {gkey}")
                    self.t.add(f"N {gkey}", k=count_numbers(g["coordinates"]))
                    self.epsg[g.get("epsg")] += 1
                else:
                    self.t.add(f"G {base}/?unreadable")
                continue
            ppath = f"{path}/{name}"
            self.t.add(f"E {ppath}")
            if "id" in p:
                self.t.add(f"A {ppath}@id", p["id"])
            if "uom" in p:
                self.t.add(f"A {ppath}@uom", p["uom"])
            if "href" in p:
                self.t.add(f"A {ppath}@href", p["href"])
            elif "nil" in p:
                self.t.add(f"A {ppath}@nil")
                if p["nil"] is not None:
                    self.t.add(f"A {ppath}@nilReason", p["nil"])
            elif "text" in p:
                text = p["text"]
                if text != text.strip():
                    self.padded[ppath] += 1
                self.t.add(f"{'T' if text.strip() else 'T0'} {ppath}", text)
            elif "elements" in p:
                self.props(p["elements"], ppath)


# --- inputs -------------------------------------------------------------------------------------


def pick(names):
    """The delivery files by name only: GI_*.xml (the _V2 one when there are two), LI_*.xml."""
    base = lambda n: n.replace("\\", "/").rsplit("/", 1)[-1].lower()  # noqa: E731
    gi = sorted(n for n in names if base(n).startswith("gi_") and base(n).endswith(".xml"))
    li = sorted(n for n in names if base(n).startswith("li_") and base(n).endswith(".xml"))
    v2 = [n for n in gi if base(n).endswith("_v2.xml")]
    gml = (v2 or gi or [None])[0]
    return gml, (li[0] if li else None), [n for n in gi if n != gml]


def inputs(corpus, meldingen):
    """(name, kind, path) for every corpus zip and every melding folder holding GI_/LI_ files."""
    out = []
    if corpus and os.path.isdir(corpus):
        for f in sorted(os.listdir(corpus)):
            if f.lower().endswith(".zip"):
                out.append((f[:-4], "zip", os.path.join(corpus, f)))
    if meldingen and os.path.isdir(meldingen):
        for d in sorted(os.listdir(meldingen)):
            p = os.path.join(meldingen, d)
            if os.path.isdir(p) and any(
                x.lower().startswith(("gi_", "li_")) and x.lower().endswith(".xml")
                for x in os.listdir(p)
            ):
                out.append((d, "dir", p))
    return out


class Source:
    """Opens the delivery files of a zip or a folder for reading, never for writing."""

    def __init__(self, kind, path):
        self.kind, self.path = kind, path
        if kind == "zip":
            self.zip = zipfile.ZipFile(path)
            self.names = [n for n in self.zip.namelist() if not n.endswith("/")]
        else:
            self.names = []
            for dirpath, _dirs, files in os.walk(path):
                for f in files:
                    rel = os.path.relpath(os.path.join(dirpath, f), path).replace("\\", "/")
                    self.names.append(rel)

    def open(self, name):
        if self.kind == "zip":
            return self.zip.open(name)
        return open(os.path.join(self.path, name), "rb")


# --- comparison ---------------------------------------------------------------------------------


def total(counter, prefix):
    return sum(v for k, v in counter.items() if k.startswith(prefix))


def compare(raw, eng):
    """Every key of either side; returns rows of (key, raw, engine, expected, verdict)."""
    rows = []
    keys = set(raw.t.n) | set(eng.t.n)
    for key in sorted(keys):
        r, e = raw.t.n.get(key, 0), eng.t.n.get(key, 0)
        expected = r - raw.shadow.get(key, 0)
        note = ""
        if key.startswith("N "):
            gkey = key[2:]
            expected = expected - raw.joins.get(gkey, 0) + raw.unclosed.get(gkey, 0)
            parts = []
            if raw.joins.get(gkey):
                parts.append(f"{raw.joins[gkey]} numbers of points shared by Curve segments")
            if raw.unclosed.get(gkey):
                parts.append(f"{raw.unclosed[gkey]} numbers closing unclosed rings")
            note = "; ".join(parts)
        if raw.shadow.get(key):
            note = (note + "; " if note else "") + f"{raw.shadow[key]} hidden by href/nil"
        hash_ok = True
        if key in raw.t.hsum or key in eng.t.hsum:
            if raw.shadow.get(key):
                hash_ok = None  # cannot compare a checksum when part of the raw side is hidden
            else:
                hash_ok = raw.t.hsum.get(key, 0) == eng.t.hsum.get(key, 0)
        if e == r and hash_ok is not False:
            verdict = "match"
        elif e == expected and hash_ok is not False:
            verdict = "explained"
        else:
            verdict = "DIFF" if e != expected else "VALUES DIFFER"
        rows.append({"key": key, "raw": r, "engine": e, "expected": expected,
                     "verdict": verdict, "note": note,
                     "values": None if hash_ok is None else bool(hash_ok)})
    return rows


def run_one(name, kind, path, engine_dir):
    started = time.perf_counter()
    eng_path = os.path.join(engine_dir, name + ".json")
    if not os.path.exists(eng_path):
        return {"input": name, "error": f"no engine JSON {eng_path}"}
    with open(eng_path, encoding="utf-8") as f:
        engine = json.load(f)
    report = engine["report"]
    src = Source(kind, path)
    gml_name, li_name, other_gi = pick(src.names)
    out = {"input": name, "kind": kind, "gml_file": gml_name, "li_file": li_name,
           "gml_not_read": other_gi, "files": {}}
    # The engine names the files it read relative to the levering; ours are too.
    out["files"]["engine_gml"] = report.get("gmlFile")
    out["files"]["engine_li"] = report.get("liFile")
    out["files"]["same_gml"] = (gml_name or None) == (report.get("gmlFile") or None)
    out["files"]["same_li"] = (li_name or None) == (report.get("liFile") or None)

    sections = {}
    if gml_name:
        raw = RawScan()
        with src.open(gml_name) as s:
            raw.scan(s)
        eng = EngineTally()
        for rec in engine["features"]:
            eng.record(rec)
        if engine.get("boundedBy") is not None:
            bb = engine["boundedBy"]
            eng.t.add("E (root)/boundedBy")
            gkey = f"(root)/boundedBy/{bb['type']}"
            eng.t.add(f"G {gkey}")
            eng.t.add(f"N {gkey}", k=count_numbers(bb["coordinates"]))
        sections["gml"] = (raw, eng)
    if li_name:
        raw = RawScan()
        with src.open(li_name) as s:
            raw.scan(s, record_root=True)
        eng = EngineTally()
        if engine.get("leveringsinformatie") is not None:
            eng.record(engine["leveringsinformatie"])
        sections["li"] = (raw, eng)

    srs_wrap, srs_drop, srs_drop_paths = Counter(), Counter(), Counter()
    raw_nk, raw_geom_attr, nk_paths, raw_enk = Counter(), Counter(), Counter(), Counter()
    for sec, (raw, eng) in list(sections.items()):
        rows = compare(raw, eng)
        res = {
            "records_raw": raw.features,
            "records_engine": eng.features,
            "keys": len(rows),
            "match": sum(r["verdict"] == "match" for r in rows),
            "explained": [r for r in rows if r["verdict"] == "explained"],
            "differences": [r for r in rows if r["verdict"] not in ("match", "explained")],
            "elements_raw": total(raw.t.n, "E "),
            "elements_engine": total(eng.t.n, "E "),
            "geometries_raw": total(raw.t.n, "G "),
            "geometries_engine": total(eng.t.n, "G "),
            "numbers_raw": total(raw.t.n, "N "),
            "numbers_engine": total(eng.t.n, "N "),
            "numbers_shared_by_curve_segments": sum(raw.joins.values()),
            "numbers_closing_rings": sum(raw.unclosed.values()),
            "curves_by_segment_count": dict(sorted(raw.curves.items())),
            "curve_segment_pairs_not_joined": raw.segment_gaps,
            "text_values_raw": total(raw.t.n, "T "),
            "empty_leaves_raw": total(raw.t.n, "T0 "),
            "kept_attribute_values_raw": total(raw.t.n, "A "),
            "value_checksums_compared": sum(1 for r in rows if r["values"] is not None),
            "value_checksums_matched": sum(1 for r in rows if r["values"]),
            "geometry_elements_raw": dict(raw.geom_names),
            "geometry_inner_elements": dict(raw.inner),
            "geometry_attributes_not_compared": dict(raw.geom_attrs),
            "engine_epsg": {str(k): v for k, v in eng.epsg.items()},
            "engine_geometry_property_ids": eng.geom_ids,
            "text_with_outer_whitespace_raw": dict(raw.padded),
            "text_with_outer_whitespace_engine": dict(eng.padded),
            "raw_findings": dict(raw.lost),
            "geometry_elements_not_coordinates_raw": dict(raw.geom_elements_not_coords),
            "elements_holding_gml_exterior_raw": dict(raw.implicit_polygons),
            "comments": raw.comments,
        }
        if sec == "gml":
            # Classes against the report's classCounts.
            cls_raw = {k[2:]: v for k, v in raw.t.n.items() if k.startswith("C ")}
            cc = report.get("classCounts", {})
            res["class_counts"] = {"raw": cls_raw, "report": cc, "equal": cls_raw == cc}
            not_read = {k: v for k, v in raw.root_children.items()
                        if k not in ("featureMember", "featureMembers", "boundedBy")}
            rr = report.get("rootElementsNotRead", {})
            res["root_elements_not_read"] = {"raw": not_read, "report": rr, "equal": not_read == rr}
            res["root_attributes"] = dict(raw.root_attrs)
            res["member_attributes"] = dict(raw.member_attrs)
            res["empty_members"] = raw.empty_members
        sections[sec] = res
        srs_wrap.update(raw.srs_wrap)
        srs_drop.update(raw.srs_drop)
        srs_drop_paths.update(raw.srs_drop_paths)
        raw_nk.update(raw.not_kept)
        raw_enk.update(raw.geom_elements_not_coords)
        raw_geom_attr.update(raw.geom_attrs)
        nk_paths.update(raw.not_kept_paths)

    # attributesNotKept is one table over the GML and the leveringsinformatie together.
    rep_nk = report.get("attributesNotKept", {})
    nk_rows = []
    for k in sorted(set(raw_nk) | set(rep_nk) | set(srs_wrap) | set(srs_drop)):
        r, e = raw_nk.get(k, 0) + srs_wrap.get(k, 0) + srs_drop.get(k, 0), rep_nk.get(k, 0)
        row = {"key": k, "raw": r, "report": e, "verdict": "match" if r == e else "DIFF"}
        if srs_wrap.get(k):
            # A srsName/srsDimension on a property that holds a geometry is that geometry's srs:
            # the engine uses it (the shape's epsg) rather than listing it as not kept.
            row["raw_on_geometry_wrappers"] = srs_wrap[k]
            if r - e == srs_wrap[k]:
                row["verdict"] = "explained"
                row["note"] = ("on a property holding a geometry: read as that geometry's srs, "
                               "kept as the shape's epsg")
        if r != e and e > r and raw_geom_attr.get(k, 0) >= e - r:
            row["verdict"] = "explained"
            row["note"] = "on a geometry element that is itself a property"
        if srs_drop.get(k):
            attr = k.split("@")[1]
            row["raw_on_elements_without_geometry"] = srs_drop[k]
            row["paths"] = {p: n for p, n in srs_drop_paths.items() if p.endswith("@" + attr)
                            and p.rsplit("/", 1)[-1].split("@")[0] == k.split("@")[0]}
        nk_rows.append(row)
    # elementsNotKept: what sits inside a geometry and is not its coordinates.
    rep_enk = report.get("elementsNotKept", {})
    enk_rows = []
    for k in sorted(set(raw_enk) | set(rep_enk)):
        r, e = raw_enk.get(k, 0), rep_enk.get(k, 0)
        enk_rows.append({"key": k, "raw": r, "report": e, "verdict": "match" if r == e else "DIFF"})
    out["elements_not_kept"] = enk_rows
    out["attributes_not_kept"] = nk_rows
    out["issues_total"] = report.get("issuesTotal")
    out["issues"] = report.get("issues", [])[:50]
    out["notes"] = report.get("notes", [])
    # Not counts of elements, so nothing to compare; carried so that a result names them too.
    out["doubtful_positions_total"] = report.get("doubtfulPositionsTotal")
    out["geometry_rules"] = report.get("geometryRules", {})
    out.update(sections)
    out["seconds"] = round(time.perf_counter() - started, 2)
    return out


def default_out():
    return os.path.join(tempfile.gettempdir(), "openklic-verify", "count_elements.json")


def refuse_inside_repo(path):
    repo = os.path.abspath(os.path.join(os.path.dirname(__file__), "..", ".."))
    p = os.path.abspath(path)
    if os.path.commonpath([repo.lower(), p.lower()]) == repo.lower():
        sys.exit(f"refusing to write {p}: results name real deliveries and stay outside the repo")


def main():
    ap = argparse.ArgumentParser(description=__doc__.split("\n\n")[0])
    ap.add_argument("--engine-json", required=True, help="directory of the engine's <name>.json")
    ap.add_argument("--out", default=default_out(), help="result JSON (outside the repository)")
    ap.add_argument("--only", nargs="*", help="input names to run (default: all)")
    ap.add_argument("--verbose", action="store_true", help="print every explained key too")
    args = ap.parse_args()
    refuse_inside_repo(args.out)

    corpus = os.environ.get("OPENKLIC_CORPUS") or sys.exit("set OPENKLIC_CORPUS to a folder of leveringen")
    meldingen = os.environ.get("OPENKLIC_MELDINGEN", "")
    todo = [i for i in inputs(corpus, meldingen) if not args.only or i[0] in args.only]
    t0 = time.perf_counter()
    results = []
    for name, kind, path in todo:
        res = run_one(name, kind, path, args.engine_json)
        results.append(res)
        print_one(res, args.verbose)
    total = round(time.perf_counter() - t0, 1)
    print_summary(results, total)
    os.makedirs(os.path.dirname(os.path.abspath(args.out)), exist_ok=True)
    with open(args.out, "w", encoding="utf-8") as f:
        json.dump({"check": "count_elements", "seconds": total, "results": results}, f,
                  indent=1, default=lambda o: dict(o) if isinstance(o, Counter) else str(o))
    print(f"\nresult JSON: {args.out}")


def print_one(res, verbose):
    print(f"\n== {res['input']} ({res.get('seconds', '?')} s)")
    if "error" in res:
        print("   ERROR", res["error"])
        return
    f = res["files"]
    print(f"   files: gml={res['gml_file']} li={res['li_file']}  same as engine: "
          f"gml={f['same_gml']} li={f['same_li']}")
    if res["gml_not_read"]:
        print(f"   other GI files not read: {res['gml_not_read']}")
    for sec in ("gml", "li"):
        s = res.get(sec)
        if not s:
            continue
        print(f"   [{sec}] records raw/engine {s['records_raw']}/{s['records_engine']}; "
              f"keys {s['keys']}: {s['match']} match, {len(s['explained'])} explained, "
              f"{len(s['differences'])} differ; numbers raw/engine "
              f"{s['numbers_raw']}/{s['numbers_engine']} (shared by segments "
              f"{s['numbers_shared_by_curve_segments']}, ring closing "
              f"{s['numbers_closing_rings']}); values compared {s['value_checksums_compared']}, "
              f"matched {s['value_checksums_matched']}")
        if sec == "gml":
            print(f"   classCounts equal: {s['class_counts']['equal']}; rootElementsNotRead "
                  f"raw {s['root_elements_not_read']['raw']} report "
                  f"{s['root_elements_not_read']['report']}; root attributes "
                  f"{s['root_attributes']}; member attributes {s['member_attributes']}; "
                  f"empty members {s['empty_members']}")
        for r in s["differences"]:
            print(f"     {r['verdict']} {r['key']}: raw {r['raw']} engine {r['engine']} expected "
                  f"{r['expected']} values {r['values']} {r['note']}")
        for r in (s["explained"] if verbose else s["explained"][:10]):
            print(f"     explained {r['key']}: raw {r['raw']} engine {r['engine']} ({r['note']})")
        if not verbose and len(s["explained"]) > 10:
            print(f"     ... {len(s['explained']) - 10} more explained")
        if s["raw_findings"]:
            print(f"     raw-side findings: {s['raw_findings']}")
        if s["text_with_outer_whitespace_raw"] or s["text_with_outer_whitespace_engine"]:
            print(f"     texts with outer whitespace raw {s['text_with_outer_whitespace_raw']} "
                  f"engine {s['text_with_outer_whitespace_engine']}")
    for r in res["attributes_not_kept"]:
        if r["verdict"] != "match":
            print(f"   attributesNotKept {r['verdict']} {r['key']}: raw {r['raw']} "
                  f"report {r['report']} {r.get('note', '')} {r.get('paths', '')}")
    for r in res["elements_not_kept"]:
        if r["verdict"] != "match":
            print(f"   elementsNotKept {r['verdict']} {r['key']}: raw {r['raw']} report {r['report']}")
    print(f"   attributesNotKept: {sum(r['verdict'] == 'match' for r in res['attributes_not_kept'])}"
          f"/{len(res['attributes_not_kept'])} keys match; elementsNotKept: "
          f"{sum(r['verdict'] == 'match' for r in res['elements_not_kept'])}"
          f"/{len(res['elements_not_kept'])} keys match; issues {res['issues_total']}")


def print_summary(results, total):
    print("\n" + "=" * 100)
    hdr = (f"{'input':28} {'sec':3} {'records':>15} {'keys':>6} {'match':>6} {'expl':>5} "
           f"{'diff':>5} {'numbers raw/eng':>21} {'notkept':>7} {'s':>6}")
    print(hdr)
    for res in results:
        if "error" in res:
            print(f"{res['input']:28} ERROR {res['error']}")
            continue
        nkr = res["attributes_not_kept"] + res["elements_not_kept"]
        nk = f"{sum(r['verdict'] != 'DIFF' for r in nkr)}/{len(nkr)}"
        for sec in ("gml", "li"):
            s = res.get(sec)
            if not s:
                continue
            print(f"{res['input']:28} {sec:3} {str(s['records_raw']) + '/' + str(s['records_engine']):>15} "
                  f"{s['keys']:>6} {s['match']:>6} {len(s['explained']):>5} "
                  f"{len(s['differences']):>5} "
                  f"{str(s['numbers_raw']) + '/' + str(s['numbers_engine']):>21} {nk:>7} "
                  f"{res['seconds']:>6}")
    print(f"total {total} s")


if __name__ == "__main__":
    main()
