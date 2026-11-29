//! What a GeoPackage holds beside its layers: the nets (`utiliteitsnetten`) and the documents
//! (`documenten`), and the relations that let QGIS go from a cable to its net and from the net
//! to its documents.
//!
//! Without these, a net's standard depth, its disclaimer and the netbeheerders' letters,
//! drawings and precaution documents would be in no export. Each document is a row with what it
//! belongs to (`crates/layers/src/documents.rs`) and where it lies in the levering; the files themselves
//! stay in the levering's zip.
//!
//! **The relations are foreign keys.** GDAL (3.12) lists a foreign key as a relationship, and
//! QGIS's "Discover relations" (Project properties, Relations) finds it; QGIS does not add it to
//! a project by itself, and does not use the Related Tables Extension for that. In QGIS 3.44 a
//! cable's form then reaches its net, and the net's documents. But QGIS enforces
//! the keys: without a unique index on the parent's columns it refused every edit of a cable
//! layer ("foreign key mismatch"). So a relation is declared only when it holds: the nets' keys
//! (`levering`, `gml_id`) unique, with an index, and every net a layer
//! or document names among them. Otherwise the tables are written without it, and the file
//! stays as editable as before.

use std::collections::{HashMap, HashSet};

use openklic_imkl::{Feature, Property, Value};
use openklic_layers::code;
use rusqlite::params;

use crate::Source;
use crate::table::{Table, own_columns};

/// A net's key: its levering (`99S0000001_1`) and its `gml:id`.
type Key = (Option<String>, String);

/// The nets of the leveringen, by key, and whether their keys are unique.
#[derive(Debug)]
pub(crate) struct Nets {
    keys: HashSet<Key>,
    /// No two nets share a key: the relations may be declared.
    pub unique: bool,
}

fn key_of(src: &Source<'_>, id: &str) -> Key {
    (src.levering(), id.to_string())
}

fn nets_of<'a>(src: &Source<'a>) -> impl Iterator<Item = (usize, &'a Feature)> {
    src.levering
        .features
        .iter()
        .enumerate()
        .filter(|(_, f)| f.class == "Utiliteitsnet")
}

