//! The engine for OpenKLIC's web page: the same crates as the Python package, in a worker.
//!
//! The page's worker holds one [`Workspace`]: every levering the user opened, each its
//! records and the map made of them. The page's main thread only draws, from what the workspace
//! hands it once per change of leveringen: every position of all of them as one `Float64Array`,
//! the parts that make features of them, and per feature its layer, status, netbeheerder and
//! levering, all in RD New as the leveringen give them (nothing here reprojects). The layers and
//! the netbeheerders are those of all leveringen together: a layer per kind, class and thema, a
//! netbeheerder per code. Text for panels crosses as JSON; a clicked feature's whole record, any
//! file of a zip, and the downloads, on demand. Nothing leaves the browser.

use std::cell::RefCell;
use std::collections::HashMap;
use std::io::{Cursor, Read};
use std::rc::Rc;

use openklic_imkl::{Geometry, Levering, Limits, Pos, ReadError, read_zip, to_json};
use openklic_layers::{Map, MapFeature, Netbeheerder, Status};
use serde_json::{Value as Json, json};
use wasm_bindgen::prelude::*;

/// A part of a drawn feature: a point, a line, or a ring of an area.
const POINT: u32 = 0;
const LINE: u32 = 1;
const OUTER_RING: u32 = 2;
const INNER_RING: u32 = 3;

/// The most a file of the zip may unpack to when the page asks for it (a drawing).
const MAX_ENTRY_BYTES: u64 = 256 * 1024 * 1024;

fn error(e: &ReadError) -> JsValue {
    let err = js_sys::Error::new(&e.to_string());
    // An Error object takes a property; if it somehow did not, the message still reaches the page.
    let _ = js_sys::Reflect::set(&err, &"kind".into(), &e.kind().into());
    err.into()
}

fn fail(message: &str) -> JsValue {
    js_sys::Error::new(message).into()
}

/// One levering, read.
#[derive(Debug)]
struct Session {
    lev: Levering,
    map: Map,
}

fn contact_json(c: &openklic_layers::Contact) -> Json {
    json!({
        "themas": c.themas, "omschrijving": c.omschrijving, "naam": c.naam,
        "telefoon": c.telefoon, "email": c.email, "storing": c.storing,
    })
}

/// A download's look by its code; the page's clean look when there is none.
fn look_of(code: Option<&str>) -> openklic_export::Look {
    code.and_then(openklic_export::Look::from_code)
        .unwrap_or_default()
}

fn netbeheerder_json(n: &Netbeheerder) -> Json {
    json!({
        "code": n.code, "naam": n.naam, "website": n.website,
        "betrokken": n.betrokken, "geleverd": n.geleverd, "themas": n.themas,
        "eisVoorzorgsmaatregel": n.eis_voorzorgsmaatregel,
        "contacts": n.contacts.iter().map(contact_json).collect::<Vec<_>>(),
    })
}

fn extend(b: &mut [f64; 4], p: &Pos) {
    b[0] = b[0].min(p.x);
    b[1] = b[1].min(p.y);
    b[2] = b[2].max(p.x);
    b[3] = b[3].max(p.y);
}

fn bounds<'a>(features: impl Iterator<Item = &'a MapFeature>) -> Option<[f64; 4]> {
    let mut b = [
        f64::INFINITY,
        f64::INFINITY,
        f64::NEG_INFINITY,
        f64::NEG_INFINITY,
    ];
    for f in features {
        for s in &f.shapes {
            for p in s.geometry.positions() {
                extend(&mut b, &p);
            }
        }
    }
    b[0].is_finite().then_some(b)
}

fn union(a: Option<[f64; 4]>, b: Option<[f64; 4]>) -> Option<[f64; 4]> {
    match (a, b) {
        (Some(a), Some(b)) => Some([
            a[0].min(b[0]),
            a[1].min(b[1]),
            a[2].max(b[2]),
            a[3].max(b[3]),
        ]),
        (a, None) => a,
        (None, b) => b,
    }
}

fn u32_of(n: usize) -> u32 {
    u32::try_from(n).unwrap_or(u32::MAX)
}

/// Whether these properties hold a geometry, nested ones too.
fn has_geometry(props: &[openklic_imkl::Property]) -> bool {
    props.iter().any(|p| match &p.value {
        openklic_imkl::Value::Geometry(_) => true,
        openklic_imkl::Value::Elements(e) => has_geometry(e),
        _ => false,
    })
}

impl Session {
    fn klic(&self) -> (Option<&str>, Option<&str>) {
        (
            self.map.melding.klicnummer.as_deref(),
            self.map.melding.leveringsvolgnummer.as_deref(),
        )
    }

    /// What the page shows of this levering alone: the melding, the reading report, the files,
    /// where it lies.
    fn overview(&self, id: u32) -> Json {
        let m = &self.map.melding;
        json!({
            "id": id,
            "packageRoot": self.lev.package_root,
            "entries": self.lev.entries,
            "report": serde_json::to_value(&self.lev.report).unwrap_or(Json::Null),
            "features": self.lev.features.len(),
            "drawn": self.map.features.len(),
            "melding": {
                "klicnummer": m.klicnummer, "ordernummer": m.ordernummer,
                "positienummer": m.positienummer, "referentie": m.referentie,
                "aanvraagSoort": m.aanvraag_soort, "soortWerkzaamheden": m.soort_werkzaamheden,
                "omschrijvingWerkzaamheden": m.omschrijving_werkzaamheden,
                "aanvraagDatum": m.aanvraag_datum, "datumLevering": m.datum_levering,
                "leveringsvolgnummer": m.leveringsvolgnummer, "compleet": m.compleet,
                "adres": m.adres, "aanvrager": m.aanvrager,
            },
            "netbeheerders": self.map.netbeheerders.iter().filter(|n| n.betrokken).count(),
            "withoutLine": self.map.without_line.iter().map(|i| {
                let f = &self.lev.features[*i];
                json!({"class": f.class, "id": f.id})
            }).collect::<Vec<_>>(),
            // Drawn, but short of a UtilityLink the levering does not hold.
            "partialLine": self.map.partial_line.iter().map(|i| {
                let f = &self.lev.features[*i];
                json!({"class": f.class, "id": f.id})
            }).collect::<Vec<_>>(),
            "bounds": bounds(self.map.features.iter()),
            "focus": bounds(self.map.features.iter().filter(|f| f.kind == openklic_layers::Kind::Aanvraag)),
            "backgroundMap": self.background_map(),
        })
    }

