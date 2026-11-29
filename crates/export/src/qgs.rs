//! A QGIS project (`.qgs`) for the GeoPackage beside it: what the ArcGIS layer file is for
//! ArcGIS Pro, and the way into an object's documents.
//!
//! - **The layers**, in one group named for the leveringen, each styled as the GeoPackage's
//!   `layer_styles` styles it (`qml.rs`), in the order ArcGIS lists them; a project does not
//!   take a layer's default style from its file, so the style is written into the project.
//!   The tables (`documenten`, `documenten_per_object`, `utiliteitsnetten`, `netbeheerders`,
//!   `melding`) in a second group, read-only.
//! - **The documents of an object** are relations, which a layer's form shows at its foot: a
//!   relation from the layer to `documenten_per_object` on (`levering`, `gml_id`) for the
//!   documents that name the object, to `documenten` on (`levering`, the net column) for the
//!   documents of its net, and on (`levering`, `netbeheerder`) for every document of its
//!   netbeheerder. A relation matches equal values only; `documenten_per_object` exists because
//!   `documenten` lists a document's objects in one text (`related.rs`).
//! - **A document opens** through `pad`, a link in a document's own form, from the project's
//!   folder, which is the GeoPackage's, so it holds wherever the download is unpacked: a
//!   project resolves paths from its own folder at runtime, which an ArcGIS pop-up cannot.
//!
//! The layers' sources are relative (`./<name>.gpkg|layername=<table>`), so the two files move
//! together. A coordinate system is written as its WKT, the GeoPackage's own: QGIS 3.44 does
//! not take one from its EPSG code alone, and the project then has none.

use std::collections::HashSet;
use std::fmt::Write as _;

use crate::Source;
use crate::qml::esc;
use crate::style::Look;
use crate::table::{Shape, Table};

