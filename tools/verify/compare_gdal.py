"""The GDAL check of docs/verification.md: an independent reader.

GDAL's GML driver reads the same GML, and what it makes of it is compared with the engine's JSON:

- features per class (GDAL makes a layer per feature class), exactly;
- per feature, matched by gml:id: every geometry vertex by vertex, within 1 mm;
- every field value GDAL produces, against the engine's text, reference (`xlink:href`) or
  attribute (`uom`, `nilReason`, ...) at the same element path.

GDAL is used only as a test tool. Nothing here knows IMKL: the element path behind each GDAL
field is read from the `.gfs` schema GDAL writes for itself on the first open, and looked up in
the engine's record under the same path of local names.

What keeps GDAL honest and harmless:
- every GML is first copied into a fresh scratch directory (from the zip, or from the melding
  folder) and opened there, so the `.gfs` GDAL writes never lands beside a delivery;
- `GML_FIELDTYPES=ALWAYS_STRING`, so values are the text as written, not GDAL's typed reading;
- `EMPTY_AS_NULL=NO`, so an empty element is "" and an absent one is null;
- `GML_ATTRIBUTES_TO_OGR_FIELDS=YES`, so `xlink:href`, `uom` and friends become `<element>_<attr>`;
- `GML_SKIP_RESOLVE_ELEMS=ALL` and `DOWNLOAD_SCHEMA=NO`, and every HTTP request is sent to a
  dead local proxy: the IMKL schemaLocation (register.geostandaarden.nl) is never fetched. GDAL's
  debug log is kept and searched for any network attempt, which is reported.

Usage (from the repository root, with an interpreter that has pyogrio and shapely):

    python tools/verify/compare_gdal.py --engine-json DIR [--out FILE] [--only NAME ...]

The corpus is found through OPENKLIC_CORPUS, the unpacked meldingen through OPENKLIC_MELDINGEN.
The result JSON must be written outside this repository.
"""

import argparse
import json
import math
import os
import shutil
import sys
import tempfile
import time
import warnings
import xml.etree.ElementTree as ET
import zipfile
from collections import Counter, defaultdict

import pyogrio
import shapely

TOLERANCE = 0.001  # metres; IMKL writes three decimals

# XML attribute names GDAL may turn into `<element>_<attr>` fields (GML and XLink vocabulary).
ATTR_NAMES = {"href", "uom", "nilReason", "nil", "codeSpace", "id", "title", "type", "role",
              "arcrole", "show", "actuate", "remoteSchema", "owns", "srsName", "srsDimension"}

OPEN_OPTIONS = dict(
    WRITE_GFS="YES",            # into the scratch copy's directory only; the schema is read back
    DOWNLOAD_SCHEMA="NO",
    EXPOSE_GML_ID="YES",
    EMPTY_AS_NULL="NO",
    GML_ATTRIBUTES_TO_OGR_FIELDS="YES",
)


def configure_gdal(log_path):
    pyogrio.set_gdal_config_options({
        "GML_FIELDTYPES": "ALWAYS_STRING",
        "GML_SKIP_RESOLVE_ELEMS": "ALL",
        "GML_DOWNLOAD_WFS_SCHEMA": "NO",
        # Nothing may leave the machine: any HTTP request goes to a closed local port.
        "GDAL_HTTP_PROXY": "127.0.0.1:9",
        "GDAL_HTTP_TIMEOUT": "2",
        "GDAL_HTTP_MAX_RETRY": "0",
        "CPL_DEBUG": "ON",
        "CPL_LOG": log_path,
    })


# --- inputs (as in count_elements.py) ------------------------------------------------------------


def pick(names):
    base = lambda n: n.replace("\\", "/").rsplit("/", 1)[-1].lower()  # noqa: E731
    gi = sorted(n for n in names if base(n).startswith("gi_") and base(n).endswith(".xml"))
    v2 = [n for n in gi if base(n).endswith("_v2.xml")]
    return (v2 or gi or [None])[0]