    /// Where the objects the reading report names are on the map: `{gml:id: feature index}`,
    /// the index over all open leveringen (this one's begin at `offset`). An id is found as a
    /// drawn feature's own, else as a UtilityLink a drawn cable runs along; ids the map does not
    /// draw are left out.
    fn located(&self, offset: usize) -> Json {
        let mut at: HashMap<&str, usize> = HashMap::new();
        for (j, f) in self.map.features.iter().enumerate() {
            if let Some(id) = self.lev.features[f.feature].id.as_deref() {
                at.entry(id).or_insert(offset + j);
            }
        }
        for (j, f) in self.map.features.iter().enumerate() {
            for href in self.lev.features[f.feature]
                .all("link")
                .filter_map(|p| p.href())
            {
                at.entry(href).or_insert(offset + j);
            }
        }
        let r = &self.lev.report;
        let own = |i: &usize| self.lev.features[*i].id.as_deref();
        let named = r
            .issues
            .iter()
            .chain(&r.doubtful_positions)
            .filter_map(|i| i.id.as_deref())
            .chain(
                r.unresolved_references
                    .iter()
                    .filter_map(|u| u.id.as_deref()),
            )
            .chain(self.map.partial_line.iter().filter_map(own))
            .chain(self.map.without_line.iter().filter_map(own));
        let mut out = serde_json::Map::new();
        for id in named {
            if let Some(i) = at.get(id) {
                out.insert(id.to_string(), json!(i));
            }
        }
        Json::Object(out)
    }

    /// Kadaster's background map in the levering (`GB_*.png`, named by the
    /// GebiedsinformatieLevering's `kaartreferentie`) and where it lies. The GML gives no
    /// georeference for it, but in every levering of the corpus the image covers the GML's
    /// `boundedBy` exactly, at 1/14 m per pixel (docs/records.md).
    fn background_map(&self) -> Json {
        let Some(openklic_imkl::Shape {
            geometry: Geometry::Envelope(lo, hi),
            ..
        }) = &self.lev.bounded_by
        else {
            return Json::Null;
        };
        let named = self
            .lev
            .of_class("GebiedsinformatieLevering")
            .find_map(|f| {
                f.path(&["achtergrondkaart", "Achtergrondkaart", "kaartreferentie"])
                    .and_then(openklic_imkl::Property::text)
            })
            .map(str::to_string);
        let base = |e: &str| e.rsplit('/').next().unwrap_or(e).to_string();
        let entry = self
            .lev
            .entries
            .iter()
            .find(|e| named.as_deref().is_some_and(|n| base(e) == n))
            .or_else(|| {
                self.lev.entries.iter().find(|e| {
                    let b = base(e).to_ascii_lowercase();
                    b.starts_with("gb_") && b.ends_with(".png")
                })
            });
        match entry {
            Some(e) => json!({"entry": e, "bounds": [lo.x, lo.y, hi.x, hi.y]}),
            None => Json::Null,
        }
    }

    /// The levering's documents (`openklic_layers::Document`), as the page lists them: each
    /// with its netbeheerder as an index in the combined list (`owners`), its net by `gml:id`,
    /// and the drawn features that name it as indices over all leveringen (from `offset`).
    /// Beside them, the nets they are on: `gml:id` to thema and name.
    fn documents(&self, offset: usize, owners: &[u32]) -> (Json, Json) {
        let drawn: HashMap<usize, usize> = self
            .map
            .features
            .iter()
            .enumerate()
            .map(|(i, f)| (f.feature, offset + i))
            .collect();
        let id_of = |i: usize| self.lev.features[i].id.clone();
        let documents: Vec<Json> = self
            .map
            .documents
            .iter()
            .map(|d| {
                json!({
                    "kind": d.kind.map(openklic_layers::DocumentKind::code),
                    "subtype": d.subtype,
                    "location": d.location,
                    "name": d.file_name(),
                    "entry": d.entry,
                    "mediaType": d.media_type,
                    "owner": d.netbeheerder.and_then(|n| owners.get(n)),
                    "net": d.net.and_then(id_of),
                    "thema": d.thema,
                    "eis": d.eis_voorzorgsmaatregel,
                    "description": d.description,
                    "id": d.record.and_then(id_of),
                    "objects": d.objects.iter().filter_map(|i| drawn.get(i)).collect::<Vec<_>>(),
                })
            })
            .collect();
        let mut nets = serde_json::Map::new();
        for d in &self.map.documents {
            let Some(n) = d.net else { continue };
            let f = &self.lev.features[n];
            let Some(id) = &f.id else { continue };
            let text = |name: &str| {
                f.get(name)
                    .and_then(openklic_imkl::Property::text)
                    .map(str::trim)
                    .filter(|t| !t.is_empty())
                    .map(str::to_string)
            };
            nets.entry(id.clone()).or_insert_with(|| {
                json!({
                    "thema": f.get("thema").and_then(openklic_imkl::Property::href)
                        .map(|h| openklic_layers::code(h).to_string()),
                    "name": text("label").or_else(|| text("omschrijving")),
                    "owner": self.map.features.iter().find(|m| m.net == Some(n))
                        .and_then(|m| m.netbeheerder).and_then(|o| owners.get(o)),
                })
            });
        }
        (Json::Array(documents), Json::Object(nets))
    }

