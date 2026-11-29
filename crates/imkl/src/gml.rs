//! GML 3.2 geometry to [`Geometry`].
//!
//! Handles Point, LineString, Curve (every segment, not only the last), Polygon with holes,
//! MultiSurface, MultiCurve, MultiPoint and Envelope, in EPSG:28992 (2D) and EPSG:7415 (RD with
//! NAP heights). `gml:Arc`, `gml:Circle` and their relatives are refused with an error naming them:
//! IMKL forbids them, and flattening one silently would put a wrong line on the map.

use crate::record::{Geometry, Pos, Shape};
use crate::xml::Node;

/// The local names of the GML geometry elements this reader knows, so that a property holding
/// one is read as geometry rather than as nested elements.
pub(crate) const GEOMETRY_ELEMENTS: &[&str] = &[
    "Point",
    "LineString",
    "Curve",
    "Polygon",
    "Surface",
    "MultiSurface",
    "MultiPolygon",
    "MultiCurve",
    "MultiLineString",
    "MultiPoint",
    "Envelope",
    // Refused with a clear message rather than read as nested elements.
    "Arc",
    "Circle",
    "ArcString",
    "CircleByCenterPoint",
    "ArcByCenterPoint",
    "ArcByBulge",
    "ArcStringByBulge",
    "OrientableCurve",
    "CompositeCurve",
    "CompositeSurface",
    "MultiGeometry",
];

/// Which of the two coordinate systems a geometry is in, and so how many numbers a position has
/// unless `srsDimension` says otherwise.
#[derive(Clone, Copy)]
struct Crs {
    /// How many numbers make a position here.
    dims: usize,
    /// How many the `srsName` implies: 2 for 28992, 3 for 7415; `None` without a `srsName`.
    srs_dims: Option<usize>,
    /// Whether an `srsDimension` on the way down said so, rather than the default.
    explicit: bool,
}

const DEFAULT_CRS: Crs = Crs {
    dims: 2,
    srs_dims: None,
    explicit: false,
};

/// The area RD New is defined for, in its own coordinates: the projected bounds of EPSG:28992's
/// area of use, "Netherlands - onshore and offshore" (the EPSG registry: x -46 786.28 to
/// 284 182.97, y 306 606.26 to 869 003.13), and [`RD_MARGIN`] around
/// it. A position further out is not in or near the Netherlands or its part of the North Sea, so
/// the levering cannot mean it. It is also where heights read as positions land (see
/// `heights_fit`): three numbers a position read two at a time pair a northing with a height,
/// which is a northing of a few metres, so a line read that way always has positions outside,
/// margin or not.
pub(crate) fn in_rd_area(x: f64, y: f64) -> bool {
    ((-46_786.28 - RD_MARGIN)..=(284_182.97 + RD_MARGIN)).contains(&x)
        && ((306_606.26 - RD_MARGIN)..=(869_003.13 + RD_MARGIN)).contains(&y)
}

/// How far past the area of use a position may lie before it is doubtful, in metres. EPSG's area
/// ends some 6 km past the eastern border and at the tip of Limburg, and a net may run on across
/// a border.
const RD_MARGIN: f64 = 25_000.0;

/// The spellings of `srsName` Kadaster accepts from netbeheerders since January 2022
/// ("Toelichting controles netinformatie KLIC", srsName): `urn:ogc:def:crs:EPSG::28992` and
/// `epsg:28992`, the latter in any case (half the corpus writes `EPSG:28992`, and Kadaster let
/// it through). The same two forms for 7415, which the document does not name but IMKL allows
/// for heights.
fn accepted_spelling(srs: &str) -> bool {
    let s = srs.trim();
    [
        "urn:ogc:def:crs:EPSG::28992",
        "epsg:28992",
        "urn:ogc:def:crs:EPSG::7415",
        "epsg:7415",
    ]
    .iter()
    .any(|a| s.eq_ignore_ascii_case(a))
}

/// The EPSG code at the end of a `srsName`, in any of the spellings deliveries use:
/// `urn:ogc:def:crs:EPSG::28992`, `EPSG:28992`, `epsg:28992`, `http://www.opengis.net/def/crs/EPSG/0/28992`.
pub(crate) fn epsg_code(srs: &str) -> Option<u32> {
    let end = srs.trim_end();
    let digits = end.bytes().rev().take_while(u8::is_ascii_digit).count();
    if digits == 0 {
        return None;
    }
    let head = &end[..end.len() - digits];
    // Require an EPSG mention so that a stray number is not taken for a code.
    if !head.to_ascii_lowercase().contains("epsg") {
        return None;
    }
    end[end.len() - digits..].parse().ok()
}

