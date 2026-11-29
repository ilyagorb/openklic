//! An ArcGIS Pro layer file (`.lyrx`) for the GeoPackage: one group with every layer, each
//! styled in the look asked for ([`Look`]), as the QGIS style draws it (`qml.rs`).
//!
//! ArcGIS reads no style from a GeoPackage, so the style travels beside it: a CIM layer document
//! whose layers point at the GeoPackage next to it. The renderer is a unique value renderer on `thema` and `status`
//! with a class per thema and state the layer holds; annotations, dimensions and depths get their
//! text as a label class.

use std::collections::BTreeMap;

use openklic_layers::Kind;
use serde_json::{Value, json};

use crate::Source;
use crate::style::{
    BLACK, Fill, Look, Marker, MarkerShape, Paint, Pen, Rgb, State, fixed_rgb, paint, thema_name,
    thema_rgb,
};
use crate::table::{Shape, Table};

/// Points in a millimetre: ArcGIS sizes symbols in points.
const PT: f64 = 72.0 / 25.4;

fn colour(c: Rgb, alpha: f64) -> Value {
    json!({"type": "CIMRGBColor", "values": [c.0, c.1, c.2, alpha]})
}

fn round(v: f64) -> f64 {
    (v * 100.0).round() / 100.0
}

/// An opacity of 0–255 as CIM's percentage.
fn percent(alpha: u8) -> f64 {
    round(f64::from(alpha) / 2.55)
}

fn stroke(pen: &Pen) -> Value {
    let mut s = json!({
        "type": "CIMSolidStroke", "enable": true, "capStyle": "Round", "joinStyle": "Round",
        "lineStyle3D": "Strip", "miterLimit": 10, "width": round(pen.width_mm * PT),
        "color": colour(pen.colour, percent(pen.alpha)),
    });
    if !pen.dash_mm.is_empty() {
        s["capStyle"] = json!("Butt");
        s["effects"] = json!([{
            "type": "CIMGeometricEffectDashes",
            "dashTemplate": pen.dash_mm.iter().map(|d| round(d * PT)).collect::<Vec<_>>(),
            "lineDashEnding": "NoConstraint", "offsetAlongLine": 0,
        }]);
    }
    s
}

/// A solid pen for a marker's outline.
fn outline(c: Rgb, width_mm: f64) -> Value {
    stroke(&Pen {
        colour: c,
        alpha: 255,
        width_mm,
        dash_mm: &[],
    })
}

fn ring(points: &[(f64, f64)]) -> Value {
    let mut pts: Vec<Value> = points
        .iter()
        .map(|(x, y)| json!([round(*x), round(*y)]))
        .collect();
    pts.push(pts[0].clone());
    json!({"rings": [pts]})
}

fn circle(r: f64) -> Value {
    let n = 24;
    let pts: Vec<(f64, f64)> = (0..n)
        .map(|i| {
            let a = std::f64::consts::TAU * f64::from(i) / f64::from(n);
            (r * a.cos(), r * a.sin())
        })
        .collect();
    ring(&pts)
}

/// A marker; `fill` None is hollow.
fn marker(m: &Marker) -> Value {
    let geometry = match m.shape {
        MarkerShape::Square => ring(&[(-5.0, -5.0), (-5.0, 5.0), (5.0, 5.0), (5.0, -5.0)]),
        MarkerShape::Cross => json!({"paths": [[[-5, -5], [5, 5]], [[-5, 5], [5, -5]]]}),
        MarkerShape::Circle => circle(5.0),
    };
    let symbol = if m.shape == MarkerShape::Cross {
        json!({"type": "CIMLineSymbol", "symbolLayers": [outline(m.outline, m.outline_mm)]})
    } else {
        let mut layers = Vec::new();
        if m.outline_mm > 0.0 {
            layers.push(outline(m.outline, m.outline_mm));
        }
        layers.push(json!({
            "type": "CIMSolidFill", "enable": true,
            "color": colour(m.fill.unwrap_or(m.outline), if m.fill.is_some() { 100.0 } else { 0.0 }),
        }));
        json!({"type": "CIMPolygonSymbol", "symbolLayers": layers})
    };
    json!({
        "type": "CIMPointSymbol", "angleAlignment": "Map", "scaleX": 1,
        "symbolLayers": [{
            "type": "CIMVectorMarker", "enable": true, "anchorPointUnits": "Relative",
            "dominantSizeAxis3D": "Z", "size": round(m.size_mm * PT), "billboardMode3D": "FaceNearPlane",
            "frame": {"xmin": -5, "ymin": -5, "xmax": 5, "ymax": 5},
            "markerGraphics": [{"type": "CIMMarkerGraphic", "geometry": geometry, "symbol": symbol}],
            "scaleSymbolsProportionally": true, "respectFrame": true,
        }],
    })
}

