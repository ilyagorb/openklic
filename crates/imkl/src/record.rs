//! The records: a levering's features as IMKL has them, before anything is interpreted.
//!
//! A feature is its class, its `gml:id` and its child elements in document order. Nothing is
//! renamed, resolved, converted or dropped: a codelist value stays the URL the delivery gives, a
//! reference stays the id it names, a quantity keeps its unit as written. What a value *means* is
//! the business of whoever reads the records (in OpenKLIC, `openklic-layers`); keeping that out
//! of here is what lets any program share this crate.
//!
//! The one interpretation is geometry: a child element that is a GML geometry is parsed into
//! [`Geometry`], because every reader needs the coordinates and none should parse GML twice.

use std::collections::HashMap;

/// One position in metres: RD easting and northing, and a NAP height when the delivery gives one
/// (EPSG:7415 or `srsDimension="3"`).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Pos {
    pub x: f64,
    pub y: f64,
    pub z: Option<f64>,
}

/// A GML geometry. Rings are kept closed, as GML and GeoJSON both write them.
#[derive(Debug, Clone, PartialEq)]
pub enum Geometry {
    Point(Pos),
    /// A `LineString`, or a `Curve` whose segments are joined in order (a point shared by two
    /// segments appears once).
    LineString(Vec<Pos>),
    /// The exterior ring, then each interior ring.
    Polygon(Vec<Vec<Pos>>),
    MultiPoint(Vec<Pos>),
    MultiLineString(Vec<Vec<Pos>>),
    MultiPolygon(Vec<Vec<Vec<Pos>>>),
    /// A `gml:Envelope`: the lower and upper corner.
    Envelope(Pos, Pos),
}

impl Geometry {
    /// The GeoJSON type name, and `Envelope` for an envelope.
    #[must_use]
    pub fn type_name(&self) -> &'static str {
        match self {
            Self::Point(_) => "Point",
            Self::LineString(_) => "LineString",
            Self::Polygon(_) => "Polygon",
            Self::MultiPoint(_) => "MultiPoint",
            Self::MultiLineString(_) => "MultiLineString",
            Self::MultiPolygon(_) => "MultiPolygon",
            Self::Envelope(..) => "Envelope",
        }
    }

    /// How many positions [`Geometry::positions`] gives, without gathering them.
    pub(crate) fn positions_count(&self) -> usize {
        match self {
            Self::Point(_) => 1,
            Self::LineString(l) | Self::MultiPoint(l) => l.len(),
            Self::Polygon(rings) | Self::MultiLineString(rings) => rings.iter().map(Vec::len).sum(),
            Self::MultiPolygon(polys) => polys.iter().flatten().map(Vec::len).sum(),
            Self::Envelope(..) => 2,
        }
    }

    /// Every position, in order.
    #[must_use]
    pub fn positions(&self) -> Vec<Pos> {
        match self {
            Self::Point(p) => vec![*p],
            Self::LineString(l) | Self::MultiPoint(l) => l.clone(),
            Self::Polygon(rings) | Self::MultiLineString(rings) => rings.concat(),
            Self::MultiPolygon(polys) => polys.iter().flat_map(|p| p.concat()).collect(),
            Self::Envelope(a, b) => vec![*a, *b],
        }
    }
}

/// A geometry and the coordinate system its `srsName` named (or inherited).
#[derive(Debug, Clone, PartialEq)]
pub struct Shape {
    /// 28992 (RD New) or 7415 (RD New + NAP height); `None` when no `srsName` was given.
    pub epsg: Option<u32>,
    pub geometry: Geometry,
}

/// What one child element holds.
#[derive(Debug, Clone, PartialEq)]
pub enum Value {
    /// The text of an element without element children, exactly as written (entities decoded,
    /// whitespace kept). Empty for `<a/>` and `<a></a>`.
    Text(String),
    /// An `xlink:href`: a codelist URL, or the `gml:id` of another feature (a leading `#` removed).
    Href(String),
    /// `xsi:nil="true"`, with its `nilReason` if one is given.
    Nil(Option<String>),
    /// A GML geometry element, parsed.
    Geometry(Shape),
    /// A GML geometry element that could not be read; the message says why. The feature is kept,
    /// and the problem is also in the report's issues.
    Unreadable(String),
    /// Element children, in order: an IMKL property that wraps an object
    /// (`organisatie` / `Organisatie` / `naam`) or groups values.
    Elements(Vec<Property>),
}

/// One child element: its local name, what it holds, and the attributes that qualify it.
#[derive(Debug, Clone, PartialEq)]
pub struct Property {
    /// The local name, without prefix: `currentStatus`, `inNetwork`, `Organisatie`.
    pub name: String,
    /// The element's `gml:id`, when it has one.
    pub id: Option<String>,
    /// The `uom` attribute as written (`urn:ogc:def:uom:OGC::mm`), for a measure.
    pub uom: Option<String>,
    pub value: Value,
}

