//! How a feature is drawn, for the formats that carry a style (QGIS, ArcGIS, DXF), in two looks
//! ([`Look`]): the page's clean one, the default, and PMKL's as Kadaster draws it. [`paint`]
//! says what a feature draws in either, and each format translates that.
//!
//! The colours are PMKL's in both looks, as KLIC's style files give them and as the page
//! draws them (`web/js/pmkl.js`).

use openklic_layers::Kind;

use crate::table::Shape;

/// The thema colours, in the order a legend lists them.
pub const THEMA_RGB: [(&str, Rgb); 15] = [
    ("water", Rgb(0, 0, 255)),
    ("datatransport", Rgb(0, 255, 0)),
    ("gasLageDruk", Rgb(255, 215, 80)),
    ("gasHogeDruk", Rgb(255, 175, 60)),
    ("buisleidingGevaarlijkeInhoud", Rgb(255, 127, 0)),
    ("laagspanning", Rgb(150, 0, 0)),
    ("middenspanning", Rgb(200, 0, 0)),
    ("hoogspanning", Rgb(255, 0, 0)),
    ("landelijkHoogspanningsnet", Rgb(255, 0, 0)),
    ("petrochemie", Rgb(182, 74, 0)),
    ("rioolVrijverval", Rgb(186, 56, 168)),
    ("rioolOnderOverOfOnderdruk", Rgb(128, 0, 128)),
    ("warmte", Rgb(0, 128, 128)),
    ("overig", Rgb(111, 92, 16)),
    ("wees", Rgb(145, 138, 111)),
];

/// The thema names a legend shows.
pub const THEMA_NAME: [(&str, &str); 15] = [
    ("water", "Water"),
    ("datatransport", "Datatransport"),
    ("gasLageDruk", "Gas lage druk"),
    ("gasHogeDruk", "Gas hoge druk"),
    (
        "buisleidingGevaarlijkeInhoud",
        "Buisleiding gevaarlijke inhoud",
    ),
    ("laagspanning", "Laagspanning"),
    ("middenspanning", "Middenspanning"),
    ("hoogspanning", "Hoogspanning"),
    ("landelijkHoogspanningsnet", "Landelijk hoogspanningsnet"),
    ("petrochemie", "Petrochemie"),
    ("rioolVrijverval", "Riool vrijverval"),
    (
        "rioolOnderOverOfOnderdruk",
        "Riool onder over- of onderdruk",
    ),
    ("warmte", "Warmte"),
    ("overig", "Overig"),
    ("wees", "Wees"),
];

/// The Dutch names of the IMKL classes, as the page shows them (`web/js/strings.js`).
const CLASS_NAME: [(&str, &str); 27] = [
    ("Elektriciteitskabel", "Elektriciteitskabel"),
    ("Telecommunicatiekabel", "Telecommunicatiekabel"),
    ("Waterleiding", "Waterleiding"),
    ("Rioolleiding", "Rioolleiding"),
    (
        "OlieGasChemicalienPijpleiding",
        "Olie-, gas- of chemicaliënleiding",
    ),
    ("ThermischePijpleiding", "Warmteleiding"),
    ("Mantelbuis", "Mantelbuis"),
    ("Kabelbed", "Kabelbed"),
    ("Duct", "Koker"),
    ("Kast", "Kast"),
    ("Mangat", "Mangat"),
    ("TechnischGebouw", "Technisch gebouw"),
    ("Toren", "Toren"),
    ("Mast", "Mast"),
    ("Appurtenance", "Leidingelement"),
    ("Annotatie", "Annotatie"),
    ("Maatvoering", "Maatvoering"),
    ("ExtraDetailinfo", "Extra detailinformatie"),
    ("DiepteTovMaaiveld", "Diepte t.o.v. maaiveld"),
    ("DiepteNAP", "Diepte t.o.v. NAP"),
    ("EigenTopografie", "Eigen topografie"),
    ("ExtraGeometrie", "Extra geometrie"),
    ("AanduidingEisVoorzorgsmaatregel", "Eis voorzorgsmaatregel"),
    ("Orientatiepolygoon", "Oriëntatiegebied"),
    ("Graafpolygoon", "Graafgebied"),
    ("Informatiepolygoon", "Informatiegebied"),
    ("UtilityLink", "UtilityLink (losse ligging)"),
];

