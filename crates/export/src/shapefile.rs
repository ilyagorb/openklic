//! The leveringen as shapefiles: a zip with a shapefile per layer of [`crate::table`]
//! (`.shp`, `.shx`, `.dbf`, `.prj`, `.cpg`), a QGIS style beside each (`.qml`, which QGIS
//! applies when it opens the layer), one ArcGIS Pro layer file for them all (`.lyrx`), and a
//! `LEESMIJ.txt`.
//!
//! A shapefile is older than the GeoPackage and narrower, and the note says where:
//! - **A field name is at most 10 characters** (dBASE). The joins get short names of their own
//!   (`nb_code`, `nb_naam`), a longer column is cut to 10 and numbered when that
//!   names two (`dieptePeil_uom` is `diepteP_2`). Both styles give every field its full name as
//!   its alias, and their expressions use the short names.
//! - **A text is at most 254 bytes**: a longer one is cut, and the note counts them.
//! - **Spaces at a text's start or end are lost**: readers trim a field's padding, and the
//!   levering's own with it. The note counts them.
//! - **At most 255 fields**: any beyond are left out, and the note names them.
//! - **No empty value for text**: an absent value is blank, so the styles test for blank where
//!   the GeoPackage's test for NULL.
//! - **No table without geometry**: the netbeheerders, the nets and the documents are only in
//!   the GeoPackage.
//!
//! Geometry is as the GeoPackage has it, in RD New (the `.prj`): a layer of single points is
//! Point, else MultiPoint, PolyLine or Polygon, with heights (the Z types) where any position has
//! one. A polygon's outer ring runs clockwise and its holes anticlockwise, as shapefiles want.

use std::collections::{HashMap, HashSet};

use openklic_imkl::Pos;
use serde_json::Value;

use crate::Source;
use crate::style::Look;
use crate::table::{JOINED, Parts, Shape, Table, tables};

/// RD New as Esri writes it; QGIS and ArcGIS both know it as EPSG:28992.
const PRJ: &str = r#"PROJCS["RD_New",GEOGCS["GCS_Amersfoort",DATUM["D_Amersfoort",SPHEROID["Bessel_1841",6377397.155,299.1528128]],PRIMEM["Greenwich",0.0],UNIT["Degree",0.0174532925199433]],PROJECTION["Double_Stereographic"],PARAMETER["False_Easting",155000.0],PARAMETER["False_Northing",463000.0],PARAMETER["Central_Meridian",5.38763888888889],PARAMETER["Scale_Factor",0.9999079],PARAMETER["Latitude_Of_Origin",52.15616055555555],UNIT["Meter",1.0]]"#;

/// The joins' field names, in the order of [`JOINED`].
const JOINED_SHORT: [&str; 6] = [
    "gml_id", "levering", "thema", "nb_code", "nb_naam", "status",
];

const MAX_NAME: usize = 10;
const MAX_TEXT: usize = 254;
const MAX_FIELDS: usize = 255;
/// "No data" for a measure (the shapefile specification: any value below -10^38).
const NO_MEASURE: f64 = -1e39;