impl Nets {
    pub(crate) fn of(sources: &[Source<'_>]) -> Self {
        let mut keys = HashSet::new();
        let mut unique = true;
        for src in sources {
            for (_, f) in nets_of(src) {
                // A net without an id cannot be referred to; it is a row all the same.
                if let Some(id) = &f.id {
                    unique &= keys.insert(key_of(src, id));
                }
            }
        }
        Self { keys, unique }
    }

    fn holds(&self, key: &Key) -> bool {
        self.keys.contains(key)
    }
}

/// The value the column `inNetwork` holds for a record (as `table.rs` flattens it): the first
/// `inNetwork` of the record, a reference as the id it names.
fn in_network(record: &Feature) -> Option<String> {
    match &record.get("inNetwork")?.value {
        Value::Href(h) if h.contains("://") => Some(code(h).to_string()),
        Value::Href(h) | Value::Text(h) => Some(h.clone()),
        _ => None,
    }
}

/// The foreign key a layer may carry, from its `inNetwork` to the net: `None` when it has no
/// such column, or when one of its rows names a net the file does not hold.
pub(crate) fn layer_key(sources: &[Source<'_>], t: &Table<'_>, nets: &Nets) -> Option<String> {
    if !nets.unique {
        return None;
    }
    let column = t
        .columns
        .iter()
        .find(|c| c.eq_ignore_ascii_case("inNetwork"))?;
    let all_found = t.rows.iter().all(|row| {
        let src = &sources[row.source];
        in_network(&src.levering.features[row.feature.feature])
            .is_none_or(|id| nets.holds(&key_of(src, &id)))
    });
    all_found.then(|| {
        format!(
            r#"FOREIGN KEY ("levering", {}) REFERENCES "utiliteitsnetten" ("levering", "gml_id")"#,
            quote(column)
        )
    })
}

fn quote(name: &str) -> String {
    format!("\"{}\"", name.replace('"', "\"\""))
}

/// The netbeheerder (index in its map) of each net, by the net's feature index.
fn owners(src: &Source<'_>) -> HashMap<usize, usize> {
    let by_id: HashMap<&str, usize> = src
        .levering
        .features
        .iter()
        .enumerate()
        .filter_map(|(i, f)| f.id.as_deref().map(|id| (id, i)))
        .collect();
    let mut out = HashMap::new();
    for (n, nb) in src.map.netbeheerders.iter().enumerate() {
        let bh = &src.levering.features[nb.belanghebbende];
        for p in bh.all("utiliteitsnet") {
            if let Some(i) = p.href().and_then(|h| by_id.get(h)) {
                out.entry(*i).or_insert(n);
            }
        }
    }
    out
}

/// The table `utiliteitsnetten`: per net its levering, thema and netbeheerder, how many
/// documents it has, then every property of its record.
pub(crate) fn write_utiliteitsnetten(
    tx: &rusqlite::Transaction<'_>,
    sources: &[Source<'_>],
    stamp: &str,
    nets: &Nets,
) -> Result<(), String> {
    const BASE: [&str; 6] = [
        "gml_id",
        "levering",
        "thema",
        "netbeheerder",
        "netbeheerder_naam",
        "documenten",
    ];
    // The record's own columns over every net, the first spelling of a name kept.
    let mut columns: Vec<String> = Vec::new();
    let mut index: HashMap<String, usize> = HashMap::new();
    for src in sources {
        for (_, f) in nets_of(src) {
            for (c, _) in own_columns(f) {
                if BASE.iter().any(|b| b.eq_ignore_ascii_case(&c)) {
                    continue;
                }
                index.entry(c.to_ascii_lowercase()).or_insert_with(|| {
                    columns.push(c.clone());
                    columns.len() - 1
                });
            }
        }
    }
    let all: Vec<String> = BASE
        .iter()
        .map(|c| (*c).to_string())
        .chain(columns.iter().cloned())
        .collect();
    let ddl = format!(
        "CREATE TABLE utiliteitsnetten (fid INTEGER PRIMARY KEY AUTOINCREMENT, {})",
        all.iter()
            .map(|c| format!("{} TEXT", quote(c)))
            .collect::<Vec<_>>()
            .join(", ")
    );
    tx.execute_batch(&ddl).map_err(crate::gpkg::sql_err)?;
    let insert = format!(
        "INSERT INTO utiliteitsnetten ({}) VALUES ({})",
        all.iter().map(|c| quote(c)).collect::<Vec<_>>().join(", "),
        (1..=all.len())
            .map(|i| format!("?{i}"))
            .collect::<Vec<_>>()
            .join(", ")
    );
    let mut stmt = tx.prepare(&insert).map_err(crate::gpkg::sql_err)?;
    for src in sources {
        let owner_of = owners(src);
        for (i, f) in nets_of(src) {
            let nb = owner_of.get(&i).map(|n| &src.map.netbeheerders[*n]);
            let docs = src
                .map
                .documents
                .iter()
                .filter(|d| d.net == Some(i))
                .count();
            let mut values: Vec<Option<String>> = vec![
                f.id.clone(),
                src.levering(),
                f.get("thema")
                    .and_then(Property::href)
                    .map(|h| code(h).to_string()),
                nb.and_then(|n| n.code.clone()),
                nb.and_then(|n| n.naam.clone()),
                Some(docs.to_string()),
            ];
            values.resize(all.len(), None);
            for (c, v) in own_columns(f) {
                if let Some(k) = index.get(&c.to_ascii_lowercase()) {
                    values[BASE.len() + k] = v;
                }
            }
            stmt.execute(rusqlite::params_from_iter(values.iter()))
                .map_err(crate::gpkg::sql_err)?;
        }
    }
    drop(stmt);
    if nets.unique {
        // QGIS enforces the relations, and needs a unique parent for that (module comment).
        tx.execute_batch(
            r#"CREATE UNIQUE INDEX utiliteitsnetten_sleutel ON utiliteitsnetten ("levering", "gml_id")"#,
        )
        .map_err(crate::gpkg::sql_err)?;
    }
    tx.execute(
        "INSERT INTO gpkg_contents (table_name, data_type, identifier, description, last_change)
         VALUES ('utiliteitsnetten', 'attributes', 'utiliteitsnetten', 'De netten van de netbeheerders: thema, standaarddiepte, toelichting, documenten', ?1)",
        [stamp],
    )
    .map_err(crate::gpkg::sql_err)?;
    Ok(())
}

/// The table `documenten`: per document what it is, whose, on which net, where it lies in the
/// levering, and the objects that name it.
pub(crate) fn write_documenten(
    tx: &rusqlite::Transaction<'_>,
    sources: &[Source<'_>],
    stamp: &str,
    nets: &Nets,
    paths: Option<&crate::gpkg::DocumentPaths>,
) -> Result<(), String> {
    let net_id = |src: &Source<'_>, n: usize| src.levering.features[n].id.clone();
    // The relation to the nets, when every net a document names is one of them.
    let related = nets.unique
        && sources.iter().all(|src| {
            src.map.documents.iter().all(|d| {
                d.net
                    .and_then(|n| net_id(src, n))
                    .is_none_or(|id| nets.holds(&key_of(src, &id)))
            })
        });
    tx.execute_batch(&format!(
        "CREATE TABLE documenten (fid INTEGER PRIMARY KEY AUTOINCREMENT, levering TEXT,
           soort TEXT, type TEXT, netbeheerder TEXT, netbeheerder_naam TEXT,
           net TEXT, thema TEXT, eis_voorzorgsmaatregel TEXT, omschrijving TEXT, bestand TEXT,
           bestandsnaam TEXT, pad TEXT, mediatype TEXT, in_levering TEXT, gml_id TEXT, objecten TEXT{})",
        if related {
            r#", FOREIGN KEY ("levering", "net") REFERENCES "utiliteitsnetten" ("levering", "gml_id")"#
        } else {
            ""
        }
    ))
    .map_err(crate::gpkg::sql_err)?;
    let mut stmt = tx
        .prepare(
            "INSERT INTO documenten (levering, soort, type, netbeheerder,
               netbeheerder_naam, net, thema, eis_voorzorgsmaatregel, omschrijving, bestand,
               bestandsnaam, pad, mediatype, in_levering, gml_id, objecten)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?15, ?16)",
        )
        .map_err(crate::gpkg::sql_err)?;
    for (s, src) in sources.iter().enumerate() {
        let levering = src.levering();
        for (k, d) in src.map.documents.iter().enumerate() {
            let nb = d.netbeheerder.map(|n| &src.map.netbeheerders[n]);
            // Where the file lies in this download, when the download carries the files.
            let pad = paths
                .and_then(|p| p.get(s))
                .and_then(|p| p.get(k))
                .cloned()
                .flatten();
            let objects: Vec<&str> = d
                .objects
                .iter()
                .filter_map(|i| src.levering.features[*i].id.as_deref())
                .collect();
            stmt.execute(params![
                levering,
                d.kind.map(openklic_layers::DocumentKind::code),
                d.subtype,
                nb.and_then(|n| n.code.as_deref()),
                nb.and_then(|n| n.naam.as_deref()),
                d.net.and_then(|n| net_id(src, n)),
                d.thema,
                d.eis_voorzorgsmaatregel,
                d.description,
                d.location,
                d.file_name(),
                pad,
                d.media_type,
                if d.entry.is_some() { "ja" } else { "nee" },
                d.record
                    .and_then(|r| src.levering.features[r].id.as_deref()),
                Some(objects.join(", ")).filter(|s| !s.is_empty()),
            ])
            .map_err(crate::gpkg::sql_err)?;
        }
    }
    drop(stmt);
    tx.execute(
        "INSERT INTO gpkg_contents (table_name, data_type, identifier, description, last_change)
         VALUES ('documenten', 'attributes', 'documenten', 'De documenten van de leveringen: brieven, eisen voorzorgsmaatregelen, tekeningen; bestand zegt waar het bestand in de levering staat, pad waar in deze download (leeg zonder de documenten)', ?1)",
        [stamp],
    )
    .map_err(crate::gpkg::sql_err)?;
    write_documenten_per_object(tx, sources, stamp)
}

/// The table `documenten_per_object`: a row per document and object that names it, with what a
/// reader needs to recognise and open the document, and `document`, its row in `documenten`.
/// `documenten` lists a document's objects in one text (`objecten`), which a relation on equal
/// values cannot follow; this table can, so the QGIS project links an object to the documents
/// that name it (`qgs.rs`). Most documents name one object (a drawing its own detail place);
/// an eis voorzorgsmaatregel can name several areas.
fn write_documenten_per_object(
    tx: &rusqlite::Transaction<'_>,
    sources: &[Source<'_>],
    stamp: &str,
) -> Result<(), String> {
    tx.execute_batch(
        "CREATE TABLE documenten_per_object (fid INTEGER PRIMARY KEY AUTOINCREMENT, levering TEXT,
           object TEXT, document INTEGER, soort TEXT, type TEXT, omschrijving TEXT,
           bestandsnaam TEXT, pad TEXT, in_levering TEXT)",
    )
    .map_err(crate::gpkg::sql_err)?;
    let mut stmt = tx
        .prepare(
            "INSERT INTO documenten_per_object (levering, object, document, soort, type,
               omschrijving, bestandsnaam, pad, in_levering)
             SELECT levering, ?1, fid, soort, type, omschrijving, bestandsnaam, pad, in_levering
             FROM documenten WHERE fid = ?2",
        )
        .map_err(crate::gpkg::sql_err)?;
    // `documenten` has a row per document of each levering in turn, numbered from 1.
    let mut fid: i64 = 0;
    for src in sources {
        for d in &src.map.documents {
            fid += 1;
            for object in d
                .objects
                .iter()
                .filter_map(|i| src.levering.features[*i].id.as_deref())
            {
                stmt.execute(params![object, fid])
                    .map_err(crate::gpkg::sql_err)?;
            }
        }
    }
    drop(stmt);
    tx.execute(
        "INSERT INTO gpkg_contents (table_name, data_type, identifier, description, last_change)
         VALUES ('documenten_per_object', 'attributes', 'documenten_per_object', 'Per object de documenten die het noemen: een rij per document en object; document is de rij in documenten', ?1)",
        [stamp],
    )
    .map_err(crate::gpkg::sql_err)?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use rusqlite::Connection;