/// A class's Dutch name, or the IMKL name itself.
#[must_use]
pub fn class_name(class: &str) -> &str {
    CLASS_NAME
        .iter()
        .find(|(c, _)| *c == class)
        .map_or(class, |(_, n)| n)
}

/// A colour.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct Rgb(pub u8, pub u8, pub u8);

/// No thema, or one PMKL does not name.
pub const NO_THEMA: Rgb = Rgb(130, 130, 130);
pub const BLACK: Rgb = Rgb(0, 0, 0);
/// 6.2–6.4: EigenTopografie is grey whatever its thema.
pub const TOPO_GREY: Rgb = Rgb(102, 102, 102);
/// 2.2, 8.2–8.4: the request's polygons.
pub const MAGENTA: Rgb = Rgb(255, 0, 255);

/// The colour of a thema code.
#[must_use]
pub fn thema_rgb(thema: Option<&str>) -> Rgb {
    thema
        .and_then(|t| THEMA_RGB.iter().find(|(c, _)| *c == t))
        .map_or(NO_THEMA, |(_, rgb)| *rgb)
}

/// A thema's name in a legend, or the code itself when PMKL does not name it.
#[must_use]
pub fn thema_name(thema: Option<&str>) -> String {
    match thema {
        None => "Geen thema".to_string(),
        Some(t) => THEMA_NAME
            .iter()
            .find(|(c, _)| *c == t)
            .map_or_else(|| t.to_string(), |(_, n)| (*n).to_string()),
    }
}

/// The colour a kind is drawn in whatever its thema, if it has one.
#[must_use]
pub fn fixed_rgb(kind: Kind) -> Option<Rgb> {
    match kind {
        Kind::Annotatie | Kind::Maatvoering | Kind::ExtraDetailinfo | Kind::Diepte => Some(BLACK),
        Kind::EigenTopografie => Some(TOPO_GREY),
        Kind::Aanvraag => Some(MAGENTA),
        _ => None,
    }
}

/// PMKL's three states (2.3.2), from a status code as the levering gives it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum State {
    InGebruik,
    Geprojecteerd,
    BuitenGebruik,
}

/// The status codes PMKL draws as projected, and as out of use. Any other is in use, as the
/// map draws it (`openklic_layers::Status`).
pub const PROJECTED: [&str; 3] = ["projected", "underConstruction", "plan"];
pub const OUT_OF_USE: [&str; 2] = ["disused", "decommissioned"];

impl State {
    #[must_use]
    pub fn of(status: Option<&str>) -> Self {
        match status {
            Some(s) if PROJECTED.contains(&s) => Self::Geprojecteerd,
            Some(s) if OUT_OF_USE.contains(&s) => Self::BuitenGebruik,
            _ => Self::InGebruik,
        }
    }

    /// What a legend adds to the thema's name.
    #[must_use]
    pub fn suffix(self) -> &'static str {
        match self {
            Self::InGebruik => "",
            Self::Geprojecteerd => " (geprojecteerd)",
            Self::BuitenGebruik => " (buiten gebruik)",
        }
    }
}

impl Rgb {
    /// The colour at an opacity (0–255) over white paper, for formats without transparency.
    #[must_use]
    pub fn over_white(self, alpha: u8) -> Self {
        let a = u16::from(alpha);
        #[allow(clippy::cast_possible_truncation)]
        let mix = |c: u8| ((u16::from(c) * a + 255 * (255 - a) + 127) / 255) as u8;
        Self(mix(self.0), mix(self.1), mix(self.2))
    }

