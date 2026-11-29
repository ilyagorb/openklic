//! The leveringen as a DXF drawing for CAD, in RD New metres.
//!
//! DXF R2004 (`AC1018`): the oldest version with true colours, so every thema is its PMKL colour
//! (with the nearest AutoCAD colour index beside it for programs that read only that). Text is
//! ANSI with `\U+` escapes for anything else, as DXF before R2007 has it. The dashes are the
//! look's ([`Look`]); R2004 has no transparency, so the clean look's soft mantelbuis band is its
//! colour mixed with white.
//!
//! - **Layers** by what a CAD user turns on and off: `KLIC <thema>` for the cables, kasten and
//!   elements of a thema and their areas, `KLIC <thema> mantelbuis` and `KLIC <thema> eis
//!   voorzorgsmaatregel` beside it, with `(geprojecteerd)` and `(buiten gebruik)` for what is not
//!   in use, drawn dashed; and a layer per kind that has no thema colour: `KLIC Annotatie`,
//!   `KLIC Maatvoering`, `KLIC Diepte`, `KLIC Eigen topografie`, `KLIC Extra detailinformatie`,
//!   and the request's areas.
//! - **Entities**: a line is an LWPOLYLINE, an area its rings as closed LWPOLYLINEs, a container
//!   a square of half a metre, an element a circle, the text of an annotation, a dimension or a
//!   depth a TEXT at the point and turn the levering gives (PMKL 9.1). Drawn in the look's
//!   order, the request's outline last.
//!
//! What a DXF cannot hold, the attributes of each feature, is in the GeoPackage.

use std::collections::BTreeMap;
use std::fmt::Write as _;

use openklic_imkl::Pos;
use openklic_layers::{Kind, MapFeature};

use crate::Source;
use crate::style::{
    Look, Paint, Rgb, State, class_name, fixed_rgb, paint, status_dash_mm, thema_name, thema_rgb,
};
use crate::table::{Parts, Shape, tables};

/// The height of text, in metres: about what the page shows at 1:250.
const TEXT_HEIGHT: f64 = 0.5;
/// A container's square and an element's circle, in metres.
const CONTAINER_SIZE: f64 = 0.5;
const ELEMENT_RADIUS: f64 = 0.15;

/// AutoCAD's colour index nearest a colour, from its palette: 1–9, then 24 hues in ten shades
/// (10–249), then greys.
fn aci(c: Rgb) -> u8 {
    let mut best = (u32::MAX, 7u8);
    let mut consider = |i: u8, r: f64, g: f64, b: f64| {
        let d = |a: f64, b: u8| {
            let x = a - f64::from(b);
            #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
            let y = (x * x) as u32;
            y
        };
        let dist = d(r, c.0) + d(g, c.1) + d(b, c.2);
        if dist < best.0 {
            best = (dist, i);
        }
    };
    let basic = [
        (1, 255.0, 0.0, 0.0),
        (2, 255.0, 255.0, 0.0),
        (3, 0.0, 255.0, 0.0),
        (4, 0.0, 255.0, 255.0),
        (5, 0.0, 0.0, 255.0),
        (6, 255.0, 0.0, 255.0),
        (8, 128.0, 128.0, 128.0),
        (9, 192.0, 192.0, 192.0),
    ];
    for (i, r, g, b) in basic {
        consider(i, r, g, b);
    }
    for i in 10u8..250 {
        let hue = f64::from((i - 10) / 10) * 15.0;
        let k = (i - 10) % 10;
        let v = [1.0, 1.0, 0.8, 0.8, 0.6, 0.6, 0.5, 0.5, 0.3, 0.3][k as usize] * 255.0;
        let s = if k % 2 == 0 { 1.0 } else { 0.5 };
        let h = hue / 60.0;
        let f = h - h.floor();
        let (p, q, t) = (v * (1.0 - s), v * (1.0 - s * f), v * (1.0 - s * (1.0 - f)));
        #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
        let (r, g, b) = match h.floor() as u32 % 6 {
            0 => (v, t, p),
            1 => (q, v, p),
            2 => (p, v, t),
            3 => (p, q, v),
            4 => (t, p, v),
            _ => (v, p, q),
        };
        consider(i, r, g, b);
    }
    for (i, g) in [
        (250u8, 51.0),
        (251, 91.0),
        (252, 132.0),
        (253, 173.0),
        (254, 214.0),
    ] {
        consider(i, g, g, g);
    }
    // Black and white are one index, 7, drawn in the contrast of the background.
    if c == Rgb(0, 0, 0) || c == Rgb(255, 255, 255) {
        return 7;
    }
    best.1
}