    use crate::{Look, Source};

    fn synthetic_text() -> String {
        std::fs::read_to_string(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../imkl/tests/data/99S0000001_1/GI_gebiedsinformatielevering_99S0000001_1_V2.xml"
        ))
        .unwrap()
    }

    fn file_of(gml: &str) -> Connection {
        let lev = openklic_imkl::read_gml(gml).unwrap();
        let map = openklic_layers::map(&lev);
        let bytes = crate::geopackage(
            &[Source {
                levering: &lev,
                map: &map,
                leave_out: &[],
            }],
            Look::Clean,
        )
        .unwrap();
        let mut conn = Connection::open_in_memory().unwrap();
        conn.deserialize_read_exact(rusqlite::MAIN_DB, &bytes[..], bytes.len(), true)
            .unwrap();
        conn
    }

    /// The tables a table's foreign keys refer to, one per key (a composite key is a row per
    /// column in `foreign_key_list`).
    fn refers_to(conn: &Connection, table: &str) -> Vec<String> {
        conn.prepare("SELECT DISTINCT id, \"table\" FROM pragma_foreign_key_list(?1)")
            .unwrap()
            .query_map([table], |r| r.get::<_, String>(1))
            .unwrap()
            .collect::<Result<Vec<_>, _>>()
            .unwrap()
    }

    #[test]
    fn the_nets_and_documents_with_their_relations() {
        let conn = file_of(&synthetic_text());
        let (id, thema, owner, depth, docs): (String, String, String, String, String) = conn
            .query_row(
                "SELECT gml_id, thema, netbeheerder, standaardDieptelegging, documenten FROM utiliteitsnetten",
                [],
                |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?)),
            )
            .unwrap();
        assert_eq!(
            (id.as_str(), thema.as_str(), owner.as_str(), docs.as_str()),
            ("nl.imkl-KL9999.net1", "laagspanning", "KL9999", "1")
        );
        assert!(!depth.is_empty());
        let rows: Vec<(String, Option<String>, String, String)> = conn
            .prepare("SELECT soort, net, bestand, in_levering FROM documenten ORDER BY bestand")
            .unwrap()
            .query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)))
            .unwrap()
            .collect::<Result<_, _>>()
            .unwrap();
        assert_eq!(
            rows,
            [
                (
                    "bijlage".into(),
                    None,
                    "bronnen/KL9999/brief.pdf".into(),
                    "nee".into()
                ),
                (
                    "extraDetailinfo".into(),
                    Some("nl.imkl-KL9999.net1".into()),
                    "bronnen/KL9999/huisaansluiting1.pdf".into(),
                    "nee".into()
                ),
            ]
        );
        // A cable and a document refer to their net; the nets' key is unique.
        assert_eq!(
            refers_to(&conn, "Elektriciteitskabel"),
            ["utiliteitsnetten"]
        );
        assert_eq!(refers_to(&conn, "documenten"), ["utiliteitsnetten"]);
        assert!(refers_to(&conn, "Kast").len() <= 1);
        let unique: i64 = conn
            .query_row(
                "SELECT count(*) FROM sqlite_master WHERE name = 'utiliteitsnetten_sleutel'",
                [],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(unique, 1);
        let registered: i64 = conn
            .query_row(
                "SELECT count(*) FROM gpkg_contents WHERE table_name IN ('utiliteitsnetten', 'documenten')",
                [],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(registered, 2);
    }

    #[test]
    fn no_relation_where_it_would_not_hold() {
        // Two nets with one id: the key is not unique, so nothing refers to it (QGIS would
        // refuse every edit of a cable layer), and the rows are all there.
        let gml = synthetic_text().replace(
            "<gml:featureMembers>",
            "<gml:featureMember><imkl:Utiliteitsnet gml:id=\"nl.imkl-KL9999.net1\"/></gml:featureMember><gml:featureMembers>",
        );
        let conn = file_of(&gml);
        let nets: i64 = conn
            .query_row("SELECT count(*) FROM utiliteitsnetten", [], |r| r.get(0))
            .unwrap();
        assert_eq!(nets, 2);
        assert!(refers_to(&conn, "Elektriciteitskabel").is_empty());
        assert!(refers_to(&conn, "documenten").is_empty());
        // A cable that names a net the file does not hold: its layer refers to none.
        let gml = synthetic_text().replacen(
            "<net:inNetwork xlink:href=\"nl.imkl-KL9999.net1\"/>",
            "<net:inNetwork xlink:href=\"elders\"/>",
            1,
        );
        assert_ne!(gml, synthetic_text());
        let conn = file_of(&gml);
        let refer: usize = ["Elektriciteitskabel", "UtilityLink", "Kast", "Appurtenance"]
            .iter()
            .map(|t| refers_to(&conn, t).len())
            .sum();
        assert!(
            refer < 4,
            "the layer of the feature naming `elders` refers to no net"
        );
    }
}
