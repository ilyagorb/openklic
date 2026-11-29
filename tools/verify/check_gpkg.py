"""The GeoPackage download read back by GDAL: what a GIS will see.

For each levering, GDAL (pyogrio) opens the GeoPackage that `openklic-export` wrote, and every
layer is checked against the engine's records (its JSON), worked out here without the layer
crate's code:
- the layers are the IMKL classes with something to draw, a class with more than one kind of
  geometry split into `<class>_punt`, `_lijn` and `_vlak`, in RD New (EPSG:28992, or 7415 for a
  layer with heights), with as many features as the records have of that class with a geometry
  of their own or a `link` to a UtilityLink that has one (a UtilityLink a cable names is drawn as
  the cable, not again);
- every feature's coordinates, over the layers it is in, are those of its record: its own
  geometries, or for a cable the lines of its UtilityLinks, every number equal;
- the tables `netbeheerders`, `melding` and `layer_styles` are there, and `utiliteitsnetten` with
  a row per net of the records and `documenten` with a row per record that describes a file
  (Bijlage, EisVoorzorgsmaatregelBijlage, ExtraDetailinfo with a bestandLocatie);
- in `documenten`, every `pad` (a GeoPackage downloaded with its documents) is a file beside the
  GeoPackage, of a document the levering holds; a GeoPackage without them has none.

A GeoPackage with its documents is checked unpacked: the example writes
`<name>_gpkg_documenten.zip` with `--documents`; unpack it into a folder and give that as --gpkg.

Usage (from the repository root, with a Python that has pyogrio and shapely):
    cargo run --release -p openklic-export --example export -- "$TMP/export" "$OPENKLIC_CORPUS"
    python -m openklic --json-dir "$TMP/engine-json" "$OPENKLIC_CORPUS"
    python tools/verify/check_gpkg.py --gpkg "$TMP/export" --engine-json "$TMP/engine-json"
"""
import argparse
import json
import os
import sys
from collections import Counter, defaultdict

import pyogrio
import shapely


def geometries(props):
    """Every geometry a record holds, nested ones too, as (type, coordinates)."""
    for p in props:
        if "geometry" in p and p["geometry"]["type"] != "Envelope":
            yield p["geometry"]
        elif "elements" in p:
            yield from geometries(p["elements"])


def flat(coords):
    """The numbers of a GeoJSON coordinate nesting, x and y only."""
    if coords and isinstance(coords[0], (int, float)):
        return [(coords[0], coords[1])]
    return [xy for c in coords for xy in flat(c)]


def expected(lev):
    """gml:id -> (class, positions) for every feature that is drawn, from the records alone."""
    by_id = {f["id"]: f for f in lev["features"] if "id" in f}
    linked = set()
    for f in lev["features"]:
        for p in f["properties"]:
            if p["name"] == "link" and "href" in p:
                linked.add(p["href"])
    out = {}
    for f in lev["features"]:
        links = [p["href"] for p in f["properties"] if p["name"] == "link" and "href" in p]
        if links:
            pos = [xy for h in links if h in by_id for g in geometries(by_id[h]["properties"])
                   for xy in flat(g["coordinates"])]
        else:
            if f["class"] == "UtilityLink" and f.get("id") in linked:
                continue
            pos = [xy for g in geometries(f["properties"]) for xy in flat(g["coordinates"])]
        if pos:
            out[f.get("id")] = (f["class"], pos)
    return out


