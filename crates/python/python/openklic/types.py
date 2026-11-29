"""The shape of what `openklic.read` returns, as typed dicts, for editors and type checkers.

At run time these are plain dicts and lists; nothing here checks or converts anything. The shape
is the reading crate's JSON (`format: "openklic-imkl/1"`), documented in `crates/imkl/README.md`
of the OpenKLIC repository: fields may be added, never renamed or removed without a new `format`.

    from openklic.types import Feature, Levering

    def cables(lev: Levering) -> list[Feature]:
        return [f for f in lev["features"] if f["class"] == "Elektriciteitskabel"]

The dicts whose key is the Python keyword `class` are declared with TypedDict's functional
syntax; read that key as `feature["class"]`.
"""

from typing import Literal, TypedDict

#: A position in metres: RD New easting and northing, and a NAP height when the delivery gives
#: one (EPSG:7415).
Position = list[float]

GeometryType = Literal[
    "Point", "LineString", "Polygon", "MultiPoint", "MultiLineString", "MultiPolygon", "Envelope"
]


class Shape(TypedDict):
    """A GML geometry, GeoJSON-shaped, in the delivery's own RD coordinates, never reprojected.
    An Envelope's coordinates are `[lower, upper]`."""

    type: GeometryType
    coordinates: Position | list[Position] | list[list[Position]] | list[list[list[Position]]]
    #: 28992 (RD New), 7415 (RD New + NAP), or None when the GML names no `srsName`.
    epsg: int | None


class _Named(TypedDict):
    #: The element's local name, without prefix: `currentStatus`, `inNetwork`, `Organisatie`.
    name: str


class Property(_Named, total=False):
    """One child element: its `name` always, then exactly one of `text`, `href`, `nil`,
    `geometry`, `unreadable` and `elements`, and `id` and `uom` when it has them."""

    #: The element's `gml:id`.
    id: str
    #: The `uom` attribute as written (`urn:ogc:def:uom:OGC::mm`).
    uom: str
    #: The text, exactly as written (entities decoded); "" for an empty element.
    text: str
    #: An `xlink:href`: a codelist URL, or the `gml:id` of another feature (`#` removed).
    href: str
    #: `xsi:nil="true"`: its `nilReason`, or None.
    nil: str | None
    geometry: Shape
    #: A geometry that could not be read, and why (the report's issues say so too).
    unreadable: str
    #: Element children, in order: an IMKL property that wraps an object or groups values.
    elements: list["Property"]


#: One IMKL feature: its `class` (local name, such as `Elektriciteitskabel`), its `gml:id` when
#: it has one, and every child element in document order.
Feature = TypedDict("Feature", {"class": str, "id": str, "properties": list[Property]},
                    total=False)

#: Something in a feature that could not be read as it stands.
Issue = TypedDict("Issue", {"class": str, "id": str | None, "message": str})

#: An `xlink:href` naming a `gml:id` that no feature of the levering has; `property` is the
#: path of local names to it (`link`, `aanvrager/Aanvrager/organisatie`).
UnresolvedReference = TypedDict(
    "UnresolvedReference", {"class": str, "id": str | None, "property": str, "href": str}
)


class Report(TypedDict):
    """What the reader saw and did: nothing is passed over without a line here."""

    #: `2.0.0`, `1.2.1`, `1.5`, `3.0`, or None.
    imklVersion: str | None
    schemaLocation: str | None
    collectionId: str | None
    gmlFile: str | None
    liFile: str | None
    #: Features read, by class.
    classCounts: dict[str, int]
    #: Attributes not kept, as `element@attribute`.
    attributesNotKept: dict[str, int]
    #: What a geometry held and its reader did not read, as `parent/element`.
    elementsNotKept: dict[str, int]
    #: Elements with text beside their child elements (mixed content), by local name.
    textNotKept: dict[str, int]
    #: Children of the GML root other than `boundedBy` and the feature members.
    rootElementsNotRead: dict[str, int]
    #: The first 1000 problems; `issuesTotal` counts them all.
    issues: list[Issue]
    issuesTotal: int
    #: The first 1000 references to an id the levering does not hold.
    unresolvedReferences: list[UnresolvedReference]
    unresolvedReferencesTotal: int
    #: Every `gml:id` held more than once, with how often.
    duplicateIds: dict[str, int]
    #: Kadaster's rules for geometry ("Toelichting controles netinformatie KLIC") that the
    #: levering breaks, checked again: rule (`exteriorClockwise`, `outsideRd`, ...) -> class ->
    #: how many geometries. The geometries are kept as read.
    geometryRules: dict[str, dict[str, int]]
    #: The first 1000 geometries whose positions may not be where the netbeheerder meant them
    #: (outside RD's area, heights read as positions, an srsDimension its srsName contradicts).
    doubtfulPositions: list[Issue]
    doubtfulPositionsTotal: int
    #: Choices made: which of two GML files was read, that viewer helpers were not read.
    notes: list[str]


class Levering(TypedDict):
    """Everything one KLIC levering holds, as `openklic.read` returns it."""

    format: Literal["openklic-imkl/1"]
    #: The folder the delivery files sit in (`99S0000001_1/`), "" at the root.
    packageRoot: str
    #: Every file in the levering, `/`-separated, without Kadaster's `.kkv_` viewer helpers.
    entries: list[str]
    boundedBy: Shape | None
    #: The `LI_*.xml` leveringsinformatie as one record (IMKL 1.5 holds nothing else).
    leveringsinformatie: Feature | None
    #: The features of the GML, in document order.
    features: list[Feature]
    report: Report


__all__ = [
    "Feature", "GeometryType", "Issue", "Levering", "Position", "Property", "Report", "Shape",
    "UnresolvedReference",
]