impl Property {
    /// The text, if this is a non-empty text value.
    #[must_use]
    pub fn text(&self) -> Option<&str> {
        match &self.value {
            Value::Text(t) if !t.is_empty() => Some(t),
            _ => None,
        }
    }

    /// The reference, if this is an `xlink:href`.
    #[must_use]
    pub fn href(&self) -> Option<&str> {
        match &self.value {
            Value::Href(h) => Some(h),
            _ => None,
        }
    }

    /// The parsed geometry, if this is one.
    #[must_use]
    pub fn shape(&self) -> Option<&Shape> {
        match &self.value {
            Value::Geometry(s) => Some(s),
            _ => None,
        }
    }

    /// The element children, empty for anything else.
    #[must_use]
    pub fn elements(&self) -> &[Property] {
        match &self.value {
            Value::Elements(e) => e,
            _ => &[],
        }
    }
}

/// One IMKL feature: the element inside a `featureMember`.
#[derive(Debug, Clone, PartialEq)]
pub struct Feature {
    /// The local name of the class: `Elektriciteitskabel`, `UtilityLink`, `Belanghebbende`.
    pub class: String,
    /// `gml:id`.
    pub id: Option<String>,
    /// Every child element, in document order.
    pub properties: Vec<Property>,
}

impl Feature {
    /// The first property with this local name.
    #[must_use]
    pub fn get(&self, name: &str) -> Option<&Property> {
        self.properties.iter().find(|p| p.name == name)
    }

    /// Every property with this local name, in order.
    pub fn all<'s>(&'s self, name: &'s str) -> impl Iterator<Item = &'s Property> + 's {
        self.properties.iter().filter(move |p| p.name == name)
    }

    /// Follows a path of local names through nested elements: `["organisatie", "Organisatie",
    /// "naam"]`. The first match is taken at each step.
    #[must_use]
    pub fn path(&self, names: &[&str]) -> Option<&Property> {
        let (first, rest) = names.split_first()?;
        let mut cur = self.get(first)?;
        for name in rest {
            cur = cur.elements().iter().find(|p| p.name == *name)?;
        }
        Some(cur)
    }
}

/// Everything one KLIC levering holds.
#[derive(Debug, Clone, PartialEq)]
pub struct Levering {
    /// The features of the GML delivery file (`GI_*.xml`), in document order.
    pub features: Vec<Feature>,
    /// The `gml:boundedBy` of the delivery, when it has one.
    pub bounded_by: Option<Shape>,
    /// The `LI_*.xml` leveringsinformatie, read as one record (its root element as the class),
    /// when the levering has one. Deliveries before 2019 (IMKL 1.5) hold nothing else.
    pub leveringsinformatie: Option<Feature>,
    /// The directory the delivery files sit in (`99S0000001_1/`, with the slash; empty at the
    /// root). Relative paths in the GML, such as `bronnen/KL1040/x.pdf`, resolve against it.
    pub package_root: String,
    /// Every file in the levering, `/`-separated, relative to the zip root (or the folder).
    pub entries: Vec<String>,
    pub report: Report,
}

impl Levering {
    /// An index from `gml:id` to the features, built once; for joining references.
    #[must_use]
    pub fn index(&self) -> HashMap<&str, &Feature> {
        self.features
            .iter()
            .filter_map(|f| f.id.as_deref().map(|id| (id, f)))
            .collect()
    }

    /// The features of one class, in order.
    pub fn of_class<'s>(&'s self, class: &'s str) -> impl Iterator<Item = &'s Feature> + 's {
        self.features.iter().filter(move |f| f.class == class)
    }
}

/// A feature or element that could not be read as it stands, and why.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Issue {
    /// The class (local name) of the feature it is in.
    pub class: String,
    /// The feature's `gml:id`, when it has one.
    pub id: Option<String>,
    pub message: String,
}

/// The most issues kept in full; [`Report::issues_total`] is always exact. The same bound holds
/// for [`Report::unresolved_references`].
pub const MAX_ISSUES: usize = 1000;

/// An `xlink:href` naming a `gml:id` that no feature of the levering has.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UnresolvedReference {
    /// The class (local name) of the feature that holds the reference.
    pub class: String,
    /// That feature's `gml:id`, when it has one.
    pub id: Option<String>,
    /// The property holding the reference, as a path of local names (`link`,
    /// `utiliteitsnet`, `aanvrager/Aanvrager/organisatie`).
    pub property: String,
    /// The `gml:id` it names (a leading `#` removed); empty for `xlink:href=""`.
    pub href: String,
}