    /// `#rrggbb`.
    #[must_use]
    pub fn hex(self) -> String {
        format!("#{:02x}{:02x}{:02x}", self.0, self.1, self.2)
    }

    /// The colour as one number, `0xRRGGBB` (DXF's true colour, group 420).
    #[must_use]
    pub fn packed(self) -> u32 {
        (u32::from(self.0) << 16) | (u32::from(self.1) << 8) | u32::from(self.2)
    }
}

/// Which look a download carries.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Hash)]
pub enum Look {
    /// The page's (the default): lines in their thema colour, dashed by status; a mantelbuis a
    /// soft band of its thema; areas a light fill with their outline, an EV area's edge dashed;
    /// markers filled with a white edge, white inside their colour when planned or out of use.
    #[default]
    Clean,
    /// PMKL 3.0 as Kadaster draws it: a mantelbuis two lines, EV areas hatched, PMKL's dashes
    /// and widths, markers hollow.
    Pmkl,
}

impl Look {
    /// `clean` or `pmkl`, the names the page, the Python package and the example use.
    #[must_use]
    pub fn from_code(code: &str) -> Option<Self> {
        match code {
            "clean" => Some(Self::Clean),
            "pmkl" => Some(Self::Pmkl),
            _ => None,
        }
    }

    #[must_use]
    pub fn code(self) -> &'static str {
        match self {
            Self::Clean => "clean",
            Self::Pmkl => "pmkl",
        }
    }

    /// The order things are drawn in, bottom first. PMKL draws a mantelbuis over its cables
    /// (10.1); the clean look lays the band under them.
    #[must_use]
    pub fn draw_order(self) -> [Kind; 14] {
        let mut order = [
            Kind::EigenTopografie,
            Kind::ExtraDetailinfo,
            Kind::EisVoorzorgsmaatregel,
            Kind::ExtraGeometrie,
            Kind::Mantelbuis,
            Kind::Koker,
            Kind::Kabel,
            Kind::Overig,
            Kind::Container,
            Kind::Leidingelement,
            Kind::Diepte,
            Kind::Maatvoering,
            Kind::Annotatie,
            Kind::Aanvraag,
        ];
        if self == Self::Pmkl {
            order[4..8].rotate_left(1);
        }
        order
    }
}

/// A line as it is drawn: colour, opacity (0–255), and width and dashes in millimetres on paper.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Pen {
    pub colour: Rgb,
    pub alpha: u8,
    pub width_mm: f64,
    pub dash_mm: &'static [f64],
}

impl Pen {
    const fn new(colour: Rgb, width_mm: f64, dash_mm: &'static [f64]) -> Self {
        Self {
            colour,
            alpha: 255,
            width_mm,
            dash_mm,
        }
    }
}

/// How an area is filled.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Fill {
    None,
    /// A colour at an opacity (0–255).
    Solid(Rgb, u8),
    /// PMKL 6.5: diagonal lines in the colour.
    Hatch(Rgb),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MarkerShape {
    Circle,
    Square,
    Cross,
}

/// A point's symbol: `fill` None is hollow; an `outline_mm` of 0 has no outline.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Marker {
    pub shape: MarkerShape,
    pub size_mm: f64,
    pub fill: Option<Rgb>,
    pub outline: Rgb,
    pub outline_mm: f64,
}

/// What a feature draws, in a format's terms.
#[derive(Debug, Clone, PartialEq)]
pub enum Paint {
    /// Lines on top of each other, bottom first.
    Lines(Vec<Pen>),
    Area {
        fill: Fill,
        outline: Pen,
    },
    Point(Marker),
}

/// The page's pixel on paper, as PMKL counts it.
const PX: f64 = 0.28;
const WHITE: Rgb = Rgb(255, 255, 255);