def inputs(corpus, meldingen):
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


def copy_gml(kind, path, work):
    """Copies the delivery's GML into `work` and returns the copy's path, or None."""
    if kind == "zip":
        with zipfile.ZipFile(path) as z:
            name = pick([n for n in z.namelist() if not n.endswith("/")])
            if name is None:
                return None
            dst = os.path.join(work, name.rsplit("/", 1)[-1])
            with z.open(name) as src, open(dst, "wb") as out:
                shutil.copyfileobj(src, out)
            return dst
    names = [f for f in os.listdir(path) if os.path.isfile(os.path.join(path, f))]
    name = pick(names)
    if name is None:
        return None
    dst = os.path.join(work, name)
    shutil.copyfile(os.path.join(path, name), dst)
    return dst


# --- GDAL's own schema ----------------------------------------------------------------------------


def read_gfs(path):
    """{layer: {"fields": {name: (element path tuple, type)}, "geometries": {name: path tuple}}}"""
    out = {}
    root = ET.parse(path).getroot()
    for fc in root.iter("GMLFeatureClass"):
        name = fc.findtext("Name")
        fields, geoms = {}, {}
        if fc.findtext("GeometryElementPath") is not None:
            gname = fc.findtext("GeometryName") or "geometry"
            geoms[gname] = tuple(fc.findtext("GeometryElementPath").split("|"))
        for g in fc.findall("GeomPropertyDefn"):
            geoms[g.findtext("Name")] = tuple((g.findtext("ElementPath") or "").split("|"))
        for p in fc.findall("PropertyDefn"):
            fields[p.findtext("Name")] = (tuple(p.findtext("ElementPath").split("|")),
                                         p.findtext("Type"))
        out[name] = {"fields": fields, "geometries": geoms}
    return out


def split_attribute(path):
    """(element path, attribute) for a GDAL attribute field (`a|b|c_href`), else (path, None)."""
    last = path[-1]
    if "@" in last:
        el, _, attr = last.rpartition("@")
        return path[:-1] + (el,), attr
    if "_" in last:
        el, _, attr = last.rpartition("_")
        if attr in ATTR_NAMES and el:
            return path[:-1] + (el,), attr
    return path, None


# --- the engine's record, indexed by path ---------------------------------------------------------


def index_record(rec):
    """{path tuple: [property, ...]} for every property at every depth, in document order."""
    idx = defaultdict(list)

    def walk(props, prefix):
        for p in props:
            path = prefix + (p["name"],)
            idx[path].append(p)
            if "elements" in p:
                walk(p["elements"], path)

    walk(rec.get("properties", []), ())
    return idx


class _Nil:
    """The text of an xsi:nil element: GDAL reports it as null, the engine as nil."""

    def __repr__(self):
        return "<nil>"


NIL = _Nil()
NIL_AGREE = "nil element: GDAL null, engine nil (agree)"


def engine_value(p, attr):
    """What GDAL would report for this property: its text, or one of its attributes."""
    if attr is None:
        if "text" in p:
            return p["text"]
        if "nil" in p:
            return NIL
        if "href" in p:
            return ""          # an element with only attributes has empty text
        return None            # an element with children or a geometry has no text of its own
    if attr == "href":
        return p.get("href")
    if attr == "uom":
        return p.get("uom")
    if attr == "id":
        return p.get("id")
    if attr == "nilReason":
        return p["nil"] if "nil" in p else None
    if attr == "nil":
        return "true" if "nil" in p else None
    return ("<not kept>", attr)


# --- geometry ------------------------------------------------------------------------------------


def engine_shape(g):
    """The engine's GeoJSON-shaped geometry as a shapely geometry."""
    return shapely.geometry.shape({"type": g["type"], "coordinates": g["coordinates"]})


