//! The records as Python dicts and lists, built here rather than decoded from JSON text.
//!
//! The shape is exactly what `json.loads(openklic_imkl::to_json(..))` gives, key for key and in the
//! same order (`json.rs` in the reading crate is the reference; the Python tests compare the two
//! over the synthetic levering and, when `OPENKLIC_CORPUS` is set, the corpus). Handing the
//! records over as text cost more than parsing them: over the corpus, `json.loads` took 1.45 s
//! of `openklic.read`'s 2.9 s.
//!
//! The levering is consumed: each feature's Rust memory is freed as soon as it is converted, so
//! the peak is one copy of the records plus the Python objects, not two. Names, classes,
//! codelist URLs and units repeat thousands of times; each is made into a Python string once and
//! shared (strings are immutable, so a reader cannot tell).

use std::collections::HashMap;

use openklic_imkl::{
    Feature, Geometry, Issue, Levering, Pos, Property, Report, Shape, UnresolvedReference, Value,
};
use pyo3::intern;
use pyo3::prelude::*;
use pyo3::types::{PyDict, PyFloat, PyList, PyString};

/// Builds the Python objects, holding the strings made so far for values that repeat.
pub(crate) struct Builder<'py> {
    py: Python<'py>,
    shared: HashMap<String, Bound<'py, PyString>>,
}

impl<'py> Builder<'py> {
    pub(crate) fn new(py: Python<'py>) -> Self {
        Self {
            py,
            shared: HashMap::new(),
        }
    }