/// The page's dashes (`web/js/pmkl.js` `statusDash`, 7 on 4 and 2 on 3.5 px), in millimetres.
const CLEAN_PROJECTED: [f64; 2] = [7.0 * PX, 4.0 * PX];
const CLEAN_OUT_OF_USE: [f64; 2] = [2.0 * PX, 3.5 * PX];
/// An EV area's edge, and where a detail drawing applies, and the request's outline.
const CLEAN_EDGE: [f64; 2] = [7.0 * PX, 4.0 * PX];
const CLEAN_DETAIL: [f64; 2] = [5.0 * PX, 3.0 * PX];
const CLEAN_REQUEST: [f64; 2] = [14.0 * PX, 6.0 * PX];

/// What `kind` draws as a `shape` in colour `c` and `state`, in a look. The clean look is the
/// page's (`web/js/pmkl.js` `shapeStyle`) at PMKL's 0.28 mm a pixel.
#[must_use]
pub fn paint(kind: Kind, class: &str, shape: Shape, c: Rgb, state: State, look: Look) -> Paint {
    match look {
        Look::Clean => clean(kind, class, shape, c, state),
        Look::Pmkl => pmkl(kind, shape, c, state),
    }
}

/// The dashes a line takes for its status, in a look, in millimetres on paper.
#[must_use]
pub fn status_dash_mm(state: State, look: Look) -> &'static [f64] {
    match (look, state) {
        (_, State::InGebruik) => &[],
        (Look::Clean, State::Geprojecteerd) => &CLEAN_PROJECTED,
        (Look::Clean, State::BuitenGebruik) => &CLEAN_OUT_OF_USE,
        (Look::Pmkl, State::Geprojecteerd) => &PMKL_PROJECTED,
        (Look::Pmkl, State::BuitenGebruik) => &PMKL_OUT_OF_USE,
    }
}

fn clean(kind: Kind, class: &str, shape: Shape, c: Rgb, state: State) -> Paint {
    let dash = status_dash_mm(state, Look::Clean);
    let in_use = state == State::InGebruik;
    // The pen of a line, and of an area's outline.
    let pen = match kind {
        Kind::Kabel | Kind::Koker | Kind::Overig => Pen::new(c, 2.0 * PX, dash),
        Kind::ExtraGeometrie | Kind::Container => Pen::new(c, 1.5 * PX, dash),
        Kind::EisVoorzorgsmaatregel => Pen::new(c, 1.5 * PX, &CLEAN_EDGE),
        Kind::EigenTopografie => Pen::new(c, PX, if in_use { &[] } else { &CLEAN_OUT_OF_USE }),
        Kind::ExtraDetailinfo => Pen::new(c, PX, &CLEAN_DETAIL),
        Kind::Aanvraag if class == "Informatiepolygoon" => Pen::new(c, PX, &[]),
        Kind::Aanvraag => Pen::new(c, 2.5 * PX, &CLEAN_REQUEST),
        _ => Pen::new(c, PX, &[]),
    };
    match shape {
        // A sleeve: a soft band of its thema under the cables it carries.
        Shape::Line if kind == Kind::Mantelbuis => Paint::Lines(vec![Pen {
            colour: c,
            alpha: if in_use { 64 } else { 31 },
            width_mm: 7.0 * PX,
            dash_mm: &[],
        }]),
        Shape::Line => Paint::Lines(vec![pen]),
        Shape::Area => {
            let fill = match kind {
                Kind::EisVoorzorgsmaatregel => Fill::Solid(c, 38),
                Kind::ExtraDetailinfo => Fill::Solid(c, 15),
                Kind::Aanvraag if class == "Informatiepolygoon" => Fill::Solid(c, 20),
                Kind::Aanvraag
                | Kind::EigenTopografie
                | Kind::Annotatie
                | Kind::Maatvoering
                | Kind::Diepte => Fill::None,
                Kind::Mantelbuis => Fill::Solid(c, if in_use { 64 } else { 31 }),
                _ => Fill::Solid(c, 31),
            };
            Paint::Area { fill, outline: pen }
        }
        Shape::Point => Paint::Point(match kind {
            Kind::Diepte => Marker {
                shape: MarkerShape::Cross,
                size_mm: 2.0,
                fill: None,
                outline: c,
                outline_mm: 0.3,
            },
            Kind::ExtraDetailinfo => Marker {
                shape: MarkerShape::Circle,
                size_mm: 2.0,
                fill: Some(WHITE),
                outline: c,
                outline_mm: 0.3,
            },
            Kind::Annotatie | Kind::Maatvoering => Marker {
                shape: MarkerShape::Circle,
                size_mm: 0.8,
                fill: Some(c),
                outline: c,
                outline_mm: 0.0,
            },
            // Filled in the thema colour with a white edge; out of use or planned, white
            // inside its colour.
            _ => Marker {
                shape: if kind == Kind::Container {
                    MarkerShape::Square
                } else {
                    MarkerShape::Circle
                },
                size_mm: if kind == Kind::Container { 2.5 } else { 1.8 },
                fill: Some(if in_use { c } else { WHITE }),
                outline: if in_use { WHITE } else { c },
                outline_mm: 0.3,
            },
        }),
    }
}

