//! Reads a Kadaster KLIC levering into records as IMKL has them.
//!
//! A levering is a zip (or the folder it unpacks to) with one GML file, `GI_*.xml`, a
//! leveringsinformatie `LI_*.xml`, and the drawings. This crate reads the GML in one streaming pass,
//! one feature at a time, into [`Feature`] records: the class, the `gml:id`, and every child
//! element in document order under its local name. Geometry is parsed; nothing else is
//! interpreted, renamed, joined or dropped. Turning records into layers, labels and joins is the
//! reader's business (in OpenKLIC, `openklic-layers`), so that any program can share this one
//! parser.
//!
//! IMKL 2.0 and 1.2 (imkl2015) are what real deliveries hold; 3.0 is read the same way, because
//! nothing here depends on a class or property name. What could not be read is in the
//! [`Report`], never silently passed over. So is every geometry that breaks a rule Kadaster
//! checks netbeheerders' uploads against, checked again here, and every position the levering
//! cannot mean (outside the Netherlands, heights read as positions), kept as read.
//!
//! ```no_run
//! let bytes = std::fs::read("Levering_99S0000001_1.zip").unwrap();
//! let lev = openklic_imkl::read_zip(&bytes, &openklic_imkl::Limits::default()).unwrap();
//! for f in lev.of_class("Elektriciteitskabel") {
//!     let status = f.get("currentStatus").and_then(|p| p.href());
//!     println!("{:?} {:?}", f.id, status);
//! }
//! ```

#![forbid(unsafe_code)]

mod gml;
mod json;
mod package;
mod read;
mod record;
mod rules;
mod xml;

use std::fmt;
use std::io::{Cursor, Read, Seek};

pub use json::to_json;
pub use package::Limits;
pub use record::{
    Feature, Geometry, Issue, Levering, MAX_ISSUES, Pos, Property, Report, Shape,
    UnresolvedReference, Value,
};

/// Why a levering could not be read at all. A single bad feature is never fatal: it is kept or
/// reported, and the rest is read.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ReadError {
    /// The bytes are not a readable zip.
    Zip(String),
    /// The zip holds more entries than [`Limits::max_entries`].
    TooManyEntries { count: usize, max: usize },
    /// The zip unpacks to more than [`Limits::max_unpacked_bytes`].
    TooLargeUnpacked { bytes: u64, max: u64 },
    /// An entry is compressed more strongly than [`Limits::max_ratio`]: taken for a zip bomb.
    SuspiciousCompression(String),
    /// Neither a GML delivery file (`GI_*.xml`) nor a leveringsinformatie (`LI_*.xml`).
    NoDelivery,
    /// A delivery file is larger than [`Limits::max_xml_bytes`].
    TooLarge(String),
    /// A delivery file is not UTF-8.
    NotUtf8(String),
    /// A delivery file is not well-formed XML.
    Xml { file: String, message: String },
    /// A file could not be read from disk.
    Io(String),
}

impl ReadError {
    /// A stable code for the kind of error, for callers that translate the message.
    #[must_use]
    pub fn kind(&self) -> &'static str {
        match self {
            Self::Zip(_) => "zip",
            Self::TooManyEntries { .. } => "too_many_entries",
            Self::TooLargeUnpacked { .. } => "too_large_unpacked",
            Self::SuspiciousCompression(_) => "suspicious_compression",
            Self::NoDelivery => "no_delivery",
            Self::TooLarge(_) => "too_large",
            Self::NotUtf8(_) => "not_utf8",
            Self::Xml { .. } => "xml",
            Self::Io(_) => "io",
        }
    }
}

impl fmt::Display for ReadError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Zip(e) => write!(f, "not a readable zip: {e}"),
            Self::TooManyEntries { count, max } => {
                write!(f, "the zip holds {count} entries; at most {max} are read")
            }
            Self::TooLargeUnpacked { bytes, max } => write!(
                f,
                "the zip unpacks to {} MB; at most {} MB is allowed",
                bytes / (1024 * 1024),
                max / (1024 * 1024)
            ),
            Self::SuspiciousCompression(name) => {
                write!(
                    f,
                    "`{name}` is compressed suspiciously strongly; not unpacked"
                )
            }
            Self::NoDelivery => write!(f, "no KLIC delivery file found (GI_*.xml or LI_*.xml)"),
            Self::TooLarge(name) => write!(f, "`{name}` is larger than the reader will read"),
            Self::NotUtf8(name) => write!(f, "`{name}` is not UTF-8"),
            Self::Xml { file, message } => write!(f, "`{file}` is not well-formed XML: {message}"),
            Self::Io(e) => write!(f, "cannot read: {e}"),
        }
    }
}

impl std::error::Error for ReadError {}

