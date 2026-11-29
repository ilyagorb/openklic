//! The leveringen as a GeoPackage (OGC 12-128, version 1.4), the download a GIS takes as it is.
//!
//! - **The layers of [`crate::table`]**, in RD New (EPSG:28992), or 7415 for a layer with NAP
//!   heights, each column as text.
//! - **Tables without geometry**: `netbeheerders` (every belang, with its themas and whom to
//!   call), `melding` (a row per levering: what it answers), and `utiliteitsnetten` and
//!   `documenten` with the foreign keys that tie the layers to them (`related.rs`). In a
//!   download that carries the documents' files (`bundle.rs`), `documenten`'s `pad` says where
//!   each lies, from the GeoPackage's folder.
//! - **Styled for QGIS** as PMKL draws it (thema colours, dashes by status, the texts of
//!   annotations, dimensions and depths), in the `layer_styles` table QGIS reads when it opens a
//!   layer. That table is registered in `gpkg_contents`: GDAL, which QGIS reads a GeoPackage
//!   with, does not see an unregistered table once any table without geometry is registered,
//!   and QGIS then finds no style (QGIS 3.44).
//! - **For ArcGIS Pro**, [`arcgis`] puts the same file in a zip with a layer file (`.lyrx`)
//!   that carries the style: ArcGIS reads no style from a GeoPackage.

use std::fmt::Write as _;
use std::io::Write as _;

use openklic_imkl::Pos;
use rusqlite::{Connection, params};

use crate::Source;
use crate::style::Look;
use crate::table::{Parts, Table, tables};

/// The GeoPackage's `application_id`, "GPKG", and its `user_version` for version 1.4.0.
const APPLICATION_ID: i64 = 0x4750_4B47;
const USER_VERSION: i64 = 10400;

pub(crate) const RD_WKT: &str = r#"PROJCS["Amersfoort / RD New",GEOGCS["Amersfoort",DATUM["Amersfoort",SPHEROID["Bessel 1841",6377397.155,299.1528128,AUTHORITY["EPSG","7004"]],AUTHORITY["EPSG","6289"]],PRIMEM["Greenwich",0,AUTHORITY["EPSG","8901"]],UNIT["degree",0.0174532925199433,AUTHORITY["EPSG","9122"]],AUTHORITY["EPSG","4289"]],PROJECTION["Oblique_Stereographic"],PARAMETER["latitude_of_origin",52.1561605555556],PARAMETER["central_meridian",5.38763888888889],PARAMETER["scale_factor",0.9999079],PARAMETER["false_easting",155000],PARAMETER["false_northing",463000],UNIT["metre",1,AUTHORITY["EPSG","9001"]],AXIS["Easting",EAST],AXIS["Northing",NORTH],AUTHORITY["EPSG","28992"]]"#;
const WGS84_WKT: &str = r#"GEOGCS["WGS 84",DATUM["WGS_1984",SPHEROID["WGS 84",6378137,298.257223563,AUTHORITY["EPSG","7030"]],AUTHORITY["EPSG","6326"]],PRIMEM["Greenwich",0,AUTHORITY["EPSG","8901"]],UNIT["degree",0.0174532925199433,AUTHORITY["EPSG","9122"]],AXIS["Latitude",NORTH],AXIS["Longitude",EAST],AUTHORITY["EPSG","4326"]]"#;

/// The core tables (OGC 12-128 sections 1.1.2–1.1.3, 2.1.5) and QGIS's `layer_styles`.
const SCHEMA: &str = "
CREATE TABLE gpkg_spatial_ref_sys (
  srs_name TEXT NOT NULL, srs_id INTEGER NOT NULL PRIMARY KEY, organization TEXT NOT NULL,
  organization_coordsys_id INTEGER NOT NULL, definition TEXT NOT NULL, description TEXT);
CREATE TABLE gpkg_contents (
  table_name TEXT NOT NULL PRIMARY KEY, data_type TEXT NOT NULL, identifier TEXT UNIQUE,
  description TEXT DEFAULT '', last_change DATETIME NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%fZ','now')),
  min_x DOUBLE, min_y DOUBLE, max_x DOUBLE, max_y DOUBLE, srs_id INTEGER,
  CONSTRAINT fk_gc_r_srs_id FOREIGN KEY (srs_id) REFERENCES gpkg_spatial_ref_sys(srs_id));
CREATE TABLE gpkg_geometry_columns (
  table_name TEXT NOT NULL, column_name TEXT NOT NULL, geometry_type_name TEXT NOT NULL,
  srs_id INTEGER NOT NULL, z TINYINT NOT NULL, m TINYINT NOT NULL,
  CONSTRAINT pk_geom_cols PRIMARY KEY (table_name, column_name),
  CONSTRAINT uk_gc_table_name UNIQUE (table_name),
  CONSTRAINT fk_gc_tn FOREIGN KEY (table_name) REFERENCES gpkg_contents(table_name),
  CONSTRAINT fk_gc_srs FOREIGN KEY (srs_id) REFERENCES gpkg_spatial_ref_sys (srs_id));
CREATE TABLE layer_styles (
  id INTEGER PRIMARY KEY AUTOINCREMENT, f_table_catalog TEXT, f_table_schema TEXT,
  f_table_name TEXT, f_geometry_column TEXT, styleName TEXT, styleQML TEXT, styleSLD TEXT,
  useAsDefault BOOLEAN, description TEXT, owner TEXT, ui TEXT,
  update_time DATETIME DEFAULT (strftime('%Y-%m-%dT%H:%M:%fZ','now')));
";

