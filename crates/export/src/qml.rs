//! A QGIS style (QML) per layer: the thema colours, dashes by status, and the texts of
//! annotations, dimensions and depths, in the look asked for ([`Look`]).
//!
//! The rules are the thema and status pairs the layer holds, so the legend lists what is there.
//! The symbols are [`paint`]'s, in millimetres. An area's outline is a line symbol layer of its
//! own, since QGIS's simple fill takes no dash pattern. The label settings are QGIS 3.44's own,
//! as it writes them for a labelled layer.

use std::collections::BTreeSet;
use std::fmt::Write as _;

use openklic_layers::Kind;

use crate::style::{
    BLACK, Fill, Look, Marker, MarkerShape, OUT_OF_USE, PROJECTED, Paint, Pen, Rgb, State,
    fixed_rgb, paint, thema_name, thema_rgb,
};
use crate::table::{Shape, Table};

pub(crate) fn esc(s: &str) -> String {
    s.replace('&', "&amp;")
        .replace('"', "&quot;")
        .replace('\'', "&apos;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
}

fn rgba(c: Rgb, alpha: u8) -> String {
    format!("{},{},{},{alpha}", c.0, c.1, c.2)
}

fn list(codes: &[&str]) -> String {
    codes
        .iter()
        .map(|c| format!("'{c}'"))
        .collect::<Vec<_>>()
        .join(", ")
}

/// A QGIS expression that holds for a status code in this state.
fn state_filter(state: State) -> String {
    let all: Vec<&str> = PROJECTED.iter().chain(OUT_OF_USE.iter()).copied().collect();
    match state {
        State::InGebruik => format!(r#"("status" IS NULL OR "status" NOT IN ({}))"#, list(&all)),
        State::Geprojecteerd => format!(r#""status" IN ({})"#, list(&PROJECTED)),
        State::BuitenGebruik => format!(r#""status" IN ({})"#, list(&OUT_OF_USE)),
    }
}

fn layer(class: &str, props: &[(&str, String)]) -> String {
    let mut s = format!(r#"<layer class="{class}" enabled="1" locked="0" pass="0">"#);
    for (k, v) in props {
        let _ = write!(s, r#"<prop k="{k}" v="{}"/>"#, esc(v));
    }
    s.push_str("</layer>");
    s
}

fn line_layer(pen: &Pen) -> String {
    let dash = pen.dash_mm;
    let mut props = vec![
        ("line_color", rgba(pen.colour, pen.alpha)),
        ("line_width", pen.width_mm.to_string()),
        ("line_width_unit", "MM".into()),
        (
            "capstyle",
            if dash.is_empty() { "round" } else { "flat" }.into(),
        ),
        ("joinstyle", "round".into()),
        ("line_style", "solid".into()),
    ];
    if !dash.is_empty() {
        props.push(("use_custom_dash", "1".into()));
        props.push((
            "customdash",
            dash.iter()
                .map(f64::to_string)
                .collect::<Vec<_>>()
                .join(";"),
        ));
        props.push(("customdash_unit", "MM".into()));
    }
    layer("SimpleLine", &props)
}

fn fill_layer(colour: Rgb, alpha: u8, brush: &str) -> String {
    layer(
        "SimpleFill",
        &[
            ("color", rgba(colour, alpha)),
            ("style", brush.into()),
            ("outline_style", "no".into()),
        ],
    )
}

fn marker_layer(m: &Marker) -> String {
    let name = match m.shape {
        MarkerShape::Circle => "circle",
        MarkerShape::Square => "square",
        MarkerShape::Cross => "cross2",
    };
    layer(
        "SimpleMarker",
        &[
            ("name", name.into()),
            (
                "color",
                rgba(
                    m.fill.unwrap_or(m.outline),
                    if m.fill.is_some() { 255 } else { 0 },
                ),
            ),
            ("outline_color", rgba(m.outline, 255)),
            (
                "outline_style",
                if m.outline_mm > 0.0 { "solid" } else { "no" }.into(),
            ),
            ("outline_width", m.outline_mm.to_string()),
            ("outline_width_unit", "MM".into()),
            ("size", m.size_mm.to_string()),
            ("size_unit", "MM".into()),
        ],
    )
}

/// The symbol layers for a feature of this layer in this colour and state, bottom first.
fn symbol_layers(t: &Table<'_>, c: Rgb, state: State, look: Look) -> String {
    match paint(t.kind, t.class, t.shape, c, state, look) {
        Paint::Lines(pens) => pens.iter().map(line_layer).collect(),
        Paint::Area { fill, outline } => {
            let fill = match fill {
                Fill::None => String::new(),
                Fill::Solid(c, alpha) => fill_layer(c, alpha, "solid"),
                Fill::Hatch(c) => fill_layer(c, 255, "b_diagonal"),
            };
            fill + &line_layer(&outline)
        }
        Paint::Point(m) => marker_layer(&m),
    }
}

fn symbol_kind(shape: Shape) -> &'static str {
    match shape {
        Shape::Point => "marker",
        Shape::Line => "line",
        Shape::Area => "fill",
    }
}

/// The text a layer writes at its points, as a QGIS expression, if it writes one.
fn label_expression(t: &Table<'_>) -> Option<String> {
    if t.shape != Shape::Point {
        return None;
    }
    match t.kind {
        Kind::Annotatie | Kind::Maatvoering if t.has("label") => Some(r#""label""#.into()),
        Kind::Diepte if t.has("dieptePeil") => Some(if t.has("dieptePeil_uom") {
            r#""dieptePeil" || coalesce(' ' || "dieptePeil_uom", '')"#.into()
        } else {
            r#""dieptePeil""#.into()
        }),
        _ => None,
    }
}

/// QGIS's quadrant (0 above left … 8 below right) for IMKL's anchor of a label: `aangrijping
/// Horizontaal` 0 puts the point at the text's left, so the text to the right of it.
const QUADRANT: &str = r#"(CASE WHEN "labelpositie_aangrijpingVerticaal" = '0' THEN 0 WHEN "labelpositie_aangrijpingVerticaal" = '1' THEN 6 ELSE 3 END) + (CASE WHEN "labelpositie_aangrijpingHorizontaal" = '1' THEN 0 WHEN "labelpositie_aangrijpingHorizontaal" = '0.5' THEN 1 ELSE 2 END)"#;

fn dd_property(name: &str, expression: &str) -> String {
    format!(
        r#"<Option type="Map" name="{name}"><Option value="true" type="bool" name="active"/><Option value="{}" type="QString" name="expression"/><Option value="3" type="int" name="type"/></Option>"#,
        esc(expression)
    )
}

fn labeling(t: &Table<'_>) -> Option<String> {
    let text = label_expression(t)?;
    let mut dd = String::new();
    let quad = if t.kind == Kind::Diepte {
        2 // above right of the cross
    } else {
        if t.has("rotatiehoek") {
            // IMKL turns a label clockwise, as QGIS does.
            dd.push_str(&dd_property("LabelRotation", r#""rotatiehoek""#));
        }
        if t.has("labelpositie_aangrijpingHorizontaal")
            || t.has("labelpositie_aangrijpingVerticaal")
        {
            dd.push_str(&dd_property("OffsetQuad", QUADRANT));
        }
        5
    };
    let dist = if t.kind == Kind::Diepte { 0.5 } else { 0.0 };
    Some(format!(
        concat!(
            r#"<labeling type="simple"><settings calloutType="simple">"#,
            r#"<text-style fieldName="{field}" isExpression="1" fontFamily="Arial" namedStyle="Regular" fontSize="8" fontSizeUnit="Point" fontWeight="50" fontItalic="0" textColor="0,0,0,255" textOpacity="1" multilineHeight="1" blendMode="0">"#,
            r#"<text-buffer bufferDraw="1" bufferSize="0.6" bufferSizeUnits="MM" bufferColor="255,255,255,255" bufferOpacity="1" bufferJoinStyle="128" bufferNoFill="1" bufferBlendMode="0"/>"#,
            r#"</text-style>"#,
            r#"<text-format wrapChar="" multilineAlign="3"/>"#,
            r#"<placement placement="1" quadOffset="{quad}" dist="{dist}" distUnits="MM" offsetType="0" rotationAngle="0" rotationUnit="AngleDegrees" preserveRotation="1" overlapHandling="AllowOverlapAtNoCost" priority="5"/>"#,
            r#"<rendering scaleVisibility="1" scaleMin="1" scaleMax="2500" drawLabels="1" obstacle="0" displayAll="1" upsidedownLabels="2" limitNumLabels="0" labelPerPart="0" mergeLines="0" fontLimitPixelSize="0" zIndex="0"/>"#,
            r#"<dd_properties><Option type="Map"><Option value="" type="QString" name="name"/><Option type="Map" name="properties">{dd}</Option><Option value="collection" type="QString" name="type"/></Option></dd_properties>"#,
            r#"</settings></labeling>"#,
        ),
        field = esc(&text),
        quad = quad,
        dist = dist,
        dd = dd,
    ))
}

/// The QML for a layer.
pub(crate) fn qml(t: &Table<'_>, look: Look) -> String {
    let (style, labels) = style(t, look);
    format!(
        concat!(
            r#"<!DOCTYPE qgis PUBLIC 'http://mrcc.com/qgis.dtd' 'SYSTEM'>"#,
            r#"<qgis version="3.34" styleCategories="Symbology|Labeling" labelsEnabled="{on}">"#,
            r#"{style}</qgis>"#,
        ),
        on = u8::from(labels),
        style = style,
    )
}

/// A layer's renderer and labelling, as a QML or a project's layer holds them, and whether it
/// labels (the layer's `labelsEnabled`).
pub(crate) fn style(t: &Table<'_>, look: Look) -> (String, bool) {
    let fixed = fixed_rgb(t.kind);
    // The thema and state pairs in the layer, in a legend's order.
    let mut pairs: BTreeSet<(usize, Option<String>, State)> = BTreeSet::new();
    for row in &t.rows {
        let state = State::of(row.feature.status_code.as_deref());
        let thema = if fixed.is_some() {
            None
        } else {
            row.feature.thema.clone()
        };
        let order = thema
            .as_deref()
            .and_then(|th| crate::style::THEMA_RGB.iter().position(|(c, _)| *c == th))
            .unwrap_or(usize::MAX);
        pairs.insert((order, thema, state));
    }
    let labelled_points = t.shape == Shape::Point
        && matches!(t.kind, Kind::Annotatie | Kind::Maatvoering)
        && t.has("label");
    let mut rules = String::new();
    let mut symbols = String::new();
    let kind = symbol_kind(t.shape);
    let mut add = |id: usize, filter: &str, label: &str, body: &str| {
        let _ = write!(
            rules,
            r#"<rule filter="{}" symbol="{id}" label="{}" key="{{openklic-{}-{id}}}"/>"#,
            esc(filter),
            esc(label),
            esc(&t.name)
        );
        let _ = write!(
            symbols,
            r#"<symbol name="{id}" type="{kind}" alpha="1" clip_to_extent="1" force_rhr="0">{body}</symbol>"#
        );
    };
    if labelled_points {
        // Where an annotation or dimension has a text, the text is what is drawn.
        add(
            0,
            r#""label" IS NOT NULL"#,
            "Tekst",
            &marker_layer(&Marker {
                shape: MarkerShape::Circle,
                size_mm: 0.1,
                fill: None,
                outline: BLACK,
                outline_mm: 0.0,
            }),
        );
        add(
            1,
            "ELSE",
            "Punt",
            &symbol_layers(t, BLACK, State::InGebruik, look),
        );
    } else {
        for (id, (_, thema, state)) in pairs.iter().enumerate() {
            let colour = fixed.unwrap_or_else(|| thema_rgb(thema.as_deref()));
            let mut filter = state_filter(*state);
            let name = if fixed.is_some() {
                crate::style::class_name(t.class).to_string()
            } else {
                filter = match thema {
                    Some(th) => format!(r#""thema" = '{}' AND {filter}"#, th.replace('\'', "''")),
                    None => format!(r#""thema" IS NULL AND {filter}"#),
                };
                thema_name(thema.as_deref())
            };
            add(
                id,
                &filter,
                &format!("{name}{}", state.suffix()),
                &symbol_layers(t, colour, *state, look),
            );
        }
    }
    let labeling = labeling(t);
    let labels = labeling.is_some();
    let style = format!(
        concat!(
            r#"<renderer-v2 type="RuleRenderer" symbollevels="0" forceraster="0" enableorderby="0">"#,
            r#"<rules key="{{openklic-{name}}}">{rules}</rules><symbols>{symbols}</symbols>"#,
            r#"</renderer-v2>{labeling}"#,
        ),
        name = esc(&t.name),
        rules = rules,
        symbols = symbols,
        labeling = labeling.unwrap_or_default(),
    );
    (style, labels)
}