/// Marks an element as read by the geometry reader, and hands it back: whatever a geometry holds
/// that is never marked is reported as not kept.
fn visit<'n, 'a>(n: &'n Node<'a>) -> &'n Node<'a> {
    n.read.set(true);
    n
}

/// An element's `srsName`, marked as read; one Kadaster would not accept is noted.
fn srs_of<'n>(n: &'n Node<'_>, warn: &mut Warn) -> Option<&'n str> {
    n.srs_read.set(true);
    let srs = n.srs.as_deref();
    if srs.is_some_and(|s| !accepted_spelling(s)) {
        warn.srs_spelling = true;
    }
    srs
}

fn crs_of(srs: Option<&str>, inherited: Option<Crs>) -> Result<Crs, String> {
    let named = |dims| Crs {
        dims,
        srs_dims: Some(dims),
        explicit: false,
    };
    match srs {
        None => Ok(inherited.unwrap_or(DEFAULT_CRS)),
        Some(s) => match epsg_code(s) {
            Some(28992) => Ok(named(2)),
            Some(7415) => Ok(named(3)),
            Some(other) => Err(format!("unsupported coordinate system EPSG:{other}")),
            None => Err(format!("unreadable srsName `{s}`")),
        },
    }
}

/// The digits after the decimal point of a number as written (`12.3450` has four), up to an
/// exponent.
fn decimals(tok: &str) -> usize {
    tok.find('.').map_or(0, |dot| {
        tok[dot + 1..]
            .bytes()
            .take_while(u8::is_ascii_digit)
            .count()
    })
}

fn parse_numbers(
    text: &str,
    dims: usize,
    out: &mut Vec<Pos>,
    warn: &mut Warn,
) -> Result<(), String> {
    let mut buf = [0.0f64; 3];
    let mut k = 0usize;
    for tok in text.split_ascii_whitespace() {
        let v: f64 = tok
            .parse()
            .map_err(|_| format!("`{tok}` is not a number"))?;
        if !v.is_finite() {
            return Err(format!("`{tok}` is not a finite coordinate"));
        }
        // Kadaster: at most three decimals (millimetres). Looked at until one is found.
        if !warn.decimals && decimals(tok) > 3 {
            warn.decimals = true;
        }
        buf[k] = v;
        k += 1;
        if k == dims {
            if !in_rd_area(buf[0], buf[1]) {
                warn.outside += 1;
            }
            warn.points += 1;
            out.push(Pos {
                x: buf[0],
                y: buf[1],
                z: (dims == 3).then_some(buf[2]),
            });
            k = 0;
        }
    }
    if k != 0 {
        return Err(format!(
            "coordinate count is not a multiple of the dimension {dims}"
        ));
    }
    Ok(())
}

/// Whether a list of numbers read as pairs is better read as triples: every position then lies
/// in RD's area. Asked only of a list that has positions outside it.
fn heights_fit(text: &str) -> bool {
    let mut triples = Vec::new();
    let mut scratch = Warn::default();
    parse_numbers(text, 3, &mut triples, &mut scratch).is_ok()
        && !triples.is_empty()
        && scratch.outside == 0
}

/// One list of numbers (a `posList`, a `pos`, a corner), read with the dimension `crs` holds.
fn read_list(text: &str, crs: Crs, out: &mut Vec<Pos>, warn: &mut Warn) -> Result<(), String> {
    if !crs.explicit {
        warn.dim_missing = true;
    }
    let (start, outside) = (out.len(), warn.outside);
    parse_numbers(text, crs.dims, out, warn)?;
    // Heights given without `srsDimension="3"` are read two
    // numbers at a time when the count allows it, into wrong positions, as GDAL reads them too.
    // The positions are kept as read; the suspicion is reported.
    if !crs.explicit
        && crs.dims == 2
        && crs.srs_dims != Some(3)
        && warn.outside > outside
        && ((out.len() - start) * 2).is_multiple_of(3)
        && heights_fit(text)
    {
        warn.heights = true;
    }
    Ok(())
}