/// A layer's symbol for a colour and state, as the QGIS style draws it (`qml.rs`). CIM draws
/// its first symbol layer on top.
fn symbol(t: &Table<'_>, c: Rgb, state: State, look: Look) -> Value {
    match paint(t.kind, t.class, t.shape, c, state, look) {
        Paint::Lines(pens) => {
            let layers: Vec<Value> = pens.iter().rev().map(stroke).collect();
            json!({"type": "CIMLineSymbol", "symbolLayers": layers})
        }
        Paint::Area { fill, outline } => {
            let mut layers = vec![stroke(&outline)];
            match fill {
                Fill::None => {}
                Fill::Solid(c, alpha) => layers.push(
                    json!({"type": "CIMSolidFill", "enable": true, "color": colour(c, percent(alpha))}),
                ),
                Fill::Hatch(c) => layers.push(json!({
                    "type": "CIMHatchFill", "enable": true, "rotation": 45, "separation": 5,
                    "lineSymbol": {"type": "CIMLineSymbol", "symbolLayers": [outline_pen(c)]},
                })),
            }
            json!({"type": "CIMPolygonSymbol", "symbolLayers": layers})
        }
        Paint::Point(m) => marker(&m),
    }
}

/// PMKL's hatch line.
fn outline_pen(c: Rgb) -> Value {
    outline(c, 0.2)
}

fn symref(symbol: Value) -> Value {
    json!({"type": "CIMSymbolReference", "symbol": symbol})
}

/// ArcGIS's word for an empty field in a unique value.
fn field_value(v: Option<&str>) -> String {
    v.map_or_else(|| "<Null>".to_string(), str::to_string)
}

fn renderer(t: &Table<'_>, look: Look) -> Value {
    let fixed = fixed_rgb(t.kind);
    if t.shape == Shape::Point
        && matches!(t.kind, Kind::Annotatie | Kind::Maatvoering)
        && t.has("label")
    {
        // The text is what is drawn; the point under it is too small to see.
        return json!({
            "type": "CIMSimpleRenderer", "patch": "Default",
            "symbol": symref(marker(&Marker {
                shape: MarkerShape::Circle,
                size_mm: 0.3,
                fill: Some(BLACK),
                outline: BLACK,
                outline_mm: 0.0,
            })),
        });
    }
    // Per thema and state, the (thema, status) values that fall in it, in a legend's order.
    let mut classes: BTreeMap<(usize, Option<String>, State), Vec<Vec<String>>> = BTreeMap::new();
    for row in &t.rows {
        let status = row.feature.status_code.clone();
        let state = State::of(status.as_deref());
        let thema = row.feature.thema.clone();
        let order = thema
            .as_deref()
            .and_then(|th| crate::style::THEMA_RGB.iter().position(|(c, _)| *c == th))
            .unwrap_or(usize::MAX);
        let key = (
            order,
            if fixed.is_some() { None } else { thema.clone() },
            state,
        );
        let values = vec![
            field_value(thema.as_deref()),
            field_value(status.as_deref()),
        ];
        let list = classes.entry(key).or_default();
        if !list.contains(&values) {
            list.push(values);
        }
    }
    let classes: Vec<Value> = classes
        .into_iter()
        .map(|((_, thema, state), values)| {
            let c = fixed.unwrap_or_else(|| thema_rgb(thema.as_deref()));
            let name = if fixed.is_some() {
                crate::style::class_name(t.class).to_string()
            } else {
                thema_name(thema.as_deref())
            };
            json!({
                "type": "CIMUniqueValueClass", "label": format!("{name}{}", state.suffix()),
                "patch": "Default", "symbol": symref(symbol(t, c, state, look)),
                "values": values.iter().map(|v| json!({"type": "CIMUniqueValue", "fieldValues": v})).collect::<Vec<_>>(),
                "visible": true, "editable": true,
            })
        })
        .collect();
    json!({
        "type": "CIMUniqueValueRenderer", "useDefaultSymbol": true,
        "defaultLabel": "Anders",
        "defaultSymbol": symref(symbol(t, fixed.unwrap_or(crate::style::NO_THEMA), State::InGebruik, look)),
        "defaultSymbolPatch": "Default",
        "fields": ["thema", "status"],
        "groups": [{"type": "CIMUniqueValueGroup", "heading": "Thema", "classes": classes}],
        "polygonSymbolColorTarget": "Fill",
    })
}

