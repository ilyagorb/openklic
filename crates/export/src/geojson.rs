//! The leveringen as one GeoJSON file, in RD New.
//!
//! RFC 7946 has GeoJSON in WGS84, unless the parties agree otherwise (its 4.0). OpenKLIC writes no
//! file in WGS84 (docs/coordinates.md), so the file says its system the way GeoJSON did
//! before RFC 7946 and GDAL still writes and reads it: a `crs` member naming EPSG:28992. QGIS and
//! GDAL place it correctly; a tool that assumes WGS84 does not.
//!
//! A feature per row of every layer of [`crate::table`], with `laag` (the layer) and `klasse`
//! (the IMKL class) before the joins and the record's own properties. A property the record
//! does not have is left out; one it gives as nil is `null`. A height is the third number of a
//! position; a position without one in a feature with heights has two.

use std::fmt::Write as _;

use openklic_imkl::Pos;

use crate::Source;
use crate::table::{Parts, Shape, tables};

fn string(out: &mut String, s: &str) {
    out.push('"');
    for c in s.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c if (c as u32) < 0x20 => {
                let _ = write!(out, "\\u{:04x}", c as u32);
            }
            c => out.push(c),
        }
    }
    out.push('"');
}

fn position(out: &mut String, p: &Pos) {
    let _ = write!(out, "[{},{}", p.x, p.y);
    if let Some(z) = p.z {
        let _ = write!(out, ",{z}");
    }
    out.push(']');
}

fn line(out: &mut String, l: &[Pos]) {
    out.push('[');
    for (i, p) in l.iter().enumerate() {
        if i > 0 {
            out.push(',');
        }
        position(out, p);
    }
    out.push(']');
}

fn polygon(out: &mut String, rings: &[Vec<Pos>]) {
    out.push('[');
    for (i, r) in rings.iter().enumerate() {
        if i > 0 {
            out.push(',');
        }
        line(out, r);
    }
    out.push(']');
}

fn geometry(out: &mut String, p: &Parts, shape: Shape) {
    match shape {
        Shape::Point if p.points.len() == 1 => {
            out.push_str(r#"{"type":"Point","coordinates":"#);
            position(out, &p.points[0]);
        }
        Shape::Point => {
            out.push_str(r#"{"type":"MultiPoint","coordinates":"#);
            line(out, &p.points);
        }
        Shape::Line => {
            out.push_str(r#"{"type":"MultiLineString","coordinates":["#);
            for (i, l) in p.lines.iter().enumerate() {
                if i > 0 {
                    out.push(',');
                }
                line(out, l);
            }
            out.push(']');
        }
        Shape::Area => {
            out.push_str(r#"{"type":"MultiPolygon","coordinates":["#);
            for (i, rings) in p.polygons.iter().enumerate() {
                if i > 0 {
                    out.push(',');
                }
                polygon(out, rings);
            }
            out.push(']');
        }
    }
    out.push('}');
}

/// The leveringen as GeoJSON: the file's text.
#[must_use]
pub fn geojson(sources: &[Source<'_>]) -> String {
    let mut all = String::new();
    write(sources, &mut |part| all.push_str(part));
    all
}

/// About how much text [`write`] hands over at a time.
const PART: usize = 4 << 20;

/// The leveringen as GeoJSON, handed to `sink` a part of about 4 MB at a time, in order. The
/// web page keeps the parts outside the engine's memory: as one string the corpus's 83 MB would
/// need twice that while the string grows, and WebAssembly keeps the highest mark it reaches.
pub fn write(sources: &[Source<'_>], sink: &mut dyn FnMut(&str)) {
    let mut out = String::with_capacity(PART + (64 << 10));
    out.push_str(r#"{"type":"FeatureCollection","name":"#);
    string(&mut out, &crate::file_name(sources));
    out.push_str(
        r#","crs":{"type":"name","properties":{"name":"urn:ogc:def:crs:EPSG::28992"}},"features":["#,
    );
    let mut first = true;
    for t in tables(sources) {
        for row in &t.rows {
            if !first {
                out.push(',');
            }
            first = false;
            out.push_str("\n{\"type\":\"Feature\",\"properties\":{\"laag\":");
            string(&mut out, &t.name);
            out.push_str(",\"klasse\":");
            string(&mut out, t.class);
            for (k, v) in t.present(sources, row) {
                out.push(',');
                string(&mut out, &k);
                out.push(':');
                match v {
                    Some(v) => string(&mut out, &v),
                    None => out.push_str("null"),
                }
            }
            out.push_str("},\"geometry\":");
            geometry(&mut out, &Parts::of(row.feature, t.shape), t.shape);
            out.push('}');
            if out.len() >= PART {
                sink(&out);
                out.clear();
            }
        }
    }
    out.push_str("\n]}\n");
    sink(&out);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_feature_collection_in_rd() {
        let path = concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../imkl/tests/data/99S0000001_1/GI_gebiedsinformatielevering_99S0000001_1_V2.xml"
        );
        let lev = openklic_imkl::read_gml(&std::fs::read_to_string(path).unwrap()).unwrap();
        let map = openklic_layers::map(&lev);
        let text = geojson(&[Source {
            levering: &lev,
            map: &map,
            leave_out: &[],
        }]);
        let doc: serde_json::Value = serde_json::from_str(&text).unwrap();
        assert_eq!(
            doc["crs"]["properties"]["name"],
            "urn:ogc:def:crs:EPSG::28992"
        );
        let features = doc["features"].as_array().unwrap();
        assert_eq!(
            features.len(),
            crate::table::tables(&[Source {
                levering: &lev,
                map: &map,
                leave_out: &[],
            }])
            .iter()
            .map(|t| t.rows.len())
            .sum::<usize>()
        );
        let cable = features
            .iter()
            .find(|f| f["properties"]["klasse"] == "Elektriciteitskabel")
            .unwrap();
        assert_eq!(cable["properties"]["thema"], "laagspanning");
        assert_eq!(cable["properties"]["levering"], "99S0000001_1");
        assert_eq!(cable["geometry"]["type"], "MultiLineString");
        let x = cable["geometry"]["coordinates"][0][0][0].as_f64().unwrap();
        assert!(x > 1000.0, "RD metres, not degrees: {x}");
    }
}
