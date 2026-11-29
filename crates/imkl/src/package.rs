//! The delivery package: a zip (or an unpacked folder), its GML file, its leveringsinformatie,
//! and the limits that keep a hostile zip from being unpacked.

use std::io::{Read, Seek, SeekFrom};

use zip::ZipArchive;

use crate::ReadError;

/// What a levering may unpack to before it is refused. The defaults are well above any real
/// levering.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Limits {
    /// More entries than any real levering (the 12-levering reference corpus peaks in the
    /// hundreds).
    pub max_entries: usize,
    /// The total of the declared unpacked sizes.
    pub max_unpacked_bytes: u64,
    /// The compression ratio above which a large entry is taken for a bomb. GML compresses to
    /// around 10–30:1, so 200:1 leaves ample room.
    pub max_ratio: u64,
    /// Entries smaller than this are exempt from the ratio: a tiny file of spaces may
    /// legitimately compress to almost nothing.
    pub ratio_min_bytes: u64,
    /// The GML of a levering is at most a few tens of megabytes; this bounds what is read of it.
    pub max_xml_bytes: u64,
}

impl Default for Limits {
    fn default() -> Self {
        Self {
            max_entries: 20_000,
            max_unpacked_bytes: 2000 * 1024 * 1024,
            max_ratio: 200,
            ratio_min_bytes: 1024 * 1024,
            max_xml_bytes: 512 * 1024 * 1024,
        }
    }
}

/// The delivery's files, as read from a zip or a folder.
pub(crate) struct Package {
    /// The GML file: its name in the package, and its text.
    pub gml: Option<(String, String)>,
    /// The leveringsinformatie: its name, and its text.
    pub li: Option<(String, String)>,
    /// The directory holding the delivery files (`99S0000001_1/`, with the slash, or empty).
    pub root_dir: String,
    /// Every entry, `/`-separated, without the viewer helpers.
    pub entries: Vec<String>,
    /// Statements about choices made (which of several GML files was read).
    pub notes: Vec<String>,
}

fn base(name: &str) -> String {
    name.rsplit('/').next().unwrap_or(name).to_ascii_lowercase()
}

fn is_helper(name: &str) -> bool {
    name.to_ascii_lowercase().contains(".kkv_")
}

/// Which entries are the GML delivery file and the leveringsinformatie.
///
/// The GML is `GI_*.xml`. Deliveries from the IMKL 1.2 to 2.0 transition carry the same levering
/// twice, `GI_…_1.xml` (IMKL 1.2) and `GI_…_1_V2.xml` (IMKL 2.0); the `_V2` file is read. IMKL 3.0
/// may rename the file: with no `GI_*.xml`, a lone XML file other than the leveringsinformatie is
/// the delivery.
fn choose(names: &[String], notes: &mut Vec<String>) -> (Option<String>, Option<String>) {
    let mut gi: Vec<&String> = names
        .iter()
        .filter(|n| {
            let b = base(n);
            b.starts_with("gi_") && b.ends_with(".xml")
        })
        .collect();
    let mut li: Vec<&String> = names
        .iter()
        .filter(|n| {
            let b = base(n);
            b.starts_with("li_") && b.ends_with(".xml")
        })
        .collect();
    if gi.is_empty() {
        let others: Vec<&String> = names
            .iter()
            .filter(|n| {
                let b = base(n);
                b.ends_with(".xml") && !b.ends_with(".aux.xml") && !b.starts_with("li_")
            })
            .collect();
        if others.len() == 1 {
            gi = others;
        }
    }
    gi.sort();
    li.sort();
    let chosen = gi
        .iter()
        .find(|n| base(n).ends_with("_v2.xml"))
        .or_else(|| gi.first())
        .map(|s| (*s).clone());
    if let Some(c) = &chosen {
        for other in gi.iter().filter(|n| **n != c) {
            notes.push(format!(
                "the levering holds more than one GML file; `{c}` was read, `{other}` was not"
            ));
        }
    }
    // The leveringsinformatie that sits beside the GML, else the first.
    let dir = |n: &str| n.rfind('/').map_or(String::new(), |i| n[..=i].to_string());
    let li_chosen = match &chosen {
        Some(c) => li
            .iter()
            .find(|n| dir(n) == dir(c))
            .or_else(|| li.first())
            .map(|s| (*s).clone()),
        None => li.first().map(|s| (*s).clone()),
    };
    (chosen, li_chosen)
}

fn decode(name: &str, mut bytes: Vec<u8>) -> Result<String, ReadError> {
    // A UTF-8 byte order mark is legal before the XML declaration.
    if bytes.starts_with(&[0xEF, 0xBB, 0xBF]) {
        bytes.drain(..3);
    }
    String::from_utf8(bytes).map_err(|_| ReadError::NotUtf8(name.to_string()))
}

