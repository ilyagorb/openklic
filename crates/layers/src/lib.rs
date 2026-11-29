//! From a levering's records to what a map draws.
//!
//! The reading crate hands out records as IMKL has them and joins nothing. A map needs the joins:
//! a cable's line is on the `UtilityLink`s it names; its thema is its `Utiliteitsnet`'s; its owner
//! is the `Belanghebbende` that holds that net, through its `Beheerder`. This crate makes those
//! joins once, for every face (the page, the command, the library), and says where one finds
//! nothing instead of guessing.
//!
//! What a feature is drawn as follows PMKL 3.0, Geonovum's presentation model for KLIC
//! ("Handreiking Visualisatie"): its [`Kind`] decides the drawing rule, its thema the colour,
//! its [`Status`] the dashes. The rules themselves live with whoever draws.
//!
//! ```no_run
//! let bytes = std::fs::read("Levering_99S0000001_1.zip").unwrap();
//! let lev = openklic_imkl::read_zip(&bytes, &openklic_imkl::Limits::default()).unwrap();
//! let map = openklic_layers::map(&lev);
//! for f in &map.features {
//!     println!("{} {:?} {:?}", lev.features[f.feature].class, f.thema, f.kind);
//! }
//! ```

#![forbid(unsafe_code)]

mod documents;

use std::collections::HashMap;

pub use documents::{Document, DocumentKind};

use openklic_imkl::{Feature, Levering, Property, Shape, Value};

/// How a feature is drawn: PMKL's kinds of object.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Kind {
    /// A cable or pipe: its line is on its UtilityLinks (PMKL chapter 3).
    Kabel,
    /// A protective pipe, drawn as a thema line with a white line inside (4.5).
    Mantelbuis,
    /// A cable bed or duct (`Kabelbed`, `Duct`), drawn as a line or area in the thema colour.
    Koker,
    /// A container: Kast, Mangat, TechnischGebouw, Toren, Mast (chapter 5).
    Container,
    /// A pipe or cable element, IMKL's `Appurtenance` (chapter 7).
    Leidingelement,
    /// Always black, with its label (chapter 9).
    Annotatie,
    /// A dimension, always black, with its label (chapter 9).
    Maatvoering,
    /// A reference to a detail drawing (6.6–6.8).
    ExtraDetailinfo,
    /// A depth marker: DiepteTovMaaiveld, DiepteNAP (9.2, 9.3).
    Diepte,
    /// The netbeheerder's own topography, grey (6.2–6.4).
    EigenTopografie,
    /// The area of a container or a mantelbuis (3.17, 5.7).
    ExtraGeometrie,
    /// An area that asks for precautions, in squares of the thema colour (6.5).
    EisVoorzorgsmaatregel,
    /// The request's polygons: oriëntatie, graaf, informatie (2.2, 8.2–8.4).
    Aanvraag,
    /// Anything else with a geometry, including a UtilityLink no cable names.
    Overig,
}

impl Kind {
    /// A stable code for the kind, for faces that pass it on.
    #[must_use]
    pub fn code(self) -> &'static str {
        match self {
            Self::Kabel => "kabel",
            Self::Mantelbuis => "mantelbuis",
            Self::Koker => "koker",
            Self::Container => "container",
            Self::Leidingelement => "leidingelement",
            Self::Annotatie => "annotatie",
            Self::Maatvoering => "maatvoering",
            Self::ExtraDetailinfo => "extradetailinfo",
            Self::Diepte => "diepte",
            Self::EigenTopografie => "eigentopografie",
            Self::ExtraGeometrie => "extrageometrie",
            Self::EisVoorzorgsmaatregel => "eisvoorzorgsmaatregel",
            Self::Aanvraag => "aanvraag",
            Self::Overig => "overig",
        }
    }

    fn of(class: &str, has_links: bool) -> Self {
        match class {
            "Mantelbuis" => Self::Mantelbuis,
            "Kabelbed" | "Duct" => Self::Koker,
            "Kast" | "Mangat" | "TechnischGebouw" | "Toren" | "Mast" => Self::Container,
            "Appurtenance" => Self::Leidingelement,
            "Annotatie" => Self::Annotatie,
            "Maatvoering" => Self::Maatvoering,
            "ExtraDetailinfo" => Self::ExtraDetailinfo,
            "DiepteTovMaaiveld" | "DiepteNAP" => Self::Diepte,
            "EigenTopografie" => Self::EigenTopografie,
            "ExtraGeometrie" => Self::ExtraGeometrie,
            "AanduidingEisVoorzorgsmaatregel" => Self::EisVoorzorgsmaatregel,
            "Orientatiepolygoon" | "Graafpolygoon" | "Informatiepolygoon" => Self::Aanvraag,
            _ if has_links => Self::Kabel,
            _ => Self::Overig,
        }
    }
}