    /// A string that repeats across the levering, made once.
    fn shared(&mut self, s: &str) -> Bound<'py, PyString> {
        if let Some(v) = self.shared.get(s) {
            return v.clone();
        }
        let v = PyString::new(self.py, s);
        self.shared.insert(s.to_owned(), v.clone());
        v
    }

    fn pos(&self, p: &Pos) -> PyResult<Bound<'py, PyList>> {
        let x = PyFloat::new(self.py, p.x);
        let y = PyFloat::new(self.py, p.y);
        match p.z {
            Some(z) => PyList::new(self.py, [x, y, PyFloat::new(self.py, z)]),
            None => PyList::new(self.py, [x, y]),
        }
    }

    fn line(&self, l: &[Pos]) -> PyResult<Bound<'py, PyList>> {
        let items = l
            .iter()
            .map(|p| self.pos(p))
            .collect::<PyResult<Vec<_>>>()?;
        PyList::new(self.py, items)
    }

    fn lines(&self, ls: &[Vec<Pos>]) -> PyResult<Bound<'py, PyList>> {
        let items = ls
            .iter()
            .map(|l| self.line(l))
            .collect::<PyResult<Vec<_>>>()?;
        PyList::new(self.py, items)
    }

    fn shape(&mut self, s: &Shape) -> PyResult<Bound<'py, PyDict>> {
        let py = self.py;
        let d = PyDict::new(py);
        d.set_item(intern!(py, "type"), self.shared(s.geometry.type_name()))?;
        let coordinates = match &s.geometry {
            Geometry::Point(p) => self.pos(p)?,
            Geometry::LineString(l) | Geometry::MultiPoint(l) => self.line(l)?,
            Geometry::Polygon(r) | Geometry::MultiLineString(r) => self.lines(r)?,
            Geometry::MultiPolygon(p) => {
                let items = p
                    .iter()
                    .map(|r| self.lines(r))
                    .collect::<PyResult<Vec<_>>>()?;
                PyList::new(py, items)?
            }
            Geometry::Envelope(a, b) => PyList::new(py, [self.pos(a)?, self.pos(b)?])?,
        };
        d.set_item(intern!(py, "coordinates"), coordinates)?;
        d.set_item(intern!(py, "epsg"), s.epsg)?;
        Ok(d)
    }

    fn property(&mut self, p: Property) -> PyResult<Bound<'py, PyDict>> {
        let py = self.py;
        let d = PyDict::new(py);
        d.set_item(intern!(py, "name"), self.shared(&p.name))?;
        if let Some(id) = p.id {
            d.set_item(intern!(py, "id"), id)?;
        }
        if let Some(u) = p.uom {
            d.set_item(intern!(py, "uom"), self.shared(&u))?;
        }
        match p.value {
            Value::Text(t) => d.set_item(intern!(py, "text"), t)?,
            Value::Href(h) => {
                // A codelist URL repeats; a reference to a feature is nearly unique.
                if h.contains("://") {
                    d.set_item(intern!(py, "href"), self.shared(&h))?;
                } else {
                    d.set_item(intern!(py, "href"), h)?;
                }
            }
            Value::Nil(r) => d.set_item(intern!(py, "nil"), r)?,
            Value::Geometry(s) => d.set_item(intern!(py, "geometry"), self.shape(&s)?)?,
            Value::Unreadable(e) => d.set_item(intern!(py, "unreadable"), e)?,
            Value::Elements(e) => {
                let items = e
                    .into_iter()
                    .map(|c| self.property(c))
                    .collect::<PyResult<Vec<_>>>()?;
                d.set_item(intern!(py, "elements"), PyList::new(py, items)?)?;
            }
        }
        Ok(d)
    }

    fn feature(&mut self, f: Feature) -> PyResult<Bound<'py, PyDict>> {
        let py = self.py;
        let d = PyDict::new(py);
        d.set_item(intern!(py, "class"), self.shared(&f.class))?;
        if let Some(id) = f.id {
            d.set_item(intern!(py, "id"), id)?;
        }
        let props = f
            .properties
            .into_iter()
            .map(|p| self.property(p))
            .collect::<PyResult<Vec<_>>>()?;
        d.set_item(intern!(py, "properties"), PyList::new(py, props)?)?;
        Ok(d)
    }

    fn counts(&self, m: std::collections::BTreeMap<String, u64>) -> PyResult<Bound<'py, PyDict>> {
        let d = PyDict::new(self.py);
        for (k, v) in m {
            d.set_item(k, v)?;
        }
        Ok(d)
    }

    fn issue(&mut self, i: Issue) -> PyResult<Bound<'py, PyDict>> {
        let py = self.py;
        let d = PyDict::new(py);
        d.set_item(intern!(py, "class"), self.shared(&i.class))?;
        d.set_item(intern!(py, "id"), i.id)?;
        d.set_item(intern!(py, "message"), i.message)?;
        Ok(d)
    }

    fn unresolved(&mut self, u: UnresolvedReference) -> PyResult<Bound<'py, PyDict>> {
        let py = self.py;
        let d = PyDict::new(py);
        d.set_item(intern!(py, "class"), self.shared(&u.class))?;
        d.set_item(intern!(py, "id"), u.id)?;
        d.set_item(intern!(py, "property"), u.property)?;
        d.set_item(intern!(py, "href"), u.href)?;
        Ok(d)
    }

    fn report(&mut self, r: Report) -> PyResult<Bound<'py, PyDict>> {
        let py = self.py;
        let d = PyDict::new(py);
        d.set_item(intern!(py, "imklVersion"), r.imkl_version)?;
        d.set_item(intern!(py, "schemaLocation"), r.schema_location)?;
        d.set_item(intern!(py, "collectionId"), r.collection_id)?;
        d.set_item(intern!(py, "gmlFile"), r.gml_file)?;
        d.set_item(intern!(py, "liFile"), r.li_file)?;
        d.set_item(intern!(py, "classCounts"), self.counts(r.class_counts)?)?;
        d.set_item(
            intern!(py, "attributesNotKept"),
            self.counts(r.attributes_not_kept)?,
        )?;
        d.set_item(
            intern!(py, "elementsNotKept"),
            self.counts(r.elements_not_kept)?,
        )?;
        d.set_item(intern!(py, "textNotKept"), self.counts(r.text_not_kept)?)?;
        d.set_item(
            intern!(py, "rootElementsNotRead"),
            self.counts(r.root_elements_not_read)?,
        )?;
        let issues = r
            .issues
            .into_iter()
            .map(|i| self.issue(i))
            .collect::<PyResult<Vec<_>>>()?;
        d.set_item(intern!(py, "issues"), PyList::new(py, issues)?)?;
        d.set_item(intern!(py, "issuesTotal"), r.issues_total)?;
        let unresolved = r
            .unresolved_references
            .into_iter()
            .map(|u| self.unresolved(u))
            .collect::<PyResult<Vec<_>>>()?;
        d.set_item(
            intern!(py, "unresolvedReferences"),
            PyList::new(py, unresolved)?,
        )?;
        d.set_item(
            intern!(py, "unresolvedReferencesTotal"),
            r.unresolved_references_total,
        )?;
        d.set_item(intern!(py, "duplicateIds"), self.counts(r.duplicate_ids)?)?;
        let rules = PyDict::new(py);
        for (rule, by_class) in r.geometry_rules {
            rules.set_item(rule, self.counts(by_class)?)?;
        }
        d.set_item(intern!(py, "geometryRules"), rules)?;
        let doubtful = r
            .doubtful_positions
            .into_iter()
            .map(|i| self.issue(i))
            .collect::<PyResult<Vec<_>>>()?;
        d.set_item(intern!(py, "doubtfulPositions"), PyList::new(py, doubtful)?)?;
        d.set_item(
            intern!(py, "doubtfulPositionsTotal"),
            r.doubtful_positions_total,
        )?;
        d.set_item(intern!(py, "notes"), PyList::new(py, r.notes)?)?;
        Ok(d)
    }

    /// The whole levering, consumed.
    pub(crate) fn levering(&mut self, lev: Levering) -> PyResult<Bound<'py, PyDict>> {
        let py = self.py;
        let d = PyDict::new(py);
        d.set_item(intern!(py, "format"), intern!(py, "openklic-imkl/1"))?;
        d.set_item(intern!(py, "packageRoot"), lev.package_root)?;
        d.set_item(intern!(py, "entries"), PyList::new(py, lev.entries)?)?;
        match &lev.bounded_by {
            Some(s) => d.set_item(intern!(py, "boundedBy"), self.shape(s)?)?,
            None => d.set_item(intern!(py, "boundedBy"), py.None())?,
        }
        match lev.leveringsinformatie {
            Some(li) => d.set_item(intern!(py, "leveringsinformatie"), self.feature(li)?)?,
            None => d.set_item(intern!(py, "leveringsinformatie"), py.None())?,
        }
        let mut features = Vec::with_capacity(lev.features.len());
        for f in lev.features {
            features.push(self.feature(f)?);
        }
        d.set_item(intern!(py, "features"), PyList::new(py, features)?)?;
        d.set_item(intern!(py, "report"), self.report(lev.report)?)?;
        Ok(d)
    }
}