fn root_of(gml: Option<&String>, li: Option<&String>) -> String {
    gml.or(li)
        .and_then(|n| n.rfind('/').map(|i| n[..=i].to_string()))
        .unwrap_or_default()
}

/// Opens a zip, checks it against the limits before reading a byte of content, and reads the
/// delivery files out of it.
pub(crate) fn open_zip<R: Read + Seek>(
    mut reader: R,
    limits: &Limits,
) -> Result<Package, ReadError> {
    // The archive's real length bounds what an entry can hold: the limits below are checked on
    // the sizes the headers declare, and a header may lie.
    let archive_len = reader
        .seek(SeekFrom::End(0))
        .and_then(|len| reader.seek(SeekFrom::Start(0)).map(|_| len))
        .map_err(|e| ReadError::Zip(e.to_string()))?;
    let mut archive = ZipArchive::new(reader).map_err(|e| ReadError::Zip(e.to_string()))?;
    // A name held twice leaves which file is the delivery to chance: the zip crate keeps the
    // last silently (the robustness test found the reader taking a second, empty GML).
    if archive.has_duplicate_names() {
        return Err(ReadError::Zip(
            "the zip holds one file name more than once".into(),
        ));
    }
    if archive.len() > limits.max_entries {
        return Err(ReadError::TooManyEntries {
            count: archive.len(),
            max: limits.max_entries,
        });
    }
    // The declared sizes are enough to decide on: the reader stops at an entry's declared size,
    // and an entry that unpacks to anything else is refused below, so an entry cannot unpack to
    // more. A declared compressed size is checked against the archive itself, so that the ratio
    // cannot be passed by claiming compressed data the zip does not hold (the robustness test
    // found a 30 kB zip passing every limit while it claimed 300 MB).
    let mut total: u64 = 0;
    // (index, name with `/` separators) of every file entry, in archive order.
    let mut files: Vec<(usize, String)> = Vec::with_capacity(archive.len());
    let mut helpers = 0usize;
    for i in 0..archive.len() {
        let entry = archive
            .by_index_raw(i)
            .map_err(|e| ReadError::Zip(e.to_string()))?;
        let size = entry.size();
        // A name the archive cannot decode is not a delivery file; its size still counts.
        let name = entry.name().map(|n| n.replace('\\', "/")).ok();
        if entry.compressed_size() > archive_len {
            return Err(ReadError::Zip(format!(
                "`{}` claims {} bytes of compressed data; the zip holds {archive_len}",
                name.unwrap_or_default(),
                entry.compressed_size()
            )));
        }
        total = total.saturating_add(size);
        if size > limits.ratio_min_bytes
            && size
                > limits
                    .max_ratio
                    .saturating_mul(entry.compressed_size().max(1))
        {
            return Err(ReadError::SuspiciousCompression(name.unwrap_or_default()));
        }
        match name {
            Some(n) if n.ends_with('/') => {}
            Some(n) if is_helper(&n) => helpers += 1,
            Some(n) => files.push((i, n)),
            None => {}
        }
    }
    if total > limits.max_unpacked_bytes {
        return Err(ReadError::TooLargeUnpacked {
            bytes: total,
            max: limits.max_unpacked_bytes,
        });
    }

    let names: Vec<String> = files.iter().map(|(_, n)| n.clone()).collect();
    // Names that differ only in `\` and `/` are one name once unpacked.
    let mut seen = std::collections::HashSet::with_capacity(names.len());
    if let Some(twice) = names.iter().find(|n| !seen.insert(n.as_str())) {
        return Err(ReadError::Zip(format!(
            "the zip holds `{twice}` more than once"
        )));
    }
    let mut notes = Vec::new();
    if helpers > 0 {
        notes.push(format!(
            "{helpers} Kadaster viewer helper files (.kkv_) are not read"
        ));
    }
    let (gml_name, li_name) = choose(&names, &mut notes);
    let mut read = |name: &str| -> Result<String, ReadError> {
        let index = files
            .iter()
            .find(|(_, n)| n == name)
            .map(|(i, _)| *i)
            .ok_or_else(|| ReadError::Zip(format!("cannot find `{name}` again")))?;
        let mut entry = archive
            .by_index(index)
            .map_err(|e| ReadError::Zip(e.to_string()))?;
        let declared = entry.size();
        if declared > limits.max_xml_bytes {
            return Err(ReadError::TooLarge(name.to_string()));
        }
        // Room for what the entry declares, up to what a real GML needs: a declared size is
        // only a claim until the bytes are there.
        let mut bytes =
            Vec::with_capacity(usize::try_from(declared.min(64 * 1024 * 1024)).unwrap_or(0));
        entry
            .by_ref()
            .take(limits.max_xml_bytes + 1)
            .read_to_end(&mut bytes)
            .map_err(|e| ReadError::Zip(e.to_string()))?;
        if bytes.len() as u64 > limits.max_xml_bytes {
            return Err(ReadError::TooLarge(name.to_string()));
        }
        if bytes.len() as u64 != declared {
            // The checksum matched, but the zip's own header says otherwise: damaged.
            return Err(ReadError::Zip(format!(
                "`{name}` unpacks to {} bytes, but the zip says {declared}",
                bytes.len()
            )));
        }
        decode(name, bytes)
    };
    let gml = match &gml_name {
        Some(n) => Some((n.clone(), read(n)?)),
        None => None,
    };
    let li = match &li_name {
        Some(n) => Some((n.clone(), read(n)?)),
        None => None,
    };
    Ok(Package {
        root_dir: root_of(gml_name.as_ref(), li_name.as_ref()),
        gml,
        li,
        entries: names,
        notes,
    })
}