/// IMKL's anchor of a label (`aangrijpingHorizontaal`, `aangrijpingVerticaal`) as a filter
/// and the side of the point Maplex puts the text: anchor 0 across is the text's left end, so
/// the text east of the point; 0 up its bottom, so the text north of it. No anchor is the
/// page's: left and middle.
const ANCHORS: [(&str, &str, &str); 9] = [
    ("h0", "v0", "NorthEastOfPoint"),
    ("h5", "v0", "NorthOfPoint"),
    ("h1", "v0", "NorthWestOfPoint"),
    ("h0", "v5", "EastOfPoint"),
    ("h5", "v5", "CenteredOnPoint"),
    ("h1", "v5", "WestOfPoint"),
    ("h0", "v1", "SouthEastOfPoint"),
    ("h5", "v1", "SouthOfPoint"),
    ("h1", "v1", "SouthWestOfPoint"),
];

fn anchor_filter(h: &str, v: &str) -> String {
    let hc = "labelpositie_aangrijpingHorizontaal";
    let vc = "labelpositie_aangrijpingVerticaal";
    let across = match h {
        "h1" => format!("{hc} = '1'"),
        "h5" => format!("{hc} = '0.5'"),
        _ => format!("({hc} IS NULL OR {hc} NOT IN ('0.5', '1'))"),
    };
    let up = match v {
        "v0" => format!("{vc} = '0'"),
        "v1" => format!("{vc} = '1'"),
        _ => format!("({vc} IS NULL OR {vc} NOT IN ('0', '1'))"),
    };
    format!("{across} AND {up}")
}