/// Text as DXF before R2007 holds it: ASCII, anything else as `\U+XXXX`.
fn text(s: &str) -> String {
    let mut out = String::new();
    for ch in s.chars() {
        match ch {
            '\r' | '\n' => out.push(' '),
            c if c.is_ascii() && !c.is_ascii_control() => out.push(c),
            c if (c as u32) <= 0xFFFF => {
                let _ = write!(out, "\\U+{:04X}", c as u32);
            }
            _ => out.push('?'),
        }
    }
    out
}

/// A layer name: letters, digits, spaces and `()-_` only, without accents.
fn layer_name(s: &str) -> String {
    s.chars()
        .map(|c| match c {
            'ë' | 'é' | 'è' | 'ê' => 'e',
            'ï' | 'í' => 'i',
            'ö' | 'ó' => 'o',
            'ü' | 'ú' => 'u',
            'á' | 'ä' => 'a',
            c if c.is_ascii_alphanumeric() || " ()-_.".contains(c) => c,
            _ => '_',
        })
        .collect()
}

#[derive(Debug, Clone, PartialEq)]
struct Layer {
    name: String,
    colour: Rgb,
    linetype: Linetype,
    /// In hundredths of a millimetre.
    weight: i32,
}

/// A linetype: its name, its description, and its dashes in metres (a gap negative).
#[derive(Debug, Clone, PartialEq)]
struct Linetype {
    name: String,
    title: String,
    dashes: Vec<f64>,
}

/// Millimetres on paper as metres in the drawing: PMKL's 0.28 mm pixel as an eighth of a metre,
/// so that geprojecteerd's 4 on 16 px is half a metre on two.
const MM_TO_M: f64 = 1.0 / 2.24;

/// The linetype for a line of `kind` in `state` with `dash` (millimetres on paper): Continuous,
/// the status's own, or one for a kind whose edge is dashed whatever its status.
fn linetype(kind: Kind, state: State, dash: &[f64], look: Look) -> Linetype {
    let (name, title) = if dash.is_empty() {
        ("Continuous".to_string(), "Solid line".to_string())
    } else if dash == status_dash_mm(state, look) {
        match state {
            State::BuitenGebruik => ("KLIC_BUITEN_GEBRUIK".into(), "Buiten gebruik".into()),
            _ => ("KLIC_GEPROJECTEERD".into(), "Geprojecteerd".into()),
        }
    } else {
        (
            format!("KLIC_{}", kind.code().to_ascii_uppercase()),
            format!("Rand {}", kind.code()),
        )
    };
    let dashes = dash
        .iter()
        .enumerate()
        .map(|(i, d)| {
            let m = (d * MM_TO_M * 1000.0).round() / 1000.0;
            if i % 2 == 0 { m } else { -m }
        })
        .collect();
    Linetype {
        name,
        title,
        dashes,
    }
}

