"""OpenKLIC's reading engine for Python: a Kadaster KLIC levering in, IMKL records out.

    import openklic
    lev = openklic.read("Levering_99S0000001_1.zip")    # a zip, its folder, its bytes, or a file
    openklic.geopackage("Levering_99S0000001_1.zip", "klic.gpkg")   # for QGIS
    openklic.dxf(["a.zip", "b.zip"], "klic.dxf")         # several leveringen, for CAD
    index = openklic.index(lev)                           # gml:id -> feature, for references
    for f in lev["features"]:
        if f["class"] == "Elektriciteitskabel":
            status = openklic.get(f, "currentStatus")      # the first property of that name
            links = [p["href"] for p in openklic.get_all(f, "link")]

The records are those of the Rust crate `openklic-imkl`: every feature with its class, its
`gml:id` and every child element in order, as plain dicts and lists (their shape is in
`openklic.types`). Nothing is interpreted but geometry: codelist values are URLs, references are
ids, units are as written, coordinates are the delivery's RD. The report says what was not
read or kept.

A levering that cannot be read at all raises `LeveringError` (a ValueError) with a stable
`kind`: `zip`, `too_many_entries`, `too_large_unpacked`, `suspicious_compression`,
`no_delivery`, `too_large`, `not_utf8`, `xml` or `io`.

`geopackage` (QGIS), `arcgis` (a zip with the GeoPackage and an ArcGIS Pro layer file),
`shapefile` (a zip of shapefiles styled for both), `geojson` and `dxf` (CAD) write one levering
or a list of them into one file, in RD New.
`documents` writes their documents' files into a zip, organised as the page's viewer groups them,
alone or beside the GeoPackage.

The reading and writing run with the interpreter released, so several threads can work at once.
"""

from __future__ import annotations

from importlib.metadata import PackageNotFoundError, version

from ._engine import (LeveringError, arcgis, documents, dxf, geojson, geopackage, read, read_json,
                      shapefile)
from .types import Feature, Levering, Property

try:
    __version__ = version("openklic")
except PackageNotFoundError:  # running from a source tree without being installed
    __version__ = "0+unknown"

__all__ = ["LeveringError", "arcgis", "documents", "dxf", "geojson", "geopackage", "get", "get_all",
           "index", "read", "read_json", "shapefile", "__version__"]


def index(levering: Levering) -> dict[str, Feature]:
    """Every feature of the levering by its `gml:id`, for following references (`href`)."""
    return {f["id"]: f for f in levering["features"] if "id" in f}


def get(record: Feature | Property, *path: str) -> Property | None:
    """The property at a path of local names, taking the first match at each step:
    `get(f, "inspireId", "Identifier", "localId")`. None when there is none."""
    props = record.get("properties", record.get("elements", []))
    found = None
    for name in path:
        found = next((p for p in props if p["name"] == name), None)
        if found is None:
            return None
        props = found.get("elements", [])
    return found


def get_all(record: Feature | Property, name: str) -> list[Property]:
    """Every property of this local name directly under a feature or a property, in order."""
    props = record.get("properties", record.get("elements", []))
    return [p for p in props if p["name"] == name]
