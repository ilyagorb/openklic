//! The leveringen as layers, the division every format shares.
//!
//! A layer is an IMKL class with something to draw. A class whose features hold one kind of
//! geometry (points, lines or areas) is one layer, named after the class; a class that holds more
//! than one kind is a layer per kind, `<class>_punt`, `<class>_lijn`, `<class>_vlak`, because QGIS
//! and ArcGIS take one kind per layer (QGIS splits a mixed GeoPackage table itself, and then
//! cannot style the parts; ArcGIS does not show it). A feature with a point and a line is in both.
//!
//! The columns are the joins the map makes, then every property of the records, flattened:
//! a codelist value is its code (`functional`), a reference the `gml:id` it names, a unit goes in
//! a `…_uom` column beside its value, a nil is empty. Nested properties are joined with `_`, the
//! name of a wrapped IMKL object left out (`inspireId_localId`); a repeated one is numbered
//! (`link`, `link_2`). A property whose name is one of the joins is prefixed `imkl_`.

use std::collections::{BTreeMap, BTreeSet, HashMap};

use openklic_imkl::{Feature, Geometry, Pos, Property, Value};
use openklic_layers::{Kind, MapFeature, code, code_of_uom};

use crate::Source;

/// The columns the map's joins add, before the record's own.
pub const JOINED: [&str; 6] = [
    "gml_id",
    "levering",
    "thema",
    "netbeheerder",
    "netbeheerder_naam",
    "status",
];

/// The kinds of geometry a layer holds one of.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Shape {
    Point,
    Line,
    Area,
}

impl Shape {
    fn of(g: &Geometry) -> Option<Self> {
        match g {
            Geometry::Point(_) | Geometry::MultiPoint(_) => Some(Self::Point),
            Geometry::LineString(_) | Geometry::MultiLineString(_) => Some(Self::Line),
            Geometry::Polygon(_) | Geometry::MultiPolygon(_) => Some(Self::Area),
            Geometry::Envelope(..) => None,
        }
    }

    /// The suffix of a layer of this kind, for a class with more than one.
    #[must_use]
    pub fn suffix(self) -> &'static str {
        match self {
            Self::Point => "punt",
            Self::Line => "lijn",
            Self::Area => "vlak",
        }
    }
}

/// A feature's geometry of one kind: its points, its lines, or its polygons (each its rings,
/// the outer first).
#[derive(Debug, Default)]
pub struct Parts {
    pub points: Vec<Pos>,
    pub lines: Vec<Vec<Pos>>,
    pub polygons: Vec<Vec<Vec<Pos>>>,
}

impl Parts {
    /// The parts of a feature that are of this kind.
    #[must_use]
    pub fn of(f: &MapFeature, shape: Shape) -> Self {
        let mut p = Self::default();
        for s in &f.shapes {
            if Shape::of(&s.geometry) != Some(shape) {
                continue;
            }
            match &s.geometry {
                Geometry::Point(x) => p.points.push(*x),
                Geometry::MultiPoint(xs) => p.points.extend(xs),
                Geometry::LineString(l) => p.lines.push(l.clone()),
                Geometry::MultiLineString(ls) => p.lines.extend(ls.iter().cloned()),
                Geometry::Polygon(r) => p.polygons.push(r.clone()),
                Geometry::MultiPolygon(ps) => p.polygons.extend(ps.iter().cloned()),
                Geometry::Envelope(..) => {}
            }
        }
        p
    }

    /// Every position, in order.
    pub fn positions(&self) -> impl Iterator<Item = &Pos> {
        self.points
            .iter()
            .chain(self.lines.iter().flatten())
            .chain(self.polygons.iter().flatten().flatten())
    }

    /// `[min x, min y, max x, max y]`, or None when there is no position.
    #[must_use]
    pub fn bounds(&self) -> Option<[f64; 4]> {
        let mut b = [
            f64::INFINITY,
            f64::INFINITY,
            f64::NEG_INFINITY,
            f64::NEG_INFINITY,
        ];
        for p in self.positions() {
            b[0] = b[0].min(p.x);
            b[1] = b[1].min(p.y);
            b[2] = b[2].max(p.x);
            b[3] = b[3].max(p.y);
        }
        b[0].is_finite().then_some(b)
    }
}

/// A feature of a layer: which levering it is from, and the map's feature.
#[derive(Debug, Clone, Copy)]
pub struct Row<'a> {
    pub source: usize,
    pub feature: &'a MapFeature,
}