def sequences(geom):
    """Every coordinate run of a geometry (a point, a line, a ring), in order, with z only when
    the geometry has heights (shapely gives NaN for a missing z)."""
    z = bool(shapely.has_z(geom))
    out = []
    for part in shapely.get_parts(geom):
        if part.geom_type == "Polygon":
            out.append(shapely.get_coordinates(part.exterior, include_z=z))
            for r in part.interiors:
                out.append(shapely.get_coordinates(r, include_z=z))
        else:
            out.append(shapely.get_coordinates(part, include_z=z))
    return out


def read_wkb(wkb):
    """GDAL's geometry, and a note when GDAL's WKB was not valid as written."""
    if wkb is None:
        return None, None
    try:
        return shapely.from_wkb(wkb), None
    except shapely.errors.GEOSException as e:
        # GDAL hands an unclosed ring through as delivered; shapely refuses that unless asked to
        # close it, which is what the engine does too.
        return (shapely.from_wkb(wkb, on_invalid="fix"),
                f"GDAL's geometry was invalid ({e}); compared after shapely closed it")


def compare_geometry(gdal_geom, eng_geom):
    """(verdict, detail, max deviation in metres)."""
    if gdal_geom is None and eng_geom is None:
        return "both empty", "", 0.0
    if gdal_geom is None:
        return "GDAL has none", eng_geom.geom_type, None
    if eng_geom is None:
        return "engine has none", gdal_geom.geom_type, None
    gt, et = gdal_geom.geom_type, eng_geom.geom_type
    note = ""
    if shapely.has_z(gdal_geom) and not shapely.has_z(eng_geom):
        zs = shapely.get_coordinates(gdal_geom, include_z=True)[:, 2]
        if len(zs) and (zs == 0).all():
            # GDAL gives every geometry of a layer the layer's dimension: a 2D geometry in a
            # layer that also holds 3D ones comes back with z = 0.
            gdal_geom = shapely.force_2d(gdal_geom)
            note = " (GDAL added z=0: its layer is 3D)"
    a, b = sequences(gdal_geom), sequences(eng_geom)
    if len(a) != len(b):
        return "part count differs", f"GDAL {gt} {len(a)} runs, engine {et} {len(b)} runs", None
    worst = 0.0
    for sa, sb in zip(a, b):
        if len(sa) != len(sb):
            return ("vertex count differs",
                    f"GDAL {gt} {[len(s) for s in a]}, engine {et} {[len(s) for s in b]}", None)
        if sa.shape[1] != sb.shape[1]:
            return "dimension differs", f"GDAL {sa.shape[1]}D, engine {sb.shape[1]}D", None
        d = float(abs(sa - sb).max()) if len(sa) else 0.0
        if math.isnan(d):
            return "NaN coordinate", "", None
        worst = max(worst, d)
    if worst > TOLERANCE:
        return "vertex off by more than 1 mm" + note, f"max {worst:.6f} m", worst
    if gt != et:
        return "same vertices, type differs" + note, f"GDAL {gt}, engine {et}", worst
    return "match" + note, "", worst


# --- one levering --------------------------------------------------------------------------------


def classify_value(g, e, attr=None, nil=False):
    """Why a GDAL value and an engine value differ, as a short class name."""
    if isinstance(e, tuple) and e[:1] == ("<not kept>",):
        if isinstance(g, str) and "://" in g:
            # GDAL turns `xmlns:gmd="http://..."` on a nested element into a field `<el>_gmd`.
            return (f"GDAL exposes the namespace declaration xmlns:{e[1]} as a field "
                    "(not data; the engine skips namespace declarations)")
        return f"attribute `{e[1]}` is not kept by the engine"
    if nil and attr is not None and g is None:
        return f"GDAL reports no `{attr}` on an xsi:nil element (the engine keeps it)"
    if g is None and e == "":
        return "GDAL null where the engine has empty text"
    if g == "" and e is None:
        return "GDAL empty where the engine has no text (element with children/geometry)"
    if isinstance(g, str) and isinstance(e, str):
        if g == e.lstrip():
            # GDAL's GML reader skips whitespace before a value's first character and keeps
            # the rest; the engine keeps the text exactly as written.
            return "GDAL drops leading whitespace (trailing kept)"
        if g == e.strip():
            return "GDAL strips outer whitespace"
        if g.replace("\r\n", "\n") == e.replace("\r\n", "\n"):
            return "line endings differ"
        if g.startswith("#") and g[1:] == e:
            return "engine removes a leading # from a reference (by design)"
        if " ".join(g.split()) == " ".join(e.split()):
            return "whitespace inside the value differs"
    return "value differs"