/// PMKL's three states (2.3.2, 5.2): in use, projected, out of use. A status the levering does
/// not give, or one outside these, is drawn as in use, as PMKL does.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Status {
    InGebruik,
    Geprojecteerd,
    BuitenGebruik,
}

impl Status {
    fn of(code: Option<&str>) -> Self {
        match code {
            Some("projected" | "underConstruction" | "plan") => Self::Geprojecteerd,
            Some("disused" | "decommissioned") => Self::BuitenGebruik,
            _ => Self::InGebruik,
        }
    }

    /// PMKL's letter for it: `g`, `p` or `b`.
    #[must_use]
    pub fn code(self) -> &'static str {
        match self {
            Self::InGebruik => "g",
            Self::Geprojecteerd => "p",
            Self::BuitenGebruik => "b",
        }
    }
}

/// The text a map writes at a feature: an annotation's or dimension's `label`, or a depth's
/// `dieptePeil`.
#[derive(Debug, Clone, PartialEq)]
pub struct Label {
    pub text: String,
    /// `rotatiehoek` in degrees, clockwise as PMKL turns labels; 0 when not given.
    pub rotation: f64,
    /// `aangrijpingHorizontaal`: `0`, `0.5` or `1` across, as written.
    pub horizontal: Option<String>,
    /// `aangrijpingVerticaal`: `0`, `0.5` or `1` up, as written.
    pub vertical: Option<String>,
}

/// One feature as a map draws it.
#[derive(Debug, Clone, PartialEq)]
pub struct MapFeature {
    /// Its index in [`Levering::features`].
    pub feature: usize,
    pub kind: Kind,
    /// The thema of its Utiliteitsnet (`laagspanning`, `rioolVrijverval`): the codelist value.
    pub thema: Option<String>,
    /// The index of its Utiliteitsnet in [`Levering::features`].
    pub net: Option<usize>,
    /// The index of its netbeheerder in [`Map::netbeheerders`].
    pub netbeheerder: Option<usize>,
    pub status: Status,
    /// The status code as the levering gives it (`functional`, `disused`), or None: the
    /// feature's own `currentStatus` or `status`, or for an ExtraGeometrie that of the object
    /// that names it, as [`MapFeature::status`]. Every face shows and styles by this one, so
    /// that the page and the exports agree, also for an ExtraGeometrie, which has no status of
    /// its own.
    pub status_code: Option<String>,
    /// What is drawn: its own geometries, or for a cable the lines of its UtilityLinks.
    pub shapes: Vec<Shape>,
    pub label: Option<Label>,
    /// The kind within its kind, a codelist value: `annotatielijn`, `maatvoeringspijlpunt`,
    /// `mof`, `profielschets`, `waterloop`. For an ExtraGeometrie, the class of the object
    /// that names it (`Mantelbuis`, `TechnischGebouw`, `Leidingelement`), whose status it takes.
    pub subtype: Option<String>,
    /// `rotatiehoekSymbool` of a container, element or depth, in degrees.
    pub symbol_rotation: Option<f64>,
}

/// A belang of a netbeheerder: its themas and whom to call.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Contact {
    pub themas: Vec<String>,
    pub omschrijving: Option<String>,
    /// The contact for net information: name, phone, e-mail.
    pub naam: Option<String>,
    pub telefoon: Option<String>,
    pub email: Option<String>,
    /// The number to call about damage.
    pub storing: Option<String>,
}

/// A netbeheerder with a belang in the area: a Belanghebbende and its Beheerder.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Netbeheerder {
    /// The index of its Belanghebbende in [`Levering::features`].
    pub belanghebbende: usize,
    /// `bronhoudercode`: `KL1040`, `WS0616`.
    pub code: Option<String>,
    pub naam: Option<String>,
    pub website: Option<String>,
    /// `betrokkenBijAanvraag`: false is "niet betrokken".
    pub betrokken: bool,
    /// `beheerdersinformatieGeleverd`.
    pub geleverd: bool,
    /// The themas of the nets it delivered.
    pub themas: Vec<String>,
    /// Its belangen in the area, with their contacts.
    pub contacts: Vec<Contact>,
    /// `indicatieEisVoorzorgsmaatregel`.
    pub eis_voorzorgsmaatregel: bool,
}

