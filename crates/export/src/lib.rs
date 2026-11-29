//! One or more KLIC leveringen as files other programs open: a GeoPackage for QGIS, the same with
//! a layer file for ArcGIS Pro, shapefiles with styles for both, GeoJSON, and DXF for CAD.
//!
//! Every format is in RD New as the leveringen give it (EPSG:28992; 7415 in a GeoPackage layer
//! that carries NAP heights). Nothing is reprojected (docs/coordinates.md).
//!
//! All formats share one division into layers ([`table`]): a layer per IMKL class that has
//! something to draw (`Elektriciteitskabel`, `Kast`, `Maatvoering`), and for a class with points
//! as well as lines or areas, a layer per kind (`Maatvoering_punt`, `Maatvoering_lijn`): QGIS and
//! ArcGIS take one kind of geometry per layer. Each feature carries the joins the map makes
//! (`levering`, `thema`, `netbeheerder`, `status`) and every property of its record.
//!
//! Several leveringen go in one file: a layer holds the features of that class from all of them,
//! and `levering` (`99S0000001_1`, as Kadaster names the levering) says which each came from.
//!
//! The documents' files (letters, precaution documents, drawings) go in a download of their
//! own, or beside the GeoPackage of the QGIS and ArcGIS downloads: [`bundle`], laid out by
//! [`documents`].

#![forbid(unsafe_code)]

pub mod bundle;
pub mod documents;
pub mod dxf;
pub mod geojson;
pub mod gpkg;
pub mod lyrx;
mod qgs;
mod qml;
mod related;
pub mod separate;
pub mod shapefile;
pub mod style;
pub mod table;

use openklic_imkl::Levering;
use openklic_layers::{Kind, Map};

pub use bundle::{Bundle, Contents};
pub use gpkg::{arcgis, geopackage, qgis};
pub use separate::{Format, separately};
pub use shapefile::shapefile;
pub use style::Look;

/// One levering to export: its records and the map made of them, and the kinds of object to
/// leave out of the layers (none: `&[]`; the page's default: [`DETAILS`]). What is left out is
/// left out of every format's layers; the documents still list every document.
#[derive(Debug, Clone, Copy)]
pub struct Source<'a> {
    pub levering: &'a Levering,
    pub map: &'a Map,
    pub leave_out: &'a [Kind],
}

/// The netbeheerders' dimensions (`Maatvoering`) and texts (`Annotatie`), and the places a
/// detail drawing belongs to (`ExtraDetailinfo`): what the page's downloads leave out unless
/// asked for. The depths (`Diepte`) are not among them.
pub const DETAILS: &[Kind] = &[Kind::Maatvoering, Kind::Annotatie, Kind::ExtraDetailinfo];

impl Source<'_> {
    /// `99S0000001_1`: the klicnummer and the leveringsvolgnummer, as Kadaster names the zip.
    #[must_use]
    pub fn name(&self) -> String {
        self.levering().unwrap_or_else(|| "levering".to_string())
    }

    /// The levering as Kadaster names it (`99S0000001_1`): what the column `levering` of every
    /// row and table holds. One column, not the klicnummer and leveringsvolgnummer apart: a
    /// melding can have several leveringen (an incomplete one is followed by a second), and
    /// only the two together say which. Without a volgnummer the klicnummer alone; without a
    /// klicnummer, none (empty, never made up).
    #[must_use]
    pub fn levering(&self) -> Option<String> {
        let m = &self.map.melding;
        match (&m.klicnummer, &m.leveringsvolgnummer) {
            (Some(k), Some(v)) => Some(format!("{k}_{v}")),
            (Some(k), None) => Some(k.clone()),
            _ => None,
        }
    }
}

/// For a download's `LEESMIJ.txt`: which kinds of object it leaves out, so a reader of the
/// files knows they are not all of the levering. Empty when nothing is left out.
pub(crate) fn left_out_note(sources: &[Source<'_>]) -> String {
    let mut kinds: Vec<Kind> = sources.iter().flat_map(|s| s.leave_out).copied().collect();
    kinds.sort_by_key(|k| DETAILS.iter().position(|d| d == k).unwrap_or(usize::MAX));
    kinds.dedup();
    let names: Vec<String> = kinds
        .iter()
        .map(|k| match k {
            Kind::Maatvoering => "maatvoering".to_string(),
            Kind::Annotatie => "annotaties".to_string(),
            Kind::ExtraDetailinfo => "extra detailinformatie".to_string(),
            other => format!("{other:?}"),
        })
        .collect();
    let list = match names.as_slice() {
        [] => return String::new(),
        [one] => one.clone(),
        [rest @ .., last] => format!("{} en {last}", rest.join(", ")),
    };
    format!("Zonder {list}: uitgezet bij het downloaden.\r\n\r\n")
}

/// The name of the group a GIS shows the layers in (the ArcGIS layer file's, the QGIS
/// project's): `KLIC 99S0000001_1` for one levering, `3 KLIC-leveringen` for several. Named for
/// the leveringen, not for the download: two downloads of one day would look alike in one map.
#[must_use]
pub fn group_name(sources: &[Source<'_>]) -> String {
    match sources {
        [one] => format!("KLIC {}", one.name()),
        many => format!("{} KLIC-leveringen", many.len()),
    }
}

/// The leveringen's own name for a file of them: the one's own name (`99S0000001_1`), or for
/// several `KLIC_<n>_leveringen`. The exports that name files inside a download ([`arcgis`],
/// [`shapefile`], [`Bundle::new`]) take the download's name from their caller instead, so that
/// it is the caller's choice (the page names its downloads by the day they are made); this is
/// the name to give them otherwise.
#[must_use]
pub fn file_name(sources: &[Source<'_>]) -> String {
    match sources {
        [one] => one.name(),
        many => format!("KLIC_{}_leveringen", many.len()),
    }
}