    /// Calls `f(feature, kind of part, positions)` for every part of every drawn feature, in
    /// order: the one walk `coords` and `parts` share, so that they agree.
    fn walk(&self, mut f: impl FnMut(usize, u32, &[Pos])) {
        for (i, mf) in self.map.features.iter().enumerate() {
            for s in &mf.shapes {
                match &s.geometry {
                    Geometry::Point(p) => f(i, POINT, std::slice::from_ref(p)),
                    Geometry::MultiPoint(ps) => {
                        for p in ps {
                            f(i, POINT, std::slice::from_ref(p));
                        }
                    }
                    Geometry::LineString(l) => f(i, LINE, l),
                    Geometry::MultiLineString(ls) => {
                        for l in ls {
                            f(i, LINE, l);
                        }
                    }
                    Geometry::Polygon(rings) => {
                        for (k, r) in rings.iter().enumerate() {
                            f(i, if k == 0 { OUTER_RING } else { INNER_RING }, r);
                        }
                    }
                    Geometry::MultiPolygon(polys) => {
                        for rings in polys {
                            for (k, r) in rings.iter().enumerate() {
                                f(i, if k == 0 { OUTER_RING } else { INNER_RING }, r);
                            }
                        }
                    }
                    // Only the delivery's boundedBy is an envelope; a feature is never one.
                    Geometry::Envelope(..) => {}
                }
            }
        }
    }
}

/// A file of a levering's zip (a drawing, a letter), by its name in the levering's `entries`.
/// The page hands the zip over again for this: the workspace does not keep zips, whose drawings
/// and letters would otherwise take as much memory as the records (139 MB for the corpus).
///
/// # Errors
/// The file is not in the zip, or cannot be unpacked.
#[wasm_bindgen]
pub fn entry(zip: &[u8], name: &str) -> Result<Vec<u8>, JsValue> {
    unpack(zip, name).map_err(|e| fail(&e))
}

fn unpack(zip: &[u8], name: &str) -> Result<Vec<u8>, String> {
    {
        let mut archive = zip::ZipArchive::new(Cursor::new(zip)).map_err(|e| e.to_string())?;
        let index = (0..archive.len())
            .find(|i| {
                archive
                    .name_for_index(*i)
                    .and_then(Result::ok)
                    .is_some_and(|n| n.replace('\\', "/") == name)
            })
            .ok_or_else(|| format!("`{name}` is not in the levering"))?;
        let entry = archive.by_index(index).map_err(|e| e.to_string())?;
        let mut out = Vec::new();
        entry
            .take(MAX_ENTRY_BYTES)
            .read_to_end(&mut out)
            .map_err(|e| e.to_string())?;
        Ok(out)
    }
}

/// How much of a download being written the engine holds before handing it on as a part.
const PART_BYTES: usize = 1 << 20;

/// What a download being written has made so far: whole parts for the page, and the start of
/// the next. The engine never holds a whole download with the documents (132 MB of files over
/// the corpus), since its memory in the browser keeps its highest mark.
#[derive(Debug)]
struct Outbox {
    buf: Vec<u8>,
    parts: js_sys::Array,
}

impl Outbox {
    fn part(&mut self) {
        if !self.buf.is_empty() {
            self.parts
                .push(&js_sys::Uint8Array::from(self.buf.as_slice()));
            self.buf.clear();
        }
    }

    fn take(&mut self) -> js_sys::Array {
        self.part();
        std::mem::replace(&mut self.parts, js_sys::Array::new())
    }
}

/// Where a download writes: into the outbox, a part at a time.
#[derive(Debug, Clone)]
struct Sink(Rc<RefCell<Outbox>>);

impl std::io::Write for Sink {
    fn write(&mut self, data: &[u8]) -> std::io::Result<usize> {
        let mut o = self.0.borrow_mut();
        o.buf.extend_from_slice(data);
        if o.buf.len() >= PART_BYTES {
            o.part();
        }
        Ok(data.len())
    }

    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}

/// A download that carries the documents' files (`openklic_export::Bundle`): the documents
/// alone, or a GeoPackage for QGIS or ArcGIS with them. Written in steps, because the workspace
/// does not keep the leveringen's zips: [`Workspace::documents_download`] starts it,
/// [`DocumentsDownload::add`] takes each levering's zip in turn (the page reads one at a time),
/// [`DocumentsDownload::finish`] ends it. Each step returns what it wrote, as parts of a Blob.
#[wasm_bindgen]
#[derive(Debug)]
pub struct DocumentsDownload {
    bundle: Option<openklic_export::Bundle<Sink>>,
    outbox: Rc<RefCell<Outbox>>,
    ids: Vec<u32>,
}

#[wasm_bindgen]
impl DocumentsDownload {
    /// The leveringen whose zips it needs, in the order to add them.
    #[must_use]
    pub fn ids(&self) -> Vec<u32> {
        self.ids.clone()
    }

    /// What it has written and not handed on yet.
    pub fn take(&mut self) -> js_sys::Array {
        self.outbox.borrow_mut().take()
    }

    /// Copies the documents of levering `id` from the bytes of its zip, and returns what that
    /// wrote. A file the zip lacks or holds damaged is named in the download's note instead.
    ///
    /// # Errors
    /// The levering is not in this download, the download is finished, or the zip failed.
    pub fn add(&mut self, id: u32, zip: &[u8]) -> Result<js_sys::Array, JsValue> {
        let index = self
            .ids
            .iter()
            .position(|i| *i == id)
            .ok_or_else(|| fail("this levering is not in the download"))?;
        let bundle = self
            .bundle
            .as_mut()
            .ok_or_else(|| fail("the download is finished"))?;
        bundle.add(index, zip).map_err(|e| fail(&e))?;
        Ok(self.take())
    }