/// PMKL's dashes (2.3.2), in millimetres on paper: its pixels at 0.28 mm each.
const PMKL_PROJECTED: [f64; 2] = [1.12, 4.48];
const PMKL_OUT_OF_USE: [f64; 4] = [11.2, 3.36, 2.24, 3.36];

/// A line's width in PMKL: 2 px for a cable, 1 px for what is drawn thin.
fn pmkl_line_mm(kind: Kind) -> f64 {
    match kind {
        Kind::Mantelbuis => 1.4,
        Kind::Annotatie
        | Kind::Maatvoering
        | Kind::EigenTopografie
        | Kind::ExtraDetailinfo
        | Kind::Diepte => 0.28,
        Kind::Aanvraag => 0.84,
        _ => 0.56,
    }
}

fn pmkl(kind: Kind, shape: Shape, c: Rgb, state: State) -> Paint {
    let dash = status_dash_mm(state, Look::Pmkl);
    let width = pmkl_line_mm(kind);
    let hollow = state != State::InGebruik;
    let thin = matches!(
        kind,
        Kind::Aanvraag
            | Kind::EigenTopografie
            | Kind::ExtraDetailinfo
            | Kind::Annotatie
            | Kind::Maatvoering
    );
    match shape {
        // 4.5: a thema line with a white line inside it.
        Shape::Line if kind == Kind::Mantelbuis => Paint::Lines(vec![
            Pen::new(c, width, dash),
            Pen::new(WHITE, width * 0.6, dash),
        ]),
        Shape::Line => Paint::Lines(vec![Pen::new(c, width, dash)]),
        Shape::Area => {
            let (fill, outline) = if thin {
                (Fill::None, Pen::new(c, width, dash))
            } else if kind == Kind::EisVoorzorgsmaatregel {
                // 6.5: an area that asks for precautions, hatched in the thema colour.
                (Fill::Hatch(c), Pen::new(c, 0.28, dash))
            } else {
                (Fill::Solid(c, 70), Pen::new(c, 0.4, dash))
            };
            Paint::Area { fill, outline }
        }
        Shape::Point => Paint::Point(match kind {
            // 5.2: a container is a square in the thema colour.
            Kind::Container => Marker {
                shape: MarkerShape::Square,
                size_mm: 2.5,
                fill: Some(WHITE),
                outline: c,
                outline_mm: 0.5,
            },
            Kind::Diepte => Marker {
                shape: MarkerShape::Cross,
                size_mm: 2.0,
                fill: None,
                outline: c,
                outline_mm: 0.3,
            },
            Kind::ExtraDetailinfo => Marker {
                shape: MarkerShape::Circle,
                size_mm: 2.0,
                fill: Some(WHITE),
                outline: c,
                outline_mm: 0.3,
            },
            Kind::Annotatie | Kind::Maatvoering => Marker {
                shape: MarkerShape::Circle,
                size_mm: 0.8,
                fill: Some(c),
                outline: c,
                outline_mm: 0.0,
            },
            _ => Marker {
                shape: MarkerShape::Circle,
                size_mm: 1.6,
                fill: (!hollow).then_some(c),
                outline: c,
                outline_mm: 0.3,
            },
        }),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const RED: Rgb = Rgb(200, 0, 0);

    #[test]
    fn the_clean_look_lays_a_soft_band_under_the_cables() {
        let band = paint(
            Kind::Mantelbuis,
            "Mantelbuis",
            Shape::Line,
            RED,
            State::InGebruik,
            Look::Clean,
        );
        let Paint::Lines(pens) = band else {
            panic!("a line")
        };
        assert_eq!(pens.len(), 1);
        assert!(pens[0].alpha < 255 && pens[0].width_mm > 1.5);
        let order = Look::Clean.draw_order();
        let at = |k| order.iter().position(|x| *x == k).unwrap();
        assert!(at(Kind::Mantelbuis) < at(Kind::Kabel));
    }

    #[test]
    fn pmkl_draws_a_sleeve_as_two_lines_over_the_cables() {
        let sleeve = paint(
            Kind::Mantelbuis,
            "Mantelbuis",
            Shape::Line,
            RED,
            State::InGebruik,
            Look::Pmkl,
        );
        let Paint::Lines(pens) = sleeve else {
            panic!("a line")
        };
        assert_eq!(pens.len(), 2);
        assert_eq!(pens[1].colour, WHITE);
        let order = Look::Pmkl.draw_order();
        let at = |k| order.iter().position(|x| *x == k).unwrap();
        assert!(at(Kind::Mantelbuis) > at(Kind::Kabel));
    }

    #[test]
    fn an_ev_area_is_lightly_filled_or_hatched() {
        let ev = |look| {
            paint(
                Kind::EisVoorzorgsmaatregel,
                "AanduidingEisVoorzorgsmaatregel",
                Shape::Area,
                RED,
                State::InGebruik,
                look,
            )
        };
        let Paint::Area { fill, outline } = ev(Look::Clean) else {
            panic!("an area")
        };
        assert_eq!(fill, Fill::Solid(RED, 38));
        assert!(!outline.dash_mm.is_empty(), "its edge dashed");
        let Paint::Area { fill, .. } = ev(Look::Pmkl) else {
            panic!("an area")
        };
        assert_eq!(fill, Fill::Hatch(RED));
    }

    #[test]
    fn dashes_by_status() {
        let cable = |state, look| match paint(
            Kind::Kabel,
            "Elektriciteitskabel",
            Shape::Line,
            RED,
            state,
            look,
        ) {
            Paint::Lines(p) => p[0].dash_mm,
            _ => panic!("a line"),
        };
        assert!(cable(State::InGebruik, Look::Clean).is_empty());
        assert_eq!(
            cable(State::Geprojecteerd, Look::Clean),
            status_dash_mm(State::Geprojecteerd, Look::Clean)
        );
        assert_eq!(cable(State::BuitenGebruik, Look::Pmkl), &PMKL_OUT_OF_USE);
    }

    #[test]
    fn looks_by_their_codes() {
        for look in [Look::Clean, Look::Pmkl] {
            assert_eq!(Look::from_code(look.code()), Some(look));
        }
        assert_eq!(Look::default(), Look::Clean);
        assert_eq!(Look::from_code("kadaster"), None);
    }

    #[test]
    fn a_colour_over_white() {
        assert_eq!(RED.over_white(255), RED);
        assert_eq!(RED.over_white(0), WHITE);
        assert_eq!(Rgb(0, 0, 0).over_white(64), Rgb(191, 191, 191));
    }
}