/// The melding the levering answers.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Melding {
    pub klicnummer: Option<String>,
    pub ordernummer: Option<String>,
    pub positienummer: Option<String>,
    pub referentie: Option<String>,
    /// `graafmelding`, `calamiteitenmelding`, `orientatieverzoek`.
    pub aanvraag_soort: Option<String>,
    pub soort_werkzaamheden: Vec<String>,
    pub omschrijving_werkzaamheden: Option<String>,
    pub aanvraag_datum: Option<String>,
    pub datum_levering: Option<String>,
    pub leveringsvolgnummer: Option<String>,
    pub compleet: Option<bool>,
    /// The address of the work: street, number and letter, postcode, place.
    pub adres: Option<String>,
    /// The organisation that asked.
    pub aanvrager: Option<String>,
}

/// Everything a map of the levering needs.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Map {
    pub features: Vec<MapFeature>,
    pub netbeheerders: Vec<Netbeheerder>,
    pub melding: Melding,
    /// Features that name UtilityLinks (`link`) none of which has a line: nothing to draw.
    pub without_line: Vec<usize>,
    /// Features drawn along fewer UtilityLinks than they name: a link that is not in the
    /// levering, or one without a line. What is drawn of them is shorter than the cable is, so
    /// a face must say so.
    pub partial_line: Vec<usize>,
    /// Every document the levering delivers, with what it belongs to ([`Document`]): first
    /// those a record describes, in document order, then the levering's other files.
    pub documents: Vec<Document>,
}

/// The last segment of a codelist URL: `…/Thema/laagspanning` is `laagspanning`.
#[must_use]
pub fn code(href: &str) -> &str {
    href.rsplit('/').next().unwrap_or(href)
}

fn text<'f>(f: &'f Feature, path: &[&str]) -> Option<&'f str> {
    f.path(path).and_then(Property::text)
}

fn href<'f>(f: &'f Feature, name: &str) -> Option<&'f str> {
    f.get(name).and_then(Property::href)
}

fn hrefs<'f>(f: &'f Feature, name: &'f str) -> impl Iterator<Item = &'f str> + 'f {
    f.all(name).filter_map(Property::href)
}

fn number(f: &Feature, name: &str) -> Option<f64> {
    f.get(name)
        .and_then(Property::text)
        .and_then(|t| t.trim().parse().ok())
}

/// Every geometry a feature holds as a property of its own (nested ones too).
fn own_shapes(f: &Feature) -> Vec<Shape> {
    fn walk(props: &[Property], out: &mut Vec<Shape>) {
        for p in props {
            match &p.value {
                Value::Geometry(s) => out.push(s.clone()),
                Value::Elements(e) => walk(e, out),
                _ => {}
            }
        }
    }
    let mut out = Vec::new();
    walk(&f.properties, &mut out);
    out
}

fn contact(belang: &Feature) -> Contact {
    let net = |k: &str| {
        text(belang, &["contactNetinformatie", "AanvraagSoortContact", k]).map(str::to_string)
    };
    Contact {
        themas: hrefs(belang, "thema")
            .map(|h| code(h).to_string())
            .collect(),
        omschrijving: text(belang, &["omschrijving"]).map(str::to_string),
        naam: net("naam"),
        telefoon: net("telefoon"),
        email: net("email"),
        storing: text(belang, &["contactBeschadiging", "Contact", "telefoon"]).map(str::to_string),
    }
}

