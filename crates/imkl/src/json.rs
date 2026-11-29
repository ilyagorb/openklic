//! The records as JSON: what the Python package, the command and the page hand out.
//!
//! The shape is documented in the crate's README and is a stable interface: a field may be added,
//! never renamed or removed without a new major version. Geometry is GeoJSON-shaped (`type`,
//! `coordinates`) in the delivery's own RD coordinates, never reprojected.

use serde::ser::{Serialize, SerializeMap, SerializeSeq, Serializer};

use crate::record::{
    Feature, Geometry, Issue, Levering, Pos, Property, Report, Shape, UnresolvedReference, Value,
};

impl Serialize for Pos {
    fn serialize<S: Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        let mut seq = s.serialize_seq(Some(if self.z.is_some() { 3 } else { 2 }))?;
        seq.serialize_element(&self.x)?;
        seq.serialize_element(&self.y)?;
        if let Some(z) = self.z {
            seq.serialize_element(&z)?;
        }
        seq.end()
    }
}

impl Serialize for Shape {
    fn serialize<S: Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        let mut m = s.serialize_map(Some(3))?;
        m.serialize_entry("type", self.geometry.type_name())?;
        match &self.geometry {
            Geometry::Point(p) => m.serialize_entry("coordinates", p)?,
            Geometry::LineString(l) | Geometry::MultiPoint(l) => {
                m.serialize_entry("coordinates", l)?;
            }
            Geometry::Polygon(r) | Geometry::MultiLineString(r) => {
                m.serialize_entry("coordinates", r)?;
            }
            Geometry::MultiPolygon(p) => m.serialize_entry("coordinates", p)?,
            Geometry::Envelope(a, b) => m.serialize_entry("coordinates", &[a, b])?,
        }
        m.serialize_entry("epsg", &self.epsg)?;
        m.end()
    }
}

impl Serialize for Property {
    fn serialize<S: Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        let mut m = s.serialize_map(None)?;
        m.serialize_entry("name", &self.name)?;
        if let Some(id) = &self.id {
            m.serialize_entry("id", id)?;
        }
        if let Some(u) = &self.uom {
            m.serialize_entry("uom", u)?;
        }
        match &self.value {
            Value::Text(t) => m.serialize_entry("text", t)?,
            Value::Href(h) => m.serialize_entry("href", h)?,
            Value::Nil(r) => m.serialize_entry("nil", r)?,
            Value::Geometry(g) => m.serialize_entry("geometry", g)?,
            Value::Unreadable(e) => m.serialize_entry("unreadable", e)?,
            Value::Elements(e) => m.serialize_entry("elements", e)?,
        }
        m.end()
    }
}

impl Serialize for Feature {
    fn serialize<S: Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        let mut m = s.serialize_map(None)?;
        m.serialize_entry("class", &self.class)?;
        if let Some(id) = &self.id {
            m.serialize_entry("id", id)?;
        }
        m.serialize_entry("properties", &self.properties)?;
        m.end()
    }
}

impl Serialize for Issue {
    fn serialize<S: Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        let mut m = s.serialize_map(Some(3))?;
        m.serialize_entry("class", &self.class)?;
        m.serialize_entry("id", &self.id)?;
        m.serialize_entry("message", &self.message)?;
        m.end()
    }
}

impl Serialize for Report {
    fn serialize<S: Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        let mut m = s.serialize_map(None)?;
        m.serialize_entry("imklVersion", &self.imkl_version)?;
        m.serialize_entry("schemaLocation", &self.schema_location)?;
        m.serialize_entry("collectionId", &self.collection_id)?;
        m.serialize_entry("gmlFile", &self.gml_file)?;
        m.serialize_entry("liFile", &self.li_file)?;
        m.serialize_entry("classCounts", &self.class_counts)?;
        m.serialize_entry("attributesNotKept", &self.attributes_not_kept)?;
        m.serialize_entry("elementsNotKept", &self.elements_not_kept)?;
        m.serialize_entry("textNotKept", &self.text_not_kept)?;
        m.serialize_entry("rootElementsNotRead", &self.root_elements_not_read)?;
        m.serialize_entry("issues", &self.issues)?;
        m.serialize_entry("issuesTotal", &self.issues_total)?;
        m.serialize_entry("unresolvedReferences", &self.unresolved_references)?;
        m.serialize_entry(
            "unresolvedReferencesTotal",
            &self.unresolved_references_total,
        )?;
        m.serialize_entry("duplicateIds", &self.duplicate_ids)?;
        m.serialize_entry("geometryRules", &self.geometry_rules)?;
        m.serialize_entry("doubtfulPositions", &self.doubtful_positions)?;
        m.serialize_entry("doubtfulPositionsTotal", &self.doubtful_positions_total)?;
        m.serialize_entry("notes", &self.notes)?;
        m.end()
    }
}

impl Serialize for UnresolvedReference {
    fn serialize<S: Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        let mut m = s.serialize_map(Some(4))?;
        m.serialize_entry("class", &self.class)?;
        m.serialize_entry("id", &self.id)?;
        m.serialize_entry("property", &self.property)?;
        m.serialize_entry("href", &self.href)?;
        m.end()
    }
}

impl Serialize for Levering {
    fn serialize<S: Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        let mut m = s.serialize_map(None)?;
        m.serialize_entry("format", "openklic-imkl/1")?;
        m.serialize_entry("packageRoot", &self.package_root)?;
        m.serialize_entry("entries", &self.entries)?;
        m.serialize_entry("boundedBy", &self.bounded_by)?;
        m.serialize_entry("leveringsinformatie", &self.leveringsinformatie)?;
        m.serialize_entry("features", &self.features)?;
        m.serialize_entry("report", &self.report)?;
        m.end()
    }
}

/// The levering as one JSON document.
#[must_use]
pub fn to_json(levering: &Levering) -> String {
    // Serialising these types cannot fail: every map key is a string and every number finite.
    serde_json::to_string(levering).unwrap_or_default()
}
