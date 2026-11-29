"""`python -m openklic`: read leveringen and say what they hold, or write them into files.

    python -m openklic Levering_99S0000001_1.zip            a summary per levering
    python -m openklic --json Levering_99S0000001_1.zip     the records as JSON, on stdout
    python -m openklic --json-dir out/ leveringen/*.zip     <name>.json per levering in out/
    python -m openklic --gpkg-dir out/ leveringen/          <name>.gpkg per levering, for QGIS
    python -m openklic --arcgis-dir out/ leveringen/        <name>_arcgis.zip, for ArcGIS Pro
    python -m openklic --shp-dir out/ leveringen/           <name>_shapefile.zip, styled shapefiles
    python -m openklic --geojson-dir out/ leveringen/       <name>.geojson
    python -m openklic --dxf-dir out/ leveringen/           <name>.dxf, for CAD
    python -m openklic --documents-dir out/ leveringen/     <name>_documenten.zip, the files
    python -m openklic --dxf-dir out/ --together leveringen/    one KLIC_<n>_leveringen.dxf
    python -m openklic --gpkg-dir out/ --pmkl leveringen/   styled as Kadaster's PMKL

A folder that holds zips is read as the list of them. The exit code is 1 when a levering could
not be read at all.
"""

from __future__ import annotations

import argparse
import os
import sys
import time

from . import (LeveringError, __version__, arcgis, documents, dxf, geojson, geopackage, read,
               read_json, shapefile)

# The file formats: option, writer, what the file name ends in.
FORMATS = {
    "gpkg_dir": (geopackage, ".gpkg"),
    "arcgis_dir": (arcgis, "_arcgis.zip"),
    "shp_dir": (shapefile, "_shapefile.zip"),
    "geojson_dir": (geojson, ".geojson"),
    "dxf_dir": (dxf, ".dxf"),
    "documents_dir": (documents, "_documenten.zip"),
}


def _inputs(paths: list[str]) -> list[str]:
    out = []
    for p in paths:
        if os.path.isdir(p):
            zips = sorted(os.path.join(p, f) for f in os.listdir(p) if f.lower().endswith(".zip"))
            out.extend(zips or [p])
        else:
            out.append(p)
    return out


def _name(path: str) -> str:
    return os.path.splitext(os.path.basename(os.path.normpath(path)))[0]


def _summary(path: str) -> str:
    t = time.perf_counter()
    lev = read(path)
    ms = (time.perf_counter() - t) * 1000
    r = lev["report"]
    line = (f"{path}: IMKL {r['imklVersion'] or '?'}, {len(lev['features'])} features in "
            f"{len(r['classCounts'])} classes, {r['issuesTotal']} issues")
    if r["unresolvedReferencesTotal"]:
        line += f", {r['unresolvedReferencesTotal']} references to nothing"
    lines = [line + f" ({ms:.0f} ms)"]
    lines += [f"    issue: {i['class']} {i['id']}: {i['message']}" for i in r["issues"][:5]]
    lines += [f"    note: {n}" for n in r["notes"]]
    not_kept = {**r["attributesNotKept"], **r["elementsNotKept"], **r["textNotKept"]}
    if not_kept:
        lines.append(f"    not kept: {', '.join(f'{k} ({v})' for k, v in sorted(not_kept.items()))}")
    return "\n".join(lines)


def main(argv: list[str] | None = None) -> int:
    ap = argparse.ArgumentParser(
        prog="python -m openklic",
        description="Read Kadaster KLIC leveringen (zips or their folders) with OpenKLIC.")
    ap.add_argument("paths", nargs="+", help="levering zips, their folders, or folders of zips")
    out = ap.add_mutually_exclusive_group()
    out.add_argument("--json", action="store_true", help="print one levering's records as JSON")
    out.add_argument("--json-dir", metavar="DIR", help="write <name>.json per levering in DIR")
    out.add_argument("--gpkg-dir", metavar="DIR",
                     help="write <name>.gpkg per levering in DIR (RD New, styled for QGIS)")
    out.add_argument("--arcgis-dir", metavar="DIR",
                     help="write <name>_arcgis.zip per levering in DIR (GeoPackage and .lyrx)")
    out.add_argument("--shp-dir", metavar="DIR",
                     help="write <name>_shapefile.zip per levering in DIR (shapefiles, .qml, .lyrx)")
    out.add_argument("--geojson-dir", metavar="DIR",
                     help="write <name>.geojson per levering in DIR (RD New)")
    out.add_argument("--dxf-dir", metavar="DIR", help="write <name>.dxf per levering in DIR (CAD)")
    out.add_argument("--documents-dir", metavar="DIR",
                     help="write <name>_documenten.zip per levering in DIR (the documents' files)")
    ap.add_argument("--together", action="store_true",
                    help="with a --*-dir file format: all leveringen in one file")
    ap.add_argument("--pmkl", action="store_true",
                    help="with --gpkg-dir, --arcgis-dir, --shp-dir or --dxf-dir: Kadaster's PMKL look "
                         "instead of the clean one")
    ap.add_argument("--version", action="version", version=f"openklic {__version__}")
    args = ap.parse_args(argv)
    paths = _inputs(args.paths)
    if args.json and len(paths) != 1:
        ap.error("--json prints one levering; use --json-dir for several")
    fmt = next((k for k in FORMATS if getattr(args, k)), None)
    if args.together and fmt is None:
        ap.error("--together goes with --gpkg-dir, --arcgis-dir, --shp-dir, --geojson-dir, --dxf-dir or "
                 "--documents-dir")
    if args.pmkl and fmt not in ("gpkg_dir", "arcgis_dir", "shp_dir", "dxf_dir"):
        ap.error("--pmkl goes with --gpkg-dir, --arcgis-dir, --shp-dir or --dxf-dir")
    style = {"style": "pmkl"} if args.pmkl else {}
    # A Windows console's code page cannot show every name a levering holds: show what it can
    # rather than stop. JSON is written as UTF-8 bytes whatever the console, as JSON must be.
    for stream in (sys.stdout, sys.stderr):
        if hasattr(stream, "reconfigure"):
            stream.reconfigure(errors="backslashreplace")
    if fmt is not None:
        write, suffix = FORMATS[fmt]
        folder = getattr(args, fmt)
        os.makedirs(folder, exist_ok=True)
        if args.together:
            target = os.path.join(folder, f"KLIC_{len(paths)}_leveringen{suffix}")
            try:
                write(paths, target, **style)
            except LeveringError as e:
                print(f"cannot be read ({e.kind}): {e}", file=sys.stderr)
                return 1
            print(f"{len(paths)} leveringen -> {target}")
            return 0
    failed = 0
    for path in paths:
        try:
            if args.json:
                sys.stdout.flush()
                sys.stdout.buffer.write(read_json(path).encode("utf-8") + b"\n")
                sys.stdout.buffer.flush()
            elif fmt is not None:
                write, suffix = FORMATS[fmt]
                target = os.path.join(getattr(args, fmt), _name(path) + suffix)
                write(path, target, **style)
                print(f"{path} -> {target}")
            elif args.json_dir:
                os.makedirs(args.json_dir, exist_ok=True)
                target = os.path.join(args.json_dir, _name(path) + ".json")
                with open(target, "w", encoding="utf-8") as f:
                    f.write(read_json(path))
                print(f"{path} -> {target}")
            else:
                print(_summary(path))
        except LeveringError as e:
            failed += 1
            print(f"{path}: cannot be read ({e.kind}): {e}", file=sys.stderr)
    return 1 if failed else 0


if __name__ == "__main__":
    sys.exit(main())
