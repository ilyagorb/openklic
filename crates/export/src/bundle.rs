//! A download that carries the documents' files: the documents download, and the QGIS and
//! ArcGIS downloads "met documenten".
//!
//! - **Documents**: a zip of the files, laid out by [`crate::documents`], with a `LEESMIJ.txt`.
//! - **GeoPackage with documents**: a zip with the GeoPackage and a folder `documenten` beside
//!   it; the table `documenten` says in `pad` where each file lies, from the GeoPackage.
//! - **ArcGIS with documents**: the ArcGIS zip (GeoPackage, layer file, note) and the same
//!   folder.
//!
//! Apart, each levering has a folder of its own with all of that for itself alone.
//!
//! The files come from the leveringen's own zips, which the reading does not keep (the page
//! hands each over again, as for showing a document). So a bundle is written in steps:
//! [`Bundle::new`] writes the GeoPackages and plans every file; [`Bundle::add`] copies one
//! levering's files from its zip; [`Bundle::finish`] writes the notes and the zip's directory.
//! The zip streams into any writer, so the page holds one levering's zip at a time and hands
//! the download on in parts, never as one buffer inside the engine (whose memory, in the
//! browser, never shrinks). A file is copied as the levering's zip holds it, still compressed:
//! nothing is unpacked or packed again (a PDF does not get smaller, and 132 MB of them over the
//! corpus would cost seconds), and its checksum travels with it, so an unzip program still
//! checks it.

use std::collections::HashSet;
use std::io::{Cursor, Write};
use std::path::Path;

use zip::write::{SimpleFileOptions, StreamWriter};
use zip::{CompressionMethod, ZipArchive, ZipWriter};

use crate::Source;
use crate::documents::{FOLDER, README, layout};
use crate::style::Look;

/// What a bundle holds besides the documents.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Contents {
    /// The documents alone.
    Documents,
    /// The GeoPackage alone.
    GeoPackage,
    /// The QGIS download: GeoPackage, project, note.
    Qgis,
    /// The ArcGIS download: GeoPackage, layer file, note.
    ArcGis,
}

impl Contents {
    /// `documenten`, `geopackage`, `qgis` or `arcgis`, as the page names them.
    #[must_use]
    pub fn from_code(code: &str) -> Option<Self> {
        match code {
            "documenten" => Some(Self::Documents),
            "geopackage" => Some(Self::GeoPackage),
            "qgis" => Some(Self::Qgis),
            "arcgis" => Some(Self::ArcGis),
            _ => None,
        }
    }
}

/// How a bundle is made.
#[derive(Debug, Clone, Copy)]
pub struct Options {
    pub contents: Contents,
    /// The look of a GeoPackage's style and layer file.
    pub look: Look,
    /// Each levering in a folder of its own, rather than together.
    pub apart: bool,
    /// The documents as the viewer groups them, rather than as the levering has them.
    pub organised: bool,
}

/// A note in a documents' folder.
#[derive(Debug)]
struct Note {
    /// Its path in the zip.
    path: String,
    text: String,
    /// What the leveringen name but do not hold, and what could not be copied.
    missing: Vec<String>,
    failed: Vec<String>,
}

/// A download with the documents, being written; see the module's description.
pub struct Bundle<W: Write> {
    zip: ZipWriter<StreamWriter<W>>,
    /// Per levering, the files still to copy: (its entry in the levering's zip, its path here).
    copies: Vec<Vec<(String, String)>>,
    /// Per levering, its note's index.
    note_of: Vec<usize>,
    notes: Vec<Note>,
    names: Vec<String>,
    options: SimpleFileOptions,
}

impl<W: Write> std::fmt::Debug for Bundle<W> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Bundle")
            .field("names", &self.names)
            .field("copies", &self.copies)
            .field("notes", &self.notes)
            .finish_non_exhaustive()
    }
}

fn zerr(e: zip::result::ZipError) -> String {
    format!("zip: {e}")
}