    /// Writes the notes and the zip's directory, and returns the last parts.
    ///
    /// # Errors
    /// The download is finished already, or the zip failed.
    pub fn finish(&mut self) -> Result<js_sys::Array, JsValue> {
        let bundle = self
            .bundle
            .take()
            .ok_or_else(|| fail("the download is finished"))?;
        bundle.finish().map_err(|e| fail(&e))?;
        Ok(self.take())
    }
}

/// A netbeheerder of all leveringen together: one per code.
#[derive(Debug, Default)]
struct Owner {
    code: Option<String>,
    naam: Option<String>,
    website: Option<String>,
    betrokken: bool,
    themas: Vec<String>,
    contacts: Vec<openklic_layers::Contact>,
    /// The klicnummers of the leveringen it is in, and of those where it is involved but has
    /// not delivered yet, and where it asks for precautions.
    leveringen: Vec<String>,
    niet_geleverd: Vec<String>,
    eis_voorzorgsmaatregel: Vec<String>,
}

/// What the map draws of all open leveringen: the tables over every feature of them.
#[derive(Debug, Default)]
struct Combined {
    /// The open leveringen, in the order of their features; and where each one's features
    /// begin, with the total last.
    ids: Vec<u32>,
    offsets: Vec<usize>,
    layers: Vec<(String, String, Option<String>)>,
    layer_of: Vec<u32>,
    subtypes: Vec<String>,
    subtype_of: Vec<u32>,
    owners: Vec<Owner>,
    owner_of: Vec<u32>,
    /// Per open levering, its netbeheerders' indices in `owners`.
    owner_maps: Vec<Vec<u32>>,
}

/// Every levering the user opened.
#[wasm_bindgen]
#[derive(Debug, Default)]
pub struct Workspace {
    /// By id; a closed levering leaves None, so ids stay what the page was told.
    sessions: Vec<Option<Session>>,
    combined: Combined,
}

#[wasm_bindgen]
impl Workspace {
    #[wasm_bindgen(constructor)]
    #[must_use]
    pub fn new() -> Workspace {
        Workspace::default()
    }

    /// Reads a levering from the bytes of its zip and returns its id. A levering that cannot be
    /// read throws an `Error` whose `kind` is the reading crate's stable code; one that is open
    /// already (the same klicnummer and leveringsvolgnummer) throws with kind `already_open`.
    /// Call [`Workspace::combine`] when every levering of a batch is in.
    ///
    /// # Errors
    /// The levering cannot be read at all (`ReadError`), or is open already.
    pub fn open(&mut self, zip: Vec<u8>) -> Result<u32, JsValue> {
        match self.add(zip) {
            Ok(id) => Ok(id),
            Err(Some(e)) => Err(error(&e)),
            Err(None) => {
                let err = js_sys::Error::new("this levering is open already");
                let _ = js_sys::Reflect::set(&err, &"kind".into(), &"already_open".into());
                Err(err.into())
            }
        }
    }

    /// Closes a levering. Call [`Workspace::combine`] after.
    pub fn close(&mut self, id: u32) {
        if let Some(s) = self.sessions.get_mut(id as usize) {
            *s = None;
        }
    }

    /// Joins the open leveringen into what the map draws: their layers, subtypes and
    /// netbeheerders, and per feature its index in each.
    pub fn combine(&mut self) {
        let mut c = Combined::default();
        let mut layer_index: HashMap<(String, String, Option<String>), u32> = HashMap::new();
        let mut subtype_index: HashMap<String, u32> = HashMap::new();
        let mut owner_index: HashMap<String, u32> = HashMap::new();
        let mut at = 0usize;
        for (id, s) in self.sessions.iter().enumerate() {
            let Some(s) = s else { continue };
            c.ids.push(u32_of(id));
            c.offsets.push(at);
            at += s.map.features.len();
            let klic = s.map.melding.klicnummer.clone().unwrap_or_default();
            // This levering's netbeheerders, as indices into the joined list.
            let mine: Vec<u32> = s
                .map
                .netbeheerders
                .iter()
                .map(|n| {
                    let key = n
                        .code
                        .clone()
                        .or_else(|| n.naam.clone())
                        .unwrap_or_else(|| "?".into());
                    let i = *owner_index.entry(key).or_insert_with(|| {
                        c.owners.push(Owner {
                            code: n.code.clone(),
                            naam: n.naam.clone(),
                            website: n.website.clone(),
                            ..Owner::default()
                        });
                        u32_of(c.owners.len() - 1)
                    });
                    let o = &mut c.owners[i as usize];
                    o.betrokken |= n.betrokken;
                    for t in &n.themas {
                        if !o.themas.contains(t) {
                            o.themas.push(t.clone());
                        }
                    }
                    for k in &n.contacts {
                        if !o.contacts.contains(k) {
                            o.contacts.push(k.clone());
                        }
                    }
                    if !o.leveringen.contains(&klic) {
                        o.leveringen.push(klic.clone());
                    }
                    if n.betrokken && !n.geleverd {
                        o.niet_geleverd.push(klic.clone());
                    }
                    if n.eis_voorzorgsmaatregel {
                        o.eis_voorzorgsmaatregel.push(klic.clone());
                    }
                    if o.website.is_none() {
                        o.website.clone_from(&n.website);
                    }
                    i
                })
                .collect();
            for f in &s.map.features {
                let key = (
                    f.kind.code().to_string(),
                    s.lev.features[f.feature].class.clone(),
                    f.thema.clone(),
                );
                let i = *layer_index.entry(key.clone()).or_insert_with(|| {
                    c.layers.push(key);
                    u32_of(c.layers.len() - 1)
                });
                c.layer_of.push(i);
                c.subtype_of.push(f.subtype.as_ref().map_or(u32::MAX, |st| {
                    *subtype_index.entry(st.clone()).or_insert_with(|| {
                        c.subtypes.push(st.clone());
                        u32_of(c.subtypes.len() - 1)
                    })
                }));
                c.owner_of
                    .push(f.netbeheerder.map_or(u32::MAX, |n| mine[n]));
            }
            c.owner_maps.push(mine);
        }
        c.offsets.push(at);
        self.combined = c;
    }