/// What the reader saw and did. Nothing is passed over without a line here.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Report {
    /// The IMKL version: from the GML root's `schemaLocation` (`2.0.0`, `3.0`), or for a levering
    /// with only leveringsinformatie, its `version` element (`1.5`).
    pub imkl_version: Option<String>,
    /// The GML root's `xsi:schemaLocation`, as written.
    pub schema_location: Option<String>,
    /// The GML root's own `gml:id`.
    pub collection_id: Option<String>,
    /// The GML delivery file that was read, if any.
    pub gml_file: Option<String>,
    /// The leveringsinformatie file that was read, if any.
    pub li_file: Option<String>,
    /// Every feature read, by class.
    pub class_counts: std::collections::BTreeMap<String, u64>,
    /// Attributes that are not kept (anything but `gml:id`, `xlink:href`, `xsi:nil`, `nilReason`,
    /// `uom`, and those a geometry is read from), as `element@attribute`, with how often. On a
    /// feature element itself only its `gml:id` is kept.
    pub attributes_not_kept: std::collections::BTreeMap<String, u64>,
    /// Elements not kept: GML metadata inside a geometry (`description`, `name`, `identifier`,
    /// `metaDataProperty`), as `geometry/element`, with how often.
    pub elements_not_kept: std::collections::BTreeMap<String, u64>,
    /// Elements with text (other than whitespace) beside their child elements, by local name:
    /// mixed content, which IMKL does not use. The text is not kept; the elements are. A
    /// feature element that holds text and no elements is counted here too.
    pub text_not_kept: std::collections::BTreeMap<String, u64>,
    /// Elements of the GML root other than `boundedBy` and the feature members, by local name.
    pub root_elements_not_read: std::collections::BTreeMap<String, u64>,
    /// The first [`MAX_ISSUES`] problems.
    pub issues: Vec<Issue>,
    /// The number of problems, including those beyond the ones kept in `issues`.
    pub issues_total: u64,
    /// The first [`MAX_ISSUES`] references to a `gml:id` the levering does not hold. The
    /// reference itself is kept as it is; a reader that joins on it will find nothing there.
    pub unresolved_references: Vec<UnresolvedReference>,
    /// The number of those, including any beyond the ones kept.
    pub unresolved_references_total: u64,
    /// Every `gml:id` held by more than one feature (or element), with how many hold it: a
    /// reference to it is ambiguous.
    pub duplicate_ids: std::collections::BTreeMap<String, u64>,
    /// The rules Kadaster checks netbeheerders' geometry against ("Toelichting controles
    /// netinformatie KLIC") that this levering's geometries break, checked again: rule (a
    /// stable key such as `exteriorClockwise`) → class → how many geometries break it. The
    /// geometries are kept as read.
    pub geometry_rules: std::collections::BTreeMap<String, std::collections::BTreeMap<String, u64>>,
    /// The first [`MAX_ISSUES`] geometries whose positions may not be where the netbeheerder
    /// meant them, and why: positions far outside the area RD New is defined for, heights read as
    /// positions, an `srsDimension` its `srsName` contradicts. They are read and drawn as
    /// written; a reader of the map should know.
    pub doubtful_positions: Vec<Issue>,
    /// The number of those, including any beyond the ones kept.
    pub doubtful_positions_total: u64,
    /// Plain statements about decisions taken (which file was read when there was a choice).
    pub notes: Vec<String>,
}

impl Report {
    pub(crate) fn issue(&mut self, class: &str, id: Option<&str>, message: String) {
        self.issues_total += 1;
        if self.issues.len() < MAX_ISSUES {
            self.issues.push(Issue {
                class: class.to_string(),
                id: id.map(str::to_string),
                message,
            });
        }
    }

    pub(crate) fn doubtful(&mut self, class: &str, id: Option<&str>, message: String) {
        self.doubtful_positions_total += 1;
        if self.doubtful_positions.len() < MAX_ISSUES {
            self.doubtful_positions.push(Issue {
                class: class.to_string(),
                id: id.map(str::to_string),
                message,
            });
        }
    }

    pub(crate) fn unresolved(&mut self, class: &str, id: Option<&str>, property: &str, href: &str) {
        self.unresolved_references_total += 1;
        if self.unresolved_references.len() < MAX_ISSUES {
            self.unresolved_references.push(UnresolvedReference {
                class: class.to_string(),
                id: id.map(str::to_string),
                property: property.to_string(),
                href: href.to_string(),
            });
        }
    }

    /// Total features read.
    #[must_use]
    pub fn features_read(&self) -> u64 {
        self.class_counts.values().sum()
    }
}