/// The label classes of a layer that writes a text at its points: one per anchor.
fn label_classes(t: &Table<'_>) -> Vec<Value> {
    if t.shape != Shape::Point {
        return Vec::new();
    }
    let expression = match t.kind {
        Kind::Annotatie | Kind::Maatvoering if t.has("label") => "$feature.label".to_string(),
        Kind::Diepte if t.has("dieptePeil") => {
            if t.has("dieptePeil_uom") {
                "Concatenate([$feature.dieptePeil, DefaultValue($feature.dieptePeil_uom, '')], ' ')"
                    .to_string()
            } else {
                "$feature.dieptePeil".to_string()
            }
        }
        _ => return Vec::new(),
    };
    let rotate = t.kind != Kind::Diepte && t.has("rotatiehoek");
    let anchored = t.kind != Kind::Diepte
        && (t.has("labelpositie_aangrijpingHorizontaal")
            || t.has("labelpositie_aangrijpingVerticaal"));
    let classes: Vec<(String, Option<String>, &str)> = if anchored {
        ANCHORS
            .iter()
            .map(|(h, v, place)| (format!("Tekst {h}{v}"), Some(anchor_filter(h, v)), *place))
            .collect()
    } else if t.kind == Kind::Diepte {
        vec![("Tekst".to_string(), None, "NorthEastOfPoint")]
    } else {
        vec![("Tekst".to_string(), None, "EastOfPoint")]
    };
    classes
        .into_iter()
        .map(|(name, filter, place)| {
            let mut maplex = json!({
                "type": "CIMMaplexLabelPlacementProperties", "featureType": "Point",
                "pointPlacementMethod": place, "primaryOffset": 0, "primaryOffsetUnit": "Point",
                "neverRemoveLabel": true, "canOverrunFeature": true, "canShiftPointLabel": false,
            });
            if rotate {
                // IMKL turns a label clockwise; ArcGIS turns it anticlockwise by the angle an
                // expression gives (whatever its rotation type says, in ArcGIS Pro 3.6). Every
                // column is text, and ArcGIS turns by a number only.
                maplex["rotationProperties"] = json!({
                    "type": "CIMMaplexRotationProperties", "enable": true,
                    "rotationType": "Arithmetic", "rotationField": "",
                    "rotationExpressionInfo": {
                        "type": "CIMExpressionInfo", "title": "rotatiehoek",
                        "expression": "-Number(DefaultValue($feature.rotatiehoek, 0))",
                        "returnType": "Numeric",
                    },
                    "alignmentType": "Straight", "alignLabelToAngle": false,
                    "perpendicularToAngle": false, "additionalAngle": 0,
                });
            }
            let mut class = json!({
                "type": "CIMLabelClass", "name": name, "expressionTitle": "Custom",
                "expression": expression, "expressionEngine": "Arcade",
                "featuresToLabel": "AllVisibleFeatures", "priority": -1, "visibility": true,
                "useCodedValue": true, "maximumScale": 0, "minimumScale": 2500,
                "standardLabelPlacementProperties": {
                    "type": "CIMStandardLabelPlacementProperties", "featureType": "Point",
                    "featureWeight": "None", "labelWeight": "High",
                    "numLabelsOption": "OneLabelPerFeature",
                    "pointPlacementMethod": "AroundPoint", "allowOverlappingLabels": "Allow",
                },
                "maplexLabelPlacementProperties": maplex,
                "textSymbol": symref(json!({
                    "type": "CIMTextSymbol", "blockProgression": "TTB", "fontFamilyName": "Arial",
                    "fontStyleName": "Regular", "fontEncoding": "Unicode", "fontType": "Unspecified",
                    "height": 8, "haloSize": 1,
                    "haloSymbol": {"type": "CIMPolygonSymbol", "symbolLayers": [
                        {"type": "CIMSolidFill", "enable": true, "color": colour(Rgb(255, 255, 255), 100.0)}]},
                    "horizontalAlignment": "Left", "verticalAlignment": "Center",
                    "symbol": {"type": "CIMPolygonSymbol", "symbolLayers": [
                        {"type": "CIMSolidFill", "enable": true, "color": colour(BLACK, 100.0)}]},
                    "textCase": "Normal", "textDirection": "LTR",
                })),
            });
            if let Some(f) = filter {
                class["whereClause"] = json!(f);
            }
            class
        })
        .collect()
}

/// A layer's relates: to its net and the net's documents (by `inNetwork`), and to its
/// netbeheerder's documents (by `netbeheerder`), the GeoPackage's tables `utiliteitsnetten`
/// and `documenten` (`related.rs`). ArcGIS reads no relationship from a GeoPackage, but keeps a
/// relate in a layer: it is written as ArcGIS Pro 3.6 writes one made with Add Relate. A relate has one field on each side, so in a file of several leveringen it
/// also reaches the same net's or netbeheerder's documents of the others; their `levering`
/// tells them apart.
fn relates(t: &Table<'_>, gpkg_name: &str) -> Vec<Value> {
    let table = |dataset: &str| {
        json!({
            "type": "CIMStandardDataConnection",
            "workspaceConnectionString": format!("AUTHENTICATION_MODE=OSA;DATABASE={gpkg_name}"),
            "workspaceFactory": "Sql",
            "dataset": format!("main.{dataset}"),
            "datasetType": "esriDTTable",
        })
    };
    let relate = |name: &str, dataset: &str, primary: &str, foreign: &str, cardinality: &str| {
        json!({
            "type": "CIMRelateInfo", "name": name, "dataConnection": table(dataset),
            "primaryKey": primary, "foreignKey": foreign,
            "cardinality": cardinality, "serviceRelateID": -1,
        })
    };
    let mut out = Vec::new();
    if let Some(net) = t
        .columns
        .iter()
        .find(|c| c.eq_ignore_ascii_case("inNetwork"))
    {
        out.push(relate(
            "Net",
            "utiliteitsnetten",
            net,
            "gml_id",
            "esriRelCardinalityOneToOne",
        ));
        out.push(relate(
            "Documenten bij dit net",
            "documenten",
            net,
            "net",
            "esriRelCardinalityOneToMany",
        ));
    }
    out.push(relate(
        "Documenten van deze netbeheerder",
        "documenten",
        "netbeheerder",
        "netbeheerder",
        "esriRelCardinalityOneToMany",
    ));
    out
}

