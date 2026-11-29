//! Where the leveringen's documents go in a download: the documents download, and the folder
//! `documenten` beside the GeoPackage of the QGIS and ArcGIS downloads "met documenten"
//! ([`crate::bundle`]).
//!
//! What a document belongs to is decided once, by `openklic_layers` (its `documents.rs`); this
//! module only names the place of its file. Two layouts:
//!
//! - **Organised** (the default): as the page's documents viewer groups them
//!   (`web/js/documents.js`). A folder per netbeheerder, in it `Eisen voorzorgsmaatregelen`,
//!   `Brieven en bijlagen` and a folder per net with its drawings (`Net Laagspanning - Noord`);
//!   the levering's own files (its overview `LI_*.pdf`, Kadaster's start page, the background
//!   map) in `Bij de levering`. Kadaster's prefix `nl.imkl-<code>_<klicnummer>.` is left off a
//!   file's name there: the folder says whose it is, and the names stay short enough to unpack.
//! - **As in the levering**: every file at its own path (`bronnen/KL1040/…`).
//!
//! Over more than one levering, each has a folder of its own first (`99S0000001_1/`).
//!
//! Every name is one Windows can make: no `<>:"/\|?*` or control characters, no trailing dot
//! or space, no reserved name (`CON`, `LPT1`); in the organised layout a folder's name is cut at
//! 40 characters and a file's at 80, so that a path stays under Windows' 260 once unpacked in a
//! Downloads folder. Names that would coincide (also by case alone, which Windows does not tell
//! apart) get ` (2)`, ` (3)`: no file overwrites another. A file two documents share in one
//! folder is there once. A file the levering names but does not hold has no place: it is never
//! made up, and the download's `LEESMIJ.txt` lists it. Kadaster's `.kkv_` viewer helpers are
//! never placed (the reading crate does not list them either).

use std::collections::HashMap;

use openklic_layers::DocumentKind;

use crate::Source;

/// The folder beside a GeoPackage that holds its documents.
pub const FOLDER: &str = "documenten";
/// The note in the documents' folder: the layout, and what the levering lacks.
pub const README: &str = "LEESMIJ.txt";

// The viewer's group names (web/js/strings.js: docsLeveringGroup, docsEv, docsLetters, docsNet,
// docsNoNet), so that a folder is called what the page calls its group.
const LEVERING_GROUP: &str = "Bij de levering";
const EV_GROUP: &str = "Eisen voorzorgsmaatregelen";
const LETTERS_GROUP: &str = "Brieven en bijlagen";
const NET_GROUP: &str = "Net";
const NO_NET_GROUP: &str = "Tekeningen zonder net";
const NO_THEMA: &str = "zonder thema";

/// The longest folder and file name in the organised layout, in characters.
const MAX_FOLDER: usize = 40;
const MAX_FILE: usize = 80;