/// The layer a feature goes in, with the colour, weight and dashes of the look.
fn layer_of(class: &str, f: &MapFeature, state: State, look: Look) -> Layer {
    let weight = match f.kind {
        Kind::Mantelbuis if look == Look::Clean => 100,
        Kind::Mantelbuis => 50,
        Kind::Kabel | Kind::Koker | Kind::Overig => 25,
        Kind::Aanvraag => 35,
        _ => 13,
    };
    let (name, colour) = match fixed_rgb(f.kind) {
        Some(c) => {
            let name = match f.kind {
                Kind::Diepte => "Diepte".to_string(),
                _ => class_name(class).to_string(),
            };
            (format!("KLIC {name}"), c)
        }
        None => {
            let thema = thema_name(f.thema.as_deref());
            let name = match f.kind {
                Kind::Mantelbuis => format!("KLIC {thema} mantelbuis"),
                Kind::EisVoorzorgsmaatregel => format!("KLIC {thema} eis voorzorgsmaatregel"),
                _ => format!("KLIC {thema}"),
            };
            (name, thema_rgb(f.thema.as_deref()))
        }
    };
    // The pen the layer draws with: the line of its kind, or the edge of its areas. What else
    // shares a thema layer (kasten, elements, extra geometry) draws as its cables do.
    let (kind, shape) = match f.kind {
        Kind::Mantelbuis | Kind::Annotatie | Kind::Maatvoering | Kind::Diepte => {
            (f.kind, Shape::Line)
        }
        Kind::EisVoorzorgsmaatregel
        | Kind::Aanvraag
        | Kind::EigenTopografie
        | Kind::ExtraDetailinfo => (f.kind, Shape::Area),
        _ if fixed_rgb(f.kind).is_none() => (Kind::Kabel, Shape::Line),
        _ => (f.kind, Shape::Line),
    };
    let pen = match paint(kind, class, shape, colour, state, look) {
        Paint::Lines(pens) => pens[0],
        Paint::Area { outline, .. } => outline,
        Paint::Point(_) => unreachable!("a layer's pen is a line's or an edge's"),
    };
    Layer {
        name: layer_name(&format!("{name}{}", state.suffix())),
        colour: if pen.alpha < 255 {
            colour.over_white(pen.alpha)
        } else {
            colour
        },
        linetype: linetype(kind, state, pen.dash_mm, look),
        weight,
    }
}

/// The DXF being written: its group codes, and the next handle.
struct Out {
    s: String,
    handle: u32,
}

impl Out {
    fn pair(&mut self, code: u16, value: impl std::fmt::Display) {
        let _ = write!(self.s, "{code:>3}\n{value}\n");
    }
    fn next(&mut self) -> String {
        let h = format!("{:X}", self.handle);
        self.handle += 1;
        h
    }
    fn xy(&mut self, code: u16, x: f64, y: f64) {
        self.pair(code, x);
        self.pair(code + 10, y);
    }
    fn xyz(&mut self, code: u16, x: f64, y: f64, z: f64) {
        self.xy(code, x, y);
        self.pair(code + 20, z);
    }
    /// The start of an entity in model space.
    fn entity(&mut self, kind: &str, owner: &str, layer: &str) {
        self.pair(0, kind);
        let h = self.next();
        self.pair(5, h);
        self.pair(330, owner);
        self.pair(100, "AcDbEntity");
        self.pair(8, layer);
    }
    fn polyline(&mut self, owner: &str, layer: &str, points: &[Pos], closed: bool) {
        // A closed ring repeats its first position as its last; DXF closes it with the flag.
        let points = if closed && points.len() > 1 && points.first() == points.last() {
            &points[..points.len() - 1]
        } else {
            points
        };
        if points.len() < 2 {
            return;
        }
        self.entity("LWPOLYLINE", owner, layer);
        self.pair(100, "AcDbPolyline");
        self.pair(90, points.len());
        self.pair(70, if closed { 1 } else { 0 } | 128);
        self.pair(43, 0.0);
        for p in points {
            self.xy(10, p.x, p.y);
        }
    }
    fn circle(&mut self, owner: &str, layer: &str, p: &Pos, r: f64) {
        self.entity("CIRCLE", owner, layer);
        self.pair(100, "AcDbCircle");
        self.xyz(10, p.x, p.y, p.z.unwrap_or(0.0));
        self.pair(40, r);
    }
    fn point(&mut self, owner: &str, layer: &str, p: &Pos) {
        self.entity("POINT", owner, layer);
        self.pair(100, "AcDbPoint");
        self.xyz(10, p.x, p.y, p.z.unwrap_or(0.0));
    }
    #[allow(clippy::too_many_arguments)]
    fn text(
        &mut self,
        owner: &str,
        layer: &str,
        p: (f64, f64),
        s: &str,
        rotation: f64,
        h: u8,
        v: u8,
    ) {
        self.entity("TEXT", owner, layer);
        self.pair(100, "AcDbText");
        self.xyz(10, p.0, p.1, 0.0);
        self.pair(40, TEXT_HEIGHT);
        self.pair(1, text(s));
        if rotation != 0.0 {
            self.pair(50, rotation);
        }
        self.pair(7, "Standard");
        if h != 0 || v != 0 {
            self.pair(72, h);
            self.xyz(11, p.0, p.1, 0.0);
        }
        self.pair(100, "AcDbText");
        if v != 0 {
            self.pair(73, v);
        }
    }
    fn table_head(&mut self, name: &str, count: usize) -> String {
        self.pair(0, "TABLE");
        self.pair(2, name);
        let h = self.next();
        self.pair(5, &h);
        self.pair(330, 0);
        self.pair(100, "AcDbSymbolTable");
        self.pair(70, count);
        h
    }
    fn record(&mut self, kind: &str, table: &str, subclass: &str, name: &str) {
        self.pair(0, kind);
        let h = self.next();
        self.pair(5, h);
        self.pair(330, table);
        self.pair(100, "AcDbSymbolTableRecord");
        self.pair(100, subclass);
        self.pair(2, name);
        self.pair(70, 0);
    }
}

