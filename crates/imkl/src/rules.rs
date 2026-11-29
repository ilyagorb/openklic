//! The rules Kadaster checks the geometry of netbeheerders' uploads against, checked again on
//! what the levering holds, so that what Kadaster should have caught is still said.
//!
//! The source is Kadaster's "Toelichting controles netinformatie KLIC"
//! (github.com/kadaster/klic-win, `Toepassing IMKL/`), section *Geometrie*. A breach is counted
//! in the report per rule and class; the geometry stays as it was read, since the reader
//! repairs nothing and drops nothing. Three rules say a position may not be where the
//! netbeheerder meant it, and those geometries are also listed one by one, for the map to warn
//! of (`Report::doubtful_positions`).
//!
//! What reading already enforces is not repeated here: a coordinate system other than RD New
//! (with or without NAP heights), a number that is not one, a count of numbers that is no
//! multiple of the dimension, a point without exactly one position, a line of fewer than two and
//! a ring of fewer than three. Those geometries are not read at all, and are issues.
//!
//! Left out, for cost or doubt: whether the surfaces of a MultiSurface overlap (a polygon
//! intersection per pair, for 21 MultiSurfaces in the corpus), whether two rings of one polygon
//! cross (touching in one point is allowed there, which a plain segment test cannot tell from
//! crossing), and the arcs Kadaster allows in no IMKL geometry (refused when read).

use crate::gml::Warn;
use crate::record::{Geometry, Pos};

/// One rule. The key is what the report and the JSON carry; it never changes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Rule {
    /// No `srsName` on the geometry: RD New was assumed.
    SrsNameMissing,
    /// A `srsName` spelled other than `urn:ogc:def:crs:EPSG::28992` or `epsg:28992`.
    SrsNameSpelling,
    /// No `srsDimension` over the positions.
    SrsDimensionMissing,
    /// An `srsDimension` its `srsName` contradicts. Doubtful: which one is wrong is open.
    SrsDimensionContradicts,
    /// Positions more than 25 km outside the area RD New is defined for. Doubtful.
    OutsideRd,
    /// Three numbers a position, it seems, read two at a time (N1). Doubtful.
    HeightsAsPositions,
    /// More than 5000 positions in one geometry.
    MorePointsThan5000,
    /// A number with more than three decimals.
    MoreDecimalsThan3,
    /// A ring that does not end where it starts (closed by the reader).
    RingNotClosed,
    /// A curve segment that does not start where the one before ends (joined by the reader).
    CurveGap,
    /// An exterior ring that runs clockwise (seen from above).
    ExteriorClockwise,
    /// An interior ring that runs counter-clockwise.
    InteriorCounterClockwise,
    /// A ring that crosses or touches itself.
    RingSelfIntersects,
    /// An interior ring (a hole) with a corner outside its exterior ring.
    InteriorOutsideExterior,
    /// Two rings of one polygon with the same corners.
    IdenticalRings,
}

impl Rule {
    pub(crate) fn key(self) -> &'static str {
        match self {
            Self::SrsNameMissing => "srsNameMissing",
            Self::SrsNameSpelling => "srsNameSpelling",
            Self::SrsDimensionMissing => "srsDimensionMissing",
            Self::SrsDimensionContradicts => "srsDimensionContradicts",
            Self::OutsideRd => "outsideRd",
            Self::HeightsAsPositions => "heightsAsPositions",
            Self::MorePointsThan5000 => "morePointsThan5000",
            Self::MoreDecimalsThan3 => "moreDecimalsThan3",
            Self::RingNotClosed => "ringNotClosed",
            Self::CurveGap => "curveGap",
            Self::ExteriorClockwise => "exteriorClockwise",
            Self::InteriorCounterClockwise => "interiorCounterClockwise",
            Self::RingSelfIntersects => "ringSelfIntersects",
            Self::InteriorOutsideExterior => "interiorOutsideExterior",
            Self::IdenticalRings => "identicalRings",
        }
    }
}

/// Kadaster: "Het maximaal aantal punten wat een geometrieobject mag bevatten is ingesteld op
/// 5000 punten."
const MAX_POINTS: u32 = 5000;