/// Where each document of each levering goes, relative to the documents' folder: per source,
/// per document of its `map.documents`, its path; None when the levering does not hold the file.
#[must_use]
pub fn layout(sources: &[Source<'_>], organised: bool) -> Vec<Vec<Option<String>>> {
    let folders = crate::separate::names(sources);
    let mut names = Names::default();
    // The note's name is taken at the top, so that no document is called that.
    names.unique("", README, "readme");
    sources
        .iter()
        .zip(&folders)
        .enumerate()
        .map(|(k, (src, folder))| {
            let root = if sources.len() > 1 {
                names.unique("", &safe(folder, usize::MAX), &format!("levering:{k}"))
            } else {
                String::new()
            };
            src.map
                .documents
                .iter()
                .map(|d| {
                    let entry = d.entry.as_deref()?;
                    if entry.to_ascii_lowercase().contains(".kkv_") {
                        return None;
                    }
                    let owner = format!("file:{k}:{entry}");
                    if !organised {
                        let relative = entry
                            .strip_prefix(src.levering.package_root.as_str())
                            .unwrap_or(entry);
                        let mut parts: Vec<&str> =
                            relative.split('/').filter(|p| !p.is_empty()).collect();
                        let file = parts.pop()?;
                        let mut at = root.clone();
                        // A folder by its path in the levering, whatever its case: Windows
                        // makes one folder of `bronnen` and `Bronnen`.
                        let mut raw = String::new();
                        for p in parts {
                            raw = format!("{raw}/{}", p.to_lowercase());
                            at = names.unique(&at, &safe(p, usize::MAX), &format!("dir:{k}:{raw}"));
                        }
                        return Some(names.unique(&at, &safe_file(file, usize::MAX), &owner));
                    }
                    let mut at = root.clone();
                    let nb = d.netbeheerder.map(|n| &src.map.netbeheerders[n]);
                    match nb {
                        None => {
                            at = names.unique(&at, LEVERING_GROUP, &format!("group:{k}"));
                        }
                        Some(nb) => {
                            let n = d.netbeheerder.unwrap_or_default();
                            let wanted = nb
                                .naam
                                .as_deref()
                                .or(nb.code.as_deref())
                                .unwrap_or("Netbeheerder");
                            at = names.unique(
                                &at,
                                &safe(wanted, MAX_FOLDER),
                                &format!("nb:{k}:{n}"),
                            );
                            let (sub, key) = match (d.kind, d.net) {
                                (Some(DocumentKind::EisVoorzorgsmaatregel), _) => {
                                    (EV_GROUP.to_string(), "ev".to_string())
                                }
                                (Some(DocumentKind::ExtraDetailinfo), Some(net)) => (
                                    net_folder(src, net, d.thema.as_deref()),
                                    format!("net:{net}"),
                                ),
                                (Some(DocumentKind::ExtraDetailinfo), None) => {
                                    (NO_NET_GROUP.to_string(), "nonet".to_string())
                                }
                                _ => (LETTERS_GROUP.to_string(), "letters".to_string()),
                            };
                            at = names.unique(
                                &at,
                                &safe(&sub, MAX_FOLDER),
                                &format!("{key}:{k}:{n}"),
                            );
                        }
                    }
                    let file = entry.rsplit('/').next().unwrap_or(entry);
                    Some(names.unique(&at, &safe_file(short_name(file), MAX_FILE), &owner))
                })
                .collect()
        })
        .collect()
}

/// A net's folder, as the viewer titles its group: `Net Laagspanning - Noord` (its thema, and
/// its own name when it gives one).
fn net_folder(src: &Source<'_>, net: usize, thema: Option<&str>) -> String {
    let f = &src.levering.features[net];
    let text = |name: &str| {
        f.get(name)
            .and_then(openklic_imkl::Property::text)
            .map(str::trim)
            .filter(|t| !t.is_empty())
    };
    let own = f
        .get("thema")
        .and_then(openklic_imkl::Property::href)
        .map(openklic_layers::code);
    let thema = own.or(thema).map_or(NO_THEMA, |t| {
        crate::style::THEMA_NAME
            .iter()
            .find(|(c, _)| *c == t)
            .map_or(t, |(_, n)| n)
    });
    match text("label").or_else(|| text("omschrijving")) {
        Some(name) => format!("{NET_GROUP} {thema} - {name}"),
        None => format!("{NET_GROUP} {thema}"),
    }
}

/// A file's name without Kadaster's `nl.imkl-<code>_<klicnummer>.` before it, when a name of its
/// own follows (`nl.imkl-KL1010_99S0000001.BriefAlgemeen.pdf` is `BriefAlgemeen.pdf`).
fn short_name(file: &str) -> &str {
    let Some(rest) = file
        .get(..8)
        .filter(|p| p.eq_ignore_ascii_case("nl.imkl-"))
        .map(|_| &file[8..])
    else {
        return file;
    };
    let Some((id, own)) = rest.split_once('.') else {
        return file;
    };
    let plain = !id.is_empty()
        && id
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-');
    // What is left must still be a name with an extension, not the extension alone.
    let named = own.rfind('.').is_some_and(|dot| dot > 0);
    if plain && named { own } else { file }
}

/// The names given out, so that none is given twice.
#[derive(Debug, Default)]
struct Names {
    /// Every path taken, in lower case (Windows does not tell case apart), with what took it.
    taken: HashMap<String, String>,
}

impl Names {
    /// The path for `owner` of the name `wanted` in the folder `parent` (`""` is the top): the
    /// name itself, or with ` (2)`, ` (3)` before its extension when another owner has it. The
    /// same owner asking again gets the same path.
    fn unique(&mut self, parent: &str, wanted: &str, owner: &str) -> String {
        let (stem, ext) = split_ext(wanted);
        for n in 1usize.. {
            let name = if n == 1 {
                wanted.to_string()
            } else {
                format!("{stem} ({n}){ext}")
            };
            let path = if parent.is_empty() {
                name
            } else {
                format!("{parent}/{name}")
            };
            match self.taken.get(&path.to_lowercase()) {
                Some(o) if o == owner => return path,
                Some(_) => {}
                None => {
                    self.taken.insert(path.to_lowercase(), owner.to_string());
                    return path;
                }
            }
        }
        unreachable!("1.. does not end")
    }
}

/// `brief.pdf` as `("brief", ".pdf")`; a name without an extension of at most 10 characters
/// as itself and `""`.
fn split_ext(name: &str) -> (&str, &str) {
    match name.rfind('.') {
        Some(dot) if dot > 0 && name.len() - dot <= 11 && name.len() - dot > 1 => {
            (&name[..dot], &name[dot..])
        }
        _ => (name, ""),
    }
}

/// Windows' reserved device names, which no file or folder may have, with or without an
/// extension.
const RESERVED: [&str; 22] = [
    "CON", "PRN", "AUX", "NUL", "COM1", "COM2", "COM3", "COM4", "COM5", "COM6", "COM7", "COM8",
    "COM9", "LPT1", "LPT2", "LPT3", "LPT4", "LPT5", "LPT6", "LPT7", "LPT8", "LPT9",
];

/// A name Windows can make, of at most `max` characters: forbidden characters as `_`, no
/// trailing dot or space, not a reserved name, never empty.
fn safe(name: &str, max: usize) -> String {
    let clean: String = name
        .chars()
        .map(|c| {
            if c.is_control() || matches!(c, '<' | '>' | ':' | '"' | '/' | '\\' | '|' | '?' | '*') {
                '_'
            } else {
                c
            }
        })
        .collect();
    let cut: String = clean.trim().chars().take(max).collect();
    let mut out = cut.trim_end_matches(['.', ' ']).to_string();
    if out.is_empty() {
        out.push('_');
    }
    let device = out
        .split('.')
        .next()
        .unwrap_or("")
        .trim_end()
        .to_ascii_uppercase();
    if RESERVED.contains(&device.as_str()) {
        out.insert(0, '_');
    }
    out
}

/// [`safe`] for a file: the name cut before its extension, so that `.pdf` stays.
fn safe_file(name: &str, max: usize) -> String {
    let whole = safe(name, usize::MAX);
    if whole.chars().count() <= max {
        return whole;
    }
    let (stem, ext) = split_ext(&whole);
    let keep = max.saturating_sub(ext.chars().count()).max(1);
    let stem = safe(stem, keep);
    format!("{stem}{ext}")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_windows_can_make() {
        assert_eq!(safe("Liander N.V.", 40), "Liander N.V");
        assert_eq!(safe("a<b>c:d\"e/f\\g|h?i*j", 40), "a_b_c_d_e_f_g_h_i_j");
        assert_eq!(safe("  x . ", 40), "x");
        assert_eq!(safe("...", 40), "_");
        assert_eq!(safe("", 40), "_");
        assert_eq!(safe("con", 40), "_con");
        assert_eq!(safe("LPT1.pdf", 40), "_LPT1.pdf");
        assert_eq!(safe("console", 40), "console");
        assert_eq!(safe("tab\there", 40), "tab_here");
        assert_eq!(safe("abcdef", 3), "abc");
        // Cut at the limit, the extension kept.
        let long = format!("{}.pdf", "x".repeat(200));
        let cut = safe_file(&long, 80);
        assert_eq!(cut.chars().count(), 80);
        assert!(cut.ends_with(".pdf"), "{cut}");
        assert_eq!(safe_file("brief.pdf", 80), "brief.pdf");
    }

    #[test]
    fn kadasters_prefix_comes_off_when_a_name_follows() {
        assert_eq!(
            short_name("nl.imkl-KL1010_99S0000001.BriefAlgemeen.pdf"),
            "BriefAlgemeen.pdf"
        );
        assert_eq!(
            short_name("nl.imkl-KL1177.BL_colt_99S0000001_brief.pdf"),
            "BL_colt_99S0000001_brief.pdf"
        );
        // Nothing but an extension would be left, or it is not the prefix.
        assert_eq!(short_name("nl.imkl-KL1010.pdf"), "nl.imkl-KL1010.pdf");
        assert_eq!(short_name("nl.imkl-.x.pdf"), "nl.imkl-.x.pdf");
        assert_eq!(short_name("LI_99S0000001_1.pdf"), "LI_99S0000001_1.pdf");
        assert_eq!(short_name("nl.imkl-KL 10.x.pdf"), "nl.imkl-KL 10.x.pdf");
    }

    #[test]
    fn no_name_is_given_twice() {
        let mut n = Names::default();
        assert_eq!(n.unique("a", "brief.pdf", "1"), "a/brief.pdf");
        // Another file of the same name, also by case alone: a number.
        assert_eq!(n.unique("a", "Brief.pdf", "2"), "a/Brief (2).pdf");
        assert_eq!(n.unique("a", "brief.pdf", "3"), "a/brief (3).pdf");
        // The same file again: the same place.
        assert_eq!(n.unique("a", "brief.pdf", "1"), "a/brief.pdf");
        // Another folder is another name space.
        assert_eq!(n.unique("b", "brief.pdf", "2"), "b/brief.pdf");
        assert_eq!(n.unique("", "Net", "x"), "Net");
        assert_eq!(n.unique("", "net", "y"), "net (2)");
        assert_eq!(split_ext("archive.tar.gz"), ("archive.tar", ".gz"));
        assert_eq!(split_ext(".hidden"), (".hidden", ""));
        assert_eq!(split_ext("noext"), ("noext", ""));
    }
}
