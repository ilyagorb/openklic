//! The documents a levering delivers, and what each one belongs to.
//!
//! IMKL describes a delivered file by a record that holds its `bestandLocatie`, a path in the
//! levering, and says what it belongs to only through references. Three kinds of record do:
//!
//! - a `Bijlage`, a netbeheerder's letter or general attachment, named by its
//!   `Belanghebbende` (`bijlage`): it belongs to the netbeheerder, to no net or object;
//! - an `EisVoorzorgsmaatregelBijlage`, the precautions a netbeheerder asks for one thema, also
//!   named by its `Belanghebbende`. An `AanduidingEisVoorzorgsmaatregel` (the area where they
//!   apply) gives the same code in its `eisVoorzorgsmaatregel`; that code is the one link from
//!   an area to its document (121 of the corpus's 136 areas give one, each matching exactly one
//!   document of their netbeheerder and thema);
//! - an `ExtraDetailinfo`, a drawing (`profielschets`, `aansluiting`, `overig`) on a net
//!   (`inNetwork`), and on an object only when the object names it (`heeftExtraInformatie`,
//!   2 objects in the corpus).
//!
//! Nothing here infers a link from where a file lies, its name or its place on the map: a
//! letter of a netbeheerder is not presented as a drawing of the cable that was clicked. Every
//! other file of the levering
//! (its overview `LI_*.pdf`, Kadaster's start page, the background map) is a document of the
//! levering itself; one in a netbeheerder's folder (`bronnen/<code>/`) that no record names is
//! that netbeheerder's, since Kadaster files each netbeheerder's delivery there.

use std::collections::{HashMap, HashSet};

use openklic_imkl::{Feature, Levering, Property};

use crate::{Netbeheerder, code};

/// What kind of record describes a document.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum DocumentKind {
    /// A netbeheerder's letter or attachment (`Bijlage`).
    Bijlage,
    /// The precautions a netbeheerder asks for (`EisVoorzorgsmaatregelBijlage`).
    EisVoorzorgsmaatregel,
    /// A drawing on a net or an object (`ExtraDetailinfo`).
    ExtraDetailinfo,
    /// A file of the levering no record describes: its overview, its start page, its map.
    Levering,
}

impl DocumentKind {
    /// A stable code, for faces that pass it on.
    #[must_use]
    pub fn code(self) -> &'static str {
        match self {
            Self::Bijlage => "bijlage",
            Self::EisVoorzorgsmaatregel => "eisVoorzorgsmaatregel",
            Self::ExtraDetailinfo => "extraDetailinfo",
            Self::Levering => "levering",
        }
    }
}

/// One delivered document.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Document {
    /// The record that describes it, an index in [`Levering::features`]; None for a file of the
    /// levering no record describes.
    pub record: Option<usize>,
    pub kind: Option<DocumentKind>,
    /// The kind within its kind, a codelist value: `algemeen` (`bijlageType`), `profielschets`
    /// (`extraInfoType`).
    pub subtype: Option<String>,
    /// Where the levering puts it: `bestandLocatie` as written, relative to the levering's
    /// folder (`bronnen/KL1040/brief.pdf`).
    pub location: String,
    /// The file in the levering's [`Levering::entries`], when the levering holds it. None when a
    /// record names a file the levering does not hold: that is said, not passed over.
    pub entry: Option<String>,
    /// `bestandMediaType`'s code (`PDF`, `PNG`), when a record gives it.
    pub media_type: Option<String>,
    /// The netbeheerder it is delivered for, an index in [`crate::Map::netbeheerders`].
    pub netbeheerder: Option<usize>,
    /// The net it is delivered with (`inNetwork`), an index in [`Levering::features`].
    pub net: Option<usize>,
    /// The thema it is for: a precaution document's own, or its net's.
    pub thema: Option<String>,
    /// A precaution document's code (`eisVoorzorgsmaatregel`, `O_HS_W1_6`).
    pub eis_voorzorgsmaatregel: Option<String>,
    /// What the record says of it: `toelichting`, `omschrijving` or `label`.
    pub description: Option<String>,
    /// The objects that name it themselves, indices in [`Levering::features`]: through
    /// `heeftExtraInformatie`, an EV area through its code, and a drawing's own record.
    pub objects: Vec<usize>,
}