/// The Arcade that lists an object's documents in its pop-up (`documents.arcade`).
const DOCUMENTS_ARCADE: &str = include_str!("documents.arcade");

/// A layer's pop-up: its fields, then the object's documents. A relate shows only through
/// the attribute table's Related Data, and ArcGIS Pro reads no relationship class from a
/// GeoPackage, so the pop-up reads the table `documenten` itself, through `$datastore`, the
/// GeoPackage the layer draws from. Written as ArcGIS Pro 3.6 writes one through `arcpy.cim`.
/// The files cannot be links: Pro builds a pop-up's HTML in a temporary folder, so a path
/// relative to the GeoPackage would point nowhere, so the pop-up says where each file is.
fn popup(t: &Table<'_>) -> Value {
    let net = t
        .columns
        .iter()
        .find(|c| c.eq_ignore_ascii_case("inNetwork"))
        .map_or_else(|| "null".to_string(), |c| format!("$feature[\"{c}\"]"));
    json!({
        "type": "CIMPopupInfo",
        "title": "{gml_id}",
        "mediaInfos": [
            {
                "type": "CIMTableMediaInfo", "refreshRateUnit": "esriTimeUnitsSeconds",
                "rowSpan": 1, "columnSpan": 1, "useLayerFields": true,
            },
            {
                "type": "CIMExpressionMediaInfo", "refreshRateUnit": "esriTimeUnitsSeconds",
                "row": 1, "rowSpan": 1, "columnSpan": 1,
                "expression": {
                    "type": "CIMExpressionInfo", "title": "Documenten", "name": "documenten",
                    "expression": DOCUMENTS_ARCADE.replace("{NET}", &net),
                    "returnType": "Default",
                },
            },
        ],
        "gridLayout": {"type": "CIMPopupLayout", "borderWidth": 1},
    })
}

/** Where a layer file's layers find their data. */
pub(crate) enum Data<'a> {
    /// The tables of this GeoPackage, beside the layer file; with relates to its nets and
    /// documents.
    GeoPackage(&'a str),
    /// A shapefile per layer, `<layer>.shp`, beside the layer file.
    Shapefiles,
}

fn feature_layer(t: &Table<'_>, data: &Data<'_>, look: Look) -> Value {
    let labels = label_classes(t);
    let (connection, relates, popup) = match data {
        Data::GeoPackage(gpkg_name) => (
            json!({
                "type": "CIMStandardDataConnection",
                "workspaceConnectionString": format!("AUTHENTICATION_MODE=OSA;DATABASE={gpkg_name}"),
                "workspaceFactory": "Sql",
                "dataset": format!("main.{}", t.name),
                "datasetType": "esriDTFeatureClass",
            }),
            relates(t, gpkg_name),
            Some(popup(t)),
        ),
        // The folder the layer file lies in.
        Data::Shapefiles => (
            json!({
                "type": "CIMStandardDataConnection",
                "workspaceConnectionString": "DATABASE=.",
                "workspaceFactory": "Shapefile",
                "dataset": format!("{}.shp", t.name),
                "datasetType": "esriDTFeatureClass",
            }),
            Vec::new(),
            None,
        ),
    };
    let title = layer_title(t);
    let mut layer = json!({
        "type": "CIMFeatureLayer", "name": title, "uRI": format!("CIMPATH=openklic/{}.json", t.name.to_ascii_lowercase()),
        "useSourceMetadata": true, "description": t.name, "layerType": "Operational",
        "showLegends": true, "visibility": true, "displayCacheType": "Permanent",
        "maxDisplayCacheAge": 5, "showPopups": true, "serviceLayerID": -1, "refreshRate": -1,
        "refreshRateUnit": "esriTimeUnitsSeconds", "autoGenerateFeatureTemplates": true,
        "featureElevationExpression": "0",
        "featureTable": {
            "type": "CIMFeatureTable", "displayField": "gml_id", "editable": true,
            "dataConnection": connection,
            "studyAreaSpatialRel": "esriSpatialRelUndefined",
            "searchOrder": "esriSearchOrderSpatial",
            "relates": relates,
        },
        "htmlPopupEnabled": true, "selectable": true, "featureCacheType": "Session",
        "scaleSymbols": false, "snappable": true,
        "labelVisibility": !labels.is_empty(),
        "labelClasses": labels,
        "renderer": renderer(t, look),
    });
    if let Some(p) = popup {
        layer["popupInfo"] = p;
    }
    layer
}

