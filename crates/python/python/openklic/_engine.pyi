"""The compiled engine (Rust, PyO3). `openklic` re-exports everything here."""

import os
from typing import BinaryIO, Literal

from .types import Levering

Source = bytes | bytearray | str | os.PathLike[str] | BinaryIO

class LeveringError(ValueError):
    """The levering cannot be read at all. `kind` is a stable code: `zip`, `too_many_entries`,
    `too_large_unpacked`, `suspicious_compression`, `no_delivery`, `too_large`, `not_utf8`,
    `xml` or `io`."""

    kind: str

def read(
    source: Source,
    *,
    max_entries: int | None = None,
    max_unpacked_bytes: int | None = None,
    max_ratio: int | None = None,
    ratio_min_bytes: int | None = None,
    max_xml_bytes: int | None = None,
) -> Levering:
    """Read a levering: the bytes of its zip (or a file opened in binary mode), or the path of
    a zip or of the folder it unpacked to. The limits default to the engine's: 20,000 entries,
    2000 MB unpacked, a ratio of 200 for entries over 1 MB, 512 MB for a delivery file."""

Sources = Source | list[Source] | tuple[Source, ...]
Style = Literal["clean", "pmkl"]
Target = str | os.PathLike[str] | None

def geopackage(
    sources: Sources,
    path: Target = None,
    *,
    style: Style = "clean",
    max_entries: int | None = None,
    max_unpacked_bytes: int | None = None,
    max_ratio: int | None = None,
    ratio_min_bytes: int | None = None,
    max_xml_bytes: int | None = None,
) -> bytes | None:
    """One levering, or a list of them in one file, as a GeoPackage in RD New, styled for QGIS.

    A layer per IMKL class (a class with points and lines a layer per kind: `Maatvoering_punt`,
    `Maatvoering_lijn`), each feature with `levering` (`99S0000001_1`), `thema`,
    `netbeheerder`, `status` and every property of its record; the tables `netbeheerders` and
    `melding`. Written to `path` (returning None), or returned as bytes.
    `style` is the look: `"clean"`, the page's (lines in their thema colour, a mantelbuis a soft
    band, areas lightly filled), or `"pmkl"`, Kadaster's PMKL (a mantelbuis two lines, EV areas
    hatched)."""

def arcgis(
    sources: Sources,
    path: Target = None,
    *,
    style: Style = "clean",
    max_entries: int | None = None,
    max_unpacked_bytes: int | None = None,
    max_ratio: int | None = None,
    ratio_min_bytes: int | None = None,
    max_xml_bytes: int | None = None,
) -> bytes | None:
    """For ArcGIS Pro: a zip holding the GeoPackage of `geopackage` and a layer file (`.lyrx`)
    that adds every layer of it styled, with the texts of annotations and dimensions. Unzipped,
    the layer file is dragged into the map.
    `style` is the look: `"clean"`, the page's (lines in their thema colour, a mantelbuis a soft
    band, areas lightly filled), or `"pmkl"`, Kadaster's PMKL (a mantelbuis two lines, EV areas
    hatched)."""

def shapefile(
    sources: Sources,
    path: Target = None,
    *,
    style: Style = "clean",
    max_entries: int | None = None,
    max_unpacked_bytes: int | None = None,
    max_ratio: int | None = None,
    ratio_min_bytes: int | None = None,
    max_xml_bytes: int | None = None,
) -> bytes | None:
    """A zip with a shapefile per layer of `geopackage` (`.shp`, `.shx`, `.dbf`, `.prj`, `.cpg`),
    a QGIS style beside each (`.qml`, applied when QGIS opens the layer), one ArcGIS Pro layer
    file for them all (`.lyrx`), and a `LEESMIJ.txt`. Field names are at most 10 characters, so
    longer ones are shortened; both styles show the full names. A text longer than 254 bytes is
    cut, and the note counts what a shapefile could not hold.
    `style` is the look, as for `geopackage`."""

def geojson(
    sources: Sources,
    path: Target = None,
    *,
    max_entries: int | None = None,
    max_unpacked_bytes: int | None = None,
    max_ratio: int | None = None,
    ratio_min_bytes: int | None = None,
    max_xml_bytes: int | None = None,
) -> bytes | None:
    """One GeoJSON file (UTF-8) in RD New, named by a `crs` member (EPSG:28992) as GDAL reads
    it: a feature per row of the GeoPackage's layers, with `laag` and `klasse`."""

def dxf(
    sources: Sources,
    path: Target = None,
    *,
    style: Style = "clean",
    max_entries: int | None = None,
    max_unpacked_bytes: int | None = None,
    max_ratio: int | None = None,
    ratio_min_bytes: int | None = None,
    max_xml_bytes: int | None = None,
) -> bytes | None:
    """A DXF drawing (R2004) in RD New metres for CAD: a layer per thema and status in PMKL's
    colours, dashed by status, and the texts of annotations, dimensions and depths.
    `style` is the look: `"clean"`, the page's (lines in their thema colour, a mantelbuis a soft
    band, areas lightly filled), or `"pmkl"`, Kadaster's PMKL (a mantelbuis two lines, EV areas
    hatched)."""

def documents(
    sources: Sources,
    path: Target = None,
    *,
    organised: bool = True,
    apart: bool = False,
    beside: Literal["geopackage", "arcgis"] | None = None,
    style: Style = "clean",
    max_entries: int | None = None,
    max_unpacked_bytes: int | None = None,
    max_ratio: int | None = None,
    ratio_min_bytes: int | None = None,
    max_xml_bytes: int | None = None,
) -> bytes | None:
    """A zip of the documents' files: the netbeheerders' letters, precaution documents and
    drawings, and the levering's own files such as its overview PDF, each as the levering holds
    it. A `LEESMIJ.txt` says how they are laid out and names what a levering refers to but does
    not hold. Kadaster's `.kkv_` helpers and the XML are never in it.
    `organised` lays them out per netbeheerder, then precaution documents, letters and a folder
    per net; `False` keeps them where the levering has them.
    `beside` is `"geopackage"` or `"arcgis"`: that download with a folder `documenten` beside it,
    the table `documenten` saying in `pad` where each file lies (`style` is its look).
    `apart` gives each levering a folder of its own, with all of that for itself alone.
    Written to `path` (returning None, the files streaming to disk), or returned as bytes."""

def read_json(
    source: Source,
    *,
    max_entries: int | None = None,
    max_unpacked_bytes: int | None = None,
    max_ratio: int | None = None,
    ratio_min_bytes: int | None = None,
    max_xml_bytes: int | None = None,
) -> str:
    """As `read`, as the engine's JSON text (`json.loads` of it equals `read`)."""