/// The coordinate system below `n`: its `srsDimension`, if it gives one, over what came down.
fn dims_of(n: &Node, crs: Crs, warn: &mut Warn) -> Result<Crs, String> {
    n.dim_read.set(true);
    let dims = match n.dim.as_deref() {
        None => return Ok(crs),
        Some("2") => 2,
        Some("3") => 3,
        Some(d) => return Err(format!("unsupported srsDimension {d}")),
    };
    // 28992 has two numbers a position and 7415 three; a `srsDimension` that says otherwise
    // leaves it open which of the two is wrong. It is read as the `srsDimension` says.
    if crs.srs_dims.is_some_and(|s| s != dims) {
        warn.dim_contradicts = true;
    }
    Ok(Crs {
        dims,
        explicit: true,
        ..crs
    })
}

/// The positions of a LineString/LinearRing/segment: one `posList`, or a run of `pos`.
fn positions(n: &Node, crs: Crs, warn: &mut Warn) -> Result<Vec<Pos>, String> {
    visit(n);
    let mut out = Vec::new();
    let own = dims_of(n, crs, warn)?;
    // One posList, or a run of pos. Positions given any other way, or twice, are refused: read
    // without them the line or ring would be short of some of its points, and on a map that
    // looks like any other line.
    let pos_lists = n.children_named("posList").count();
    if pos_lists > 1 || (pos_lists == 1 && n.child("pos").is_some()) {
        return Err(format!(
            "gml:{} gives its positions more than once (a posList beside another or beside pos)",
            n.name
        ));
    }
    if let Some(other) = n.children.iter().find(|c| {
        matches!(
            c.name,
            "pointProperty" | "pointRep" | "coordinates" | "coord"
        )
    }) {
        return Err(format!(
            "gml:{} gives positions as gml:{}, which is not read",
            n.name, other.name
        ));
    }
    if let Some(pl) = n.child("posList") {
        let c = dims_of(pl, own, warn)?;
        read_list(&visit(pl).text, c, &mut out, warn)?;
    } else {
        for p in n.children_named("pos") {
            let c = dims_of(p, own, warn)?;
            read_list(&visit(p).text, c, &mut out, warn)?;
        }
    }
    Ok(out)
}

fn refuse_curved(name: &str) -> String {
    format!("gml:{name} is not supported (IMKL forbids arcs and circles)")
}

fn line_of(n: &Node, crs: Crs, warn: &mut Warn) -> Result<Vec<Pos>, String> {
    let pts = positions(n, crs, warn)?;
    if pts.len() < 2 {
        return Err("a line needs at least two points".into());
    }
    Ok(pts)
}

/// What was done to a geometry to read it, and what reading it noticed of the rules Kadaster
/// checks netbeheerders' uploads against (`crate::rules`), for the report.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Warn {
    /// A ring was delivered unclosed and was closed.
    pub unclosed: bool,
    /// Places where a segment of a Curve (or a curve member of a Ring) does not start where the
    /// one before it ends; the parts were joined across the gap.
    pub gaps: u32,
    /// No `srsName` on the geometry (nor on the property holding it): RD New was assumed.
    pub srs_missing: bool,
    /// A `srsName` spelled other than the forms Kadaster accepts.
    pub srs_spelling: bool,
    /// Positions read without an `srsDimension` above them.
    pub dim_missing: bool,
    /// An `srsDimension` that disagrees with its `srsName` (3 under 28992, 2 under 7415).
    pub dim_contradicts: bool,
    /// Positions as written, a point shared by two segments counted in each, as Kadaster counts.
    pub points: u32,
    /// A number with more than three decimals.
    pub decimals: bool,
    /// Positions more than 25 km outside the area RD New is defined for.
    pub outside: u32,
    /// A list of numbers that reads as heights taken for positions (N1).
    pub heights: bool,
}

/// Appends a part to a line; a part that starts where the line ends (the usual case for the
/// segments of a Curve) contributes that point once. A part that starts elsewhere is a gap.
fn join(out: &mut Vec<Pos>, part: Vec<Pos>, warn: &mut Warn) {
    let touches = part.first() == out.last();
    if !out.is_empty() && !touches {
        warn.gaps += 1;
    }
    let skip = usize::from(!out.is_empty() && touches);
    out.extend_from_slice(&part[skip.min(part.len())..]);
}