/// The tables without geometry the GeoPackage holds, in the order the project lists them, each
/// with the expression a list of its rows shows them by.
const TABLES: [(&str, &str); 5] = [
    ("documenten", r#"coalesce("omschrijving", "bestandsnaam")"#),
    (
        "documenten_per_object",
        r#"coalesce("omschrijving", "bestandsnaam")"#,
    ),
    ("utiliteitsnetten", r#""gml_id""#),
    ("netbeheerders", r#"coalesce("naam", "code")"#),
    ("melding", r#""levering""#),
];

/// A coordinate system as a project holds it: QGIS reads it from its WKT.
fn crs(z: bool) -> String {
    let wkt = if z {
        crate::gpkg::rd_nap_wkt()
    } else {
        crate::gpkg::RD_WKT.to_string()
    };
    format!(
        "<spatialrefsys><wkt>{}</wkt><authid>{}</authid></spatialrefsys>",
        esc(&wkt),
        if z { "EPSG:7415" } else { "EPSG:28992" }
    )
}

/// A layer's id in the project: its table's name, which is unique in the GeoPackage.
fn layer_id(table: &str) -> String {
    format!("openklic_{table}")
}

/// The project for `<gpkg_name>`, the GeoPackage of these leveringen and tables, styled in
/// `look`.
pub(crate) fn project(
    sources: &[Source<'_>],
    tables: &[Table<'_>],
    gpkg_name: &str,
    look: Look,
) -> String {
    let mut ordered: Vec<&Table<'_>> = tables.iter().collect();
    ordered.sort_by_key(|t| crate::lyrx::draw_rank(t, look));
    let source = |table: &str| esc(&format!("./{gpkg_name}|layername={table}"));
    let group = crate::group_name(sources);

    // The objects a document names, by levering: a layer whose objects no document names gets
    // no relation to them, so its form has no empty list for it.
    let named: HashSet<(Option<String>, &str)> = sources
        .iter()
        .flat_map(|s| {
            s.map.documents.iter().flat_map(move |d| {
                d.objects
                    .iter()
                    .filter_map(move |i| s.levering.features[*i].id.as_deref())
                    .map(move |id| (s.levering(), id))
            })
        })
        .collect();

    let mut tree = String::new();
    let _ = write!(
        tree,
        r#"<layer-tree-group name="{}" checked="Qt::Checked" expanded="1">"#,
        esc(&group)
    );
    for t in &ordered {
        let _ = write!(
            tree,
            r#"<layer-tree-layer id="{}" name="{}" source="{}" providerKey="ogr" checked="Qt::Checked" expanded="0"/>"#,
            layer_id(&t.name),
            esc(&crate::lyrx::layer_title(t)),
            source(&t.name)
        );
    }
    tree.push_str(
        r#"</layer-tree-group><layer-tree-group name="Tabellen" checked="Qt::Checked" expanded="0">"#,
    );
    for (table, _) in TABLES {
        let _ = write!(
            tree,
            r#"<layer-tree-layer id="{}" name="{table}" source="{}" providerKey="ogr" checked="Qt::Checked" expanded="0"/>"#,
            layer_id(table),
            source(table)
        );
    }
    tree.push_str("</layer-tree-group>");

    let mut relations = String::new();
    let mut relation = |id: String,
                        name: &str,
                        child: &str,
                        parent: &str,
                        pairs: &[(&str, &str)]| {
        let _ = write!(
            relations,
            r#"<relation id="{}" name="{}" referencingLayer="{}" referencedLayer="{}" strength="Association">"#,
            esc(&id),
            esc(name),
            layer_id(child),
            layer_id(parent)
        );
        for (child_field, parent_field) in pairs {
            let _ = write!(
                relations,
                r#"<fieldRef referencingField="{}" referencedField="{}"/>"#,
                esc(child_field),
                esc(parent_field)
            );
        }
        relations.push_str("</relation>");
    };
    // In the order a form lists them: what names the object, its net's, its netbeheerder's. A
    // form lists a layer's relations by their id, so the id carries the order.
    for t in &ordered {
        let names_one = t.rows.iter().any(|r| {
            let src = &sources[r.source];
            src.levering.features[r.feature.feature]
                .id
                .as_deref()
                .is_some_and(|id| named.contains(&(src.levering(), id)))
        });
        if names_one {
            relation(
                format!("{}_documenten_1_object", t.name),
                "Bij dit object",
                "documenten_per_object",
                &t.name,
                &[("levering", "levering"), ("object", "gml_id")],
            );
        }
        if let Some(net) = t
            .columns
            .iter()
            .find(|c| c.eq_ignore_ascii_case("inNetwork"))
        {
            relation(
                format!("{}_documenten_2_net", t.name),
                "Geleverd bij dit net",
                "documenten",
                &t.name,
                &[("levering", "levering"), ("net", net)],
            );
        }
        relation(
            format!("{}_documenten_3_netbeheerder", t.name),
            "Alle documenten van deze netbeheerder",
            "documenten",
            &t.name,
            &[("levering", "levering"), ("netbeheerder", "netbeheerder")],
        );
    }

    let mut layers = String::new();
    for t in &ordered {
        let (style, labels) = crate::qml::style(t, look);
        let (geometry, wkb) = match (t.shape, t.geometry_type) {
            (Shape::Point, "POINT") => ("Point", "Point"),
            (Shape::Point, _) => ("Point", "MultiPoint"),
            (Shape::Line, _) => ("Line", "MultiLineString"),
            (Shape::Area, _) => ("Polygon", "MultiPolygon"),
        };
        let _ = write!(
            layers,
            concat!(
                r#"<maplayer type="vector" geometry="{geometry}" wkbType="{wkb}{z}" labelsEnabled="{labels}" readOnly="0" "#,
                r#"styleCategories="AllStyleCategories" hasScaleBasedVisibilityFlag="0" minScale="0" maxScale="0">"#,
                "{extent}<id>{id}</id><datasource>{source}</datasource><layername>{title}</layername>",
                "<srs>{crs}</srs>",
                r#"<provider encoding="UTF-8">ogr</provider>"#,
                "<previewExpression>{preview}</previewExpression>{style}</maplayer>",
            ),
            geometry = geometry,
            wkb = wkb,
            z = if t.z { "Z" } else { "" },
            labels = u8::from(labels),
            extent = t.bounds().map(extent).unwrap_or_default(),
            id = layer_id(&t.name),
            source = source(&t.name),
            title = esc(&crate::lyrx::layer_title(t)),
            crs = crs(t.z),
            preview = esc(r#""gml_id""#),
            style = style,
        );
    }
    // `pad` shown as a file relative to the project's folder: a link, but only in a document's
    // own form; in a table it is text.
    let link = concat!(
        r#"<field name="pad" configurationFlags="NoFlag"><editWidget type="ExternalResource"><config><Option type="Map">"#,
        r#"<Option type="int" value="0" name="DocumentViewer"/><Option type="bool" value="true" name="FileWidget"/>"#,
        r#"<Option type="bool" value="true" name="FileWidgetButton"/><Option type="bool" value="false" name="FullUrl"/>"#,
        r#"<Option type="int" value="1" name="RelativeStorage"/><Option type="int" value="0" name="StorageMode"/>"#,
        r#"<Option type="bool" value="true" name="UseLink"/></Option></config></editWidget></field>"#,
    );
    for (table, preview) in TABLES {
        // The columns the relations match on, shown as what they hold. Left to itself QGIS shows
        // a relation's column as a reference to one parent, the first relation's: a document's
        // netbeheerder as some object of the map.
        let keys: &[&str] = match table {
            "documenten" => &["levering", "netbeheerder", "net"],
            "documenten_per_object" => &["levering", "object"],
            _ => &[],
        };
        let mut fields = String::new();
        for key in keys {
            let _ = write!(
                fields,
                concat!(
                    r#"<field name="{}" configurationFlags="NoFlag"><editWidget type="TextEdit"><config><Option type="Map">"#,
                    r#"<Option type="bool" value="false" name="IsMultiline"/><Option type="bool" value="false" name="UseHtml"/>"#,
                    r#"</Option></config></editWidget></field>"#,
                ),
                key
            );
        }
        if !keys.is_empty() {
            fields = format!("<fieldConfiguration>{fields}{link}</fieldConfiguration>");
        }
        let _ = write!(
            layers,
            concat!(
                r#"<maplayer type="vector" geometry="No geometry" wkbType="NoGeometry" readOnly="1" "#,
                r#"styleCategories="AllStyleCategories" hasScaleBasedVisibilityFlag="0" minScale="0" maxScale="0">"#,
                "<id>{id}</id><datasource>{source}</datasource><layername>{table}</layername>",
                r#"<provider encoding="UTF-8">ogr</provider>"#,
                "<previewExpression>{preview}</previewExpression>{fields}</maplayer>",
            ),
            id = layer_id(table),
            source = source(table),
            table = table,
            preview = esc(preview),
            fields = fields,
        );
    }

    // The map opens on everything the layers draw.
    let canvas = tables
        .iter()
        .filter_map(Table::bounds)
        .reduce(|a, b| {
            [
                a[0].min(b[0]),
                a[1].min(b[1]),
                a[2].max(b[2]),
                a[3].max(b[3]),
            ]
        })
        .map(|b| {
            let pad = ((b[2] - b[0]).max(b[3] - b[1]) * 0.05).max(10.0);
            extent([b[0] - pad, b[1] - pad, b[2] + pad, b[3] + pad])
        })
        .unwrap_or_default();

    format!(
        concat!(
            r#"<!DOCTYPE qgis PUBLIC 'http://mrcc.com/qgis.dtd' 'SYSTEM'>"#,
            "\n",
            r#"<qgis projectname="{title}" version="3.34.0">"#,
            "<title>{title}</title>",
            "<projectCrs>{rd}</projectCrs>",
            "<layer-tree-group>{tree}</layer-tree-group>",
            "<relations>{relations}</relations>",
            r#"<mapcanvas name="theMapCanvas" annotationsVisible="1"><units>meters</units>{canvas}<rotation>0</rotation>"#,
            "<destinationsrs>{rd}</destinationsrs></mapcanvas>",
            "<projectlayers>{layers}</projectlayers>",
            // Without ProjectionsEnabled, QGIS (3.44) reads no project CRS.
            r#"<properties><Paths><Absolute type="bool">false</Absolute></Paths>"#,
            r#"<SpatialRefSys><ProjectionsEnabled type="int">1</ProjectionsEnabled></SpatialRefSys></properties>"#,
            "</qgis>\n",
        ),
        title = esc(&group),
        rd = crs(false),
        tree = tree,
        relations = relations,
        canvas = canvas,
        layers = layers,
    )
}

/// An extent as a project writes one.
fn extent(b: [f64; 4]) -> String {
    format!(
        "<extent><xmin>{}</xmin><ymin>{}</ymin><xmax>{}</xmax><ymax>{}</ymax></extent>",
        b[0], b[1], b[2], b[3]
    )
}