/// The rules a geometry breaks, from what reading it noticed and from its rings.
pub(crate) fn broken(geometry: &Geometry, warn: &Warn) -> Vec<Rule> {
    let mut out = Vec::new();
    for (breach, rule) in [
        (warn.srs_missing, Rule::SrsNameMissing),
        (warn.srs_spelling, Rule::SrsNameSpelling),
        (warn.dim_missing, Rule::SrsDimensionMissing),
        (warn.dim_contradicts, Rule::SrsDimensionContradicts),
        (warn.outside > 0, Rule::OutsideRd),
        (warn.heights, Rule::HeightsAsPositions),
        (warn.points > MAX_POINTS, Rule::MorePointsThan5000),
        (warn.decimals, Rule::MoreDecimalsThan3),
        (warn.unclosed, Rule::RingNotClosed),
        (warn.gaps > 0, Rule::CurveGap),
    ] {
        if breach {
            out.push(rule);
        }
    }
    let mut rings = RingBreaches::default();
    match geometry {
        Geometry::Polygon(p) => rings.polygon(p),
        Geometry::MultiPolygon(ps) => ps.iter().for_each(|p| rings.polygon(p)),
        _ => {}
    }
    for (breach, rule) in [
        (rings.exterior_clockwise, Rule::ExteriorClockwise),
        (rings.interior_ccw, Rule::InteriorCounterClockwise),
        (rings.self_intersects, Rule::RingSelfIntersects),
        (rings.interior_outside, Rule::InteriorOutsideExterior),
        (rings.identical, Rule::IdenticalRings),
    ] {
        if breach {
            out.push(rule);
        }
    }
    out
}

/// Why a geometry's positions may not be where the netbeheerder meant them, in a sentence for
/// the report; `None` when nothing says so.
pub(crate) fn doubt(warn: &Warn, positions: usize) -> Option<String> {
    let mut why = Vec::new();
    if warn.heights {
        why.push(
            "three numbers per position, it seems (heights?), without srsDimension: read two \
             at a time"
                .to_string(),
        );
    }
    if warn.outside > 0 {
        why.push(format!(
            "{} of {positions} positions lie more than 25 km outside the area RD New (EPSG:28992) \
             is defined for",
            warn.outside
        ));
    }
    if warn.dim_contradicts {
        why.push(
            "its srsDimension contradicts its srsName (28992 has 2 numbers per position, 7415 \
             has 3); read as srsDimension says"
                .to_string(),
        );
    }
    (!why.is_empty()).then(|| why.join("; "))
}

#[derive(Default)]
struct RingBreaches {
    exterior_clockwise: bool,
    interior_ccw: bool,
    self_intersects: bool,
    interior_outside: bool,
    identical: bool,
}

impl RingBreaches {
    fn polygon(&mut self, rings: &[Vec<Pos>]) {
        let Some((ext, holes)) = rings.split_first() else {
            return;
        };
        // Kadaster (ISO 19107): seen from above, the exterior counter-clockwise and the
        // interiors clockwise. RD's x is east and y north, so counter-clockwise is a positive
        // area. A ring without area has no direction and is left to the self-intersection test.
        if signed_area(ext) < 0.0 {
            self.exterior_clockwise = true;
        }
        for h in holes {
            if signed_area(h) > 0.0 {
                self.interior_ccw = true;
            }
        }
        for r in rings {
            if !self.self_intersects && self_intersects(r) {
                self.self_intersects = true;
            }
        }
        for h in holes {
            if !self.interior_outside && h.iter().any(|p| strictly_outside(*p, ext)) {
                self.interior_outside = true;
            }
        }
        for (i, a) in rings.iter().enumerate() {
            if rings[i + 1..].iter().any(|b| same_corners(a, b)) {
                self.identical = true;
            }
        }
    }
}

/// Twice the area enclosed by a closed ring, positive when it runs counter-clockwise.
fn signed_area(ring: &[Pos]) -> f64 {
    ring.windows(2)
        .map(|w| w[0].x * w[1].y - w[1].x * w[0].y)
        .sum()
}