    /// The open leveringen, in order, each [`Session::overview`] of it, and what they share:
    /// the layers with their counts, the subtypes, the netbeheerders, the extent of all and of
    /// their requests, as JSON.
    #[must_use]
    pub fn overview(&self) -> String {
        let c = &self.combined;
        let mut counts = vec![0u64; c.layers.len()];
        for l in &c.layer_of {
            counts[*l as usize] += 1;
        }
        let mut all = None;
        let mut focus = None;
        let leveringen: Vec<Json> = self
            .opened()
            .enumerate()
            .map(|(k, (id, s))| {
                let mut o = s.overview(id);
                all = union(all, serde_json::from_value(o["bounds"].clone()).ok());
                focus = union(focus, serde_json::from_value(o["focus"].clone()).ok());
                let (documents, nets) = s.documents(c.offsets[k], &c.owner_maps[k]);
                o["documents"] = documents;
                o["nets"] = nets;
                o["located"] = s.located(c.offsets[k]);
                o
            })
            .collect();
        json!({
            "format": "openklic-map/2",
            "leveringen": leveringen,
            "layers": c.layers.iter().zip(counts).map(|((kind, class, thema), n)| {
                json!({"kind": kind, "class": class, "thema": thema, "count": n})
            }).collect::<Vec<_>>(),
            "subtypes": c.subtypes,
            "netbeheerders": c.owners.iter().map(|o| json!({
                "code": o.code, "naam": o.naam, "website": o.website, "betrokken": o.betrokken,
                "themas": o.themas, "contacts": o.contacts.iter().map(contact_json).collect::<Vec<_>>(),
                "leveringen": o.leveringen, "nietGeleverd": o.niet_geleverd,
                "eisVoorzorgsmaatregel": o.eis_voorzorgsmaatregel,
            })).collect::<Vec<_>>(),
            "bounds": all,
            "focus": focus.or(all),
        })
        .to_string()
    }

    /// Every drawn position, `x, y` after one another, in RD metres.
    #[must_use]
    pub fn coords(&self) -> Vec<f64> {
        let mut out = Vec::new();
        for (_, s) in self.opened() {
            s.walk(|_, _, line| {
                for p in line {
                    out.push(p.x);
                    out.push(p.y);
                }
            });
        }
        out
    }

    /// The parts, four numbers each: the feature (over all leveringen), the kind of part
    /// (0 point, 1 line, 2 an area's outer ring, 3 a hole), its first position and its number of
    /// positions.
    #[must_use]
    pub fn parts(&self) -> Vec<u32> {
        let mut out = Vec::new();
        let mut at = 0u32;
        for (k, (_, s)) in self.opened().enumerate() {
            let offset = self.combined.offsets[k];
            s.walk(|feature, kind, line| {
                let n = u32_of(line.len());
                out.extend_from_slice(&[u32_of(offset + feature), kind, at, n]);
                at = at.saturating_add(n);
            });
        }
        out
    }

    /// Per feature, the index of its layer in the overview's `layers`.
    #[must_use]
    pub fn layers(&self) -> Vec<u32> {
        self.combined.layer_of.clone()
    }

    /// Per feature, its status: 0 in gebruik, 1 geprojecteerd, 2 buiten gebruik.
    #[must_use]
    pub fn statuses(&self) -> Vec<u8> {
        self.opened()
            .flat_map(|(_, s)| s.map.features.iter())
            .map(|f| match f.status {
                Status::InGebruik => 0,
                Status::Geprojecteerd => 1,
                Status::BuitenGebruik => 2,
            })
            .collect()
    }

    /// Per feature, the index of its subtype in the overview's `subtypes`, or 2^32 - 1.
    #[must_use]
    pub fn subtypes(&self) -> Vec<u32> {
        self.combined.subtype_of.clone()
    }

    /// Per feature, the index of its netbeheerder in the overview's `netbeheerders`, or
    /// 2^32 - 1.
    #[must_use]
    pub fn owners(&self) -> Vec<u32> {
        self.combined.owner_of.clone()
    }

    /// Per feature, the index of its levering in the overview's `leveringen`.
    #[must_use]
    pub fn sources(&self) -> Vec<u32> {
        let c = &self.combined;
        let mut out = Vec::with_capacity(c.layer_of.len());
        for k in 0..c.ids.len() {
            out.extend(std::iter::repeat_n(
                u32_of(k),
                c.offsets[k + 1] - c.offsets[k],
            ));
        }
        out
    }

    /// The labels, as JSON: `[feature, text, rotation, horizontal, vertical]` each, and the
    /// symbols' rotations as `[feature, degrees]`.
    #[must_use]
    pub fn labels(&self) -> String {
        let mut labels = Vec::new();
        let mut rotations = Vec::new();
        for (k, (_, s)) in self.opened().enumerate() {
            let offset = self.combined.offsets[k];
            for (i, f) in s.map.features.iter().enumerate() {
                if let Some(l) = &f.label {
                    labels.push(json!([
                        offset + i,
                        l.text,
                        l.rotation,
                        l.horizontal,
                        l.vertical
                    ]));
                }
                if let Some(r) = f.symbol_rotation {
                    rotations.push(json!([offset + i, r]));
                }
            }
        }
        json!({"labels": labels, "symbolRotations": rotations}).to_string()
    }