/// A Curve: its segments joined in order.
fn curve_of(n: &Node, crs: Crs, warn: &mut Warn) -> Result<Vec<Pos>, String> {
    visit(n);
    let crs = dims_of(n, crs, warn)?;
    let segments = visit(
        n.child("segments")
            .ok_or_else(|| "a Curve without segments".to_string())?,
    );
    let mut out = Vec::new();
    for seg in &segments.children {
        match seg.name {
            "LineStringSegment" => {
                let part = positions(seg, crs, warn)?;
                join(&mut out, part, warn);
            }
            other => return Err(refuse_curved(other)),
        }
    }
    if out.len() < 2 {
        return Err("a curve needs at least two points".into());
    }
    Ok(out)
}

/// A ring, closed. A ring delivered unclosed is closed here; the caller is told so that it can
/// be reported.
fn ring_of(n: &Node, crs: Crs, warn: &mut Warn) -> Result<Vec<Pos>, String> {
    // exterior/interior hold a LinearRing; a Ring of curve members is read as one too.
    visit(n);
    let ring = visit(n.first_child().ok_or_else(|| "an empty ring".to_string())?);
    let mut pts = match ring.name {
        "LinearRing" => positions(ring, crs, warn)?,
        "Ring" => {
            let mut all = Vec::new();
            for cm in ring.children_named("curveMember") {
                let c = visit(cm)
                    .first_child()
                    .ok_or_else(|| "an empty curveMember".to_string())?;
                let part = match c.name {
                    "LineString" => line_of(c, crs, warn)?,
                    "Curve" => curve_of(c, crs, warn)?,
                    other => return Err(refuse_curved(other)),
                };
                join(&mut all, part, warn);
            }
            all
        }
        other => return Err(format!("unsupported ring type gml:{other}")),
    };
    if pts.len() > 1 && pts.first() != pts.last() {
        warn.unclosed = true;
        pts.push(pts[0]);
    }
    if pts.len() < 4 {
        return Err("a ring needs at least three distinct points".into());
    }
    Ok(pts)
}

fn polygon_of(n: &Node, crs: Crs, warn: &mut Warn) -> Result<Vec<Vec<Pos>>, String> {
    visit(n);
    let crs = dims_of(n, crs, warn)?;
    // A Surface of one PolygonPatch is a polygon written the long way.
    let body = if n.name == "Surface" {
        let patches = visit(
            n.child("patches")
                .ok_or_else(|| "a Surface without patches".to_string())?,
        );
        if patches.children.len() != 1 || patches.children[0].name != "PolygonPatch" {
            return Err("a Surface is read only when it has one PolygonPatch".into());
        }
        visit(&patches.children[0])
    } else {
        n
    };
    let ext = body
        .child("exterior")
        .ok_or_else(|| "a Polygon without an exterior ring".to_string())?;
    let mut rings = vec![ring_of(ext, crs, warn)?];
    for int in body.children_named("interior") {
        rings.push(ring_of(int, crs, warn)?);
    }
    Ok(rings)
}

/// Reads one GML geometry element. `inherited_srs` is the `srsName` of an enclosing element.
///
/// Returns the shape, and what had to be done to read it.
///
/// # Errors
/// A message naming what is wrong: an arc or circle, an unsupported coordinate system or
/// geometry type, bad numbers, too few points.
pub(crate) fn parse_geometry(
    g: &Node,
    inherited_srs: Option<&str>,
) -> Result<(Shape, Warn), String> {
    let mut warn = Warn::default();
    let own = srs_of(g, &mut warn);
    if own.is_none() && inherited_srs.is_some_and(|s| !accepted_spelling(s)) {
        warn.srs_spelling = true;
    }
    let srs = own.or(inherited_srs);
    // Kadaster: the `srsName` on the highest geometry level of every object.
    warn.srs_missing = srs.is_none();
    let crs = crs_of(srs, None)?;
    let geometry = parse_in(g, crs, &mut warn)?;
    Ok((
        Shape {
            epsg: srs.and_then(epsg_code),
            geometry,
        },
        warn,
    ))
}