fn melding(lev: &Levering) -> Melding {
    let a = lev.of_class("GebiedsinformatieAanvraag").next();
    let l = lev.of_class("GebiedsinformatieLevering").next();
    let at = |path: &[&str]| a.and_then(|f| text(f, path)).map(str::to_string);
    let adres = a.map(|f| {
        let part = |k: &str| text(f, &["locatieWerkzaamheden", "Adres", k]);
        let street = [
            part("openbareRuimteNaam"),
            part("huisnummer"),
            part("huisletter"),
        ]
        .into_iter()
        .flatten()
        .collect::<Vec<_>>()
        .join(" ");
        let place = [part("postcode"), part("woonplaatsNaam")]
            .into_iter()
            .flatten()
            .collect::<Vec<_>>()
            .join(" ");
        [street, place]
            .into_iter()
            .filter(|s| !s.is_empty())
            .collect::<Vec<_>>()
            .join(", ")
    });
    Melding {
        klicnummer: at(&["klicMeldnummer"]),
        ordernummer: at(&["ordernummer"]),
        positienummer: at(&["positienummer"]),
        referentie: at(&["referentie"]),
        aanvraag_soort: a
            .and_then(|f| href(f, "aanvraagSoort"))
            .map(|h| code(h).to_string()),
        soort_werkzaamheden: a
            .map(|f| {
                hrefs(f, "soortWerkzaamheden")
                    .map(|h| code(h).to_string())
                    .collect()
            })
            .unwrap_or_default(),
        omschrijving_werkzaamheden: at(&["omschrijvingWerkzaamheden"]),
        aanvraag_datum: at(&["aanvraagDatum"]),
        datum_levering: l
            .and_then(|f| text(f, &["datumLeveringSamengesteld"]))
            .map(str::to_string),
        leveringsvolgnummer: l
            .and_then(|f| text(f, &["leveringsvolgnummer"]))
            .map(str::to_string),
        compleet: l
            .and_then(|f| text(f, &["indicatieLeveringCompleet"]))
            .map(|t| t.trim() == "true"),
        adres: adres.filter(|s| !s.is_empty()),
        aanvrager: at(&[
            "aanvrager",
            "Aanvrager",
            "organisatie",
            "Organisatie",
            "naam",
        ]),
    }
}