/// A layer's name in a GIS: its class as a reader says it, the kind of geometry after it for a
/// class split by kind (`Maatvoering (punt)`). The QGIS project names its layers the same.
pub(crate) fn layer_title(t: &Table<'_>) -> String {
    match t.name.strip_prefix(t.class) {
        Some(suffix) if !suffix.is_empty() => {
            format!("{} ({})", crate::style::class_name(t.class), &suffix[1..])
        }
        _ => crate::style::class_name(t.class).to_string(),
    }
}

/// The order ArcGIS (and the QGIS project) lists the layers in, top first: the look's drawing
/// order upside down.
pub(crate) fn draw_rank(t: &Table<'_>, look: Look) -> usize {
    let order = look.draw_order();
    let shape = match t.shape {
        Shape::Point => 0,
        Shape::Line => 1,
        Shape::Area => 2,
    };
    order
        .iter()
        .rev()
        .position(|k| *k == t.kind)
        .unwrap_or(order.len())
        * 3
        + shape
}

/// The layer file: a group named after the leveringen with every layer of the GeoPackage
/// `gpkg_name`, which lies next to it.
#[must_use]
pub fn layer_file(
    sources: &[Source<'_>],
    tables: &[Table<'_>],
    gpkg_name: &str,
    look: Look,
) -> String {
    layer_document(
        sources,
        tables,
        &Data::GeoPackage(gpkg_name),
        look,
        &|_, layer| layer,
    )
}

/// The layer file over `data`; `adjust` may change each layer's definition (the shapefiles'
/// shortened field names).
pub(crate) fn layer_document(
    sources: &[Source<'_>],
    tables: &[Table<'_>],
    data: &Data<'_>,
    look: Look,
    adjust: &dyn Fn(&Table<'_>, Value) -> Value,
) -> String {
    let mut ordered: Vec<&Table<'_>> = tables.iter().collect();
    ordered.sort_by_key(|t| draw_rank(t, look));
    let layers: Vec<Value> = ordered
        .iter()
        .map(|t| adjust(t, feature_layer(t, data, look)))
        .collect();
    let group_uri = "CIMPATH=openklic/klic.json";
    // Pop-ups on, as ArcGIS Pro writes a group: off on the group, Explore shows no pop-up for
    // any layer in it.
    let group = json!({
        "type": "CIMGroupLayer", "name": crate::group_name(sources), "uRI": group_uri,
        "useSourceMetadata": true, "layerType": "Operational", "showLegends": true,
        "visibility": true, "displayCacheType": "Permanent", "maxDisplayCacheAge": 5,
        "showPopups": true, "serviceLayerID": -1, "refreshRate": -1,
        "refreshRateUnit": "esriTimeUnitsSeconds",
        "layers": layers.iter().map(|l| l["uRI"].clone()).collect::<Vec<_>>(),
    });
    let mut definitions = vec![group];
    definitions.extend(layers);
    let doc = json!({
        "type": "CIMLayerDocument", "version": "3.0.0", "build": 36056,
        "layers": [group_uri], "layerDefinitions": definitions,
        "binaryReferences": [], "elevationSurfaces": [],
        "rGBColorProfile": "sRGB IEC61966-2.1",
        "cMYKColorProfile": "U.S. Web Coated (SWOP) v2",
    });
    serde_json::to_string_pretty(&doc).unwrap_or_default()
}