def check(gpkg, engine_json):
    with open(engine_json, encoding="utf-8") as fh:
        lev = json.load(fh)
    want = expected(lev)
    want_counts = Counter(c for c, _ in want.values())
    layers = {name: gtype for name, gtype in pyogrio.list_layers(gpkg)}
    tables = ("netbeheerders", "melding", "layer_styles", "utiliteitsnetten", "documenten")
    problems = []
    for t in tables:
        if t not in layers:
            problems.append(f"no table {t}")
    # The nets, and the documents the records describe, each a row.
    nets = {f["id"] for f in lev["features"] if f["class"] == "Utiliteitsnet"}
    described = {f["id"] for f in lev["features"]
                 if f["class"] in ("Bijlage", "EisVoorzorgsmaatregelBijlage", "ExtraDetailinfo")
                 and any(p["name"] == "bestandLocatie" and p.get("text") for p in f["properties"])}
    if "utiliteitsnetten" in layers:
        got = pyogrio.read_dataframe(gpkg, layer="utiliteitsnetten", read_geometry=False)
        if sorted(got["gml_id"]) != sorted(nets):
            problems.append(f"utiliteitsnetten: {len(got)} rows, the records hold {len(nets)} nets")
    files = 0
    if "documenten" in layers:
        got = pyogrio.read_dataframe(gpkg, layer="documenten", read_geometry=False)
        missing = described - set(got["gml_id"].dropna())
        if missing:
            problems.append(f"documenten: {len(missing)} described documents have no row")
        # `pad`: where the file lies in a download that carries the files, from the GeoPackage's
        # folder; empty in one that does not. Each one given must be a file there.
        if "pad" not in got.columns:
            problems.append("documenten: no column pad")
        else:
            here = os.path.dirname(os.path.abspath(gpkg))
            for bestand, pad, held in zip(got["bestand"], got["pad"], got["in_levering"]):
                if not isinstance(pad, str) or not pad:
                    continue
                files += 1
                if not os.path.isfile(os.path.join(here, pad)):
                    problems.append(f"documenten: {bestand} has pad {pad}, which is no file beside the GeoPackage")
                if held != "ja":
                    problems.append(f"documenten: {bestand} is not in the levering, yet has pad {pad}")
    # A feature with a point and a line is in two layers: its positions are those of both.
    got_pos = defaultdict(list)
    got_cls = {}
    for name, gtype in layers.items():
        if name in tables:
            continue
        info = pyogrio.read_info(gpkg, layer=name)
        crs = info["crs"]
        if crs not in ("EPSG:28992", "EPSG:7415"):
            problems.append(f"{name}: crs {crs}")
        if gtype in ("Unknown", "Geometry", "GeometryCollection"):
            problems.append(f"{name}: a layer of mixed geometry ({gtype})")
        cls = name.rsplit("_", 1)[0] if name.rsplit("_", 1)[-1] in ("punt", "lijn", "vlak") else name
        df = pyogrio.read_dataframe(gpkg, layer=name)
        for gid, geom in zip(df["gml_id"], df.geometry):
            got_pos[gid] += [(c[0], c[1]) for c in shapely.get_coordinates(geom, include_z=False).tolist()]
            got_cls[gid] = cls
    compared = 0
    seen = Counter()
    for gid, got in got_pos.items():
        if gid not in want:
            problems.append(f"{got_cls[gid]}: {gid} is not a drawn feature of the records")
            continue
        cls, pos = want[gid]
        seen[got_cls[gid]] += 1
        if cls != got_cls[gid] or sorted(got) != sorted(pos):
            problems.append(f"{got_cls[gid]}: {gid} coordinates differ ({len(got)} against {len(pos)})")
        compared += len(got)
    for cls in set(want_counts) | set(seen):
        if want_counts[cls] != seen[cls]:
            problems.append(f"{cls}: {seen[cls]} features in the GeoPackage, {want_counts[cls]} drawn in the records")
    return {"layers": len(layers) - len(tables), "features": sum(seen.values()), "numbers": compared,
            "files": files, "problems": problems}


def main():
    ap = argparse.ArgumentParser(description=__doc__.split("\n\n")[0])
    ap.add_argument("--gpkg", required=True, help="folder of <name>.gpkg")
    ap.add_argument("--engine-json", required=True, help="folder of the engine's <name>.json")
    args = ap.parse_args()
    bad = 0
    total = Counter()
    for f in sorted(os.listdir(args.gpkg)):
        if not f.endswith(".gpkg"):
            continue
        name = f[:-5]
        # The export names a levering `99S0000001_1`, the command line its zip
        # `Levering_99S0000001_1`; a file of several leveringen has no one JSON to compare with.
        json_path = next((p for p in (os.path.join(args.engine_json, n + ".json")
                                      for n in (name, "Levering_" + name)) if os.path.exists(p)), None)
        if json_path is None:
            print(f"{name}: no records to compare with, passed over")
            continue
        res = check(os.path.join(args.gpkg, f), json_path)
        total.update({k: res[k] for k in ("layers", "features", "numbers", "files")})
        print(f"{name}: {res['layers']} layers, {res['features']} features, "
              f"{res['numbers']} positions equal, {res['files']} documents beside it, "
              f"{len(res['problems'])} problems")
        for p in res["problems"][:10]:
            print("   ", p)
        bad += bool(res["problems"])
    print(f"\n{dict(total)}; {bad} GeoPackages with problems")
    if not total:
        print("nothing was compared: no GeoPackage had its records beside it")
        return 1
    return 1 if bad else 0


if __name__ == "__main__":
    sys.exit(main())