/// Makes the joins and returns what a map of the levering needs.
#[must_use]
pub fn map(lev: &Levering) -> Map {
    let by_id: HashMap<&str, usize> = lev
        .features
        .iter()
        .enumerate()
        .filter_map(|(i, f)| f.id.as_deref().map(|id| (id, i)))
        .collect();
    let feature_of = |id: &str| by_id.get(id).map(|i| (*i, &lev.features[*i]));

    // The netbeheerders, and what each holds: its nets and its own topography.
    let mut netbeheerders = Vec::new();
    let mut owner_of: HashMap<usize, usize> = HashMap::new();
    for (i, bh) in lev.features.iter().enumerate() {
        if bh.class != "Belanghebbende" {
            continue;
        }
        let beheerder = href(bh, "netbeheerder")
            .and_then(feature_of)
            .map(|(_, f)| f);
        let index = netbeheerders.len();
        let mut themas = Vec::new();
        for (net, f) in hrefs(bh, "utiliteitsnet").filter_map(feature_of) {
            owner_of.insert(net, index);
            for t in hrefs(f, "thema").map(code) {
                if !themas.iter().any(|x| x == t) {
                    themas.push(t.to_string());
                }
            }
        }
        for (topo, _) in hrefs(bh, "eigenTopografie").filter_map(feature_of) {
            owner_of.insert(topo, index);
        }
        let flag = |name: &str| text(bh, &[name]).is_some_and(|t| t.trim() == "true");
        // Its belangen, by whichever of the request's polygons they are touched: IMKL has
        // `geraaktBelangBijGraafpolygoon`, `…Informatiepolygoon` and `…Orientatiepolygoon`
        // (imkl-wibon.xsd 2.0.0). Following only the last, which is all the corpus of
        // oriëntatieverzoeken holds, would leave a graafmelding without anyone to call. A belang
        // named by two polygons is one contact.
        let mut belangen: Vec<usize> = Vec::new();
        for p in &bh.properties {
            if !p.name.starts_with("geraaktBelangBij") {
                continue;
            }
            if let Some((b, _)) = p.href().and_then(feature_of)
                && !belangen.contains(&b)
            {
                belangen.push(b);
            }
        }
        netbeheerders.push(Netbeheerder {
            belanghebbende: i,
            code: beheerder
                .and_then(|b| text(b, &["bronhoudercode"]))
                .map(str::to_string),
            naam: beheerder
                .and_then(|b| text(b, &["organisatie", "Organisatie", "naam"]))
                .map(str::to_string),
            website: beheerder
                .and_then(|b| text(b, &["websiteKlic"]))
                .map(str::to_string),
            betrokken: flag("betrokkenBijAanvraag"),
            geleverd: flag("beheerdersinformatieGeleverd"),
            themas,
            contacts: belangen
                .iter()
                .map(|b| contact(&lev.features[*b]))
                .collect(),
            eis_voorzorgsmaatregel: flag("indicatieEisVoorzorgsmaatregel"),
        });
    }

    // Which UtilityLinks a cable names: those are drawn as the cable, not on their own. And
    // which object names an ExtraGeometrie: PMKL draws the area by that object's rules and status
    // (3.17, 4.4, 4.6, 5.7, 7.3).
    let mut linked = vec![false; lev.features.len()];
    let mut named_by: HashMap<usize, usize> = HashMap::new();
    for (owner, f) in lev.features.iter().enumerate() {
        for (i, _) in hrefs(f, "link").filter_map(feature_of) {
            linked[i] = true;
        }
        for (i, _) in hrefs(f, "extraGeometrie").filter_map(feature_of) {
            named_by.entry(i).or_insert(owner);
        }
    }

    let mut features = Vec::new();
    let mut without_line = Vec::new();
    let mut partial_line = Vec::new();
    for (i, f) in lev.features.iter().enumerate() {
        let links: Vec<&str> = hrefs(f, "link").collect();
        let shapes = if links.is_empty() {
            if f.class == "UtilityLink" && linked[i] {
                continue;
            }
            own_shapes(f)
        } else {
            // The lines of the links it names, then any geometry of its own (IMKL gives a cable
            // none, but what a levering holds is drawn). A link that leads to no line leaves
            // the cable drawn short: that is listed, not passed over.
            let mut missing = 0usize;
            let mut shapes: Vec<Shape> = Vec::new();
            for h in &links {
                let lines = feature_of(h)
                    .map(|(_, ul)| own_shapes(ul))
                    .unwrap_or_default();
                if lines.is_empty() {
                    missing += 1;
                }
                shapes.extend(lines);
            }
            shapes.extend(own_shapes(f));
            if shapes.is_empty() {
                without_line.push(i);
                continue;
            }
            if missing > 0 {
                partial_line.push(i);
            }
            shapes
        };
        if shapes.is_empty() {
            continue;
        }
        let kind = Kind::of(&f.class, !links.is_empty());
        let net = href(f, "inNetwork").and_then(feature_of);
        let thema = net
            .and_then(|(_, n)| href(n, "thema"))
            .map(|h| code(h).to_string());
        let netbeheerder = net
            .and_then(|(n, _)| owner_of.get(&n))
            .or_else(|| owner_of.get(&i))
            .copied();
        // An ExtraGeometrie takes the status of the object that names it.
        let owner_object = named_by.get(&i).map(|o| &lev.features[*o]);
        let status_of = owner_object.unwrap_or(f);
        let status_code = href(status_of, "currentStatus")
            .or_else(|| href(status_of, "status"))
            .map(|h| code(h).to_string());
        let status = Status::of(status_code.as_deref());
        let label = match kind {
            Kind::Annotatie | Kind::Maatvoering => text(f, &["label"]).map(|t| Label {
                text: t.to_string(),
                rotation: number(f, "rotatiehoek").unwrap_or(0.0),
                horizontal: f
                    .path(&["labelpositie", "Labelpositie", "aangrijpingHorizontaal"])
                    .and_then(Property::href)
                    .map(|h| code(h).to_string()),
                vertical: f
                    .path(&["labelpositie", "Labelpositie", "aangrijpingVerticaal"])
                    .and_then(Property::href)
                    .map(|h| code(h).to_string()),
            }),
            Kind::Diepte => f.get("dieptePeil").and_then(|p| {
                p.text().map(|t| Label {
                    text: format!(
                        "{} {}",
                        t.trim(),
                        p.uom.as_deref().map_or("", |u| code_of_uom(u))
                    )
                    .trim()
                    .to_string(),
                    rotation: 0.0,
                    horizontal: None,
                    vertical: None,
                })
            }),
            _ => None,
        };
        // For an ExtraGeometrie, its subtype is the class of the object that names it
        // (`Leidingelement` for an Appurtenance, as PMKL calls it).
        let subtype = if kind == Kind::ExtraGeometrie {
            owner_object.map(|o| match o.class.as_str() {
                "Appurtenance" => "Leidingelement".to_string(),
                c => c.to_string(),
            })
        } else {
            [
                "annotatieType",
                "maatvoeringsType",
                "appurtenanceType",
                "extraInfoType",
                "typeTopografischObject",
            ]
            .iter()
            .find_map(|n| href(f, n))
            .map(|h| code(h).to_string())
        };
        features.push(MapFeature {
            feature: i,
            kind,
            thema,
            net: net.map(|(n, _)| n),
            netbeheerder,
            status,
            status_code,
            shapes,
            label,
            subtype,
            symbol_rotation: number(f, "rotatiehoekSymbool"),
        });
    }
    let documents = documents::documents(lev, &by_id, &netbeheerders, &owner_of);
    Map {
        features,
        netbeheerders,
        melding: melding(lev),
        without_line,
        partial_line,
        documents,
    }
}

/// A unit as people write it: `urn:ogc:def:uom:OGC::m` is `m`.
#[must_use]
pub fn code_of_uom(uom: &str) -> &str {
    uom.rsplit(':').next().unwrap_or(uom)
}