/// The download: one zip with every layer's shapefile and style, the layer file and the note.
/// `name` is the download's own name, which the layer file takes (`<name>.lyrx`;
/// [`crate::file_name`] gives the leveringen's).
///
/// # Errors
/// The zip could not be written.
pub fn shapefile(sources: &[Source<'_>], name: &str, look: Look) -> Result<Vec<u8>, String> {
    let files = shapefile_files(sources, name, look);
    crate::gpkg::zip_files(
        sources,
        files.iter().map(|(n, b)| (n.as_str(), b.as_slice())),
    )
}

/// The download's files, by their names in the zip.
pub(crate) fn shapefile_files(
    sources: &[Source<'_>],
    name: &str,
    look: Look,
) -> Vec<(String, Vec<u8>)> {
    let tables = tables(sources);
    let date = dbf_date(sources);
    let mut files = Vec::new();
    let mut cut_values = 0usize;
    let mut edge_spaces = 0usize;
    let mut left_out: Vec<String> = Vec::new();
    let mut fields_of: HashMap<String, Vec<(String, String)>> = HashMap::new();
    for t in &tables {
        let mut fields: Vec<(String, String)> = t
            .all_columns()
            .map(str::to_string)
            .zip(field_names(t))
            .collect();
        if fields.len() > MAX_FIELDS {
            left_out.extend(
                fields[MAX_FIELDS..]
                    .iter()
                    .map(|(c, _)| format!("{}: {c}", t.name)),
            );
            fields.truncate(MAX_FIELDS);
        }
        let rows: Vec<Vec<Option<String>>> = t
            .rows
            .iter()
            .map(|r| {
                let mut v = t.values(sources, r);
                v.truncate(fields.len());
                v
            })
            .collect();
        let (dbf, cut, spaced) = dbf(&fields, &rows, date);
        cut_values += cut;
        edge_spaces += spaced;
        let (shp, shx) = shp(t);
        let name = &t.name;
        files.push((format!("{name}.shp"), shp));
        files.push((format!("{name}.shx"), shx));
        files.push((format!("{name}.dbf"), dbf));
        files.push((format!("{name}.prj"), PRJ.as_bytes().to_vec()));
        files.push((format!("{name}.cpg"), b"UTF-8".to_vec()));
        files.push((format!("{name}.qml"), qml(t, look, &fields).into_bytes()));
        fields_of.insert(t.name.clone(), fields);
    }
    let lyrx = crate::lyrx::layer_document(
        sources,
        &tables,
        &crate::lyrx::Data::Shapefiles,
        look,
        &|t, layer| arcgis_layer(&layer, fields_of.get(&t.name).map_or(&[], Vec::as_slice)),
    );
    files.push((format!("{name}.lyrx"), lyrx.into_bytes()));
    files.push((
        "LEESMIJ.txt".to_string(),
        note(sources, name, cut_values, edge_spaces, &left_out).into_bytes(),
    ));
    files
}

// ── field names ─────────────────────────────────────────────────────────────

/// A layer's field names, one per column of [`Table::all_columns`]: at most 10 ASCII characters,
/// unique in any case. The joins have names of their own; any other column keeps its name when
/// it fits, else is cut, and numbered when the cut names a field already there.
pub(crate) fn field_names(t: &Table<'_>) -> Vec<String> {
    let mut used: HashSet<String> = HashSet::new();
    let mut out = Vec::new();
    for (i, column) in t.all_columns().enumerate() {
        let base: String = if i < JOINED.len() {
            JOINED_SHORT[i].to_string()
        } else {
            column
                .chars()
                .map(|c| if c.is_ascii() { c } else { '_' })
                .take(MAX_NAME)
                .collect()
        };
        let mut name = base.clone();
        let mut n = 1;
        while used.contains(&name.to_ascii_lowercase()) {
            n += 1;
            let suffix = format!("_{n}");
            name = format!(
                "{}{suffix}",
                &base[..base.len().min(MAX_NAME - suffix.len())]
            );
        }
        used.insert(name.to_ascii_lowercase());
        out.push(name);
    }
    out
}

/// `text` with every whole word that is a key of `renames` (letters, digits and `_`) replaced:
/// a style's field names, in its expressions and filters alike.
fn rename_words(text: &str, renames: &HashMap<&str, &str>) -> String {
    let mut out = String::with_capacity(text.len());
    let mut word = String::new();
    let flush = |word: &mut String, out: &mut String| {
        out.push_str(renames.get(word.as_str()).copied().unwrap_or(word));
        word.clear();
    };
    for c in text.chars() {
        if c.is_ascii_alphanumeric() || c == '_' {
            word.push(c);
        } else {
            flush(&mut word, &mut out);
            out.push(c);
        }
    }
    flush(&mut word, &mut out);
    out
}

fn renames(fields: &[(String, String)]) -> HashMap<&str, &str> {
    fields
        .iter()
        .filter(|(c, s)| c != s)
        .map(|(c, s)| (c.as_str(), s.as_str()))
        .collect()
}

// ── styles ──────────────────────────────────────────────────────────────────

/// The layer's QGIS style: the GeoPackage's, on the short field names, a blank value taken for
/// an absent one, and every field's full name as its alias.
fn qml(t: &Table<'_>, look: Look, fields: &[(String, String)]) -> String {
    let mut s = crate::qml::qml(t, look);
    // A dBASE text has no NULL: an absent value reads as blank (or as NULL, by the reader).
    for f in ["thema", "status", "label"] {
        s = s
            .replace(
                &format!("&quot;{f}&quot; IS NULL"),
                &format!("coalesce(&quot;{f}&quot;, '') = ''"),
            )
            .replace(
                &format!("&quot;{f}&quot; IS NOT NULL"),
                &format!("coalesce(&quot;{f}&quot;, '') &lt;&gt; ''"),
            );
    }
    let mut s = rename_words(&s, &renames(fields));
    let aliases: String = fields
        .iter()
        .enumerate()
        .map(|(i, (column, short))| {
            format!(
                r#"<alias index="{i}" field="{short}" name="{}"/>"#,
                crate::qml::esc(column)
            )
        })
        .collect();
    s = s.replacen(
        r#"styleCategories="Symbology|Labeling""#,
        r#"styleCategories="Fields|Symbology|Labeling""#,
        1,
    );
    match s.rfind("</qgis>") {
        Some(end) => {
            s.insert_str(end, &format!("<aliases>{aliases}</aliases>"));
            s
        }
        None => s,
    }
}

/// A layer of the layer file, on the short field names, with a blank value where the
/// GeoPackage's has NULL, and every field's full name as its alias.
fn arcgis_layer(layer: &Value, fields: &[(String, String)]) -> Value {
    let text = serde_json::to_string(layer).unwrap_or_default();
    let text = rename_words(&text, &renames(fields)).replace(r#""<Null>""#, r#""""#);
    let mut layer: Value = serde_json::from_str(&text).unwrap_or(Value::Null);
    let descriptions: Vec<Value> = fields
        .iter()
        .map(|(column, short)| {
            serde_json::json!({
                "type": "CIMFieldDescription", "alias": column, "fieldName": short,
                "visible": true, "searchMode": "Exact",
            })
        })
        .collect();
    if let Some(table) = layer.get_mut("featureTable") {
        table["fieldDescriptions"] = Value::Array(descriptions);
    }
    layer
}

// ── the note ────────────────────────────────────────────────────────────────

fn note(
    sources: &[Source<'_>],
    name: &str,
    cut_values: usize,
    edge_spaces: usize,
    left_out: &[String],
) -> String {
    let title = if sources.len() > 1 {
        "KLIC-leveringen als shapefiles"
    } else {
        "KLIC-levering als shapefiles"
    };
    let mut t = format!(
        "{title}\r\n{}\r\n\r\n\
         Pak de zip uit en laat alles bij elkaar staan.\r\n\
         - QGIS: sleep de .shp-bestanden naar de kaart; de opmaak komt vanzelf mee.\r\n\
         - ArcGIS Pro: sleep {name}.lyrx naar een kaart, niet ook de .shp-bestanden.\r\n\r\n\
         {}\
         Anders dan in de GeoPackage:\r\n\
         - kolomnamen zijn hooguit 10 tekens (de opmaak toont de volledige naam);\r\n",
        "=".repeat(title.chars().count()),
        crate::left_out_note(sources),
    );
    if cut_values > 0 {
        t.push_str(&format!(
            "- {cut_values} {} ingekort tot 254 tekens;\r\n",
            if cut_values == 1 {
                "tekst is"
            } else {
                "teksten zijn"
            }
        ));
    }
    if edge_spaces > 0 {
        t.push_str(&format!(
            "- spaties aan het begin of eind van {edge_spaces} {} vallen weg;\r\n",
            if edge_spaces == 1 { "tekst" } else { "teksten" }
        ));
    }
    if !left_out.is_empty() {
        t.push_str("- deze kolommen ontbreken (een shapefile heeft hooguit 255 kolommen):\r\n");
        for c in left_out {
            t.push_str(&format!("    {c}\r\n"));
        }
    }
    t.push_str(
        "- een onbekende waarde is leeg;\r\n\
         - de netbeheerders, de netten en de documenten ontbreken.\r\n\r\n\
         Coördinaten: RD New (EPSG:28992), in meters.\r\n\
         Gemaakt met OpenKLIC.\r\n",
    );
    t
}

// ── .shp and .shx ───────────────────────────────────────────────────────────

/// The shape type of a layer: Point, MultiPoint, PolyLine or Polygon, the Z kind with heights.
fn shape_type(t: &Table<'_>) -> i32 {
    let plain = match t.shape {
        Shape::Point if t.geometry_type == "POINT" => 1,
        Shape::Point => 8,
        Shape::Line => 3,
        Shape::Area => 5,
    };
    if t.z { plain + 10 } else { plain }
}

/// A position's height, or NaN where a layer with heights has none for it (as the GeoPackage).
fn z_of(p: &Pos) -> f64 {
    p.z.unwrap_or(f64::NAN)
}

/// Twice a ring's signed area: positive when it runs anticlockwise (RD's y up).
fn signed_area(ring: &[Pos]) -> f64 {
    ring.windows(2)
        .map(|w| w[0].x * w[1].y - w[1].x * w[0].y)
        .sum()
}

/// A record's parts and their positions: each line; or each ring, the outer clockwise and the
/// holes anticlockwise.
fn parts_of(t: &Table<'_>, parts: &Parts) -> Vec<Vec<Pos>> {
    match t.shape {
        Shape::Point => vec![parts.points.clone()],
        Shape::Line => parts.lines.clone(),
        Shape::Area => {
            let mut out = Vec::new();
            for polygon in &parts.polygons {
                for (i, ring) in polygon.iter().enumerate() {
                    let mut r = ring.clone();
                    let clockwise = signed_area(&r) < 0.0;
                    if (i == 0) != clockwise {
                        r.reverse();
                    }
                    out.push(r);
                }
            }
            out
        }
    }
}

fn put_f64(b: &mut Vec<u8>, v: f64) {
    b.extend_from_slice(&v.to_le_bytes());
}

fn put_i32(b: &mut Vec<u8>, v: i32) {
    b.extend_from_slice(&v.to_le_bytes());
}

fn len_i32(n: usize) -> i32 {
    i32::try_from(n).unwrap_or(i32::MAX)
}

/// `[min x, min y, max x, max y]` and `[min z, max z]` of these positions.
fn bounds(ps: &[&Pos]) -> ([f64; 4], [f64; 2]) {
    let mut b = [f64::MAX, f64::MAX, f64::MIN, f64::MIN];
    let mut z = [f64::MAX, f64::MIN];
    for p in ps {
        b = [b[0].min(p.x), b[1].min(p.y), b[2].max(p.x), b[3].max(p.y)];
        if let Some(h) = p.z {
            z = [z[0].min(h), z[1].max(h)];
        }
    }
    if z[0] > z[1] {
        z = [0.0, 0.0];
    }
    (b, z)
}

/// One record's content: a shape, as the shapefile specification lays it out.
fn record(kind: i32, parts: &[Vec<Pos>]) -> Vec<u8> {
    let all: Vec<&Pos> = parts.iter().flatten().collect();
    let (b, z) = bounds(&all);
    let mut c = Vec::new();
    put_i32(&mut c, kind);
    match kind {
        1 | 11 => {
            let p = all[0];
            put_f64(&mut c, p.x);
            put_f64(&mut c, p.y);
            if kind == 11 {
                put_f64(&mut c, z_of(p));
                put_f64(&mut c, NO_MEASURE);
            }
        }
        8 | 18 => {
            for v in b {
                put_f64(&mut c, v);
            }
            put_i32(&mut c, len_i32(all.len()));
            for p in &all {
                put_f64(&mut c, p.x);
                put_f64(&mut c, p.y);
            }
            if kind == 18 {
                put_f64(&mut c, z[0]);
                put_f64(&mut c, z[1]);
                for p in &all {
                    put_f64(&mut c, z_of(p));
                }
            }
        }
        _ => {
            for v in b {
                put_f64(&mut c, v);
            }
            put_i32(&mut c, len_i32(parts.len()));
            put_i32(&mut c, len_i32(all.len()));
            let mut start = 0;
            for part in parts {
                put_i32(&mut c, len_i32(start));
                start += part.len();
            }
            for p in &all {
                put_f64(&mut c, p.x);
                put_f64(&mut c, p.y);
            }
            if kind > 10 {
                put_f64(&mut c, z[0]);
                put_f64(&mut c, z[1]);
                for p in &all {
                    put_f64(&mut c, z_of(p));
                }
            }
        }
    }
    c
}

/// The 100-byte header of a `.shp` or `.shx` of `bytes` bytes.
fn header(kind: i32, bytes: usize, b: [f64; 4], z: [f64; 2]) -> Vec<u8> {
    let mut h = Vec::with_capacity(100);
    h.extend_from_slice(&9994_i32.to_be_bytes());
    h.extend_from_slice(&[0; 20]);
    h.extend_from_slice(&len_i32(bytes / 2).to_be_bytes());
    put_i32(&mut h, 1000);
    put_i32(&mut h, kind);
    for v in b {
        put_f64(&mut h, v);
    }
    put_f64(&mut h, z[0]);
    put_f64(&mut h, z[1]);
    put_f64(&mut h, 0.0);
    put_f64(&mut h, 0.0);
    h
}

/// A layer's `.shp` and its index, the `.shx`.
fn shp(t: &Table<'_>) -> (Vec<u8>, Vec<u8>) {
    let kind = shape_type(t);
    let mut body = Vec::new();
    let mut index = Vec::new();
    let mut every: Vec<Pos> = Vec::new();
    for (n, row) in t.rows.iter().enumerate() {
        let parts = parts_of(t, &Parts::of(row.feature, t.shape));
        every.extend(parts.iter().flatten().copied());
        let content = record(kind, &parts);
        let offset = 100 + body.len();
        index.extend_from_slice(&len_i32(offset / 2).to_be_bytes());
        index.extend_from_slice(&len_i32(content.len() / 2).to_be_bytes());
        body.extend_from_slice(&len_i32(n + 1).to_be_bytes());
        body.extend_from_slice(&len_i32(content.len() / 2).to_be_bytes());
        body.extend_from_slice(&content);
    }
    let refs: Vec<&Pos> = every.iter().collect();
    let (b, z) = if refs.is_empty() {
        ([0.0; 4], [0.0; 2])
    } else {
        bounds(&refs)
    };
    let mut shp = header(kind, 100 + body.len(), b, z);
    shp.extend_from_slice(&body);
    let mut shx = header(kind, 100 + index.len(), b, z);
    shx.extend_from_slice(&index);
    (shp, shx)
}

// ── .dbf ────────────────────────────────────────────────────────────────────

/// The `.dbf` header's date: when the latest levering was put together, so that the same
/// leveringen give the same bytes; 1980-01-01 when none says.
fn dbf_date(sources: &[Source<'_>]) -> [u8; 3] {
    let latest = sources
        .iter()
        .filter_map(|s| s.map.melding.datum_levering.clone())
        .max()
        .unwrap_or_default();
    let num = |a: usize, b: usize| latest.get(a..b).and_then(|s| s.parse::<u32>().ok());
    match (num(0, 4), num(5, 7), num(8, 10)) {
        (Some(y), Some(m), Some(d)) if (1900..2156).contains(&y) => [
            u8::try_from(y - 1900).unwrap_or(80),
            u8::try_from(m).unwrap_or(1),
            u8::try_from(d).unwrap_or(1),
        ],
        _ => [80, 1, 1],
    }
}

/// A text cut to at most 254 bytes, on a character's boundary, and whether it was cut.
fn fit(s: &str) -> (&str, bool) {
    if s.len() <= MAX_TEXT {
        return (s, false);
    }
    let mut end = MAX_TEXT;
    while !s.is_char_boundary(end) {
        end -= 1;
    }
    (&s[..end], true)
}

/// A dBASE III table of text fields in UTF-8 (the `.cpg` says so); how many values were cut
/// to fit; and how many start or end with a space, which readers drop (a dBASE text is padded
/// with spaces, so they cannot tell the levering's from the padding).
fn dbf(
    fields: &[(String, String)],
    rows: &[Vec<Option<String>>],
    date: [u8; 3],
) -> (Vec<u8>, usize, usize) {
    let mut cut = 0;
    let mut spaced = 0;
    let cells: Vec<Vec<&str>> = rows
        .iter()
        .map(|r| {
            r.iter()
                .map(|v| {
                    let (s, was_cut) = fit(v.as_deref().unwrap_or(""));
                    cut += usize::from(was_cut);
                    spaced += usize::from(s.starts_with(' ') || s.ends_with(' '));
                    s
                })
                .collect()
        })
        .collect();
    let widths: Vec<usize> = (0..fields.len())
        .map(|i| cells.iter().map(|r| r[i].len()).max().unwrap_or(0).max(1))
        .collect();
    let header_len = 32 + 32 * fields.len() + 1;
    let record_len = 1 + widths.iter().sum::<usize>();
    let mut d = Vec::with_capacity(header_len + record_len * rows.len() + 1);
    d.push(0x03);
    d.extend_from_slice(&date);
    d.extend_from_slice(&u32::try_from(rows.len()).unwrap_or(u32::MAX).to_le_bytes());
    d.extend_from_slice(&u16::try_from(header_len).unwrap_or(u16::MAX).to_le_bytes());
    d.extend_from_slice(&u16::try_from(record_len).unwrap_or(u16::MAX).to_le_bytes());
    d.extend_from_slice(&[0; 20]);
    for ((_, short), width) in fields.iter().zip(&widths) {
        let mut name = [0u8; 11];
        name[..short.len()].copy_from_slice(short.as_bytes());
        d.extend_from_slice(&name);
        d.push(b'C');
        d.extend_from_slice(&[0; 4]);
        d.push(u8::try_from(*width).unwrap_or(u8::MAX));
        d.push(0);
        d.extend_from_slice(&[0; 14]);
    }
    d.push(0x0D);
    for r in &cells {
        d.push(b' ');
        for (s, width) in r.iter().zip(&widths) {
            d.extend_from_slice(s.as_bytes());
            d.resize(d.len() + width - s.len(), b' ');
        }
    }
    d.push(0x1A);
    (d, cut, spaced)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn synthetic() -> (openklic_imkl::Levering, openklic_layers::Map) {
        let path = concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../imkl/tests/data/99S0000001_1/GI_gebiedsinformatielevering_99S0000001_1_V2.xml"
        );
        let lev = openklic_imkl::read_gml(&std::fs::read_to_string(path).expect("the levering"))
            .expect("reads");
        let map = openklic_layers::map(&lev);
        (lev, map)
    }

    fn be(b: &[u8], at: usize) -> i32 {
        i32::from_be_bytes(b[at..at + 4].try_into().unwrap())
    }

    fn le(b: &[u8], at: usize) -> i32 {
        i32::from_le_bytes(b[at..at + 4].try_into().unwrap())
    }

    #[test]
    fn every_layer_has_its_files_and_they_agree() {
        let (lev, map) = synthetic();
        let sources = [Source {
            levering: &lev,
            map: &map,
            leave_out: &[],
        }];
        let files: HashMap<String, Vec<u8>> =
            shapefile_files(&sources, &crate::file_name(&sources), Look::Clean)
                .into_iter()
                .collect();
        let tables = tables(&sources);
        assert!(!tables.is_empty());
        for t in &tables {
            for ext in ["shp", "shx", "dbf", "prj", "cpg", "qml"] {
                assert!(
                    files.contains_key(&format!("{}.{ext}", t.name)),
                    "{}.{ext}",
                    t.name
                );
            }
            let shp = &files[&format!("{}.shp", t.name)];
            let shx = &files[&format!("{}.shx", t.name)];
            let dbf = &files[&format!("{}.dbf", t.name)];
            assert_eq!(be(shp, 0), 9994);
            assert_eq!(
                usize::try_from(be(shp, 24)).unwrap() * 2,
                shp.len(),
                "the .shp's length"
            );
            assert_eq!(le(shp, 32), shape_type(t));
            assert_eq!(
                (shx.len() - 100) / 8,
                t.rows.len(),
                "an index entry per row"
            );
            assert_eq!(
                u32::from_le_bytes(dbf[4..8].try_into().unwrap()) as usize,
                t.rows.len(),
                "a dBASE record per row"
            );
            assert_eq!(*dbf.last().unwrap(), 0x1A);
        }
        assert!(files.contains_key("99S0000001_1.lyrx"));
        assert!(files.contains_key("LEESMIJ.txt"));
    }

    #[test]
    fn the_layer_file_and_the_note_are_named_as_the_download() {
        let (lev, map) = synthetic();
        let sources = [Source {
            levering: &lev,
            map: &map,
            leave_out: &[],
        }];
        let files: HashMap<String, Vec<u8>> =
            shapefile_files(&sources, "KLIC_2026-11-28", Look::Clean)
                .into_iter()
                .collect();
        assert!(
            files.contains_key("KLIC_2026-11-28.lyrx"),
            "{:?}",
            files.keys()
        );
        assert!(!files.contains_key("99S0000001_1.lyrx"));
        let note = String::from_utf8(files["LEESMIJ.txt"].clone()).unwrap();
        assert!(note.contains("sleep KLIC_2026-11-28.lyrx"), "{note}");
        assert!(!note.contains("99S0000001_1.lyrx"), "{note}");
    }

    #[test]
    fn field_names_fit_and_differ() {
        let (lev, map) = synthetic();
        let sources = [Source {
            levering: &lev,
            map: &map,
            leave_out: &[],
        }];
        for t in tables(&sources) {
            let names = field_names(&t);
            assert_eq!(names.len(), t.all_columns().count());
            let lower: HashSet<String> = names.iter().map(|n| n.to_ascii_lowercase()).collect();
            assert_eq!(lower.len(), names.len(), "unique in {}", t.name);
            assert!(
                names.iter().all(|n| n.len() <= MAX_NAME && n.is_ascii()),
                "{names:?}"
            );
            assert_eq!(&names[..JOINED.len()], &JOINED_SHORT);
        }
    }

    #[test]
    fn a_style_names_the_short_fields_and_aliases_the_long() {
        let renames: HashMap<&str, &str> = [
            ("labelpositie_aangrijpingVerticaal", "labelposit"),
            ("dieptePeil_uom", "diepteP_2"),
        ]
        .into_iter()
        .collect();
        assert_eq!(
            rename_words(
                r#""dieptePeil" || "dieptePeil_uom" $feature.labelpositie_aangrijpingVerticaal = '0'"#,
                &renames
            ),
            r#""dieptePeil" || "diepteP_2" $feature.labelposit = '0'"#
        );
    }

    #[test]
    fn text_is_cut_on_a_character_boundary() {
        let long = "é".repeat(200);
        let (s, cut) = fit(&long);
        assert!(cut && s.len() <= MAX_TEXT && s.chars().all(|c| c == 'é'));
        assert_eq!(fit("kort"), ("kort", false));
    }

    #[test]
    fn rings_run_as_shapefiles_want() {
        let p = |x: f64, y: f64| Pos { x, y, z: None };
        let anticlockwise = vec![p(0.0, 0.0), p(1.0, 0.0), p(1.0, 1.0), p(0.0, 0.0)];
        assert!(signed_area(&anticlockwise) > 0.0);
        let parts = Parts {
            polygons: vec![vec![anticlockwise.clone(), anticlockwise]],
            ..Parts::default()
        };
        let (lev, map) = synthetic();
        let sources = [Source {
            levering: &lev,
            map: &map,
            leave_out: &[],
        }];
        let tables = tables(&sources);
        let area = tables
            .iter()
            .find(|t| t.shape == Shape::Area)
            .expect("an area layer");
        let rings = parts_of(area, &parts);
        assert!(signed_area(&rings[0]) < 0.0, "the outer ring clockwise");
        assert!(signed_area(&rings[1]) > 0.0, "a hole anticlockwise");
    }
}