    /// One drawn feature in full, as JSON: what the map knows of it (kind, thema, status, its
    /// netbeheerder, its levering) and its record as the reading crate has it, with the records
    /// of the UtilityLinks it is drawn along and of its Utiliteitsnet.
    #[must_use]
    pub fn feature(&self, index: u32) -> String {
        let c = &self.combined;
        let index = index as usize;
        let Some(k) = (0..c.ids.len()).find(|k| index >= c.offsets[*k] && index < c.offsets[k + 1])
        else {
            return "null".into();
        };
        let Some(s) = self.sessions[c.ids[k] as usize].as_ref() else {
            return "null".into();
        };
        let f = &s.map.features[index - c.offsets[k]];
        let record = &s.lev.features[f.feature];
        let by_id: HashMap<&str, usize> = s
            .lev
            .features
            .iter()
            .enumerate()
            .filter_map(|(i, f)| f.id.as_deref().map(|id| (id, i)))
            .collect();
        let links: Vec<Json> = record
            .all("link")
            .filter_map(|p| p.href())
            .filter_map(|h| by_id.get(h))
            .map(|i| serde_json::to_value(&s.lev.features[*i]).unwrap_or(Json::Null))
            .collect();
        let net = f
            .net
            .map(|n| serde_json::to_value(&s.lev.features[n]).unwrap_or(Json::Null));
        // The UtilityLinks it names that give no line: not in the levering, or without a
        // geometry. What is drawn of the feature is short of them.
        let missing_links: Vec<&str> = record
            .all("link")
            .filter_map(|p| p.href())
            .filter(|h| {
                by_id
                    .get(h)
                    .is_none_or(|i| !has_geometry(&s.lev.features[*i].properties))
            })
            .collect();
        // Why its positions, or those of the UtilityLinks it is drawn along, may not be where
        // the netbeheerder meant them (the report's doubtful positions, Kadaster's rules).
        let own_ids: Vec<&str> = record
            .id
            .as_deref()
            .into_iter()
            .chain(record.all("link").filter_map(|p| p.href()))
            .collect();
        let doubtful: Vec<&str> = s
            .lev
            .report
            .doubtful_positions
            .iter()
            .filter(|d| d.id.as_deref().is_some_and(|id| own_ids.contains(&id)))
            .map(|d| d.message.as_str())
            .collect();
        json!({
            "index": index, "levering": c.ids[k],
            "klicnummer": s.map.melding.klicnummer,
            "class": record.class, "id": record.id,
            "kind": f.kind.code(), "thema": f.thema, "status": f.status.code(),
            // The status as the levering gives it (`functional`, `disused`), or null: the page
            // names the ones it knows and shows any other as it is.
            "statusCode": f.status_code,
            "missingLinks": missing_links,
            "doubtful": doubtful,
            "subtype": f.subtype,
            "netbeheerder": f.netbeheerder.map(|n| netbeheerder_json(&s.map.netbeheerders[n])),
            "record": serde_json::to_value(record).unwrap_or(Json::Null),
            "links": links,
            "net": net,
        })
        .to_string()
    }

    /// A levering as the reading crate's JSON, for download.
    #[must_use]
    pub fn records(&self, id: u32) -> String {
        self.session(id)
            .map_or_else(String::new, |s| to_json(&s.lev))
    }

    /// These leveringen (all open ones when none are named) as a GeoPackage for QGIS, styled in
    /// `look`: `clean` (the page's, also when absent or unknown) or `pmkl`. Every download takes
    /// `details`: whether the dimensions, texts and detail places go in.
    ///
    /// # Errors
    /// SQLite failed.
    pub fn geopackage(
        &self,
        ids: Vec<u32>,
        look: Option<String>,
        details: bool,
    ) -> Result<Vec<u8>, JsValue> {
        self.with_sources(&ids, details, |s| {
            openklic_export::geopackage(s, look_of(look.as_deref()))
        })
        .map_err(|e| fail(&e))
    }

    /// For QGIS: a zip with the GeoPackage and a project that opens it, styled in `look`, each
    /// object's documents in its form, named `name` as the download is (`<name>.gpkg`,
    /// `<name>.qgs`).
    ///
    /// # Errors
    /// SQLite or the zip failed.
    pub fn qgis(
        &self,
        ids: Vec<u32>,
        look: Option<String>,
        details: bool,
        name: &str,
    ) -> Result<Vec<u8>, JsValue> {
        self.with_sources(&ids, details, |s| {
            openklic_export::qgis(s, name, look_of(look.as_deref()))
        })
        .map_err(|e| fail(&e))
    }

    /// For ArcGIS Pro: a zip with the GeoPackage and its layer file, styled in `look`, named
    /// `name` as the download is (`<name>.gpkg`, `<name>.lyrx`).
    ///
    /// # Errors
    /// SQLite or the zip failed.
    pub fn arcgis(
        &self,
        ids: Vec<u32>,
        look: Option<String>,
        details: bool,
        name: &str,
    ) -> Result<Vec<u8>, JsValue> {
        self.with_sources(&ids, details, |s| {
            openklic_export::arcgis(s, name, look_of(look.as_deref()))
        })
        .map_err(|e| fail(&e))
    }

    /// As shapefiles: a zip with a shapefile per layer, its QGIS style beside it, one ArcGIS
    /// Pro layer file for them all (`<name>.lyrx`, named as the download is), and a note,
    /// styled in `look`.
    ///
    /// # Errors
    /// The zip failed.
    pub fn shapefile(
        &self,
        ids: Vec<u32>,
        look: Option<String>,
        details: bool,
        name: &str,
    ) -> Result<Vec<u8>, JsValue> {
        self.with_sources(&ids, details, |s| {
            openklic_export::shapefile(s, name, look_of(look.as_deref()))
        })
        .map_err(|e| fail(&e))
    }

    /// As a DXF drawing for CAD, styled in `look`.
    #[must_use]
    pub fn dxf(&self, ids: Vec<u32>, look: Option<String>, details: bool) -> Vec<u8> {
        self.with_sources(&ids, details, |s| {
            openklic_export::dxf::dxf(s, look_of(look.as_deref())).into_bytes()
        })
    }