/// Which side of the line a→b the point c lies on: positive left, negative right, zero on it.
fn orient(a: Pos, b: Pos, c: Pos) -> f64 {
    (b.x - a.x) * (c.y - a.y) - (b.y - a.y) * (c.x - a.x)
}

/// Whether c, known to be on the line through a and b, lies within the segment a–b.
fn within(a: Pos, b: Pos, c: Pos) -> bool {
    c.x >= a.x.min(b.x) && c.x <= a.x.max(b.x) && c.y >= a.y.min(b.y) && c.y <= a.y.max(b.y)
}

/// Whether segments a–b and c–d have a point in common.
fn segments_meet(a: Pos, b: Pos, c: Pos, d: Pos) -> bool {
    let (o1, o2, o3, o4) = (
        orient(a, b, c),
        orient(a, b, d),
        orient(c, d, a),
        orient(c, d, b),
    );
    if o1 * o2 < 0.0 && o3 * o4 < 0.0 {
        return true;
    }
    (o1 == 0.0 && within(a, b, c))
        || (o2 == 0.0 && within(a, b, d))
        || (o3 == 0.0 && within(c, d, a))
        || (o4 == 0.0 && within(c, d, b))
}

/// Whether a closed ring crosses or touches itself anywhere but where one segment hands over
/// to the next. A position repeated straight after itself is passed over, as GEOS does. The
/// segments are swept in order of their least x, so only those whose x ranges overlap are
/// compared: near linear for the rings a levering holds, where comparing every pair of a
/// 5000-point ring would take 12 million tests.
fn self_intersects(ring: &[Pos]) -> bool {
    let mut pts: Vec<Pos> = Vec::with_capacity(ring.len());
    for p in ring {
        if pts.last().is_none_or(|q| q.x != p.x || q.y != p.y) {
            pts.push(*p);
        }
    }
    let n = pts.len().saturating_sub(1);
    if n < 3 {
        // At most two segments, out and back: no area, a ring that lies on itself.
        return true;
    }
    let mut segs: Vec<(f64, f64, usize)> = (0..n)
        .map(|i| (pts[i].x.min(pts[i + 1].x), pts[i].x.max(pts[i + 1].x), i))
        .collect();
    segs.sort_by(|a, b| a.0.total_cmp(&b.0));
    for (k, &(_, max_x, i)) in segs.iter().enumerate() {
        for &(min_x, _, j) in &segs[k + 1..] {
            if min_x > max_x {
                break;
            }
            // Neighbours share one end, `via`, and meet elsewhere only by turning back along
            // each other (a spike): their far ends `p` and `q` then lie on one line through
            // `via`, on the same side of it.
            let neighbours = if (i + 1) % n == j {
                Some((pts[i], pts[j], pts[j + 1]))
            } else if (j + 1) % n == i {
                Some((pts[j], pts[i], pts[i + 1]))
            } else {
                None
            };
            if let Some((p, via, q)) = neighbours {
                let turns_back =
                    (p.x - via.x) * (q.x - via.x) + (p.y - via.y) * (q.y - via.y) > 0.0;
                if orient(p, via, q) == 0.0 && turns_back {
                    return true;
                }
            } else if segments_meet(pts[i], pts[i + 1], pts[j], pts[j + 1]) {
                return true;
            }
        }
    }
    false
}

/// Whether a point lies outside a closed ring, not on it.
fn strictly_outside(p: Pos, ring: &[Pos]) -> bool {
    let mut inside = false;
    for w in ring.windows(2) {
        let (a, b) = (w[0], w[1]);
        if orient(a, b, p) == 0.0 && within(a, b, p) {
            return false;
        }
        if (a.y > p.y) != (b.y > p.y) && p.x < a.x + (p.y - a.y) * (b.x - a.x) / (b.y - a.y) {
            inside = !inside;
        }
    }
    !inside
}