#[cfg(test)]
mod tests {
    use super::*;
    use openklic_imkl::read_gml;

    fn synthetic() -> Levering {
        let path = concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../imkl/tests/data/99S0000001_1/GI_gebiedsinformatielevering_99S0000001_1_V2.xml"
        );
        read_gml(&std::fs::read_to_string(path).expect("the synthetic levering")).expect("reads")
    }

    #[test]
    fn status_codes_map_to_pmkls_three_states() {
        assert_eq!(Status::of(Some("functional")), Status::InGebruik);
        for code in ["projected", "underConstruction", "plan"] {
            assert_eq!(Status::of(Some(code)), Status::Geprojecteerd, "{code}");
        }
        for code in ["disused", "decommissioned"] {
            assert_eq!(Status::of(Some(code)), Status::BuitenGebruik, "{code}");
        }
        // PMKL draws what it does not know as in use; the code itself is kept (below).
        assert_eq!(Status::of(Some("somethingNew")), Status::InGebruik);
        assert_eq!(Status::of(None), Status::InGebruik);
    }

    #[test]
    fn a_status_is_drawn_by_its_state_and_kept_as_the_levering_gives_it() {
        let path = concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../imkl/tests/data/99S0000001_1/GI_gebiedsinformatielevering_99S0000001_1_V2.xml"
        );
        let gml = std::fs::read_to_string(path).expect("the synthetic levering");
        // The cable, with its status (and its links') set to `code`.
        let cable = |code: &str| {
            let lev = read_gml(&gml.replace(
                "ConditionOfFacilityValue/functional",
                &format!("ConditionOfFacilityValue/{code}"),
            ))
            .expect("reads");
            map(&lev)
                .features
                .into_iter()
                .find(|f| lev.features[f.feature].class == "Elektriciteitskabel")
                .expect("the cable is drawn")
        };
        let disused = cable("disused");
        assert_eq!(disused.status, Status::BuitenGebruik);
        assert_eq!(disused.status_code.as_deref(), Some("disused"));
        let unknown = cable("somethingNew");
        assert_eq!(unknown.status, Status::InGebruik);
        assert_eq!(unknown.status_code.as_deref(), Some("somethingNew"));
    }

    #[test]
    fn a_cable_is_drawn_along_its_links_in_its_nets_thema() {
        let lev = synthetic();
        let map = map(&lev);
        let cable = map
            .features
            .iter()
            .find(|f| lev.features[f.feature].class == "Elektriciteitskabel")
            .expect("the cable is drawn");
        assert_eq!(cable.kind, Kind::Kabel);
        assert_eq!(cable.thema.as_deref(), Some("laagspanning"));
        assert_eq!(cable.shapes.len(), 2, "one line per UtilityLink");
        let owner = &map.netbeheerders[cable.netbeheerder.expect("an owner")];
        assert_eq!(owner.code.as_deref(), Some("KL9999"));
        assert_eq!(owner.naam.as_deref(), Some("Netbeheerder Voorbeeld"));
        // The UtilityLinks are drawn as the cable, not again on their own.
        assert!(
            !map.features
                .iter()
                .any(|f| lev.features[f.feature].class == "UtilityLink")
        );
        assert!(map.without_line.is_empty());
    }

    #[test]
    fn labels_depths_and_the_melding() {
        let lev = synthetic();
        let map = map(&lev);
        let ann = map
            .features
            .iter()
            .find(|f| f.kind == Kind::Annotatie)
            .unwrap();
        let label = ann.label.as_ref().unwrap();
        assert_eq!(label.text, "LS 4x150");
        assert!((label.rotation + 12.25).abs() < 1e-9);
        assert_eq!(ann.subtype.as_deref(), Some("annotatielabel"));
        let depth = map
            .features
            .iter()
            .find(|f| f.kind == Kind::Diepte)
            .unwrap();
        assert_eq!(depth.label.as_ref().unwrap().text, "-0.8 m");
        assert_eq!(map.melding.klicnummer.as_deref(), Some("99S0000001"));
        assert_eq!(
            map.melding.adres.as_deref(),
            Some("Voorbeeldstraat 1 a, 9999 ZZ Voorbeeldstad")
        );
        assert_eq!(map.melding.compleet, Some(true));
        let nb = &map.netbeheerders[0];
        assert!(nb.betrokken && nb.geleverd);
        assert_eq!(nb.contacts[0].storing.as_deref(), Some("0800-0000000"));
        assert_eq!(nb.contacts[0].themas, ["laagspanning", "middenspanning"]);
    }

    fn synthetic_text() -> String {
        std::fs::read_to_string(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../imkl/tests/data/99S0000001_1/GI_gebiedsinformatielevering_99S0000001_1_V2.xml"
        ))
        .unwrap()
    }

    #[test]
    fn a_graafmelding_has_its_contacts_too() {
        // IMKL names a Belang by the polygon that touches it; a graafmelding by its
        // graafpolygoon (and its informatiepolygoon), not by an oriëntatiepolygoon.
        for name in [
            "geraaktBelangBijGraafpolygoon",
            "geraaktBelangBijInformatiepolygoon",
        ] {
            let gml = synthetic_text().replace("geraaktBelangBijOrientatiepolygoon", name);
            let map = map(&read_gml(&gml).unwrap());
            let nb = &map.netbeheerders[0];
            assert_eq!(nb.contacts.len(), 1, "{name}");
            assert_eq!(nb.contacts[0].storing.as_deref(), Some("0800-0000000"));
        }
        // A belang named by two polygons is one contact.
        let gml = synthetic_text().replace(
            "<imkl:geraaktBelangBijOrientatiepolygoon xlink:href=\"nl.imkl-KL9999.belang1\"/>",
            "<imkl:geraaktBelangBijGraafpolygoon xlink:href=\"nl.imkl-KL9999.belang1\"/>\
             <imkl:geraaktBelangBijInformatiepolygoon xlink:href=\"nl.imkl-KL9999.belang1\"/>",
        );
        assert_ne!(gml, synthetic_text());
        let map = map(&read_gml(&gml).unwrap());
        assert_eq!(map.netbeheerders[0].contacts.len(), 1);
    }

    #[test]
    fn a_cable_drawn_short_of_a_link_is_listed() {
        let gml =
            synthetic_text().replace("xlink:href=\"nl.imkl-KL9999.ul2\"", "xlink:href=\"weg2\"");
        let lev = read_gml(&gml).unwrap();
        let map = map(&lev);
        assert!(map.without_line.is_empty());
        assert_eq!(map.partial_line.len(), 1);
        let cable = &lev.features[map.partial_line[0]];
        assert_eq!(cable.class, "Elektriciteitskabel");
        let drawn = map
            .features
            .iter()
            .find(|f| f.feature == map.partial_line[0])
            .expect("what there is of it is drawn");
        assert_eq!(drawn.shapes.len(), 1, "one of its two links has a line");
        // The whole levering has none.
        assert!(super::map(&synthetic()).partial_line.is_empty());
    }

    #[test]
    fn documents_belong_to_what_names_them() {
        // A precaution document named by the netbeheerder, whose code the EV area gives; the
        // cable names the drawing on its net itself.
        let gml = synthetic_text()
            .replace(
                "<imkl:bijlage xlink:href=\"nl.imkl-KL9999.bijlage1\"/>",
                "<imkl:bijlage xlink:href=\"nl.imkl-KL9999.bijlage1\"/>\
                 <imkl:bijlage xlink:href=\"nl.imkl-KL9999.ev1\"/>",
            )
            .replace(
                "<imkl:Bijlage gml:id=\"nl.imkl-KL9999.bijlage1\">",
                "<imkl:EisVoorzorgsmaatregelBijlage gml:id=\"nl.imkl-KL9999.ev1\">\
                 <imkl:bestandLocatie>bronnen\\KL9999\\EV.PDF</imkl:bestandLocatie>\
                 <imkl:thema xlink:href=\"http://x/Thema/laagspanning\"/>\
                 <imkl:eisVoorzorgsmaatregel>O_LS_1</imkl:eisVoorzorgsmaatregel>\
                 <imkl:toelichting>Proefsleuf graven</imkl:toelichting>\
                 </imkl:EisVoorzorgsmaatregelBijlage>\
                 <imkl:Bijlage gml:id=\"nl.imkl-KL9999.bijlage1\">",
            )
            .replace(
                "<imkl:AanduidingEisVoorzorgsmaatregel gml:id=\"nl.imkl-KL9999.eis1\">",
                "<imkl:AanduidingEisVoorzorgsmaatregel gml:id=\"nl.imkl-KL9999.eis1\">\
                 <imkl:eisVoorzorgsmaatregel>O_LS_1</imkl:eisVoorzorgsmaatregel>",
            )
            .replace(
                "<net:link xlink:href=\"nl.imkl-KL9999.ul1\"/>",
                "<net:link xlink:href=\"nl.imkl-KL9999.ul1\"/>\
                 <imkl:heeftExtraInformatie xlink:href=\"nl.imkl-KL9999.extra1\"/>",
            );
        assert_ne!(gml, synthetic_text());
        let mut lev = read_gml(&gml).unwrap();
        lev.entries = ["brief.pdf", "huisaansluiting1.pdf", "EV.pdf", "nergens.pdf"]
            .iter()
            .map(|f| format!("99S0000001_1/bronnen/KL9999/{f}"))
            .chain(["99S0000001_1/LI_99S0000001_1.pdf".to_string()])
            .chain(["99S0000001_1/GI_x.xml".to_string()])
            .collect();
        lev.package_root = "99S0000001_1/".into();
        let map = map(&lev);
        let id = |i: usize| lev.features[i].id.as_deref().unwrap_or("");
        let doc = |name: &str| {
            map.documents
                .iter()
                .find(|d| d.file_name().eq_ignore_ascii_case(name))
                .unwrap_or_else(|| panic!("{name}: {:?}", map.documents))
        };
        // A letter: the netbeheerder's, no net, no object.
        let brief = doc("brief.pdf");
        assert_eq!(brief.kind, Some(DocumentKind::Bijlage));
        assert_eq!(brief.subtype.as_deref(), Some("algemeen"));
        assert_eq!(brief.netbeheerder, Some(0));
        assert_eq!((brief.net, brief.objects.len()), (None, 0));
        // A drawing: on its net, of its netbeheerder, named by the cable and drawn itself.
        let drawing = doc("huisaansluiting1.pdf");
        assert_eq!(drawing.kind, Some(DocumentKind::ExtraDetailinfo));
        assert_eq!(drawing.net.map(id), Some("nl.imkl-KL9999.net1"));
        assert_eq!(drawing.netbeheerder, Some(0));
        assert_eq!(drawing.media_type.as_deref(), Some("PDF"));
        let named: Vec<&str> = drawing.objects.iter().map(|i| id(*i)).collect();
        assert_eq!(named, ["nl.imkl-KL9999.extra1", "nl.imkl-KL9999.kabel1"]);
        // A precaution document: found though written with `\` and in other case, and linked
        // to the EV area by its code.
        let ev = doc("EV.PDF");
        assert_eq!(
            ev.entry.as_deref(),
            Some("99S0000001_1/bronnen/KL9999/EV.pdf")
        );
        assert_eq!(ev.eis_voorzorgsmaatregel.as_deref(), Some("O_LS_1"));
        assert_eq!(ev.description.as_deref(), Some("Proefsleuf graven"));
        let named: Vec<&str> = ev.objects.iter().map(|i| id(*i)).collect();
        assert_eq!(named, ["nl.imkl-KL9999.eis1"]);
        // A file in the netbeheerder's folder that no record names is the netbeheerder's; the
        // overview is the levering's; the delivery's XML is no document.
        let loose = doc("nergens.pdf");
        assert_eq!(loose.kind, Some(DocumentKind::Levering));
        assert_eq!(loose.netbeheerder, Some(0));
        assert_eq!(doc("LI_99S0000001_1.pdf").netbeheerder, None);
        assert!(map.documents.iter().all(|d| !d.location.ends_with(".xml")));
        assert_eq!(map.documents.len(), 5);
    }

    #[test]
    fn a_document_the_levering_does_not_hold_has_no_entry() {
        let map = map(&synthetic());
        // read_gml gives no entries: every described file is missing.
        assert!(map.documents.iter().all(|d| d.entry.is_none()));
        assert_eq!(map.documents.len(), 2);
    }

    #[test]
    fn a_cable_whose_links_lead_nowhere_is_listed() {
        let gml = std::fs::read_to_string(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../imkl/tests/data/99S0000001_1/GI_gebiedsinformatielevering_99S0000001_1_V2.xml"
        ))
        .unwrap()
        .replace("xlink:href=\"nl.imkl-KL9999.ul1\"", "xlink:href=\"weg1\"")
        .replace("xlink:href=\"nl.imkl-KL9999.ul2\"", "xlink:href=\"weg2\"");
        let lev = read_gml(&gml).unwrap();
        let map = map(&lev);
        assert_eq!(map.without_line.len(), 1);
        // The UtilityLinks no cable names now are drawn on their own.
        let loose = map
            .features
            .iter()
            .filter(|f| lev.features[f.feature].class == "UtilityLink")
            .count();
        assert_eq!(loose, 2);
    }
}