    /// These leveringen each in a file of its own, named as the levering, together in one zip:
    /// `format` is `geopackage`, `arcgis`, `shapefile` or `dxf` (or any other code
    /// [`openklic_export::Format`] knows), styled in `look` where it carries a style.
    ///
    /// # Errors
    /// An unknown format, or SQLite or the zip failed.
    pub fn separately(
        &self,
        ids: Vec<u32>,
        format: &str,
        look: Option<String>,
        details: bool,
    ) -> Result<Vec<u8>, JsValue> {
        let format = openklic_export::Format::from_code(format)
            .ok_or_else(|| fail(&format!("unknown format {format}")))?;
        self.with_sources(&ids, details, |s| {
            openklic_export::separately(s, format, look_of(look.as_deref()))
        })
        .map_err(|e| fail(&e))
    }

    /// Starts a download with the documents' files: `contents` is `documenten` (the files
    /// alone), `geopackage`, `qgis` or `arcgis` (that download with a folder `documenten` beside the
    /// GeoPackage); each levering in a folder of its own when `apart`; the files as the
    /// documents viewer groups them when `organised`, else as the levering has them; together,
    /// the GeoPackage, project and layer file are named `name` as the download is. Writes the
    /// GeoPackages at once (take them with [`DocumentsDownload::take`]); then add each
    /// levering's zip.
    ///
    /// # Errors
    /// An unknown `contents`, or SQLite or the zip failed.
    // The page's choices come as plain arguments: a struct across wasm-bindgen would need a
    // class of its own on the JavaScript side.
    #[allow(clippy::too_many_arguments)]
    pub fn documents_download(
        &self,
        ids: Vec<u32>,
        contents: &str,
        look: Option<String>,
        apart: bool,
        organised: bool,
        details: bool,
        name: &str,
    ) -> Result<DocumentsDownload, JsValue> {
        let contents = openklic_export::Contents::from_code(contents)
            .ok_or_else(|| fail(&format!("unknown download {contents}")))?;
        let order: Vec<u32> = self
            .opened()
            .filter(|(id, _)| ids.is_empty() || ids.contains(id))
            .map(|(id, _)| id)
            .collect();
        let outbox = Rc::new(RefCell::new(Outbox {
            buf: Vec::new(),
            parts: js_sys::Array::new(),
        }));
        let how = openklic_export::bundle::Options {
            contents,
            look: look_of(look.as_deref()),
            apart,
            organised,
        };
        let bundle = self
            .with_sources(&ids, details, |s| {
                openklic_export::Bundle::new(s, name, how, Sink(Rc::clone(&outbox)))
            })
            .map_err(|e| fail(&e))?;
        Ok(DocumentsDownload {
            bundle: Some(bundle),
            outbox,
            ids: order,
        })
    }
}

impl Workspace {
    /// [`Workspace::open`] without JavaScript: the error, or None when the levering is open
    /// already.
    fn add(&mut self, zip: Vec<u8>) -> Result<u32, Option<ReadError>> {
        let lev = read_zip(&zip, &Limits::default()).map_err(Some)?;
        let map = openklic_layers::map(&lev);
        let session = Session { lev, map };
        let klic = session.klic();
        if klic.0.is_some() && self.sessions.iter().flatten().any(|s| s.klic() == klic) {
            return Err(None);
        }
        self.sessions.push(Some(session));
        Ok(u32_of(self.sessions.len() - 1))
    }

    fn session(&self, id: u32) -> Option<&Session> {
        self.sessions.get(id as usize).and_then(Option::as_ref)
    }

    /// The open leveringen with their ids, in the order the combined tables have them.
    fn opened(&self) -> impl Iterator<Item = (u32, &Session)> {
        self.combined
            .ids
            .iter()
            .filter_map(|id| self.session(*id).map(|s| (*id, s)))
    }