/// Reads an unpacked levering: every file under the folder, the delivery files chosen as in a zip.
#[cfg(not(target_arch = "wasm32"))]
pub(crate) fn open_dir(path: &std::path::Path, limits: &Limits) -> Result<Package, ReadError> {
    fn walk(
        dir: &std::path::Path,
        prefix: &str,
        out: &mut Vec<String>,
        helpers: &mut usize,
        max: usize,
    ) -> Result<(), ReadError> {
        let mut items: Vec<_> = std::fs::read_dir(dir)
            .map_err(|e| ReadError::Io(format!("{}: {e}", dir.display())))?
            .filter_map(Result::ok)
            .collect();
        items.sort_by_key(std::fs::DirEntry::file_name);
        for item in items {
            let name = item.file_name().to_string_lossy().into_owned();
            let rel = format!("{prefix}{name}");
            let kind = item
                .file_type()
                .map_err(|e| ReadError::Io(format!("{rel}: {e}")))?;
            if kind.is_dir() {
                walk(&item.path(), &format!("{rel}/"), out, helpers, max)?;
            } else if is_helper(&rel) {
                *helpers += 1;
            } else {
                out.push(rel);
                if out.len() > max {
                    return Err(ReadError::TooManyEntries {
                        count: out.len(),
                        max,
                    });
                }
            }
        }
        Ok(())
    }
    let mut names = Vec::new();
    let mut helpers = 0usize;
    walk(path, "", &mut names, &mut helpers, limits.max_entries)?;
    let mut notes = Vec::new();
    if helpers > 0 {
        notes.push(format!(
            "{helpers} Kadaster viewer helper files (.kkv_) are not read"
        ));
    }
    let (gml_name, li_name) = choose(&names, &mut notes);
    let read = |name: &str| -> Result<String, ReadError> {
        let full = path.join(name);
        let len = std::fs::metadata(&full)
            .map_err(|e| ReadError::Io(format!("{name}: {e}")))?
            .len();
        if len > limits.max_xml_bytes {
            return Err(ReadError::TooLarge(name.to_string()));
        }
        let bytes = std::fs::read(&full).map_err(|e| ReadError::Io(format!("{name}: {e}")))?;
        decode(name, bytes)
    };
    let gml = match &gml_name {
        Some(n) => Some((n.clone(), read(n)?)),
        None => None,
    };
    let li = match &li_name {
        Some(n) => Some((n.clone(), read(n)?)),
        None => None,
    };
    Ok(Package {
        root_dir: root_of(gml_name.as_ref(), li_name.as_ref()),
        gml,
        li,
        entries: names,
        notes,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn names(v: &[&str]) -> Vec<String> {
        v.iter().map(|s| (*s).to_string()).collect()
    }

    #[test]
    fn the_v2_file_wins_and_the_other_is_noted() {
        let mut notes = Vec::new();
        let (g, l) = choose(
            &names(&[
                "x_1/GI_gebiedsinformatielevering_x_1.xml",
                "x_1/GI_gebiedsinformatielevering_x_1_V2.xml",
                "x_1/LI_x_1.xml",
                "x_1/bronnen/GB_x.png.aux.xml",
            ]),
            &mut notes,
        );
        assert_eq!(
            g.as_deref(),
            Some("x_1/GI_gebiedsinformatielevering_x_1_V2.xml")
        );
        assert_eq!(l.as_deref(), Some("x_1/LI_x_1.xml"));
        assert_eq!(notes.len(), 1);
    }

    #[test]
    fn a_lone_xml_is_the_delivery_and_li_alone_is_allowed() {
        let mut notes = Vec::new();
        let (g, _) = choose(&names(&["d/levering.xml", "d/a.pdf"]), &mut notes);
        assert_eq!(g.as_deref(), Some("d/levering.xml"));
        let (g, l) = choose(&names(&["LI_14G1_1.xml", "a.png.aux.xml"]), &mut notes);
        assert_eq!(g, None);
        assert_eq!(l.as_deref(), Some("LI_14G1_1.xml"));
    }
}