/// RD New with NAP heights (EPSG:7415), as WKT: the GeoPackage's and the QGIS project's.
pub(crate) fn rd_nap_wkt() -> String {
    format!(
        r#"COMPD_CS["Amersfoort / RD New + NAP height",{RD_WKT},VERT_CS["NAP height",VERT_DATUM["Normaal Amsterdams Peil",2005,AUTHORITY["EPSG","5109"]],UNIT["metre",1,AUTHORITY["EPSG","9001"]],AXIS["Gravity-related height",UP],AUTHORITY["EPSG","5709"]],AUTHORITY["EPSG","7415"]]"#
    )
}

pub(crate) fn sql_err(e: rusqlite::Error) -> String {
    format!("GeoPackage: {e}")
}

/// The leveringen as a GeoPackage, styled for QGIS in `look`: the file's bytes.
///
/// # Errors
/// SQLite failed (it should not: the database is in memory and every name is quoted).
pub fn geopackage(sources: &[Source<'_>], look: Look) -> Result<Vec<u8>, String> {
    geopackage_with(sources, look, None)
}

/// Per levering, per document of its map, where its file lies in a download, from the
/// GeoPackage's folder (`documenten/…`); None for a document whose file is not in it.
pub(crate) type DocumentPaths = [Vec<Option<String>>];

/// [`geopackage`] for a download that carries the documents' files: `paths` fills the column
/// `pad` of `documenten` (crate::bundle).
pub(crate) fn geopackage_with(
    sources: &[Source<'_>],
    look: Look,
    paths: Option<&DocumentPaths>,
) -> Result<Vec<u8>, String> {
    let tables = tables(sources);
    write(sources, &tables, look, paths)
}

/// The leveringen for ArcGIS Pro: a zip with the GeoPackage (`<name>.gpkg`), a layer file that
/// opens every layer of it styled in `look` (`<name>.lyrx`), and a note on how to use them.
/// `name` is the download's own name, so the files in it are named as the zip is
/// ([`crate::file_name`] gives the leveringen's).
///
/// # Errors
/// SQLite or the zip failed.
pub fn arcgis(sources: &[Source<'_>], name: &str, look: Look) -> Result<Vec<u8>, String> {
    let files = arcgis_files(sources, name, look, None)?;
    zip_files(
        sources,
        files.iter().map(|(n, b)| (n.as_str(), b.as_slice())),
    )
}

/// The ArcGIS download's files: `<name>.gpkg`, `<name>.lyrx` and `LEESMIJ.txt`; with `paths`,
/// for a download whose folder `documenten` holds the documents' files.
pub(crate) fn arcgis_files(
    sources: &[Source<'_>],
    name: &str,
    look: Look,
    paths: Option<&DocumentPaths>,
) -> Result<Vec<(String, Vec<u8>)>, String> {
    let tables = tables(sources);
    let gpkg = write(sources, &tables, look, paths)?;
    let lyrx = crate::lyrx::layer_file(sources, &tables, &format!("{name}.gpkg"), look);
    let documents = if paths.is_some() {
        "De pop-up toont onder de gegevens de documenten en waar elk bestand\r\n\
         opgeslagen is.\r\n"
    } else {
        "De pop-up toont onder de gegevens de documenten. De bestanden zitten niet in\r\n\
         deze download: kies in OpenKLIC 'Met de documenten' om ze mee te krijgen.\r\n"
    };
    // Several leveringen in one file: Related Data selects the rows of each of them.
    let many = if sources.len() > 1 {
        " De kolom levering\r\nzegt bij welke levering een rij hoort."
    } else {
        ""
    };
    let title = if sources.len() > 1 {
        "KLIC-leveringen voor ArcGIS Pro"
    } else {
        "KLIC-levering voor ArcGIS Pro"
    };
    let rule = "=".repeat(title.chars().count());
    let left_out = crate::left_out_note(sources);
    let note = format!(
        "{title}\r\n{rule}\r\n\r\n\
         1. Pak de zip uit en laat alles bij elkaar staan.\r\n\
         2. Sleep {name}.lyrx naar een kaart in ArcGIS Pro.\r\n\
         \x20  Voeg {name}.gpkg niet ook los toe.\r\n\r\n\
         Documenten van een object: klik met Explore (Map tab) op het object.\r\n\
         {documents}\r\n\
         Als tabel: selecteer objecten en kies Related Data (Data tab).{many}\r\n\r\n\
         {left_out}\
         Coördinaten: RD New (EPSG:28992), in meters.\r\n\
         Gemaakt met OpenKLIC.\r\n"
    );
    Ok(vec![
        (format!("{name}.gpkg"), gpkg),
        (format!("{name}.lyrx"), lyrx.into_bytes()),
        ("LEESMIJ.txt".to_string(), note.into_bytes()),
    ])
}

/// The leveringen for QGIS: a zip with the GeoPackage (`<name>.gpkg`), a project that opens
/// every layer of it styled in `look` with each object's documents in its form (`<name>.qgs`,
/// `qgs.rs`), and a note on how to use them. `name` is the download's own name.
///
/// # Errors
/// SQLite or the zip failed.
pub fn qgis(sources: &[Source<'_>], name: &str, look: Look) -> Result<Vec<u8>, String> {
    let files = qgis_files(sources, name, look, None)?;
    zip_files(
        sources,
        files.iter().map(|(n, b)| (n.as_str(), b.as_slice())),
    )
}

/// The QGIS download's files: `<name>.gpkg`, `<name>.qgs` and `LEESMIJ.txt`; with `paths`, for
/// a download whose folder `documenten` holds the documents' files.
pub(crate) fn qgis_files(
    sources: &[Source<'_>],
    name: &str,
    look: Look,
    paths: Option<&DocumentPaths>,
) -> Result<Vec<(String, Vec<u8>)>, String> {
    let tables = tables(sources);
    let gpkg = write(sources, &tables, look, paths)?;
    let project = crate::qgs::project(sources, &tables, &format!("{name}.gpkg"), look);
    // The QGIS names of what to click are QGIS's own, in English, as the sector runs QGIS.
    let documents = if paths.is_some() {
        "Kies een document: het pad is een link naar het bestand.\r\n"
    } else {
        "De bestanden zitten niet in deze download: kies in OpenKLIC 'Met de documenten'\r\n\
         om ze mee te krijgen.\r\n"
    };
    let title = if sources.len() > 1 {
        "KLIC-leveringen voor QGIS"
    } else {
        "KLIC-levering voor QGIS"
    };
    let rule = "=".repeat(title.chars().count());
    let left_out = crate::left_out_note(sources);
    let note = format!(
        "{title}\r\n{rule}\r\n\r\n\
         1. Pak de zip uit en laat alles bij elkaar staan.\r\n\
         2. Open {name}.qgs.\r\n\r\n\
         Documenten van een object: kies Identify Features en klik op het object. Klik in\r\n\
         Identify Results met de rechtermuisknop op het object en kies View Feature Form.\r\n\
         {documents}\r\n\
         {left_out}\
         Coördinaten: RD New (EPSG:28992), in meters.\r\n\
         Gemaakt met OpenKLIC.\r\n"
    );
    Ok(vec![
        (format!("{name}.gpkg"), gpkg),
        (format!("{name}.qgs"), project.into_bytes()),
        ("LEESMIJ.txt".to_string(), note.into_bytes()),
    ])
}

/// Files in a zip, dated by the leveringen they came from.
pub(crate) fn zip_files<'a>(
    sources: &[Source<'_>],
    files: impl IntoIterator<Item = (&'a str, &'a [u8])>,
) -> Result<Vec<u8>, String> {
    let mut zip = zip::ZipWriter::new(std::io::Cursor::new(Vec::new()));
    let opts = zip::write::SimpleFileOptions::default()
        .compression_method(zip::CompressionMethod::Deflated)
        .last_modified_time(zip_time(sources));
    let zerr = |e: zip::result::ZipError| format!("zip: {e}");
    for (file, bytes) in files {
        zip.start_file(file, opts).map_err(zerr)?;
        zip.write_all(bytes).map_err(|e| format!("zip: {e}"))?;
    }
    Ok(zip.finish().map_err(zerr)?.into_inner())
}

/// The zip's file time: when the latest levering was put together, so that the same leveringen
/// give the same zip.
pub(crate) fn zip_time(sources: &[Source<'_>]) -> zip::DateTime {
    let latest = sources
        .iter()
        .filter_map(|s| s.map.melding.datum_levering.as_deref())
        .max()
        .unwrap_or("");
    let num = |r: std::ops::Range<usize>| latest.get(r).and_then(|s| s.parse::<u16>().ok());
    match (
        num(0..4),
        num(5..7),
        num(8..10),
        num(11..13),
        num(14..16),
        num(17..19),
    ) {
        (Some(y), Some(mo), Some(d), Some(h), Some(mi), Some(s)) =>
        {
            #[allow(clippy::cast_possible_truncation)]
            zip::DateTime::from_date_and_time(y, mo as u8, d as u8, h as u8, mi as u8, s as u8)
                .unwrap_or_default()
        }
        _ => zip::DateTime::default(),
    }
}

fn write(
    sources: &[Source<'_>],
    tables: &[Table<'_>],
    look: Look,
    paths: Option<&DocumentPaths>,
) -> Result<Vec<u8>, String> {
    let mut conn = Connection::open_in_memory().map_err(sql_err)?;
    conn.execute_batch(&format!(
        "PRAGMA application_id = {APPLICATION_ID}; PRAGMA user_version = {USER_VERSION};"
    ))
    .map_err(sql_err)?;
    conn.execute_batch(SCHEMA).map_err(sql_err)?;
    let srs = [
        (
            "Undefined Cartesian SRS",
            -1,
            "NONE",
            -1,
            "undefined",
            "undefined Cartesian coordinate reference system",
        ),
        (
            "Undefined geographic SRS",
            0,
            "NONE",
            0,
            "undefined",
            "undefined geographic coordinate reference system",
        ),
        (
            "WGS 84 geodetic",
            4326,
            "EPSG",
            4326,
            WGS84_WKT,
            "required by GeoPackage; nothing here is in it",
        ),
        (
            "Amersfoort / RD New",
            28992,
            "EPSG",
            28992,
            RD_WKT,
            "RD New, as the levering gives it",
        ),
    ];
    for (name, id, org, org_id, def, desc) in srs {
        conn.execute(
            "INSERT INTO gpkg_spatial_ref_sys VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
            params![name, id, org, org_id, def, desc],
        )
        .map_err(sql_err)?;
    }
    // The file depends on its leveringen only: its `last_change` is when the latest of them was
    // put together (SQLite turns the offset into UTC), not when it was written. Only leveringen
    // without that date take the time of writing.
    let latest = sources
        .iter()
        .filter_map(|s| s.map.melding.datum_levering.clone())
        .max();
    let stamp: String = conn
        .query_row(
            "SELECT coalesce(strftime('%Y-%m-%dT%H:%M:%fZ', ?1), strftime('%Y-%m-%dT%H:%M:%fZ', 'now'))",
            [&latest],
            |r| r.get(0),
        )
        .map_err(sql_err)?;
    let tx = conn.transaction().map_err(sql_err)?;
    // EPSG:7415 is registered before any layer refers to it (gpkg_contents' foreign key).
    if tables.iter().any(|t| t.z) {
        tx.execute(
            "INSERT INTO gpkg_spatial_ref_sys VALUES (?1, 7415, 'EPSG', 7415, ?2, ?3)",
            params![
                "Amersfoort / RD New + NAP height",
                rd_nap_wkt(),
                "RD New with NAP heights, as the levering gives them"
            ],
        )
        .map_err(sql_err)?;
    }
    // The nets first: a layer refers to its nets only when they hold (related.rs), and SQLite
    // here checks a reference as a row is written, so the nets must be there.
    let nets = crate::related::Nets::of(sources);
    crate::related::write_utiliteitsnetten(&tx, sources, &stamp, &nets)?;
    for t in tables {
        let key = crate::related::layer_key(sources, t, &nets);
        write_layer(&tx, sources, t, &stamp, look, key.as_deref())?;
    }
    write_netbeheerders(&tx, sources, &stamp)?;
    write_melding(&tx, sources, &stamp)?;
    crate::related::write_documenten(&tx, sources, &stamp, &nets, paths)?;
    tx.execute(
        "INSERT INTO gpkg_contents (table_name, data_type, identifier, description, last_change)
         VALUES ('layer_styles', 'attributes', 'layer_styles', 'De stijl waarmee QGIS de lagen tekent', ?1)",
        [&stamp],
    )
    .map_err(sql_err)?;
    tx.commit().map_err(sql_err)?;
    // The database is closed before its copy is copied out: in the browser, WebAssembly's memory
    // keeps its highest mark, and three copies of a 44 MB file at once would set it.
    use rusqlite::serialize::Data;
    let owned = match conn.serialize(rusqlite::MAIN_DB).map_err(sql_err)? {
        Data::Owned(o) => o,
        shared @ Data::Shared(_) => return Ok(shared.to_vec()),
    };
    drop(conn);
    Ok(Data::Owned(owned).to_vec())
}

// ── geometry ────────────────────────────────────────────────────────────────

struct Wkb {
    out: Vec<u8>,
    z: bool,
}

impl Wkb {
    fn header(&mut self, wkb_type: u32) {
        self.out.push(1); // little endian
        self.out
            .extend_from_slice(&(wkb_type + if self.z { 1000 } else { 0 }).to_le_bytes());
    }
    fn count(&mut self, n: usize) {
        self.out
            .extend_from_slice(&u32::try_from(n).unwrap_or(u32::MAX).to_le_bytes());
    }
    fn pos(&mut self, p: &Pos) {
        self.out.extend_from_slice(&p.x.to_le_bytes());
        self.out.extend_from_slice(&p.y.to_le_bytes());
        if self.z {
            // A position without a height in a layer with heights: NaN, GeoPackage's "empty".
            self.out
                .extend_from_slice(&p.z.unwrap_or(f64::NAN).to_le_bytes());
        }
    }
    fn line(&mut self, l: &[Pos]) {
        self.count(l.len());
        for p in l {
            self.pos(p);
        }
    }
    fn point(&mut self, p: &Pos) {
        self.header(1);
        self.pos(p);
    }
    fn linestring(&mut self, l: &[Pos]) {
        self.header(2);
        self.line(l);
    }
    fn polygon(&mut self, rings: &[Vec<Pos>]) {
        self.header(3);
        self.count(rings.len());
        for r in rings {
            self.line(r);
        }
    }
}

/// A feature's geometry as a GeoPackage blob of the layer's type (OGC 12-128, 2.1.3): the "GP"
/// header with the srs and the envelope, then the WKB.
fn blob(p: &Parts, geometry_type: &str, srs: i32, z: bool) -> Vec<u8> {
    let mut w = Wkb { out: Vec::new(), z };
    match geometry_type {
        "POINT" => w.point(&p.points[0]),
        "MULTIPOINT" => {
            w.header(4);
            w.count(p.points.len());
            for x in &p.points {
                w.point(x);
            }
        }
        "MULTILINESTRING" => {
            w.header(5);
            w.count(p.lines.len());
            for l in &p.lines {
                w.linestring(l);
            }
        }
        _ => {
            w.header(6);
            w.count(p.polygons.len());
            for r in &p.polygons {
                w.polygon(r);
            }
        }
    }
    let [x0, y0, x1, y1] = p.bounds().unwrap_or([0.0; 4]);
    let mut out = Vec::with_capacity(8 + 32 + w.out.len());
    out.extend_from_slice(b"GP");
    out.push(0); // version 1
    out.push(0b0000_0011); // envelope [minx, maxx, miny, maxy], little endian
    out.extend_from_slice(&srs.to_le_bytes());
    for v in [x0, x1, y0, y1] {
        out.extend_from_slice(&v.to_le_bytes());
    }
    out.extend_from_slice(&w.out);
    out
}

// ── tables ──────────────────────────────────────────────────────────────────

fn quote(name: &str) -> String {
    format!("\"{}\"", name.replace('"', "\"\""))
}

fn write_layer(
    tx: &rusqlite::Transaction<'_>,
    sources: &[Source<'_>],
    t: &Table<'_>,
    stamp: &str,
    look: Look,
    foreign_key: Option<&str>,
) -> Result<(), String> {
    let srs: i32 = if t.z { 7415 } else { 28992 };
    let columns: Vec<&str> = t.all_columns().collect();
    let mut ddl = format!(
        "CREATE TABLE {} (fid INTEGER PRIMARY KEY AUTOINCREMENT, geom {}",
        quote(&t.name),
        t.geometry_type
    );
    for c in &columns {
        let _ = write!(ddl, ", {} TEXT", quote(c));
    }
    if let Some(k) = foreign_key {
        let _ = write!(ddl, ", {k}");
    }
    ddl.push(')');
    tx.execute_batch(&ddl).map_err(sql_err)?;
    let placeholders: Vec<String> = (0..=columns.len()).map(|i| format!("?{}", i + 1)).collect();
    let insert = format!(
        "INSERT INTO {} (geom, {}) VALUES ({})",
        quote(&t.name),
        columns
            .iter()
            .map(|c| quote(c))
            .collect::<Vec<_>>()
            .join(", "),
        placeholders.join(", ")
    );
    let mut stmt = tx.prepare(&insert).map_err(sql_err)?;
    let mut b = [
        f64::INFINITY,
        f64::INFINITY,
        f64::NEG_INFINITY,
        f64::NEG_INFINITY,
    ];
    for row in &t.rows {
        let parts = Parts::of(row.feature, t.shape);
        if let Some(r) = parts.bounds() {
            b = [
                b[0].min(r[0]),
                b[1].min(r[1]),
                b[2].max(r[2]),
                b[3].max(r[3]),
            ];
        }
        let geom = blob(&parts, t.geometry_type, srs, t.z);
        let values = t.values(sources, row);
        let mut args: Vec<&dyn rusqlite::ToSql> = Vec::with_capacity(values.len() + 1);
        args.push(&geom);
        for v in &values {
            args.push(v);
        }
        stmt.execute(args.as_slice()).map_err(sql_err)?;
    }
    drop(stmt);
    tx.execute(
        "INSERT INTO gpkg_contents (table_name, data_type, identifier, description, min_x, min_y, max_x, max_y, srs_id, last_change)
         VALUES (?1, 'features', ?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)",
        params![t.name, format!("IMKL {}", t.class), b[0], b[1], b[2], b[3], srs, stamp],
    )
    .map_err(sql_err)?;
    tx.execute(
        "INSERT INTO gpkg_geometry_columns VALUES (?1, 'geom', ?2, ?3, ?4, 0)",
        params![t.name, t.geometry_type, srs, i32::from(t.z)],
    )
    .map_err(sql_err)?;
    tx.execute(
        "INSERT INTO layer_styles (f_table_catalog, f_table_schema, f_table_name, f_geometry_column,
           styleName, styleQML, styleSLD, useAsDefault, description, owner, ui, update_time)
         VALUES ('', '', ?1, 'geom', 'PMKL', ?2, '', 1, 'PMKL, de kleuren van de KLIC-viewer', '', '', ?3)",
        params![t.name, crate::qml::qml(t, look), stamp],
    )
    .map_err(sql_err)?;
    Ok(())
}

fn write_netbeheerders(
    tx: &rusqlite::Transaction<'_>,
    sources: &[Source<'_>],
    stamp: &str,
) -> Result<(), String> {
    tx.execute_batch(
        "CREATE TABLE netbeheerders (fid INTEGER PRIMARY KEY AUTOINCREMENT, levering TEXT,
           code TEXT, naam TEXT, betrokken TEXT, geleverd TEXT,
           themas_geleverd TEXT, belang_themas TEXT, omschrijving TEXT, contactpersoon TEXT,
           telefoon TEXT, email TEXT, storing TEXT, website TEXT);",
    )
    .map_err(sql_err)?;
    let yes = |b: bool| if b { "ja" } else { "nee" };
    for src in sources {
        let levering = src.levering();
        for n in &src.map.netbeheerders {
            let contacts = if n.contacts.is_empty() {
                vec![openklic_layers::Contact::default()]
            } else {
                n.contacts.clone()
            };
            for c in contacts {
                tx.execute(
                    "INSERT INTO netbeheerders (levering, code, naam,
                       betrokken, geleverd, themas_geleverd, belang_themas, omschrijving,
                       contactpersoon, telefoon, email, storing, website)
                     VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13)",
                    params![
                        levering,
                        n.code,
                        n.naam,
                        yes(n.betrokken),
                        yes(n.geleverd),
                        n.themas.join(", "),
                        c.themas.join(", "),
                        c.omschrijving,
                        c.naam,
                        c.telefoon,
                        c.email,
                        c.storing,
                        n.website
                    ],
                )
                .map_err(sql_err)?;
            }
        }
    }
    tx.execute(
        "INSERT INTO gpkg_contents (table_name, data_type, identifier, description, last_change)
         VALUES ('netbeheerders', 'attributes', 'netbeheerders', 'De netbeheerders met een belang, per belang met wie te bellen', ?1)",
        [stamp],
    )
    .map_err(sql_err)?;
    Ok(())
}

fn write_melding(
    tx: &rusqlite::Transaction<'_>,
    sources: &[Source<'_>],
    stamp: &str,
) -> Result<(), String> {
    tx.execute_batch(
        "CREATE TABLE melding (fid INTEGER PRIMARY KEY AUTOINCREMENT, levering TEXT,
           ordernummer TEXT, positienummer TEXT, referentie TEXT,
           soort_melding TEXT, soort_werkzaamheden TEXT, omschrijving_werkzaamheden TEXT,
           adres TEXT, aanvrager TEXT, aangevraagd TEXT, levering_samengesteld TEXT,
           levering_compleet TEXT);",
    )
    .map_err(sql_err)?;
    for src in sources {
        let m = &src.map.melding;
        tx.execute(
            "INSERT INTO melding (levering, ordernummer, positienummer,
               referentie, soort_melding, soort_werkzaamheden, omschrijving_werkzaamheden, adres,
               aanvrager, aangevraagd, levering_samengesteld, levering_compleet)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12)",
            params![
                src.levering(),
                m.ordernummer,
                m.positienummer,
                m.referentie,
                m.aanvraag_soort,
                Some(m.soort_werkzaamheden.join(", ")).filter(|s| !s.is_empty()),
                m.omschrijving_werkzaamheden,
                m.adres,
                m.aanvrager,
                m.aanvraag_datum,
                m.datum_levering,
                m.compleet.map(|c| if c { "ja" } else { "nee" }),
            ],
        )
        .map_err(sql_err)?;
    }
    tx.execute(
        "INSERT INTO gpkg_contents (table_name, data_type, identifier, description, last_change)
         VALUES ('melding', 'attributes', 'melding', 'Per levering de KLIC-melding waarop zij het antwoord is', ?1)",
        [stamp],
    )
    .map_err(sql_err)?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn synthetic() -> openklic_imkl::Levering {
        let path = concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../imkl/tests/data/99S0000001_1/GI_gebiedsinformatielevering_99S0000001_1_V2.xml"
        );
        openklic_imkl::read_gml(&std::fs::read_to_string(path).unwrap()).unwrap()
    }

    fn open(bytes: &[u8]) -> Connection {
        let mut conn = Connection::open_in_memory().unwrap();
        conn.deserialize_read_exact(rusqlite::MAIN_DB, bytes, bytes.len(), true)
            .unwrap();
        conn
    }

    #[test]
    fn the_details_left_out_leave_their_layers_and_keep_the_documents() {
        let lev = synthetic();
        let map = openklic_layers::map(&lev);
        let layers = |leave_out| {
            let bytes = geopackage(
                &[Source {
                    levering: &lev,
                    map: &map,
                    leave_out,
                }],
                Look::Clean,
            )
            .unwrap();
            let conn = open(&bytes);
            let names: Vec<String> = conn
                .prepare("SELECT table_name FROM gpkg_contents WHERE data_type = 'features'")
                .unwrap()
                .query_map([], |r| r.get(0))
                .unwrap()
                .map(Result::unwrap)
                .collect();
            let docs: i64 = conn
                .query_row("SELECT count(*) FROM documenten", [], |r| r.get(0))
                .unwrap();
            (names, docs)
        };
        let (all, all_docs) = layers(&[]);
        let (fewer, fewer_docs) = layers(crate::DETAILS);
        let detail = |n: &String| {
            ["Maatvoering", "Annotatie", "ExtraDetailinfo"]
                .iter()
                .any(|c| n.starts_with(c))
        };
        assert!(all.iter().any(detail), "{all:?}");
        assert!(!fewer.iter().any(detail), "{fewer:?}");
        assert_eq!(
            fewer,
            all.iter()
                .filter(|n| !detail(n))
                .cloned()
                .collect::<Vec<_>>()
        );
        assert!(fewer.iter().any(|n| n == "Elektriciteitskabel"));
        assert_eq!(fewer_docs, all_docs, "the documents stay");
        // The ArcGIS download's note says what it leaves out, and says nothing when it is all.
        let note = |leave_out| {
            let files = arcgis_files(
                &[Source {
                    levering: &lev,
                    map: &map,
                    leave_out,
                }],
                "99S0000001_1",
                Look::Clean,
                None,
            )
            .unwrap();
            let (_, bytes) = files.iter().find(|(n, _)| n == "LEESMIJ.txt").unwrap();
            String::from_utf8(bytes.clone()).unwrap()
        };
        let said = "Zonder maatvoering, annotaties en extra detailinformatie";
        assert!(note(crate::DETAILS).contains(said));
        assert!(!note(&[]).contains("Zonder"));
    }

    #[test]
    fn a_geopackage_with_a_layer_per_class() {
        let lev = synthetic();
        let map = openklic_layers::map(&lev);
        let src = [Source {
            levering: &lev,
            map: &map,
            leave_out: &[],
        }];
        let bytes = geopackage(&src, Look::Clean).unwrap();
        assert_eq!(&bytes[..16], b"SQLite format 3\0");
        assert_eq!(
            geopackage(&src, Look::Clean).unwrap(),
            bytes,
            "the same levering, the same file"
        );
        let conn = open(&bytes);
        let app: i64 = conn
            .query_row("PRAGMA application_id", [], |r| r.get(0))
            .unwrap();
        assert_eq!(app, APPLICATION_ID);
        let (t, n): (String, i64) = conn
            .query_row(
                "SELECT geometry_type_name, (SELECT count(*) FROM \"Elektriciteitskabel\")
                 FROM gpkg_geometry_columns WHERE table_name = 'Elektriciteitskabel'",
                [],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .unwrap();
        assert_eq!((t.as_str(), n), ("MULTILINESTRING", 1));
        let (klic, thema, owner, voltage, uom): (String, String, String, String, String) = conn
            .query_row(
                "SELECT levering, thema, netbeheerder, nominalVoltage, nominalVoltage_uom FROM \"Elektriciteitskabel\"",
                [],
                |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?)),
            )
            .unwrap();
        assert_eq!(
            (
                klic.as_str(),
                thema.as_str(),
                owner.as_str(),
                voltage.as_str(),
                uom.as_str()
            ),
            ("99S0000001_1", "laagspanning", "KL9999", "230", "V")
        );
        let link2: String = conn
            .query_row("SELECT link_2 FROM \"Elektriciteitskabel\"", [], |r| {
                r.get(0)
            })
            .unwrap();
        assert_eq!(link2, "nl.imkl-KL9999.ul2");
        let srs: i64 = conn
            .query_row(
                "SELECT srs_id FROM gpkg_geometry_columns WHERE table_name = 'DiepteTovMaaiveld'",
                [],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(srs, 7415, "the depth point has a NAP height");
        let styles: i64 = conn
            .query_row("SELECT count(*) FROM layer_styles", [], |r| r.get(0))
            .unwrap();
        let layers: i64 = conn
            .query_row(
                "SELECT count(*) FROM gpkg_contents WHERE data_type = 'features'",
                [],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(styles, layers);
        let registered: i64 = conn
            .query_row(
                "SELECT count(*) FROM gpkg_contents WHERE table_name = 'layer_styles'",
                [],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(
            registered, 1,
            "QGIS finds the style only when it is registered"
        );
        let mixed: i64 = conn
            .query_row(
                "SELECT count(*) FROM gpkg_geometry_columns WHERE geometry_type_name = 'GEOMETRY'",
                [],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(mixed, 0, "a layer per kind of geometry");
        let contacts: i64 = conn
            .query_row("SELECT count(*) FROM netbeheerders", [], |r| r.get(0))
            .unwrap();
        assert_eq!(contacts, 1);
    }

    #[test]
    fn two_leveringen_in_one_file() {
        let lev = synthetic();
        let map = openklic_layers::map(&lev);
        let mut other_map = map.clone();
        other_map.melding.leveringsvolgnummer = Some("2".into());
        let src = [
            Source {
                levering: &lev,
                map: &map,
                leave_out: &[],
            },
            Source {
                levering: &lev,
                map: &other_map,
                leave_out: &[],
            },
        ];
        assert_eq!(crate::file_name(&src), "KLIC_2_leveringen");
        let conn = open(&geopackage(&src, Look::Clean).unwrap());
        let per: Vec<(String, i64)> = conn
            .prepare("SELECT levering, count(*) FROM \"Elektriciteitskabel\" GROUP BY 1 ORDER BY 1")
            .unwrap()
            .query_map([], |r| Ok((r.get(0)?, r.get(1)?)))
            .unwrap()
            .collect::<Result<_, _>>()
            .unwrap();
        // One column says the levering, as Kadaster names it: the two leveringen of one melding apart.
        assert_eq!(
            per,
            [
                ("99S0000001_1".to_string(), 1),
                ("99S0000001_2".to_string(), 1)
            ]
        );
        let meldingen: i64 = conn
            .query_row("SELECT count(*) FROM melding", [], |r| r.get(0))
            .unwrap();
        assert_eq!(meldingen, 2);
        // No table says the levering twice: `levering`, never klicnummer and volgnummer apart.
        for table in [
            "Elektriciteitskabel",
            "melding",
            "netbeheerders",
            "utiliteitsnetten",
            "documenten",
        ] {
            let columns: Vec<String> = conn
                .prepare(&format!("SELECT name FROM pragma_table_info('{table}')"))
                .unwrap()
                .query_map([], |r| r.get(0))
                .unwrap()
                .collect::<Result<_, _>>()
                .unwrap();
            assert!(
                columns.iter().any(|c| c == "levering"),
                "{table}: {columns:?}"
            );
            assert!(
                !columns
                    .iter()
                    .any(|c| c == "klicnummer" || c == "leveringsvolgnummer"),
                "{table}: {columns:?}"
            );
        }
    }

    #[test]
    fn the_qgis_zip_holds_the_file_its_project_and_a_note() {
        let lev = synthetic();
        let map = openklic_layers::map(&lev);
        let src = [Source {
            levering: &lev,
            map: &map,
            leave_out: &[],
        }];
        let bytes = qgis(&src, "Project Noord", Look::Clean).unwrap();
        assert_eq!(
            qgis(&src, "Project Noord", Look::Clean).unwrap(),
            bytes,
            "the same levering, the same zip"
        );
        let mut z = zip::ZipArchive::new(std::io::Cursor::new(bytes)).unwrap();
        let mut names: Vec<String> = z
            .file_names()
            .filter_map(Result::ok)
            .map(std::borrow::Cow::into_owned)
            .collect();
        names.sort_unstable();
        assert_eq!(
            names,
            ["LEESMIJ.txt", "Project Noord.gpkg", "Project Noord.qgs"]
        );
        let mut qgs = String::new();
        std::io::Read::read_to_string(&mut z.by_name("Project Noord.qgs").unwrap(), &mut qgs)
            .unwrap();
        // Every layer and table read from the GeoPackage beside it, by a path from the project.
        let gpkg = {
            let mut b = Vec::new();
            std::io::Read::read_to_end(&mut z.by_name("Project Noord.gpkg").unwrap(), &mut b)
                .unwrap();
            b
        };
        let conn = open(&gpkg);
        let in_file: Vec<String> = conn
            .prepare("SELECT table_name FROM gpkg_contents WHERE table_name <> 'layer_styles'")
            .unwrap()
            .query_map([], |r| r.get(0))
            .unwrap()
            .collect::<Result<_, _>>()
            .unwrap();
        for table in &in_file {
            assert!(
                qgs.contains(&format!(
                    "<datasource>./Project Noord.gpkg|layername={table}</datasource>"
                )),
                "{table} is not in the project"
            );
        }
        assert_eq!(
            qgs.matches("<maplayer ").count(),
            in_file.len(),
            "a layer per table"
        );
        // The documents of an object: by what names it, its net and its netbeheerder. The cable
        // has a net; the extra detail place is named by its own drawing.
        for relation in [
            r#"id="Elektriciteitskabel_documenten_2_net" name="Geleverd bij dit net""#,
            r#"id="Elektriciteitskabel_documenten_3_netbeheerder""#,
            r#"_documenten_1_object" name="Bij dit object""#,
        ] {
            assert!(qgs.contains(relation), "{relation}");
        }
        assert!(
            !qgs.contains(r#"id="Elektriciteitskabel_documenten_1_object""#),
            "no list for documents that name a cable, when none does"
        );
        assert!(qgs.contains(r#"<fieldRef referencingField="net" referencedField="inNetwork"/>"#));
        assert!(qgs.contains(r#"<editWidget type="ExternalResource">"#));
        // The coordinate system as WKT: QGIS takes none from the EPSG code alone.
        assert!(qgs.contains("<projectCrs><spatialrefsys><wkt>PROJCS["));
        assert!(qgs.contains(r#"<ProjectionsEnabled type="int">1</ProjectionsEnabled>"#));
        // A row per document and object it names, pointing at the document's row.
        let per_object: i64 = conn
            .query_row(
                "SELECT count(*) FROM documenten_per_object p JOIN documenten d ON d.fid = p.document
                 WHERE p.levering = d.levering AND instr(d.objecten, p.object) > 0",
                [],
                |r| r.get(0),
            )
            .unwrap();
        let named: i64 = conn
            .query_row(
                "SELECT coalesce(sum(length(objecten) - length(replace(objecten, ',', '')) + 1), 0)
                 FROM documenten WHERE objecten IS NOT NULL",
                [],
                |r| r.get(0),
            )
            .unwrap();
        assert!(per_object > 0);
        assert_eq!(per_object, named);
    }

    #[test]
    fn the_arcgis_zip_holds_the_file_and_its_layer_file() {
        let lev = synthetic();
        let map = openklic_layers::map(&lev);
        let src = [Source {
            levering: &lev,
            map: &map,
            leave_out: &[],
        }];
        let bytes = arcgis(&src, &crate::file_name(&src), Look::Clean).unwrap();
        assert_eq!(
            arcgis(&src, &crate::file_name(&src), Look::Clean).unwrap(),
            bytes,
            "the same levering, the same zip"
        );
        let mut z = zip::ZipArchive::new(std::io::Cursor::new(bytes)).unwrap();
        let names: Vec<String> = z
            .file_names()
            .filter_map(Result::ok)
            .map(std::borrow::Cow::into_owned)
            .collect();
        assert!(
            names.contains(&"99S0000001_1.gpkg".to_string()),
            "{names:?}"
        );
        assert!(
            names.contains(&"99S0000001_1.lyrx".to_string()),
            "{names:?}"
        );
        let mut lyrx = String::new();
        std::io::Read::read_to_string(&mut z.by_name("99S0000001_1.lyrx").unwrap(), &mut lyrx)
            .unwrap();
        let doc: serde_json::Value = serde_json::from_str(&lyrx).unwrap();
        assert_eq!(doc["type"], "CIMLayerDocument");
        // Every layer's pop-up lists the object's documents, read from the GeoPackage; the
        // cable's by its net column, a layer without one by its object and netbeheerder only.
        let layers = doc["layerDefinitions"].as_array().unwrap();
        let arcade = |name: &str| {
            let l = layers.iter().find(|l| l["description"] == name).unwrap();
            l["popupInfo"]["mediaInfos"][1]["expression"]["expression"]
                .as_str()
                .unwrap()
                .to_string()
        };
        let cable = arcade("Elektriciteitskabel");
        assert!(cable.contains("FeatureSetByName($datastore, \"documenten\""));
        assert!(
            cable.contains("var net = $feature[\"inNetwork\"];"),
            "{cable}"
        );
        assert!(!cable.contains("{NET}"));
        let feature_layers = layers.iter().filter(|l| l["type"] == "CIMFeatureLayer");
        for l in feature_layers {
            assert_eq!(l["popupInfo"]["type"], "CIMPopupInfo", "{}", l["name"]);
            assert_eq!(l["showPopups"], true, "{}", l["name"]);
        }
        // Off on the group, no layer in it shows a pop-up.
        let group = layers
            .iter()
            .find(|l| l["type"] == "CIMGroupLayer")
            .unwrap();
        assert_eq!(group["showPopups"], true);
    }

    #[test]
    fn the_arcgis_files_are_named_as_the_download() {
        let lev = synthetic();
        let map = openklic_layers::map(&lev);
        let src = [Source {
            levering: &lev,
            map: &map,
            leave_out: &[],
        }];
        let name = "KLIC_2026-11-28";
        let bytes = arcgis(&src, name, Look::Clean).unwrap();
        let mut z = zip::ZipArchive::new(std::io::Cursor::new(bytes)).unwrap();
        let mut names: Vec<String> = z
            .file_names()
            .filter_map(Result::ok)
            .map(std::borrow::Cow::into_owned)
            .collect();
        names.sort_unstable();
        assert_eq!(
            names,
            [
                "KLIC_2026-11-28.gpkg",
                "KLIC_2026-11-28.lyrx",
                "LEESMIJ.txt"
            ]
        );
        let text = |z: &mut zip::ZipArchive<_>, n: &str| {
            let mut s = String::new();
            std::io::Read::read_to_string(&mut z.by_name(n).unwrap(), &mut s).unwrap();
            s
        };
        // The layer file reads the GeoPackage beside it; its group still says which levering.
        let lyrx = text(&mut z, "KLIC_2026-11-28.lyrx");
        assert!(lyrx.contains("DATABASE=KLIC_2026-11-28.gpkg"));
        assert!(!lyrx.contains("99S0000001_1.gpkg"));
        let doc: serde_json::Value = serde_json::from_str(&lyrx).unwrap();
        let group = doc["layerDefinitions"]
            .as_array()
            .unwrap()
            .iter()
            .find(|l| l["type"] == "CIMGroupLayer")
            .unwrap();
        assert_eq!(group["name"], "KLIC 99S0000001_1");
        let note = text(&mut z, "LEESMIJ.txt");
        assert!(
            note.contains("Sleep KLIC_2026-11-28.lyrx naar een kaart"),
            "{note}"
        );
        assert!(!note.contains("99S0000001_1"), "{note}");
    }
}