    /// These leveringen (all open ones when none are named) as the export takes them; without
    /// `details`, leaving out the dimensions, texts and detail places ([`openklic_export::DETAILS`]).
    fn with_sources<T>(
        &self,
        ids: &[u32],
        details: bool,
        f: impl FnOnce(&[openklic_export::Source<'_>]) -> T,
    ) -> T {
        let leave_out = if details {
            &[]
        } else {
            openklic_export::DETAILS
        };
        let sources: Vec<openklic_export::Source<'_>> = self
            .opened()
            .filter(|(id, _)| ids.is_empty() || ids.contains(id))
            .map(|(_, s)| openklic_export::Source {
                levering: &s.lev,
                map: &s.map,
                leave_out,
            })
            .collect();
        f(&sources)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn synthetic_zip(volgnummer: &str) -> Vec<u8> {
        synthetic_zip_edited(volgnummer, |g| g)
    }

    /// The synthetic levering, its GML changed by `edit` first.
    fn synthetic_zip_edited(volgnummer: &str, edit: impl Fn(String) -> String) -> Vec<u8> {
        use std::io::Write;
        let gml = std::fs::read_to_string(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../imkl/tests/data/99S0000001_1/GI_gebiedsinformatielevering_99S0000001_1_V2.xml"
        ))
        .expect("the synthetic levering");
        let gml = edit(gml).replace(
            "<imkl:leveringsvolgnummer>1</imkl:leveringsvolgnummer>",
            &format!("<imkl:leveringsvolgnummer>{volgnummer}</imkl:leveringsvolgnummer>"),
        );
        let mut w = zip::ZipWriter::new(Cursor::new(Vec::new()));
        let opts = zip::write::SimpleFileOptions::default();
        w.start_file(
            "99S0000001_1/GI_gebiedsinformatielevering_99S0000001_1_V2.xml",
            opts,
        )
        .unwrap();
        w.write_all(gml.as_bytes()).unwrap();
        w.start_file("99S0000001_1/bronnen/KL9999/brief.pdf", opts)
            .unwrap();
        w.write_all(b"%PDF-1.4 synthetic").unwrap();
        w.finish().unwrap().into_inner()
    }

    #[test]
    fn the_buffers_agree_and_the_overview_parses() {
        let mut ws = Workspace::new();
        let id = ws.add(synthetic_zip("1")).unwrap();
        ws.combine();
        let coords = ws.coords();
        let parts = ws.parts();
        assert_eq!(parts.len() % 4, 0);
        let last = &parts[parts.len() - 4..];
        assert_eq!(((last[2] + last[3]) * 2) as usize, coords.len());
        assert_eq!(ws.layers().len(), ws.statuses().len());
        assert_eq!(ws.sources().len(), ws.statuses().len());
        let o: Json = serde_json::from_str(&ws.overview()).unwrap();
        assert_eq!(o["leveringen"][0]["melding"]["klicnummer"], "99S0000001");
        assert_eq!(
            o["leveringen"][0]["drawn"].as_u64().unwrap() as usize,
            ws.layers().len()
        );
        assert!(o["focus"].is_array());
        // The documents: the letter is in the zip, the drawing on the net is not.
        let docs = o["leveringen"][0]["documents"].as_array().unwrap();
        let named = |n: &str| docs.iter().find(|d| d["name"] == n).unwrap();
        assert_eq!(
            named("brief.pdf")["entry"],
            "99S0000001_1/bronnen/KL9999/brief.pdf"
        );
        assert_eq!(named("brief.pdf")["owner"], 0);
        let drawing = named("huisaansluiting1.pdf");
        assert!(drawing["entry"].is_null(), "not in the zip: {drawing}");
        assert_eq!(drawing["net"], "nl.imkl-KL9999.net1");
        // The drawing is drawn itself, and names itself.
        let drawn = drawing["objects"][0].as_u64().unwrap() as u32;
        let f: Json = serde_json::from_str(&ws.feature(drawn)).unwrap();
        assert_eq!(f["class"], "ExtraDetailinfo");
        assert_eq!(
            o["leveringen"][0]["nets"]["nl.imkl-KL9999.net1"]["thema"],
            "laagspanning"
        );
        let f: Json = serde_json::from_str(&ws.feature(0)).unwrap();
        assert!(f["record"]["class"].is_string());
        assert_eq!(f["levering"], id);
        let l: Json = serde_json::from_str(&ws.labels()).unwrap();
        assert!(!l["labels"].as_array().unwrap().is_empty());
        assert_eq!(
            unpack(&synthetic_zip("1"), "99S0000001_1/bronnen/KL9999/brief.pdf").unwrap(),
            b"%PDF-1.4 synthetic"
        );
        assert_eq!(
            &ws.geopackage(vec![], None, true).unwrap()[..15],
            b"SQLite format 3"
        );
    }

    #[test]
    fn the_report_s_objects_are_located_on_the_map() {
        // The second levering's cable names a link that is not there: drawn short, and found
        // at its index over both leveringen, past the first one's features.
        let mut ws = Workspace::new();
        ws.add(synthetic_zip("1")).unwrap();
        ws.add(synthetic_zip_edited("2", |g| {
            g.replace("xlink:href=\"nl.imkl-KL9999.ul2\"", "xlink:href=\"weg2\"")
        }))
        .unwrap();
        ws.combine();
        let o: Json = serde_json::from_str(&ws.overview()).unwrap();
        // The first one's Overig holds an arc, which is not read; what else it holds is drawn.
        let first = &o["leveringen"][0];
        let overig = first["report"]["issues"][0]["id"].as_str().unwrap();
        let at = first["located"][overig].as_u64().unwrap() as u32;
        let f: Json = serde_json::from_str(&ws.feature(at)).unwrap();
        assert_eq!(f["id"], overig);
        assert_eq!(f["levering"], 0);
        let second = &o["leveringen"][1];
        let cable = second["partialLine"][0]["id"].as_str().unwrap();
        let at = second["located"][cable]
            .as_u64()
            .expect("the short cable is drawn") as u32;
        let f: Json = serde_json::from_str(&ws.feature(at)).unwrap();
        assert_eq!(f["id"], cable);
        assert_eq!(f["levering"], 1);
    }

    #[test]
    fn two_leveringen_share_layers_and_netbeheerders() {
        let mut ws = Workspace::new();
        let a = ws.add(synthetic_zip("1")).unwrap();
        let b = ws.add(synthetic_zip("2")).unwrap();
        ws.combine();
        let one = {
            let mut solo = Workspace::new();
            solo.add(synthetic_zip("1")).unwrap();
            solo.combine();
            solo
        };
        assert_eq!(ws.layers().len(), 2 * one.layers().len());
        let o: Json = serde_json::from_str(&ws.overview()).unwrap();
        let o1: Json = serde_json::from_str(&one.overview()).unwrap();
        assert_eq!(
            o["layers"].as_array().unwrap().len(),
            o1["layers"].as_array().unwrap().len()
        );
        assert_eq!(
            o["netbeheerders"].as_array().unwrap().len(),
            o1["netbeheerders"].as_array().unwrap().len(),
            "one netbeheerder per code"
        );
        let sources = ws.sources();
        assert_eq!(
            sources.iter().filter(|s| **s == 1).count(),
            one.layers().len()
        );
        // The second levering's first feature is found as its own.
        let f: Json = serde_json::from_str(&ws.feature(u32_of(one.layers().len()))).unwrap();
        assert_eq!(f["levering"], b);
        // The same levering twice is refused.
        assert!(matches!(ws.add(synthetic_zip("1")), Err(None)));
        ws.close(a);
        ws.combine();
        assert_eq!(ws.layers().len(), one.layers().len());
        assert_eq!(
            ws.with_sources(&[], true, openklic_export::file_name),
            "99S0000001_2"
        );
    }
}