def run_one(name, kind, path, engine_dir, work_root):
    started = time.perf_counter()
    eng_path = os.path.join(engine_dir, name + ".json")
    if not os.path.exists(eng_path):
        return {"input": name, "error": f"no engine JSON {eng_path}"}
    with open(eng_path, encoding="utf-8") as f:
        engine = json.load(f)
    work = tempfile.mkdtemp(prefix=f"gdal_{name}_", dir=work_root)
    try:
        gml = copy_gml(kind, path, work)
        if gml is None:
            return {"input": name, "skipped": "no GML in this levering",
                    "engine_features": len(engine["features"])}
        res = compare_levering(name, gml, engine)
    finally:
        shutil.rmtree(work, ignore_errors=True)  # the copy of a real delivery does not stay
    res["seconds"] = round(time.perf_counter() - started, 2)
    return res


def compare_levering(name, gml, engine):
    with warnings.catch_warnings(record=True) as caught:
        warnings.simplefilter("always")
        # The first open carries the options, and writes the .gfs every later open reads.
        pyogrio.read_info(gml, layer=0, **OPEN_OPTIONS)
        gfs_path = os.path.splitext(gml)[0] + ".gfs"
        gfs = read_gfs(gfs_path) if os.path.exists(gfs_path) else {}
        layers = [str(n) for n, _t in pyogrio.list_layers(gml)]

        eng_by_class = defaultdict(list)
        for rec in engine["features"]:
            eng_by_class[rec["class"]].append(rec)

        counts = {}
        geo = Counter()
        geo_examples = defaultdict(list)
        geo_dev = 0.0
        vals = Counter()
        val_examples = defaultdict(list)
        field_paths_unmapped = Counter()
        unmatched_features = Counter()
        duplicate_ids = Counter()
        covered = Counter()        # engine leaf values reached by some GDAL field
        engine_leaves = Counter()  # engine leaf values in features GDAL read
        uncovered_paths = Counter()
        geom_fields_seen = Counter()
        gdal_srs = {}

        for layer in layers:
            meta, table = pyogrio.read_arrow(gml, layer=layer, **OPEN_OPTIONS)
            gdal_srs[layer] = meta.get("crs")
            schema = gfs.get(layer, {"fields": {}, "geometries": {}})
            geom_cols = [f.name for f in table.schema
                         if f.metadata and b"ARROW:extension:name" in f.metadata]
            for gname in schema["geometries"]:
                if gname not in geom_cols:
                    geo["GDAL geometry field not returned by pyogrio"] += 1
            cols = {c: table.column(c).to_pylist() for c in table.column_names}
            n = table.num_rows
            recs = eng_by_class.get(layer, [])
            counts[layer] = {"gdal": n, "engine": len(recs)}
            by_id = {}
            for r in recs:
                if r.get("id") in by_id:
                    duplicate_ids[layer] += 1
                by_id[r.get("id")] = r
            ids = cols.get("gml_id", [None] * n)
            for i in range(n):
                rec = by_id.get(ids[i])
                if rec is None:
                    unmatched_features[layer] += 1
                    continue
                idx = index_record(rec)
                # Geometry: every geometry column against the engine's property at its path.
                for gname in geom_cols:
                    gpath = schema["geometries"].get(gname, (gname,))
                    geom_fields_seen[f"{layer}.{gname} <- {'|'.join(gpath)}"] += 1
                    wkb = cols[gname][i]
                    gg, gdal_note = read_wkb(wkb)
                    props = idx.get(tuple(gpath), [])
                    shapes = [p["geometry"] for p in props if "geometry" in p]
                    eg = engine_shape(shapes[0]) if shapes else None
                    verdict, detail, dev = compare_geometry(gg, eg)
                    if len(shapes) > 1:
                        verdict, detail = "engine has several geometries at this path", ""
                    if gdal_note:
                        verdict = f"{verdict} ({gdal_note})"
                    geo[verdict] += 1
                    if dev is not None:
                        geo_dev = max(geo_dev, dev)
                    if verdict not in ("match", "both empty") and len(geo_examples[verdict]) < 10:
                        geo_examples[verdict].append(
                            {"class": layer, "id": ids[i], "field": gname, "detail": detail})
                # Fields.
                reached = set()
                for fname, (fpath, ftype) in schema["fields"].items():
                    if fname not in cols:
                        continue
                    g = cols[fname][i]
                    epath, attr = split_attribute(fpath)
                    props = idx.get(epath, [])
                    reached.add((epath, attr))
                    if not props and epath not in idx:
                        if g is None:
                            continue
                        field_paths_unmapped[f"{layer}.{fname} <- {'|'.join(fpath)}"] += 1
                        vals["GDAL field has no engine path"] += 1
                        ex = val_examples["GDAL field has no engine path"]
                        if len(ex) < 12:
                            ex.append({"class": layer, "id": ids[i], "field": fname,
                                       "path": "|".join(fpath), "gdal": g, "engine": None})
                        continue
                    evs = [engine_value(p, attr) for p in props]
                    if g is None or g == []:
                        # An attribute the engine does not keep, where GDAL has none either:
                        # nothing to compare (the element simply does not carry it).
                        evs = [v for v in evs if not isinstance(v, tuple)]
                    nils = sum(1 for v in evs if v is NIL)
                    nil_el = any("nil" in p for p in props)
                    if ftype and ftype.endswith("List"):
                        gl = list(g) if g is not None else []
                        el = [v for v in evs if v is not None and v is not NIL]
                        if nils:
                            vals[NIL_AGREE] += nils
                        if not gl and not el:
                            continue
                        ok = gl == el
                        if ok:
                            why = None
                        elif len(gl) != len(el):
                            why = "list length differs"
                        else:
                            a, b = next((a, b) for a, b in zip(gl, el) if a != b)
                            why = classify_value(a, b, attr, nil_el)
                        k = len(gl) or len(el)
                    else:
                        present = [v for v in evs if v is not None]
                        if g is None and present and all(v is NIL for v in present):
                            vals[NIL_AGREE] += len(present)
                            continue
                        if g is None and not present:
                            continue
                        k = 1
                        if len(present) > 1:
                            if g in present:
                                ok, why = False, (
                                    "GDAL keeps one of several values ("
                                    + ("first" if g == present[0] else
                                       "last" if g == present[-1] else "another") + ")")
                            else:
                                ok, why = False, "several engine values, GDAL value is none of them"
                        else:
                            e = present[0] if present else None
                            ok = g == e
                            why = None if ok else classify_value(g, e, attr, nil_el)
                    if ok:
                        vals["match"] += k
                    else:
                        vals[why] += k
                        if len(val_examples[why]) < 12:
                            val_examples[why].append({
                                "class": layer, "id": ids[i], "field": fname,
                                "path": "|".join(fpath), "gdal": g,
                                "engine": [repr(v) if v is NIL else v for v in evs]
                                if len(evs) != 1 else (repr(evs[0]) if evs[0] is NIL else evs[0])})
                # Coverage: which engine values no GDAL field reached.
                for epath, props in idx.items():
                    for p in props:
                        leaf_kinds = []
                        if "text" in p:
                            leaf_kinds.append(None)
                        if "href" in p:
                            leaf_kinds.append("href")
                        if "uom" in p:
                            leaf_kinds.append("uom")
                        if "nil" in p and p["nil"] is not None:
                            leaf_kinds.append("nilReason")
                        for a in leaf_kinds:
                            engine_leaves[layer] += 1
                            if (epath, a) in reached:
                                covered[layer] += 1
                            else:
                                uncovered_paths[f"{layer}/{'/'.join(epath)}"
                                                + (f"@{a}" if a else "")] += 1
            # Engine features GDAL did not produce.
            gids = set(ids)
            missing = [r.get("id") for r in recs if r.get("id") not in gids]
            if missing:
                counts[layer]["engine_ids_not_in_gdal"] = missing[:10]
        for cls, recs in eng_by_class.items():
            if cls not in counts:
                counts[cls] = {"gdal": 0, "engine": len(recs)}
    warn = [str(w.message) for w in caught]
    class_diffs = {k: v for k, v in counts.items() if v["gdal"] != v["engine"]}
    return {
        "input": name,
        "layers": len(layers),
        "features_gdal": sum(v["gdal"] for v in counts.values()),
        "features_engine": len(engine["features"]),
        "class_count_differences": class_diffs,
        "classes_equal": not class_diffs,
        "features_not_matched_by_id": dict(unmatched_features),
        "duplicate_engine_ids": dict(duplicate_ids),
        "geometry": dict(geo),
        "geometry_max_deviation_m": geo_dev,
        "geometry_examples": dict(geo_examples),
        "geometry_fields": dict(geom_fields_seen),
        "values": dict(vals),
        "values_compared": sum(vals.values()),
        "values_matched": vals.get("match", 0) + vals.get(NIL_AGREE, 0),
        "value_examples": dict(val_examples),
        "gdal_fields_without_engine_path": dict(field_paths_unmapped),
        "engine_leaf_values": sum(engine_leaves.values()),
        "engine_leaf_values_reached_by_gdal": sum(covered.values()),
        "engine_paths_gdal_has_no_field_for": dict(uncovered_paths.most_common(40)),
        "engine_paths_gdal_has_no_field_for_total": sum(uncovered_paths.values()),
        "gdal_layer_crs": dict(Counter(str(v) for v in gdal_srs.values())),
        "warnings": warn[:20],
    }