impl<W: Write> Bundle<W> {
    /// Starts the download in `out`: writes the GeoPackages (and layer files) it holds and plans
    /// every document's place. `name` is the download's own name, which its GeoPackage and
    /// layer file take when the leveringen are together ([`crate::file_name`] gives the
    /// leveringen's); apart, each levering's folder and files take the levering's name.
    ///
    /// # Errors
    /// SQLite, the zip or `out` failed.
    pub fn new(sources: &[Source<'_>], name: &str, how: Options, out: W) -> Result<Self, String> {
        let options = SimpleFileOptions::default()
            .compression_method(CompressionMethod::Deflated)
            .last_modified_time(crate::gpkg::zip_time(sources));
        let mut zip = ZipWriter::new_stream(out);
        let names = crate::separate::names(sources);
        // Together: one group of all, at the top, named as the download. Apart: a group per
        // levering, in its folder, its files named as the levering.
        let groups: Vec<(String, String, Vec<usize>)> = if how.apart && sources.len() > 1 {
            names
                .iter()
                .enumerate()
                .map(|(i, n)| (format!("{n}/"), crate::file_name(&sources[i..=i]), vec![i]))
                .collect()
        } else {
            vec![(
                String::new(),
                name.to_string(),
                (0..sources.len()).collect(),
            )]
        };
        let mut copies = vec![Vec::new(); sources.len()];
        let mut note_of = vec![0; sources.len()];
        let mut notes = Vec::new();
        for (prefix, gpkg_name, members) in groups {
            let subset: Vec<Source<'_>> = members.iter().map(|i| sources[*i]).collect();
            let places = layout(&subset, how.organised);
            let root = match how.contents {
                Contents::Documents => prefix.clone(),
                Contents::GeoPackage | Contents::Qgis | Contents::ArcGis => {
                    format!("{prefix}{FOLDER}/")
                }
            };
            let from_gpkg: Vec<Vec<Option<String>>> = places
                .iter()
                .map(|ps| {
                    ps.iter()
                        .map(|p| p.as_ref().map(|p| format!("{FOLDER}/{p}")))
                        .collect()
                })
                .collect();
            let mut files: Vec<(String, Vec<u8>)> = Vec::new();
            match how.contents {
                Contents::Documents => {}
                Contents::GeoPackage => files.push((
                    format!("{gpkg_name}.gpkg"),
                    crate::gpkg::geopackage_with(&subset, how.look, Some(&from_gpkg))?,
                )),
                Contents::Qgis => {
                    files =
                        crate::gpkg::qgis_files(&subset, &gpkg_name, how.look, Some(&from_gpkg))?;
                }
                Contents::ArcGis => {
                    files =
                        crate::gpkg::arcgis_files(&subset, &gpkg_name, how.look, Some(&from_gpkg))?;
                }
            }
            for (file, bytes) in files {
                zip.start_file(format!("{prefix}{file}"), options)
                    .map_err(zerr)?;
                zip.write_all(&bytes).map_err(|e| format!("zip: {e}"))?;
            }
            let mut missing = Vec::new();
            for ((i, src), ps) in members.iter().zip(&subset).zip(&places) {
                let mut seen = HashSet::new();
                for (d, p) in src.map.documents.iter().zip(ps) {
                    match (d.entry.as_ref(), p) {
                        (Some(entry), Some(p)) => {
                            if seen.insert(p.clone()) {
                                copies[*i].push((entry.clone(), format!("{root}{p}")));
                            }
                        }
                        _ => {
                            let whose = d
                                .netbeheerder
                                .map(|n| &src.map.netbeheerders[n])
                                .and_then(|n| n.naam.as_deref().or(n.code.as_deref()));
                            let of = if subset.len() > 1 {
                                format!("{}: ", names[*i])
                            } else {
                                String::new()
                            };
                            missing.push(match whose {
                                Some(w) => format!("{of}{} ({w})", d.location),
                                None => format!("{of}{}", d.location),
                            });
                        }
                    }
                }
                note_of[*i] = notes.len();
            }
            notes.push(Note {
                path: format!("{root}{README}"),
                text: note_text(&subset, &gpkg_name, how),
                missing,
                failed: Vec::new(),
            });
        }
        Ok(Self {
            zip,
            copies,
            note_of,
            notes,
            names,
            options,
        })
    }

    /// Copies the documents of `sources[index]` (as given to [`Bundle::new`]) from the bytes of
    /// its zip. A file the zip does not hold, or holds damaged, is left out and named in the note.
    ///
    /// # Errors
    /// The zip being written, or `out`, failed.
    pub fn add(&mut self, index: usize, levering_zip: &[u8]) -> Result<(), String> {
        let Some(copies) = self.copies.get_mut(index).map(std::mem::take) else {
            return Err(format!("no levering {index} in this download"));
        };
        if copies.is_empty() {
            return Ok(());
        }
        let note = self.note_of[index];
        let mut archive = match ZipArchive::new(Cursor::new(levering_zip)) {
            Ok(a) => a,
            Err(e) => {
                for (_, path) in copies {
                    self.notes[note].failed.push(format!(
                        "{path}: de zip van de levering is niet te lezen ({e})"
                    ));
                }
                return Ok(());
            }
        };
        let index_of: std::collections::HashMap<String, usize> = (0..archive.len())
            .filter_map(|i| {
                let name = archive.name_for_index(i)?.ok()?.replace('\\', "/");
                Some((name, i))
            })
            .collect();
        for (entry, path) in copies {
            let Some(&i) = index_of.get(&entry) else {
                self.notes[note]
                    .failed
                    .push(format!("{path}: niet in de zip van de levering"));
                continue;
            };
            // Whether the file's bytes are all there is checked before anything is written:
            // a copy that failed halfway could not be taken back out of the zip.
            let whole = match archive.by_index_raw(i) {
                Ok(f) => f
                    .data_start()
                    .and_then(|s| s.checked_add(f.compressed_size()))
                    .is_some_and(|end| end <= levering_zip.len() as u64),
                Err(_) => false,
            };
            if !whole {
                self.notes[note]
                    .failed
                    .push(format!("{path}: beschadigd in de zip van de levering"));
                continue;
            }
            let file = archive.by_index_raw(i).map_err(zerr)?;
            self.zip.raw_copy_file_rename(file, &path).map_err(zerr)?;
        }
        Ok(())
    }

    /// As [`Bundle::add`], for a levering read from the folder it was unpacked to. A file that
    /// cannot be read is left out and named in the note.
    ///
    /// # Errors
    /// The zip being written, or `out`, failed.
    pub fn add_folder(&mut self, index: usize, folder: &Path) -> Result<(), String> {
        let Some(copies) = self.copies.get_mut(index).map(std::mem::take) else {
            return Err(format!("no levering {index} in this download"));
        };
        let note = self.note_of[index];
        for (entry, path) in copies {
            match std::fs::read(folder.join(&entry)) {
                Ok(bytes) => {
                    self.zip.start_file(path, self.options).map_err(zerr)?;
                    self.zip
                        .write_all(&bytes)
                        .map_err(|e| format!("zip: {e}"))?;
                }
                Err(e) => self.notes[note].failed.push(format!(
                    "{path}: niet te lezen uit de map van de levering ({e})"
                )),
            }
        }
        Ok(())
    }

    /// Writes the notes and the zip's directory, and returns `out`.
    ///
    /// # Errors
    /// The zip or `out` failed.
    pub fn finish(mut self) -> Result<W, String> {
        for (i, copies) in self.copies.iter().enumerate() {
            for (_, path) in copies {
                self.notes[self.note_of[i]].failed.push(format!(
                    "{path}: de zip van levering {} is niet aangeboden",
                    self.names[i]
                ));
            }
        }
        for note in &self.notes {
            let mut text = note.text.clone();
            if !note.missing.is_empty() {
                text.push_str(
                    "\r\nNiet in de levering\r\n-------------------\r\n\
                     De levering noemt deze documenten, maar de zip bevat ze niet. Vraag ze zo\r\n\
                     nodig op bij de netbeheerder.\r\n",
                );
                for m in &note.missing {
                    text.push_str(&format!("- {m}\r\n"));
                }
            }
            if !note.failed.is_empty() {
                text.push_str("\r\nNiet overgenomen\r\n----------------\r\n");
                for f in &note.failed {
                    text.push_str(&format!("- {f}\r\n"));
                }
            }
            text.push_str("\r\nGemaakt met OpenKLIC.\r\n");
            self.zip
                .start_file(note.path.as_str(), self.options)
                .map_err(zerr)?;
            self.zip
                .write_all(text.as_bytes())
                .map_err(|e| format!("zip: {e}"))?;
        }
        Ok(self.zip.finish().map_err(zerr)?.into_inner())
    }
}

/// What a documents' folder holds and how it is laid out, for its note; `name` is the
/// GeoPackage's beside it.
fn note_text(sources: &[Source<'_>], name: &str, how: Options) -> String {
    let title = match sources {
        [one] => format!("Documenten van KLIC-levering {}", one.name()),
        many => format!("Documenten van {} KLIC-leveringen", many.len()),
    };
    let mut t = format!("{title}\r\n{}\r\n\r\n", "=".repeat(title.chars().count()));
    let de = if sources.len() > 1 {
        "de leveringen"
    } else {
        "de levering"
    };
    t.push_str(&format!("De documenten uit {de}, ongewijzigd.\r\n"));
    if sources.len() > 1 {
        t.push_str("Elke levering heeft een eigen map, met haar KLIC-meldnummer.\r\n");
    }
    if how.organised {
        t.push_str(&format!(
            "Per netbeheerder een map met Brieven en bijlagen, Eisen voorzorgsmaatregelen en\r\n\
             per net de tekeningen. De bestanden van {de} zelf staan in 'Bij de levering'.\r\n\
             Van de bestandsnamen is het begin nl.imkl-<code>_<KLIC-meldnummer>. weggelaten.\r\n"
        ));
    } else {
        t.push_str("Elk bestand staat op dezelfde plek als in de levering.\r\n");
    }
    if how.contents != Contents::Documents {
        t.push_str(&format!("Houd deze map bij {name}.gpkg.\r\n"));
        let left_out = crate::left_out_note(sources);
        if !left_out.is_empty() {
            t.push_str(&format!("\r\n{}", left_out.trim_end()));
            t.push_str("\r\n");
        }
    }
    t
}

#[cfg(test)]
mod tests {
    use std::io::Read as _;

    use super::*;

    fn synthetic() -> openklic_imkl::Levering {
        let path = concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../imkl/tests/data/99S0000001_1/GI_gebiedsinformatielevering_99S0000001_1_V2.xml"
        );
        openklic_imkl::read_gml(&std::fs::read_to_string(path).unwrap()).unwrap()
    }

    /// The synthetic levering's zip: its GML, the letter it names, a drawing it does not name,
    /// a Kadaster viewer helper; the drawing on its net is missing.
    fn levering_zip(gml: &str) -> Vec<u8> {
        let mut w = ZipWriter::new(Cursor::new(Vec::new()));
        let opts = SimpleFileOptions::default();
        for (name, bytes) in [
            (
                "99S0000001_1/GI_gebiedsinformatielevering_99S0000001_1_V2.xml",
                gml.as_bytes(),
            ),
            (
                "99S0000001_1/bronnen/KL9999/brief.pdf",
                b"%PDF-1.4 brief".as_slice(),
            ),
            (
                "99S0000001_1/LI_99S0000001_1.pdf",
                b"%PDF-1.4 overzicht".as_slice(),
            ),
            (
                "99S0000001_1/GB_99S0000001_1.kkv_x",
                b"viewer helper".as_slice(),
            ),
        ] {
            w.start_file(name, opts).unwrap();
            w.write_all(bytes).unwrap();
        }
        w.finish().unwrap().into_inner()
    }

    fn read(bytes: &[u8], name: &str) -> Vec<u8> {
        let mut z = ZipArchive::new(Cursor::new(bytes)).unwrap();
        let mut out = Vec::new();
        z.by_name(name).unwrap().read_to_end(&mut out).unwrap();
        out
    }

    fn names(bytes: &[u8]) -> Vec<String> {
        let z = ZipArchive::new(Cursor::new(bytes)).unwrap();
        let mut n: Vec<String> = z
            .file_names()
            .filter_map(Result::ok)
            .map(|n| n.to_string())
            .collect();
        n.sort_unstable();
        n
    }

    #[test]
    fn the_documents_organised_and_as_in_the_levering() {
        let gml = std::fs::read_to_string(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../imkl/tests/data/99S0000001_1/GI_gebiedsinformatielevering_99S0000001_1_V2.xml"
        ))
        .unwrap();
        let zip = levering_zip(&gml);
        let lev = openklic_imkl::read_zip(&zip, &openklic_imkl::Limits::default()).unwrap();
        let map = openklic_layers::map(&lev);
        let src = Source {
            levering: &lev,
            map: &map,
            leave_out: &[],
        };
        let how = |contents, organised, apart| Options {
            contents,
            look: Look::Clean,
            apart,
            organised,
        };
        let make = |sources: &[Source<'_>], o: Options| {
            let mut b = Bundle::new(sources, &crate::file_name(sources), o, Vec::new()).unwrap();
            for i in 0..sources.len() {
                b.add(i, &zip).unwrap();
            }
            b.finish().unwrap()
        };

        // Organised: the netbeheerder's letter in its folder, the levering's overview in its
        // own; the helper nowhere; the drawing the zip lacks in the note, not in the zip.
        let out = make(&[src], how(Contents::Documents, true, false));
        let got = names(&out);
        assert!(got.iter().all(|n| !n.contains("kkv")), "{got:?}");
        assert!(got.contains(&"LEESMIJ.txt".to_string()), "{got:?}");
        assert!(
            got.contains(&"Bij de levering/LI_99S0000001_1.pdf".to_string()),
            "{got:?}"
        );
        let letter = got
            .iter()
            .find(|n| n.ends_with("/Brieven en bijlagen/brief.pdf"))
            .unwrap_or_else(|| panic!("{got:?}"));
        assert_eq!(read(&out, letter), b"%PDF-1.4 brief");
        let note = String::from_utf8(read(&out, "LEESMIJ.txt")).unwrap();
        assert!(note.contains("Niet in de levering"), "{note}");
        assert!(
            note.contains("bronnen/KL9999/huisaansluiting1.pdf"),
            "{note}"
        );
        assert!(!note.contains("Niet overgenomen"), "{note}");

        // As in the levering: every file at its path.
        let out = make(&[src], how(Contents::Documents, false, false));
        let got = names(&out);
        assert!(
            got.contains(&"bronnen/KL9999/brief.pdf".to_string()),
            "{got:?}"
        );
        assert!(got.contains(&"LI_99S0000001_1.pdf".to_string()), "{got:?}");

        // Two leveringen together: a folder each. Apart: a folder each with its own note.
        let out = make(&[src, src], how(Contents::Documents, true, false));
        let got = names(&out);
        assert!(
            got.contains(&"99S0000001_1/Bij de levering/LI_99S0000001_1.pdf".to_string()),
            "{got:?}"
        );
        assert!(
            got.contains(&"99S0000001_1_2/Bij de levering/LI_99S0000001_1.pdf".to_string()),
            "{got:?}"
        );
        assert_eq!(got.iter().filter(|n| n.ends_with("LEESMIJ.txt")).count(), 1);
        let out = make(&[src, src], how(Contents::Documents, true, true));
        let got = names(&out);
        assert!(
            got.contains(&"99S0000001_1/LEESMIJ.txt".to_string()),
            "{got:?}"
        );
        assert!(
            got.contains(&"99S0000001_1_2/LEESMIJ.txt".to_string()),
            "{got:?}"
        );
    }