/// The leveringen as DXF: the file's text.
#[must_use]
pub fn dxf(sources: &[Source<'_>], look: Look) -> String {
    let tables = tables(sources);
    let order = look.draw_order();
    // Each table's rows with the layer they go in, in drawing order.
    let mut layers: BTreeMap<String, Layer> = BTreeMap::new();
    let mut items: Vec<(usize, usize, usize, String)> = Vec::new(); // (rank, table, row, layer)
    let mut b = [
        f64::INFINITY,
        f64::INFINITY,
        f64::NEG_INFINITY,
        f64::NEG_INFINITY,
    ];
    for (ti, t) in tables.iter().enumerate() {
        for (ri, row) in t.rows.iter().enumerate() {
            let state = State::of(row.feature.status_code.as_deref());
            let layer = layer_of(t.class, row.feature, state, look);
            let rank = order
                .iter()
                .position(|k| *k == row.feature.kind)
                .unwrap_or(order.len());
            items.push((rank, ti, ri, layer.name.clone()));
            layers.entry(layer.name.clone()).or_insert(layer);
            if let Some(r) = Parts::of(row.feature, t.shape).bounds() {
                b = [
                    b[0].min(r[0]),
                    b[1].min(r[1]),
                    b[2].max(r[2]),
                    b[3].max(r[3]),
                ];
            }
        }
    }
    items.sort_by_key(|(rank, ti, ri, _)| (*rank, tables[*ti].shape != Shape::Area, *ti, *ri));
    if !b[0].is_finite() {
        b = [0.0, 0.0, 1.0, 1.0];
    }

    let mut o = Out {
        s: String::new(),
        handle: 0x20,
    };
    // Handles fixed before the tables: the root dictionary and the group dictionary, the
    // block records of model and paper space, and the plot style every layer must name
    // (AutoCAD 2027 discards a drawing whose layer has none: "Did not receive PlotStyleName").
    let root = o.next();
    let groups = o.next();
    let model = o.next();
    let paper = o.next();
    let plot_styles = o.next();
    let normal = o.next();

    // ── TABLES ──
    o.pair(0, "SECTION");
    o.pair(2, "TABLES");
    let t = o.table_head("VPORT", 1);
    o.record("VPORT", &t, "AcDbViewportTableRecord", "*ACTIVE");
    o.xy(10, 0.0, 0.0);
    o.xy(11, 1.0, 1.0);
    o.xy(12, (b[0] + b[2]) / 2.0, (b[1] + b[3]) / 2.0);
    o.xy(13, 0.0, 0.0);
    o.xy(14, 1.0, 1.0);
    o.xy(15, 1.0, 1.0);
    o.xyz(16, 0.0, 0.0, 1.0);
    o.xyz(17, 0.0, 0.0, 0.0);
    o.pair(40, ((b[3] - b[1]).max((b[2] - b[0]) * 0.75) * 1.1).max(1.0));
    o.pair(41, 1.34);
    o.pair(42, 50.0);
    o.pair(0, "ENDTAB");

    // The linetypes the layers name, once each.
    let mut linetypes: Vec<&Linetype> = Vec::new();
    for l in layers.values() {
        if l.linetype.name != "Continuous" && !linetypes.iter().any(|t| t.name == l.linetype.name) {
            linetypes.push(&l.linetype);
        }
    }
    let t = o.table_head("LTYPE", 3 + linetypes.len());
    for name in ["ByBlock", "ByLayer", "Continuous"] {
        o.record("LTYPE", &t, "AcDbLinetypeTableRecord", name);
        o.pair(
            3,
            if name == "Continuous" {
                "Solid line"
            } else {
                ""
            },
        );
        o.pair(72, 65);
        o.pair(73, 0);
        o.pair(40, 0.0);
    }
    for lt in &linetypes {
        o.record("LTYPE", &t, "AcDbLinetypeTableRecord", &lt.name);
        o.pair(3, &lt.title);
        o.pair(72, 65);
        o.pair(73, lt.dashes.len());
        o.pair(40, lt.dashes.iter().map(|d| d.abs()).sum::<f64>());
        for d in &lt.dashes {
            o.pair(49, d);
            o.pair(74, 0);
        }
    }
    o.pair(0, "ENDTAB");

    let t = o.table_head("LAYER", layers.len() + 1);
    o.record("LAYER", &t, "AcDbLayerTableRecord", "0");
    o.pair(62, 7);
    o.pair(6, "Continuous");
    o.pair(370, -3);
    o.pair(390, &normal);
    for l in layers.values() {
        o.record("LAYER", &t, "AcDbLayerTableRecord", &l.name);
        o.pair(62, aci(l.colour));
        // Black is index 7 alone: white on CAD's dark background, black on paper. As a true
        // colour it would stay black, and vanish on the screen most CAD users work on.
        if l.colour != crate::style::BLACK {
            o.pair(420, l.colour.packed());
        }
        o.pair(6, &l.linetype.name);
        o.pair(370, l.weight);
        o.pair(390, &normal);
    }
    o.pair(0, "ENDTAB");

    let t = o.table_head("STYLE", 1);
    o.record("STYLE", &t, "AcDbTextStyleTableRecord", "Standard");
    o.pair(40, 0.0);
    o.pair(41, 1.0);
    o.pair(50, 0.0);
    o.pair(71, 0);
    o.pair(42, TEXT_HEIGHT);
    o.pair(3, "arial.ttf");
    o.pair(4, "");
    o.pair(0, "ENDTAB");

    for name in ["VIEW", "UCS"] {
        o.table_head(name, 0);
        o.pair(0, "ENDTAB");
    }
    let t = o.table_head("APPID", 1);
    o.record("APPID", &t, "AcDbRegAppTableRecord", "ACAD");
    o.pair(0, "ENDTAB");

    // DIMSTYLE has a subclass of its own and its records their handle under 105.
    o.pair(0, "TABLE");
    o.pair(2, "DIMSTYLE");
    let t = o.next();
    o.pair(5, &t);
    o.pair(330, 0);
    o.pair(100, "AcDbSymbolTable");
    o.pair(70, 1);
    o.pair(100, "AcDbDimStyleTable");
    o.pair(71, 0);
    o.pair(0, "DIMSTYLE");
    let h = o.next();
    o.pair(105, h);
    o.pair(330, &t);
    o.pair(100, "AcDbSymbolTableRecord");
    o.pair(100, "AcDbDimStyleTableRecord");
    o.pair(2, "Standard");
    o.pair(70, 0);
    o.pair(0, "ENDTAB");

    let t = o.table_head("BLOCK_RECORD", 2);
    for (h, name) in [(&model, "*Model_Space"), (&paper, "*Paper_Space")] {
        o.pair(0, "BLOCK_RECORD");
        o.pair(5, h);
        o.pair(330, &t);
        o.pair(100, "AcDbSymbolTableRecord");
        o.pair(100, "AcDbBlockTableRecord");
        o.pair(2, name);
    }
    o.pair(0, "ENDTAB");
    o.pair(0, "ENDSEC");

    // ── BLOCKS ──
    o.pair(0, "SECTION");
    o.pair(2, "BLOCKS");
    for (h, name, paper_space) in [
        (&model, "*Model_Space", false),
        (&paper, "*Paper_Space", true),
    ] {
        o.pair(0, "BLOCK");
        let bh = o.next();
        o.pair(5, bh);
        o.pair(330, h);
        o.pair(100, "AcDbEntity");
        if paper_space {
            o.pair(67, 1);
        }
        o.pair(8, "0");
        o.pair(100, "AcDbBlockBegin");
        o.pair(2, name);
        o.pair(70, 0);
        o.xyz(10, 0.0, 0.0, 0.0);
        o.pair(3, name);
        o.pair(1, "");
        o.pair(0, "ENDBLK");
        let eh = o.next();
        o.pair(5, eh);
        o.pair(330, h);
        o.pair(100, "AcDbEntity");
        if paper_space {
            o.pair(67, 1);
        }
        o.pair(8, "0");
        o.pair(100, "AcDbBlockEnd");
    }
    o.pair(0, "ENDSEC");

    // ── ENTITIES ──
    o.pair(0, "SECTION");
    o.pair(2, "ENTITIES");
    for (_, ti, ri, layer) in &items {
        let t = &tables[*ti];
        let row = &t.rows[*ri];
        let f = row.feature;
        let parts = Parts::of(f, t.shape);
        for l in &parts.lines {
            o.polyline(&model, layer, l, false);
        }
        for rings in &parts.polygons {
            for r in rings {
                o.polyline(&model, layer, r, true);
            }
        }
        for p in &parts.points {
            match f.kind {
                Kind::Container => {
                    let a = -f.symbol_rotation.unwrap_or(0.0).to_radians();
                    let h = CONTAINER_SIZE / 2.0;
                    let corners: Vec<Pos> = [(-h, -h), (h, -h), (h, h), (-h, h)]
                        .iter()
                        .map(|(dx, dy)| Pos {
                            x: p.x + dx * a.cos() - dy * a.sin(),
                            y: p.y + dx * a.sin() + dy * a.cos(),
                            z: None,
                        })
                        .collect();
                    o.polyline(&model, layer, &corners, true);
                }
                Kind::Leidingelement => o.circle(&model, layer, p, ELEMENT_RADIUS),
                Kind::ExtraDetailinfo => o.circle(&model, layer, p, ELEMENT_RADIUS * 2.0),
                Kind::Annotatie | Kind::Maatvoering if f.label.is_some() => {}
                _ => o.point(&model, layer, p),
            }
            if let Some(label) = &f.label {
                if f.kind == Kind::Diepte {
                    let d = TEXT_HEIGHT * 0.6;
                    o.text(&model, layer, (p.x + d, p.y + d), &label.text, 0.0, 0, 1);
                } else {
                    // PMKL 9.1: the point is where the text's anchor is; DXF turns
                    // anticlockwise, IMKL clockwise.
                    let h = match label.horizontal.as_deref() {
                        Some("0.5") => 1,
                        Some("1") => 2,
                        _ => 0,
                    };
                    let v = match label.vertical.as_deref() {
                        Some("0") => 1,
                        Some("1") => 3,
                        _ => 2,
                    };
                    let rotation = (-label.rotation).rem_euclid(360.0);
                    o.text(&model, layer, (p.x, p.y), &label.text, rotation, h, v);
                }
            }
        }
    }
    o.pair(0, "ENDSEC");

    // ── OBJECTS ──
    o.pair(0, "SECTION");
    o.pair(2, "OBJECTS");
    o.pair(0, "DICTIONARY");
    o.pair(5, &root);
    o.pair(330, 0);
    o.pair(100, "AcDbDictionary");
    o.pair(281, 1);
    o.pair(3, "ACAD_GROUP");
    o.pair(350, &groups);
    o.pair(3, "ACAD_PLOTSTYLENAME");
    o.pair(350, &plot_styles);
    o.pair(0, "DICTIONARY");
    o.pair(5, &groups);
    o.pair(330, &root);
    o.pair(100, "AcDbDictionary");
    o.pair(281, 1);
    // The plot styles: one, "Normal", which is also the default.
    o.pair(0, "ACDBDICTIONARYWDFLT");
    o.pair(5, &plot_styles);
    o.pair(330, &root);
    o.pair(100, "AcDbDictionary");
    o.pair(281, 1);
    o.pair(3, "Normal");
    o.pair(350, &normal);
    o.pair(100, "AcDbDictionaryWithDefault");
    o.pair(340, &normal);
    o.pair(0, "ACDBPLACEHOLDER");
    o.pair(5, &normal);
    o.pair(330, &plot_styles);
    o.pair(0, "ENDSEC");
    o.pair(0, "EOF");

    // ── HEADER, first in the file, written now that the last handle is known ──
    let rest = std::mem::take(&mut o.s);
    o.pair(
        999,
        "OpenKLIC: KLIC-levering in RD New (EPSG:28992), metres",
    );
    o.pair(0, "SECTION");
    o.pair(2, "HEADER");
    o.pair(9, "$ACADVER");
    o.pair(1, "AC1018");
    o.pair(9, "$DWGCODEPAGE");
    o.pair(3, "ANSI_1252");
    o.pair(9, "$INSBASE");
    o.xyz(10, 0.0, 0.0, 0.0);
    o.pair(9, "$EXTMIN");
    o.xyz(10, b[0], b[1], 0.0);
    o.pair(9, "$EXTMAX");
    o.xyz(10, b[2], b[3], 0.0);
    o.pair(9, "$LTSCALE");
    o.pair(40, 1.0);
    o.pair(9, "$INSUNITS");
    o.pair(70, 6);
    o.pair(9, "$MEASUREMENT");
    o.pair(70, 1);
    o.pair(9, "$LWDISPLAY");
    o.pair(290, 1);
    o.pair(9, "$HANDSEED");
    let seed = format!("{:X}", o.handle);
    o.pair(5, seed);
    o.pair(0, "ENDSEC");
    // The two object types above that are not AutoCAD's own core are declared as classes.
    o.pair(0, "SECTION");
    o.pair(2, "CLASSES");
    for (name, cpp) in [
        ("ACDBDICTIONARYWDFLT", "AcDbDictionaryWithDefault"),
        ("ACDBPLACEHOLDER", "AcDbPlaceHolder"),
    ] {
        o.pair(0, "CLASS");
        o.pair(1, name);
        o.pair(2, cpp);
        o.pair(3, "ObjectDBX Classes");
        o.pair(90, 0);
        o.pair(91, 1);
        o.pair(280, 0);
        o.pair(281, 0);
    }
    o.pair(0, "ENDSEC");
    o.s.push_str(&rest);
    o.s
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_colour_index_nearest_pmkl() {
        assert_eq!(aci(Rgb(0, 0, 255)), 5);
        assert_eq!(aci(Rgb(0, 255, 0)), 3);
        assert_eq!(aci(Rgb(255, 0, 0)), 1);
        assert_eq!(aci(Rgb(0, 0, 0)), 7);
    }

    #[test]
    fn a_drawing_with_a_layer_per_thema() {
        let path = concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../imkl/tests/data/99S0000001_1/GI_gebiedsinformatielevering_99S0000001_1_V2.xml"
        );
        let lev = openklic_imkl::read_gml(&std::fs::read_to_string(path).unwrap()).unwrap();
        let map = openklic_layers::map(&lev);
        let d = dxf(
            &[Source {
                levering: &lev,
                map: &map,
                leave_out: &[],
            }],
            Look::Clean,
        );
        assert!(d.contains("\nAC1018\n"));
        assert!(
            d.contains("\nKLIC Laagspanning\n"),
            "the cable's thema layer"
        );
        assert!(d.contains("\nLWPOLYLINE\n"));
        assert!(d.trim_end().ends_with("EOF"));
        // Every pair is a code line and a value line.
        assert_eq!(d.lines().count() % 2, 0);
        for (i, l) in d.lines().enumerate().step_by(2) {
            assert!(l.trim().parse::<u16>().is_ok(), "line {i}: {l:?}");
        }
    }
}