def network_attempts(log_path):
    """Lines of GDAL's debug log that show a network request, or an empty list."""
    if not os.path.exists(log_path):
        return ["(no GDAL log written)"]
    hits = []
    with open(log_path, encoding="utf-8", errors="replace") as f:
        for line in f:
            low = line.lower()
            if "http" in low or "curl" in low or "download" in low:
                hits.append(line.strip())
    return hits


def refuse_inside_repo(path):
    repo = os.path.abspath(os.path.join(os.path.dirname(__file__), "..", ".."))
    p = os.path.abspath(path)
    if os.path.commonpath([repo.lower(), p.lower()]) == repo.lower():
        sys.exit(f"refusing to write {p}: results name real deliveries and stay outside the repo")


def main():
    ap = argparse.ArgumentParser(description=__doc__.split("\n\n")[0])
    ap.add_argument("--engine-json", required=True, help="directory of the engine's <name>.json")
    ap.add_argument("--out", default=os.path.join(tempfile.gettempdir(), "openklic-verify",
                                                  "compare_gdal.json"),
                    help="result JSON (outside the repository)")
    ap.add_argument("--work", default=None,
                    help="scratch directory for the GML copies (default: a new temp directory)")
    ap.add_argument("--only", nargs="*", help="input names to run (default: all)")
    args = ap.parse_args()
    refuse_inside_repo(args.out)
    work_root = args.work or tempfile.mkdtemp(prefix="openklic-gdal-")
    refuse_inside_repo(os.path.join(work_root, "x"))
    os.makedirs(work_root, exist_ok=True)
    log_path = os.path.join(work_root, "gdal-debug.log")
    configure_gdal(log_path)

    corpus = os.environ.get("OPENKLIC_CORPUS") or sys.exit("set OPENKLIC_CORPUS to a folder of leveringen")
    meldingen = os.environ.get("OPENKLIC_MELDINGEN", "")
    todo = [i for i in inputs(corpus, meldingen) if not args.only or i[0] in args.only]
    t0 = time.perf_counter()
    results = []
    for name, kind, path in todo:
        res = run_one(name, kind, path, args.engine_json, work_root)
        results.append(res)
        print_one(res)
    total = round(time.perf_counter() - t0, 1)
    net = network_attempts(log_path)
    print_summary(results, total, net)
    os.makedirs(os.path.dirname(os.path.abspath(args.out)), exist_ok=True)
    with open(args.out, "w", encoding="utf-8") as f:
        json.dump({"check": "compare_gdal", "gdal": pyogrio.__gdal_version_string__,
                   "pyogrio": pyogrio.__version__, "seconds": total,
                   "network_attempts_in_gdal_log": net[:50], "results": results}, f, indent=1,
                  default=str)
    print(f"\nresult JSON: {args.out}")