/// Reads an element that is itself a polygon without being a `gml:Polygon`: IMKL 1.5's
/// leveringsinformatie writes `lev:Locatie` with the `srsName` and the `gml:exterior` directly.
pub(crate) fn parse_bare_polygon(n: &Node) -> Result<(Shape, Warn), String> {
    let mut warn = Warn::default();
    let srs = srs_of(n, &mut warn);
    warn.srs_missing = srs.is_none();
    let crs = crs_of(srs, None)?;
    let rings = polygon_of(n, crs, &mut warn)?;
    Ok((
        Shape {
            epsg: srs.and_then(epsg_code),
            geometry: Geometry::Polygon(rings),
        },
        warn,
    ))
}

fn parse_in(g: &Node, crs: Crs, warn: &mut Warn) -> Result<Geometry, String> {
    // GML's metadata on a geometry (`name`, `description`, ...) is never visited, so it is
    // reported as not kept, like anything else a geometry holds that the reader does not read.
    visit(g);
    match g.name {
        "Point" => {
            let p = positions(g, crs, warn)?;
            if p.len() != 1 {
                return Err("a Point needs exactly one position".into());
            }
            Ok(Geometry::Point(p[0]))
        }
        "LineString" => Ok(Geometry::LineString(line_of(g, crs, warn)?)),
        "Curve" => Ok(Geometry::LineString(curve_of(g, crs, warn)?)),
        "Polygon" | "Surface" => Ok(Geometry::Polygon(polygon_of(g, crs, warn)?)),
        "Envelope" => {
            let own = dims_of(g, crs, warn)?;
            let mut corner = |name: &str| -> Result<Pos, String> {
                let c = visit(
                    g.child(name)
                        .ok_or_else(|| format!("an Envelope without {name}"))?,
                );
                let mut v = Vec::new();
                let cc = dims_of(c, own, warn)?;
                read_list(&c.text, cc, &mut v, warn)?;
                if v.len() != 1 {
                    return Err(format!("{name} needs exactly one position"));
                }
                Ok(v[0])
            };
            Ok(Geometry::Envelope(
                corner("lowerCorner")?,
                corner("upperCorner")?,
            ))
        }
        "MultiSurface" | "MultiPolygon" => {
            let mut polys = Vec::new();
            let members = g
                .children
                .iter()
                .filter(|c| c.name == "surfaceMember" || c.name == "polygonMember")
                .chain(
                    g.children
                        .iter()
                        .filter(|c| c.name == "surfaceMembers")
                        .flat_map(|c| visit(c).children.iter()),
                );
            for m in members {
                // surfaceMember wraps a Polygon; surfaceMembers lists the Polygons directly.
                let poly = if matches!(m.name, "Polygon" | "Surface") {
                    Some(m)
                } else {
                    visit(m).first_child()
                };
                let poly = poly.ok_or_else(|| "an empty surfaceMember".to_string())?;
                if !matches!(poly.name, "Polygon" | "Surface") {
                    return Err(format!("unsupported surface type gml:{}", poly.name));
                }
                let c = crs_of(srs_of(poly, warn), Some(crs))?;
                polys.push(polygon_of(poly, c, warn)?);
            }
            if polys.is_empty() {
                return Err("a MultiSurface without members".into());
            }
            Ok(Geometry::MultiPolygon(polys))
        }
        "MultiCurve" | "MultiLineString" => {
            let mut lines = Vec::new();
            let members = g
                .children
                .iter()
                .filter(|c| c.name == "curveMember" || c.name == "lineStringMember")
                .chain(
                    g.children
                        .iter()
                        .filter(|c| c.name == "curveMembers")
                        .flat_map(|c| visit(c).children.iter()),
                );
            for m in members {
                let line = if matches!(m.name, "LineString" | "Curve") {
                    Some(m)
                } else {
                    visit(m).first_child()
                };
                let line = line.ok_or_else(|| "an empty curveMember".to_string())?;
                let c = crs_of(srs_of(line, warn), Some(crs))?;
                lines.push(match line.name {
                    "LineString" => line_of(line, c, warn)?,
                    "Curve" => curve_of(line, c, warn)?,
                    other => return Err(refuse_curved(other)),
                });
            }
            if lines.is_empty() {
                return Err("a MultiCurve without members".into());
            }
            Ok(Geometry::MultiLineString(lines))
        }
        "MultiPoint" => {
            let mut pts = Vec::new();
            for m in g
                .children
                .iter()
                .filter(|c| c.name == "pointMember" || c.name == "pointMembers")
            {
                // pointMember wraps one Point; pointMembers lists the Points directly.
                visit(m);
                let inner: Vec<&Node> = if m.name == "pointMembers" {
                    m.children.iter().collect()
                } else {
                    m.first_child().into_iter().collect()
                };
                if inner.is_empty() {
                    return Err("an empty pointMember".into());
                }
                for pt in inner {
                    if pt.name != "Point" {
                        return Err(format!("unsupported point type gml:{}", pt.name));
                    }
                    let c = crs_of(srs_of(pt, warn), Some(crs))?;
                    let p = positions(pt, c, warn)?;
                    if p.len() != 1 {
                        return Err("a Point needs exactly one position".into());
                    }
                    pts.push(p[0]);
                }
            }
            if pts.is_empty() {
                return Err("a MultiPoint without members".into());
            }
            Ok(Geometry::MultiPoint(pts))
        }
        "Arc"
        | "Circle"
        | "ArcString"
        | "CircleByCenterPoint"
        | "ArcByCenterPoint"
        | "ArcByBulge"
        | "ArcStringByBulge" => Err(refuse_curved(g.name)),
        other => Err(format!("unsupported geometry gml:{other}")),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::xml::{Item, for_each_feature};

    fn geom(xml: &str) -> Result<(Shape, Warn), String> {
        let doc = format!("<r><gml:featureMember><F><g>{xml}</g></F></gml:featureMember></r>");
        let mut out = None;
        for_each_feature(&doc, |item| {
            if let Item::Feature(n) = item {
                out = Some(parse_geometry(&n.children[0].children[0], None));
            }
        })
        .unwrap();
        out.unwrap()
    }

    fn p(x: f64, y: f64) -> Pos {
        Pos { x, y, z: None }
    }

    #[test]
    fn a_curve_keeps_every_segment() {
        let (s, _) = geom(
            r#"<gml:Curve srsName="urn:ogc:def:crs:EPSG::28992"><gml:segments>
               <gml:LineStringSegment><gml:posList>0 0 1 0</gml:posList></gml:LineStringSegment>
               <gml:LineStringSegment><gml:posList>1 0 1 1 2 1</gml:posList></gml:LineStringSegment>
               </gml:segments></gml:Curve>"#,
        )
        .unwrap();
        assert_eq!(s.epsg, Some(28992));
        assert_eq!(
            s.geometry,
            Geometry::LineString(vec![p(0., 0.), p(1., 0.), p(1., 1.), p(2., 1.)])
        );
    }

    #[test]
    fn segments_that_do_not_touch_are_a_gap() {
        let (s, warn) = geom(
            r#"<gml:Curve><gml:segments>
               <gml:LineStringSegment><gml:posList>0 0 1 0</gml:posList></gml:LineStringSegment>
               <gml:LineStringSegment><gml:posList>5 5 6 6</gml:posList></gml:LineStringSegment>
               </gml:segments></gml:Curve>"#,
        )
        .unwrap();
        assert_eq!(warn.gaps, 1);
        assert_eq!(s.geometry.positions().len(), 4);
    }

    #[test]
    fn heights_come_with_7415() {
        let (s, _) = geom(
            r#"<gml:Point srsName="urn:ogc:def:crs:EPSG::7415"><gml:pos>1 2 -0.8</gml:pos></gml:Point>"#,
        )
        .unwrap();
        assert_eq!(
            s.geometry,
            Geometry::Point(Pos {
                x: 1.,
                y: 2.,
                z: Some(-0.8)
            })
        );
    }

    #[test]
    fn rings_stay_closed_and_unclosed_ones_are_closed() {
        let (s, warn) = geom(
            r#"<gml:Polygon><gml:exterior><gml:LinearRing><gml:posList>0 0 1 0 1 1 0 0</gml:posList></gml:LinearRing></gml:exterior></gml:Polygon>"#,
        )
        .unwrap();
        assert!(!warn.unclosed);
        assert_eq!(
            s.geometry,
            Geometry::Polygon(vec![vec![p(0., 0.), p(1., 0.), p(1., 1.), p(0., 0.)]])
        );
        let (_, warn) = geom(
            r#"<gml:Polygon><gml:exterior><gml:LinearRing><gml:posList>0 0 1 0 1 1</gml:posList></gml:LinearRing></gml:exterior></gml:Polygon>"#,
        )
        .unwrap();
        assert!(warn.unclosed);
    }

    #[test]
    fn arcs_and_strange_systems_are_refused() {
        let e = geom(r#"<gml:Curve><gml:segments><gml:Arc><gml:posList>0 0 1 1 2 0</gml:posList></gml:Arc></gml:segments></gml:Curve>"#).unwrap_err();
        assert!(e.contains("Arc"), "{e}");
        let e = geom(r#"<gml:Point srsName="EPSG:4326"><gml:pos>1 2</gml:pos></gml:Point>"#)
            .unwrap_err();
        assert!(e.contains("4326"), "{e}");
    }

    #[test]
    fn positions_the_reader_does_not_read_refuse_the_geometry() {
        // A line read without some of its points is a wrong line, not a shorter one.
        for (xml, word) in [
            (
                r#"<gml:LineString><gml:pos>1 2</gml:pos><gml:pointProperty><gml:Point><gml:pos>3 4</gml:pos></gml:Point></gml:pointProperty><gml:pos>5 6</gml:pos></gml:LineString>"#,
                "pointProperty",
            ),
            (
                r#"<gml:LineString><gml:coordinates>1,2 3,4</gml:coordinates></gml:LineString>"#,
                "coordinates",
            ),
            (
                r#"<gml:LineString><gml:pos>9 9</gml:pos><gml:posList>1 2 3 4</gml:posList></gml:LineString>"#,
                "more than once",
            ),
            (
                r#"<gml:LineString><gml:posList>1 2 3 4</gml:posList><gml:posList>3 4 5 6</gml:posList></gml:LineString>"#,
                "more than once",
            ),
            (
                r#"<gml:Polygon><gml:exterior><gml:LinearRing><gml:pos>0 0</gml:pos><gml:pos>1 0</gml:pos><gml:pos>1 1</gml:pos><gml:pointRep><gml:Point><gml:pos>0 1</gml:pos></gml:Point></gml:pointRep><gml:pos>0 0</gml:pos></gml:LinearRing></gml:exterior></gml:Polygon>"#,
                "pointRep",
            ),
        ] {
            let e = geom(xml).unwrap_err();
            assert!(e.contains(word), "{xml}: {e}");
        }
    }

    #[test]
    fn an_envelope_has_two_corners() {
        let (s, _) = geom(
            r#"<gml:Envelope srsName="urn:ogc:def:crs:EPSG::28992" srsDimension="2"><gml:lowerCorner>1 2</gml:lowerCorner><gml:upperCorner>3 4</gml:upperCorner></gml:Envelope>"#,
        )
        .unwrap();
        assert_eq!(s.geometry, Geometry::Envelope(p(1., 2.), p(3., 4.)));
    }

    /// A line in Amersfoort, where RD's numbers are what they are meant to be.
    const RD: &str = r#"srsName="urn:ogc:def:crs:EPSG::28992""#;

    #[test]
    fn a_line_as_kadaster_wants_it_breaks_nothing() {
        let (_, w) = geom(&format!(
            r#"<gml:LineString {RD} srsDimension="2"><gml:posList>155000 463000 155010.125 463010</gml:posList></gml:LineString>"#
        ))
        .unwrap();
        assert_eq!(
            w,
            Warn {
                points: 2,
                ..Warn::default()
            }
        );
    }

    #[test]
    fn the_coordinate_system_attributes() {
        // No srsName at all, and no srsDimension: RD assumed, two numbers a position.
        let (_, w) = geom(
            r#"<gml:LineString><gml:posList>155000 463000 155010 463010</gml:posList></gml:LineString>"#,
        )
        .unwrap();
        assert!(w.srs_missing && w.dim_missing && !w.srs_spelling);
        // srsDimension on the posList is enough; EPSG:28992 in capitals is accepted, as
        // Kadaster accepts it; the opengis.net form is not one of Kadaster's.
        let (_, w) = geom(
            r#"<gml:LineString srsName="EPSG:28992"><gml:posList srsDimension="2">155000 463000 155010 463010</gml:posList></gml:LineString>"#,
        )
        .unwrap();
        assert!(!w.srs_missing && !w.dim_missing && !w.srs_spelling);
        let (_, w) = geom(
            r#"<gml:Point srsName="http://www.opengis.net/def/crs/EPSG/0/28992"><gml:pos>155000 463000</gml:pos></gml:Point>"#,
        )
        .unwrap();
        assert!(w.srs_spelling);
        // An srsDimension of 3 under 28992 is read as it says, and noted as contradicting.
        let (s, w) = geom(&format!(
            r#"<gml:LineString {RD} srsDimension="3"><gml:posList>155000 463000 -1.5 155010 463010 -1.6</gml:posList></gml:LineString>"#
        ))
        .unwrap();
        assert!(w.dim_contradicts && !w.heights && w.outside == 0);
        assert_eq!(s.geometry.positions()[1].z, Some(-1.6));
    }

    #[test]
    fn heights_without_srs_dimension_are_suspected_and_kept_as_read() {
        // N1: three numbers a position, read two at a time. The positions stay as read.
        let (s, w) = geom(&format!(
            r#"<gml:LineString {RD}><gml:posList>155000 463000 -1.5 155010 463010 -1.6</gml:posList></gml:LineString>"#
        ))
        .unwrap();
        assert!(w.heights);
        assert_eq!(w.outside, 2);
        assert_eq!(s.geometry.positions().len(), 3);
        // A line that is simply somewhere else is outside, without the suspicion of heights.
        let (_, w) = geom(&format!(
            r#"<gml:LineString {RD}><gml:posList>1 2 3 4</gml:posList></gml:LineString>"#
        ))
        .unwrap();
        assert!(!w.heights && w.outside == 2);
        // With 7415 three numbers are a position: nothing to suspect.
        let (_, w) = geom(
            r#"<gml:LineString srsName="urn:ogc:def:crs:EPSG::7415"><gml:posList>155000 463000 -1.5 155010 463010 -1.6</gml:posList></gml:LineString>"#,
        )
        .unwrap();
        assert!(!w.heights && w.outside == 0 && w.dim_missing);
    }

    #[test]
    fn decimals_and_points_are_counted_as_written() {
        let (_, w) = geom(&format!(
            r#"<gml:Point {RD} srsDimension="2"><gml:pos>155000.1234 463000</gml:pos></gml:Point>"#
        ))
        .unwrap();
        assert!(w.decimals);
        let (_, w) = geom(&format!(
            r#"<gml:Point {RD} srsDimension="2"><gml:pos>155000.123 4.63E5</gml:pos></gml:Point>"#
        ))
        .unwrap();
        assert!(!w.decimals);
        // Kadaster counts a point two segments share in each of them.
        let (s, w) = geom(&format!(
            r#"<gml:Curve {RD}><gml:segments>
               <gml:LineStringSegment><gml:posList>155000 463000 155001 463000</gml:posList></gml:LineStringSegment>
               <gml:LineStringSegment><gml:posList>155001 463000 155002 463000</gml:posList></gml:LineStringSegment>
               </gml:segments></gml:Curve>"#
        ))
        .unwrap();
        assert_eq!((w.points, s.geometry.positions().len()), (4, 3));
    }

    #[test]
    fn rd_area() {
        assert!(in_rd_area(155_000.0, 463_000.0)); // Amersfoort
        assert!(!in_rd_area(463_000.0, -1.5)); // a northing and a height
        assert!(!in_rd_area(-1.5, 155_000.0)); // a height and an easting
        // A net that runs on across a border: 20 km past the area is no doubt, 30 km is.
        assert!(in_rd_area(304_000.0, 463_000.0)); // into Germany
        assert!(!in_rd_area(315_000.0, 463_000.0));
        assert!(in_rd_area(190_000.0, 287_000.0)); // south of Limburg, into Belgium
        assert!(!in_rd_area(190_000.0, 276_000.0));
    }

    #[test]
    fn heights_are_caught_at_the_border_too() {
        // At the easternmost of the Netherlands an easting read as a northing falls inside the
        // margin, and the northing that follows, read with its height, never does.
        let (_, w) = geom(&format!(
            r#"<gml:LineString {RD}><gml:posList>283000 580000 -1.5 283010 580010 -1.6</gml:posList></gml:LineString>"#
        ))
        .unwrap();
        assert!(w.outside == 1 && w.heights, "{w:?}");
    }

    #[test]
    fn epsg_spellings() {
        for s in [
            "urn:ogc:def:crs:EPSG::28992",
            "EPSG:28992",
            "epsg:28992",
            "http://www.opengis.net/def/crs/EPSG/0/28992",
        ] {
            assert_eq!(epsg_code(s), Some(28992), "{s}");
        }
        assert_eq!(epsg_code("28992"), None);
    }
}