    #[test]
    fn a_geopackage_with_its_documents_says_where_they_are() {
        let gml = std::fs::read_to_string(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../imkl/tests/data/99S0000001_1/GI_gebiedsinformatielevering_99S0000001_1_V2.xml"
        ))
        .unwrap();
        let zip = levering_zip(&gml);
        let lev = openklic_imkl::read_zip(&zip, &openklic_imkl::Limits::default()).unwrap();
        let map = openklic_layers::map(&lev);
        let src = Source {
            levering: &lev,
            map: &map,
            leave_out: &[],
        };
        for contents in [Contents::GeoPackage, Contents::Qgis, Contents::ArcGis] {
            let o = Options {
                contents,
                look: Look::Clean,
                apart: false,
                organised: true,
            };
            let mut b = Bundle::new(&[src], "99S0000001_1", o, Vec::new()).unwrap();
            b.add(0, &zip).unwrap();
            let out = b.finish().unwrap();
            let got = names(&out);
            assert!(got.contains(&"99S0000001_1.gpkg".to_string()), "{got:?}");
            assert!(
                got.contains(&"documenten/LEESMIJ.txt".to_string()),
                "{got:?}"
            );
            if contents == Contents::ArcGis {
                assert!(got.contains(&"99S0000001_1.lyrx".to_string()), "{got:?}");
                let note = String::from_utf8(read(&out, "LEESMIJ.txt")).unwrap();
                assert!(note.contains("opgeslagen"), "{note}");
            }
            if contents == Contents::Qgis {
                // The project beside its GeoPackage, its note saying how a document opens.
                assert!(got.contains(&"99S0000001_1.qgs".to_string()), "{got:?}");
                let note = String::from_utf8(read(&out, "LEESMIJ.txt")).unwrap();
                assert!(note.contains("een link"), "{note}");
            }
            // Each `pad` is a file of the zip, from the GeoPackage's folder; a document the
            // levering lacks has none.
            let gpkg = read(&out, "99S0000001_1.gpkg");
            let mut conn = rusqlite::Connection::open_in_memory().unwrap();
            conn.deserialize_read_exact(rusqlite::MAIN_DB, &gpkg[..], gpkg.len(), true)
                .unwrap();
            let rows: Vec<(String, Option<String>)> = conn
                .prepare("SELECT bestand, pad FROM documenten")
                .unwrap()
                .query_map([], |r| Ok((r.get(0)?, r.get(1)?)))
                .unwrap()
                .collect::<Result<_, _>>()
                .unwrap();
            assert!(!rows.is_empty());
            for (bestand, pad) in rows {
                match pad {
                    Some(p) => assert!(got.contains(&p), "{p} not in {got:?}"),
                    None => assert!(bestand.ends_with("huisaansluiting1.pdf"), "{bestand}"),
                }
            }
        }
        // Without the documents, `pad` is empty.
        let plain = crate::geopackage(&[src], Look::Clean).unwrap();
        let mut conn = rusqlite::Connection::open_in_memory().unwrap();
        conn.deserialize_read_exact(rusqlite::MAIN_DB, &plain[..], plain.len(), true)
            .unwrap();
        let n: i64 = conn
            .query_row(
                "SELECT count(*) FROM documenten WHERE pad IS NOT NULL",
                [],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(n, 0);
    }