impl Document {
    /// The file's name, the last part of its location.
    #[must_use]
    pub fn file_name(&self) -> &str {
        self.location.rsplit('/').next().unwrap_or(&self.location)
    }
}

fn text<'f>(f: &'f Feature, name: &str) -> Option<&'f str> {
    f.get(name)
        .and_then(Property::text)
        .map(str::trim)
        .filter(|t| !t.is_empty())
}

fn href_code(f: &Feature, name: &str) -> Option<String> {
    f.get(name)
        .and_then(Property::href)
        .map(|h| code(h).to_string())
}

/// The netbeheerder's code in a path such as `bronnen/KL1040/x.pdf`.
fn folder_code(location: &str) -> Option<&str> {
    let mut parts = location.split('/');
    (parts.next()?.eq_ignore_ascii_case("bronnen"))
        .then(|| parts.next())
        .flatten()
        .filter(|_| parts.next().is_some())
}

/// The documents of a levering. `owner_of` gives the netbeheerder of a net, by feature index.
pub(crate) fn documents(
    lev: &Levering,
    by_id: &HashMap<&str, usize>,
    netbeheerders: &[Netbeheerder],
    owner_of: &HashMap<usize, usize>,
) -> Vec<Document> {
    // The levering's files, by their name relative to its folder, as IMKL's paths are; a
    // path that differs only in case is taken for the same file (a zip made on Windows).
    let root = &lev.package_root;
    let relative = |e: &str| e.strip_prefix(root.as_str()).unwrap_or(e).to_string();
    let exact: HashMap<String, &str> = lev
        .entries
        .iter()
        .map(|e| (relative(e), e.as_str()))
        .collect();
    let folded: HashMap<String, &str> = lev
        .entries
        .iter()
        .map(|e| (relative(e).to_lowercase(), e.as_str()))
        .collect();
    let entry_of = |location: &str| {
        let l = location.replace('\\', "/");
        let l = l.trim_start_matches("./");
        exact
            .get(l)
            .or_else(|| folded.get(&l.to_lowercase()))
            .map(|e| (*e).to_string())
    };
    let nb_of_bh: HashMap<usize, usize> = netbeheerders
        .iter()
        .enumerate()
        .map(|(n, nb)| (nb.belanghebbende, n))
        .collect();
    let nb_of_code = |c: &str| {
        netbeheerders.iter().position(|nb| {
            nb.code
                .as_deref()
                .is_some_and(|x| x.eq_ignore_ascii_case(c))
        })
    };
    // Who names each attachment.
    let mut named_by_bh: HashMap<usize, usize> = HashMap::new();
    for nb in netbeheerders {
        let bh = &lev.features[nb.belanghebbende];
        for p in bh.all("bijlage") {
            if let Some(i) = p.href().and_then(|h| by_id.get(h)) {
                named_by_bh.entry(*i).or_insert(nb.belanghebbende);
            }
        }
    }

    let mut docs: Vec<Document> = Vec::new();
    let mut doc_of_record: HashMap<usize, usize> = HashMap::new();
    for (i, f) in lev.features.iter().enumerate() {
        let kind = match f.class.as_str() {
            "Bijlage" => DocumentKind::Bijlage,
            "EisVoorzorgsmaatregelBijlage" => DocumentKind::EisVoorzorgsmaatregel,
            "ExtraDetailinfo" => DocumentKind::ExtraDetailinfo,
            _ => continue,
        };
        let Some(location) = text(f, "bestandLocatie") else {
            continue;
        };
        let net = f
            .get("inNetwork")
            .and_then(Property::href)
            .and_then(|h| by_id.get(h))
            .copied();
        let entry = entry_of(location);
        let netbeheerder = named_by_bh
            .get(&i)
            .and_then(|bh| nb_of_bh.get(bh))
            .or_else(|| net.and_then(|n| owner_of.get(&n)))
            .copied()
            .or_else(|| folder_code(location).and_then(nb_of_code));
        let thema = href_code(f, "thema")
            .or_else(|| net.and_then(|n| href_code(&lev.features[n], "thema")));
        doc_of_record.insert(i, docs.len());
        docs.push(Document {
            record: Some(i),
            kind: Some(kind),
            subtype: href_code(f, "bijlageType")
                .filter(|_| kind == DocumentKind::Bijlage)
                .or_else(|| href_code(f, "extraInfoType")),
            location: location.replace('\\', "/"),
            entry,
            media_type: href_code(f, "bestandMediaType"),
            netbeheerder,
            net,
            thema,
            eis_voorzorgsmaatregel: text(f, "eisVoorzorgsmaatregel").map(str::to_string),
            description: text(f, "toelichting")
                .or_else(|| text(f, "omschrijving"))
                .or_else(|| text(f, "label"))
                .map(str::to_string),
            // A drawing is an object of the map too: clicking it shows its own file.
            objects: if kind == DocumentKind::ExtraDetailinfo {
                vec![i]
            } else {
                Vec::new()
            },
        });
    }

    // The objects that name a document: `heeftExtraInformatie`, and an EV area by its code.
    for (i, f) in lev.features.iter().enumerate() {
        for p in f.all("heeftExtraInformatie") {
            if let Some(d) = p
                .href()
                .and_then(|h| by_id.get(h))
                .and_then(|r| doc_of_record.get(r))
                && !docs[*d].objects.contains(&i)
            {
                docs[*d].objects.push(i);
            }
        }
        if f.class != "AanduidingEisVoorzorgsmaatregel" {
            continue;
        }
        let Some(code) = text(f, "eisVoorzorgsmaatregel") else {
            continue;
        };
        let net = f
            .get("inNetwork")
            .and_then(Property::href)
            .and_then(|h| by_id.get(h))
            .copied();
        let owner = net.and_then(|n| owner_of.get(&n)).copied();
        let thema = net.and_then(|n| href_code(&lev.features[n], "thema"));
        for d in &mut docs {
            let same = d.kind == Some(DocumentKind::EisVoorzorgsmaatregel)
                && d.eis_voorzorgsmaatregel.as_deref() == Some(code)
                && (owner.is_none() || d.netbeheerder == owner)
                && (thema.is_none() || d.thema.is_none() || d.thema == thema);
            if same && !d.objects.contains(&i) {
                d.objects.push(i);
            }
        }
    }

    // Every other file of the levering. The delivery's own XML is the levering, not a document.
    let named: HashSet<&str> = docs.iter().filter_map(|d| d.entry.as_deref()).collect();
    let mut rest: Vec<Document> = lev
        .entries
        .iter()
        .filter(|e| !named.contains(e.as_str()))
        .filter(|e| {
            let lower = e.to_ascii_lowercase();
            !lower.ends_with(".xml")
        })
        .map(|e| {
            let location = relative(e);
            Document {
                kind: Some(DocumentKind::Levering),
                netbeheerder: folder_code(&location).and_then(nb_of_code),
                entry: Some(e.clone()),
                location,
                ..Document::default()
            }
        })
        .collect();
    docs.append(&mut rest);
    docs
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_folder_names_its_netbeheerder() {
        assert_eq!(folder_code("bronnen/KL1040/x.pdf"), Some("KL1040"));
        assert_eq!(folder_code("bronnen/GB_x.png"), None);
        assert_eq!(folder_code("LI_x.pdf"), None);
    }
}