/// One layer.
#[derive(Debug)]
pub struct Table<'a> {
    /// `Elektriciteitskabel`, or `Maatvoering_lijn` for a class with more than one kind.
    pub name: String,
    pub class: &'a str,
    pub shape: Shape,
    /// The kind the map draws it as (of its first feature: a class is one kind but for
    /// `Overig`, a cable when it has a line of its own).
    pub kind: Kind,
    /// `POINT` when every feature is one point, else `MULTIPOINT`, `MULTILINESTRING` or
    /// `MULTIPOLYGON`.
    pub geometry_type: &'static str,
    /// Whether any position has a height.
    pub z: bool,
    /// The record's own columns, after [`JOINED`].
    pub columns: Vec<String>,
    /// A column's index in `columns`, by its name in lower case (SQLite and the GIS programs
    /// take `Label` and `label` for the same column).
    index: HashMap<String, usize>,
    pub rows: Vec<Row<'a>>,
}

/// The layers of these leveringen, by class name, then by kind (points, lines, areas).
#[must_use]
pub fn tables<'a>(sources: &[Source<'a>]) -> Vec<Table<'a>> {
    let mut by_class: BTreeMap<&'a str, Vec<Row<'a>>> = BTreeMap::new();
    for (s, src) in sources.iter().enumerate() {
        for f in src
            .map
            .features
            .iter()
            .filter(|f| !src.leave_out.contains(&f.kind))
        {
            by_class
                .entry(src.levering.features[f.feature].class.as_str())
                .or_default()
                .push(Row {
                    source: s,
                    feature: f,
                });
        }
    }
    let mut out = Vec::new();
    for (class, rows) in by_class {
        let shapes: BTreeSet<Shape> = rows
            .iter()
            .flat_map(|r| {
                r.feature
                    .shapes
                    .iter()
                    .filter_map(|s| Shape::of(&s.geometry))
            })
            .collect();
        let split = shapes.len() > 1;
        for shape in shapes {
            let mine: Vec<Row<'a>> = rows
                .iter()
                .filter(|r| {
                    r.feature
                        .shapes
                        .iter()
                        .any(|s| Shape::of(&s.geometry) == Some(shape))
                })
                .copied()
                .collect();
            let mut single = true;
            let mut z = false;
            let mut columns = Vec::new();
            let mut index = HashMap::new();
            for r in &mine {
                let parts = Parts::of(r.feature, shape);
                single &= parts.points.len() == 1;
                z |= parts.positions().any(|p| p.z.is_some());
                let record = &sources[r.source].levering.features[r.feature.feature];
                for (c, _) in own_columns(record) {
                    let key = c.to_ascii_lowercase();
                    if let std::collections::hash_map::Entry::Vacant(e) = index.entry(key) {
                        e.insert(columns.len());
                        columns.push(c);
                    }
                }
            }
            let geometry_type = match shape {
                Shape::Point if single => "POINT",
                Shape::Point => "MULTIPOINT",
                Shape::Line => "MULTILINESTRING",
                Shape::Area => "MULTIPOLYGON",
            };
            out.push(Table {
                name: if split {
                    format!("{class}_{}", shape.suffix())
                } else {
                    class.to_string()
                },
                class,
                shape,
                kind: mine.first().map_or(Kind::Overig, |r| r.feature.kind),
                geometry_type,
                z,
                columns,
                index,
                rows: mine,
            });
        }
    }
    out
}