def print_one(res):
    print(f"\n== {res['input']} ({res.get('seconds', '?')} s)")
    if "error" in res or "skipped" in res:
        print("   ", res.get("error") or res.get("skipped"))
        return
    print(f"   layers {res['layers']}; features GDAL/engine {res['features_gdal']}/"
          f"{res['features_engine']}; classes equal: {res['classes_equal']} "
          f"{res['class_count_differences'] or ''}")
    if res["features_not_matched_by_id"]:
        print(f"   GDAL features with no engine feature of that id: "
              f"{res['features_not_matched_by_id']}")
    print(f"   geometry: {res['geometry']}; max deviation {res['geometry_max_deviation_m']} m")
    for k, ex in res["geometry_examples"].items():
        print(f"     {k}: {ex[:3]}")
    print(f"   values compared {res['values_compared']}, matched {res['values_matched']}; "
          f"engine leaf values reached by a GDAL field {res['engine_leaf_values_reached_by_gdal']}"
          f"/{res['engine_leaf_values']}")
    for k, v in res["values"].items():
        if k == NIL_AGREE:
            print(f"     {k}: {v}")
        elif k != "match":
            print(f"     {k}: {v}  e.g. {res['value_examples'].get(k, [])[:2]}")
    if res["gdal_fields_without_engine_path"]:
        print(f"   GDAL fields with no engine path: {res['gdal_fields_without_engine_path']}")
    if res["warnings"]:
        print(f"   warnings: {res['warnings'][:5]}")


def print_summary(results, total, net):
    print("\n" + "=" * 100)
    print(f"{'input':24} {'features G/E':>13} {'cls':>4} {'geoms':>7} {'geom ok':>7} "
          f"{'max dev m':>9} {'values':>8} {'match':>8} {'reach':>15} {'s':>6}")
    for r in results:
        if "error" in r or "skipped" in r:
            print(f"{r['input']:24} {r.get('error') or r.get('skipped')}")
            continue
        g = sum(r["geometry"].values())
        print(f"{r['input']:24} {str(r['features_gdal']) + '/' + str(r['features_engine']):>13} "
              f"{'ok' if r['classes_equal'] else 'DIFF':>4} {g:>7} "
              f"{r['geometry'].get('match', 0):>7} {r['geometry_max_deviation_m']:>9.6f} "
              f"{r['values_compared']:>8} {r['values_matched']:>8} "
              f"{str(r['engine_leaf_values_reached_by_gdal']) + '/' + str(r['engine_leaf_values']):>15} "
              f"{r['seconds']:>6}")
    print(f"total {total} s; network attempts in GDAL's log: {len(net)}")
    for line in net[:5]:
        print("   ", line)


if __name__ == "__main__":
    main()