    #[test]
    fn together_named_as_the_download_apart_as_each_levering() {
        let gml = std::fs::read_to_string(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../imkl/tests/data/99S0000001_1/GI_gebiedsinformatielevering_99S0000001_1_V2.xml"
        ))
        .unwrap();
        let zip = levering_zip(&gml);
        let lev = openklic_imkl::read_zip(&zip, &openklic_imkl::Limits::default()).unwrap();
        let map = openklic_layers::map(&lev);
        let src = Source {
            levering: &lev,
            map: &map,
            leave_out: &[],
        };
        let make = |contents, apart| {
            let o = Options {
                contents,
                look: Look::Clean,
                apart,
                organised: true,
            };
            let mut b = Bundle::new(&[src, src], "KLIC_2026-11-28", o, Vec::new()).unwrap();
            b.add(0, &zip).unwrap();
            b.add(1, &zip).unwrap();
            b.finish().unwrap()
        };
        let name = "KLIC_2026-11-28";
        // Together: the GeoPackage and layer file, and every note that names them, as the
        // download.
        let out = make(Contents::ArcGis, false);
        let got = names(&out);
        assert!(got.contains(&format!("{name}.gpkg")), "{got:?}");
        assert!(got.contains(&format!("{name}.lyrx")), "{got:?}");
        assert!(
            !got.iter().any(|n| n.ends_with("_leveringen.gpkg")),
            "{got:?}"
        );
        let lyrx = String::from_utf8(read(&out, &format!("{name}.lyrx"))).unwrap();
        assert!(lyrx.contains(&format!("DATABASE={name}.gpkg")));
        let note = String::from_utf8(read(&out, "LEESMIJ.txt")).unwrap();
        assert!(note.contains(&format!("Sleep {name}.lyrx")), "{note}");
        let docs = String::from_utf8(read(&out, "documenten/LEESMIJ.txt")).unwrap();
        assert!(docs.contains(&format!("bij {name}.gpkg")), "{docs}");
        let out = make(Contents::GeoPackage, false);
        assert!(names(&out).contains(&format!("{name}.gpkg")));
        // Apart: each levering's folder and files keep its KLIC-meldnummer.
        let out = make(Contents::ArcGis, true);
        let got = names(&out);
        for want in [
            "99S0000001_1/99S0000001_1.gpkg",
            "99S0000001_1/99S0000001_1.lyrx",
            "99S0000001_1_2/99S0000001_1.gpkg",
        ] {
            assert!(got.contains(&want.to_string()), "{want} not in {got:?}");
        }
        assert!(!got.iter().any(|n| n.contains(name)), "{got:?}");
        let out = make(Contents::GeoPackage, true);
        let docs = String::from_utf8(read(&out, "99S0000001_1/documenten/LEESMIJ.txt")).unwrap();
        assert!(docs.contains("bij 99S0000001_1.gpkg"), "{docs}");
    }

    #[test]
    fn what_cannot_be_copied_is_named() {
        let lev = synthetic();
        let map = openklic_layers::map(&lev);
        let src = Source {
            levering: &lev,
            map: &map,
            leave_out: &[],
        };
        let o = Options {
            contents: Contents::Documents,
            look: Look::Clean,
            apart: false,
            organised: true,
        };
        // Read from the GML alone, the levering lists no files: nothing to copy, the named ones
        // missing.
        let b = Bundle::new(&[src], "99S0000001_1", o, Vec::new()).unwrap();
        let out = b.finish().unwrap();
        let note = String::from_utf8(read(&out, "LEESMIJ.txt")).unwrap();
        assert!(note.contains("brief.pdf"), "{note}");
        assert!(!note.contains("Niet overgenomen"), "{note}");
    }

    #[test]
    fn a_levering_read_from_its_folder() {
        let gml = std::fs::read_to_string(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../imkl/tests/data/99S0000001_1/GI_gebiedsinformatielevering_99S0000001_1_V2.xml"
        ))
        .unwrap();
        let folder = std::env::temp_dir().join(format!("openklic-bundle-{}", std::process::id()));
        let root = folder.join("99S0000001_1");
        std::fs::create_dir_all(root.join("bronnen/KL9999")).unwrap();
        std::fs::write(
            root.join("GI_gebiedsinformatielevering_99S0000001_1_V2.xml"),
            &gml,
        )
        .unwrap();
        std::fs::write(root.join("bronnen/KL9999/brief.pdf"), b"%PDF-1.4 brief").unwrap();
        let lev = openklic_imkl::read_dir(&root, &openklic_imkl::Limits::default()).unwrap();
        let map = openklic_layers::map(&lev);
        let src = Source {
            levering: &lev,
            map: &map,
            leave_out: &[],
        };
        let o = Options {
            contents: Contents::Documents,
            look: Look::Clean,
            apart: false,
            organised: false,
        };
        let mut b = Bundle::new(&[src], "99S0000001_1", o, Vec::new()).unwrap();
        b.add_folder(0, &root).unwrap();
        let out = b.finish().unwrap();
        assert_eq!(read(&out, "bronnen/KL9999/brief.pdf"), b"%PDF-1.4 brief");

        // A file gone between reading and copying is named in the note, not invented.
        let mut b = Bundle::new(&[src], "99S0000001_1", o, Vec::new()).unwrap();
        std::fs::remove_file(root.join("bronnen/KL9999/brief.pdf")).unwrap();
        b.add_folder(0, &root).unwrap();
        let out = b.finish().unwrap();
        let note = String::from_utf8(read(&out, "LEESMIJ.txt")).unwrap();
        assert!(note.contains("Niet overgenomen"), "{note}");
        assert!(note.contains("brief.pdf"), "{note}");
        std::fs::remove_dir_all(&folder).unwrap();
    }
}