impl Table<'_> {
    /// `[min x, min y, max x, max y]` of the layer's geometry, or None when it has none.
    #[must_use]
    pub fn bounds(&self) -> Option<[f64; 4]> {
        self.rows
            .iter()
            .filter_map(|r| Parts::of(r.feature, self.shape).bounds())
            .reduce(|a, b| {
                [
                    a[0].min(b[0]),
                    a[1].min(b[1]),
                    a[2].max(b[2]),
                    a[3].max(b[3]),
                ]
            })
    }

    /// Every column: the joins, then the record's own.
    pub fn all_columns(&self) -> impl Iterator<Item = &str> {
        JOINED
            .iter()
            .copied()
            .chain(self.columns.iter().map(String::as_str))
    }

    /// Whether the layer has this column (in any case).
    #[must_use]
    pub fn has(&self, column: &str) -> bool {
        JOINED.contains(&column) || self.index.contains_key(&column.to_ascii_lowercase())
    }

    /// A row's values, one per column of [`Table::all_columns`]: None where its record has
    /// no such property or gives it as nil.
    #[must_use]
    pub fn values(&self, sources: &[Source<'_>], row: &Row<'_>) -> Vec<Option<String>> {
        let mut values = vec![None; JOINED.len() + self.columns.len()];
        for (i, v) in joined(sources, row).into_iter().enumerate() {
            values[i] = v;
        }
        let record = &sources[row.source].levering.features[row.feature.feature];
        for (c, v) in own_columns(record) {
            if let Some(&i) = self.index.get(&c.to_ascii_lowercase()) {
                values[JOINED.len() + i] = v;
            }
        }
        values
    }

    /// A row's values as its record has them: the joins, then the record's own columns, each
    /// only if the record has it (a nil as None). For formats where a missing value and a nil
    /// differ (GeoJSON).
    #[must_use]
    pub fn present(&self, sources: &[Source<'_>], row: &Row<'_>) -> Vec<(String, Option<String>)> {
        let mut out: Vec<(String, Option<String>)> = JOINED
            .iter()
            .map(|c| (*c).to_string())
            .zip(joined(sources, row))
            .filter(|(_, v)| v.is_some())
            .collect();
        let record = &sources[row.source].levering.features[row.feature.feature];
        out.extend(own_columns(record));
        out
    }
}

/// The joins of a row, in the order of [`JOINED`].
fn joined(sources: &[Source<'_>], row: &Row<'_>) -> [Option<String>; 6] {
    let src = &sources[row.source];
    let record = &src.levering.features[row.feature.feature];
    let owner = row.feature.netbeheerder.map(|n| &src.map.netbeheerders[n]);
    [
        record.id.clone(),
        src.levering(),
        row.feature.thema.clone(),
        owner.and_then(|o| o.code.clone()),
        owner.and_then(|o| o.naam.clone()),
        row.feature.status_code.clone(),
    ]
}

/// A column name SQLite and every GIS take: letters, digits and `_`.
fn column_name(path: &str) -> String {
    let mut s: String = path
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || c == '_' {
                c
            } else {
                '_'
            }
        })
        .collect();
    if s.is_empty() || s.starts_with(|c: char| c.is_ascii_digit()) {
        s.insert(0, '_');
    }
    s
}

/// A property's values as columns: `(column, value)` in order, nested ones joined with `_`.
fn flatten(props: &[Property], prefix: &str, out: &mut Vec<(String, Option<String>)>) {
    for p in props {
        let name = if prefix.is_empty() {
            p.name.clone()
        } else {
            format!("{prefix}_{}", p.name)
        };
        match &p.value {
            Value::Text(t) => {
                out.push((name.clone(), Some(t.clone())));
                if let Some(u) = &p.uom {
                    out.push((format!("{name}_uom"), Some(code_of_uom(u).to_string())));
                }
            }
            Value::Href(h) => {
                let v = if h.contains("://") {
                    code(h).to_string()
                } else {
                    h.clone()
                };
                out.push((name, Some(v)));
            }
            Value::Nil(_) => {
                out.push((name.clone(), None));
                if p.uom.is_some() {
                    out.push((format!("{name}_uom"), None));
                }
            }
            Value::Elements(e) => {
                // A property wrapping one IMKL object (`organisatie` / `Organisatie`) leaves the
                // object's name out: `organisatie_naam`, not `organisatie_Organisatie_naam`.
                let inner = match e.as_slice() {
                    [only]
                        if only.name.starts_with(char::is_uppercase)
                            && matches!(only.value, Value::Elements(_)) =>
                    {
                        only.elements()
                    }
                    _ => e.as_slice(),
                };
                flatten(inner, &name, out);
            }
            Value::Geometry(_) | Value::Unreadable(_) => {}
        }
    }
}

/// The columns of a record, a repeated one numbered (`link`, `link_2`), one named like a join
/// prefixed `imkl_`.
pub(crate) fn own_columns(record: &Feature) -> Vec<(String, Option<String>)> {
    let mut raw = Vec::new();
    flatten(&record.properties, "", &mut raw);
    let mut seen: HashMap<String, usize> = HashMap::new();
    raw.into_iter()
        .map(|(name, v)| {
            let base = column_name(&name);
            let n = seen.entry(base.to_ascii_lowercase()).or_default();
            *n += 1;
            let col = if *n == 1 { base } else { format!("{base}_{n}") };
            let col = if JOINED.iter().any(|j| j.eq_ignore_ascii_case(&col)) {
                format!("imkl_{col}")
            } else {
                col
            };
            (col, v)
        })
        .collect()
}