/// Reads a levering from the bytes of its zip.
///
/// # Errors
/// [`ReadError`] when the zip is unreadable or exceeds the limits, holds no delivery file, or a
/// delivery file is not well-formed.
pub fn read_zip(bytes: &[u8], limits: &Limits) -> Result<Levering, ReadError> {
    read_zip_from(Cursor::new(bytes), limits)
}

/// Reads a levering from a zip that is read as needed, so its drawings are never held in memory.
///
/// # Errors
/// As [`read_zip`].
pub fn read_zip_from<R: Read + Seek>(reader: R, limits: &Limits) -> Result<Levering, ReadError> {
    finish(package::open_zip(reader, limits)?)
}

/// Reads an unpacked levering: the folder a levering's zip unpacks to.
///
/// # Errors
/// As [`read_zip`], and [`ReadError::Io`] when the folder cannot be read.
#[cfg(not(target_arch = "wasm32"))]
pub fn read_dir(path: &std::path::Path, limits: &Limits) -> Result<Levering, ReadError> {
    finish(package::open_dir(path, limits)?)
}

/// Reads a GML delivery file on its own.
///
/// # Errors
/// [`ReadError::Xml`] when it is not well-formed.
pub fn read_gml(xml: &str) -> Result<Levering, ReadError> {
    let mut lev = empty(String::new(), Vec::new());
    read_gml_into(&mut lev, "", xml)?;
    Ok(lev)
}

fn empty(package_root: String, entries: Vec<String>) -> Levering {
    Levering {
        features: Vec::new(),
        bounded_by: None,
        leveringsinformatie: None,
        package_root,
        entries,
        report: Report::default(),
    }
}

fn read_gml_into(lev: &mut Levering, file: &str, xml: &str) -> Result<(), ReadError> {
    let report = &mut lev.report;
    let features = &mut lev.features;
    let mut bounded_by = None;
    let mut refs = read::Refs::default();
    let root = xml::for_each_feature(xml, |item| match item {
        xml::Item::Feature(mut n) => {
            read::note_feature(&n, report);
            refs.feature = features.len();
            features.push(read::feature(&mut n, report, &mut refs));
        }
        xml::Item::BoundedBy(mut n) => {
            // boundedBy wraps an Envelope (or is nil).
            let b = read::feature(&mut n, report, &mut read::Refs::default());
            report.class_counts.remove("boundedBy");
            bounded_by = b.properties.into_iter().find_map(|p| match p.value {
                Value::Geometry(s) => Some(s),
                _ => None,
            });
        }
        xml::Item::Other(name) => {
            *report
                .root_elements_not_read
                .entry(name.to_string())
                .or_default() += 1;
        }
    })
    .map_err(|message| ReadError::Xml {
        file: file.to_string(),
        message,
    })?;
    lev.bounded_by = bounded_by;
    for (key, n) in root.attributes_not_kept {
        *lev.report.attributes_not_kept.entry(key).or_default() += n;
    }
    for (key, n) in root.text_not_kept {
        *lev.report.text_not_kept.entry(key).or_default() += n;
    }
    read::check_references(&lev.features, root.id.as_deref(), &refs, &mut lev.report);
    lev.report.imkl_version = root.schema_location.as_deref().and_then(read::version_of);
    lev.report.schema_location = root.schema_location;
    lev.report.collection_id = root.id;
    if !file.is_empty() {
        lev.report.gml_file = Some(file.to_string());
    }
    Ok(())
}

fn finish(pkg: package::Package) -> Result<Levering, ReadError> {
    if pkg.gml.is_none() && pkg.li.is_none() {
        return Err(ReadError::NoDelivery);
    }
    let mut lev = empty(pkg.root_dir, pkg.entries);
    lev.report.notes = pkg.notes;
    if let Some((name, xml)) = &pkg.gml {
        read_gml_into(&mut lev, name, xml)?;
    }
    if let Some((name, text)) = &pkg.li {
        let mut node = xml::whole_document(text).map_err(|message| ReadError::Xml {
            file: name.clone(),
            message,
        })?;
        let li = read::feature(&mut node, &mut lev.report, &mut read::Refs::default());
        // The leveringsinformatie is not a feature of the delivery: keep it out of the counts.
        lev.report.class_counts.remove(&li.class);
        if lev.report.imkl_version.is_none() {
            // IMKL 1.5 states its version here (`Version`), and later ones `version`.
            lev.report.imkl_version = li
                .properties
                .iter()
                .find(|p| p.name.eq_ignore_ascii_case("version"))
                .and_then(Property::text)
                .map(str::to_string);
        }
        lev.leveringsinformatie = Some(li);
        lev.report.li_file = Some(name.clone());
    }
    Ok(lev)
}