/// Whether two closed rings have the same corners, whatever the start or the direction.
fn same_corners(a: &[Pos], b: &[Pos]) -> bool {
    if a.len() != b.len() {
        return false;
    }
    let corners = |r: &[Pos]| {
        let mut c: Vec<(u64, u64)> = r[..r.len().saturating_sub(1)]
            .iter()
            .map(|p| (p.x.to_bits(), p.y.to_bits()))
            .collect();
        c.sort_unstable();
        c
    };
    corners(a) == corners(b)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ring(xy: &[(f64, f64)]) -> Vec<Pos> {
        xy.iter().map(|&(x, y)| Pos { x, y, z: None }).collect()
    }

    const SQUARE_CCW: &[(f64, f64)] = &[(0., 0.), (10., 0.), (10., 10.), (0., 10.), (0., 0.)];
    const HOLE_CW: &[(f64, f64)] = &[(2., 2.), (2., 4.), (4., 4.), (4., 2.), (2., 2.)];

    fn rules_of(rings: Vec<Vec<Pos>>) -> Vec<Rule> {
        broken(&Geometry::Polygon(rings), &Warn::default())
    }

    #[test]
    fn a_good_polygon_breaks_nothing() {
        assert!(rules_of(vec![ring(SQUARE_CCW), ring(HOLE_CW)]).is_empty());
    }

    #[test]
    fn winding() {
        let mut ext = ring(SQUARE_CCW);
        ext.reverse();
        let mut hole = ring(HOLE_CW);
        hole.reverse();
        assert_eq!(
            rules_of(vec![ext, hole]),
            vec![Rule::ExteriorClockwise, Rule::InteriorCounterClockwise]
        );
    }

    #[test]
    fn self_intersection() {
        // A bow tie crosses itself; a ring touching itself at a corner does too (OGC).
        let bow = ring(&[(0., 0.), (10., 10.), (10., 0.), (0., 10.), (0., 0.)]);
        assert!(self_intersects(&bow));
        let touch = ring(&[
            (0., 0.),
            (10., 0.),
            (5., 5.),
            (10., 10.),
            (0., 10.),
            (5., 5.),
            (0., 0.),
        ]);
        assert!(self_intersects(&touch));
        // A spike: out along an edge and back.
        let spike = ring(&[
            (0., 0.),
            (10., 0.),
            (15., 0.),
            (10., 0.),
            (10., 10.),
            (0., 0.),
        ]);
        assert!(self_intersects(&spike));
        // A position repeated is not a crossing.
        let repeated = ring(&[(0., 0.), (10., 0.), (10., 0.), (10., 10.), (0., 0.)]);
        assert!(!self_intersects(&repeated));
        assert!(!self_intersects(&ring(SQUARE_CCW)));
        // Collinear neighbours going on in the same direction are fine.
        let straight = ring(&[(0., 0.), (5., 0.), (10., 0.), (10., 10.), (0., 0.)]);
        assert!(!self_intersects(&straight));
    }

    #[test]
    fn a_hole_outside_and_identical_rings() {
        let outside = ring(&[(20., 2.), (20., 4.), (24., 4.), (24., 2.), (20., 2.)]);
        assert!(rules_of(vec![ring(SQUARE_CCW), outside]).contains(&Rule::InteriorOutsideExterior));
        // A hole touching the exterior from inside is not outside.
        let touching = ring(&[(0., 2.), (0., 4.), (4., 4.), (4., 2.), (0., 2.)]);
        assert!(
            !rules_of(vec![ring(SQUARE_CCW), touching]).contains(&Rule::InteriorOutsideExterior)
        );
        let mut same = ring(SQUARE_CCW);
        same.reverse();
        assert!(rules_of(vec![ring(SQUARE_CCW), same]).contains(&Rule::IdenticalRings));
    }

    #[test]
    fn doubt_names_what_is_wrong() {
        assert_eq!(doubt(&Warn::default(), 3), None);
        let w = Warn {
            outside: 2,
            heights: true,
            ..Warn::default()
        };
        let d = doubt(&w, 4).unwrap();
        assert!(d.contains("heights") && d.contains("2 of 4"), "{d}");
    }
}
