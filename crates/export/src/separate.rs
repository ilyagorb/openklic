//! Each levering in a file of its own, the files together in one zip: what the page downloads
//! when the user asks for the leveringen apart rather than combined.

use crate::Source;
use crate::style::Look;

/// A download's format.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Format {
    GeoPackage,
    Qgis,
    ArcGis,
    GeoJson,
    Dxf,
    Shapefile,
}

impl Format {
    /// `geopackage`, `qgis`, `arcgis`, `shapefile`, `geojson` or `dxf`, as the page names them.
    #[must_use]
    pub fn from_code(code: &str) -> Option<Self> {
        match code {
            "geopackage" => Some(Self::GeoPackage),
            "qgis" => Some(Self::Qgis),
            "arcgis" => Some(Self::ArcGis),
            "geojson" => Some(Self::GeoJson),
            "dxf" => Some(Self::Dxf),
            "shapefile" => Some(Self::Shapefile),
            _ => None,
        }
    }

    /// What a file of it ends in.
    #[must_use]
    pub fn extension(self) -> &'static str {
        match self {
            Self::GeoPackage => ".gpkg",
            Self::Qgis => "_qgis.zip",
            Self::ArcGis => "_arcgis.zip",
            Self::GeoJson => ".geojson",
            Self::Dxf => ".dxf",
            Self::Shapefile => "_shapefile.zip",
        }
    }
}

/// A zip with every levering's own file: `99S0000001_1.gpkg` and so on, or for ArcGIS a folder
/// per levering with its GeoPackage, layer file and note (for shapefiles, its shapefiles, styles,
/// layer file and note). Each file is what the format writes for that levering alone, named as
/// the levering ([`crate::file_name`]), whatever the zip itself is called: the KLIC-meldnummer
/// tells them apart.
///
/// # Errors
/// SQLite or the zip failed.
pub fn separately(sources: &[Source<'_>], format: Format, look: Look) -> Result<Vec<u8>, String> {
    let mut files: Vec<(String, Vec<u8>)> = Vec::new();
    for (s, name) in sources.iter().zip(names(sources)) {
        let one = std::slice::from_ref(s);
        match format {
            Format::GeoPackage => {
                files.push((format!("{name}.gpkg"), crate::geopackage(one, look)?));
            }
            Format::Qgis => {
                for (file, bytes) in
                    crate::gpkg::qgis_files(one, &crate::file_name(one), look, None)?
                {
                    files.push((format!("{name}/{file}"), bytes));
                }
            }
            Format::ArcGis => {
                for (file, bytes) in
                    crate::gpkg::arcgis_files(one, &crate::file_name(one), look, None)?
                {
                    files.push((format!("{name}/{file}"), bytes));
                }
            }
            Format::GeoJson => files.push((
                format!("{name}.geojson"),
                crate::geojson::geojson(one).into_bytes(),
            )),
            Format::Dxf => files.push((
                format!("{name}.dxf"),
                crate::dxf::dxf(one, look).into_bytes(),
            )),
            Format::Shapefile => {
                for (file, bytes) in
                    crate::shapefile::shapefile_files(one, &crate::file_name(one), look)
                {
                    files.push((format!("{name}/{file}"), bytes));
                }
            }
        }
    }
    crate::gpkg::zip_files(
        sources,
        files.iter().map(|(n, b)| (n.as_str(), b.as_slice())),
    )
}

/// Each levering's name in a download of several: its own (`99S0000001_1`), and for two of one
/// name (without a klicnummer both are `levering`) `_2`, `_3`.
pub(crate) fn names(sources: &[Source<'_>]) -> Vec<String> {
    let mut used = std::collections::HashSet::new();
    sources
        .iter()
        .map(|s| {
            let base = s.name();
            (1..)
                .map(|n| {
                    if n == 1 {
                        base.clone()
                    } else {
                        format!("{base}_{n}")
                    }
                })
                .find(|n| used.insert(n.clone()))
                .unwrap_or(base)
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_file_per_levering_in_one_zip() {
        let path = concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../imkl/tests/data/99S0000001_1/GI_gebiedsinformatielevering_99S0000001_1_V2.xml"
        );
        let lev = openklic_imkl::read_gml(&std::fs::read_to_string(path).unwrap()).unwrap();
        let map = openklic_layers::map(&lev);
        let src = Source {
            levering: &lev,
            map: &map,
            leave_out: &[],
        };
        for (format, names) in [
            (
                Format::GeoPackage,
                vec!["99S0000001_1.gpkg", "99S0000001_1_2.gpkg"],
            ),
            (
                Format::Qgis,
                vec![
                    "99S0000001_1/99S0000001_1.gpkg",
                    "99S0000001_1/99S0000001_1.qgs",
                    "99S0000001_1/LEESMIJ.txt",
                    "99S0000001_1_2/99S0000001_1.gpkg",
                    "99S0000001_1_2/99S0000001_1.qgs",
                    "99S0000001_1_2/LEESMIJ.txt",
                ],
            ),
            (
                Format::ArcGis,
                vec![
                    "99S0000001_1/99S0000001_1.gpkg",
                    "99S0000001_1/99S0000001_1.lyrx",
                    "99S0000001_1/LEESMIJ.txt",
                    "99S0000001_1_2/99S0000001_1.gpkg",
                    "99S0000001_1_2/99S0000001_1.lyrx",
                    "99S0000001_1_2/LEESMIJ.txt",
                ],
            ),
            (
                Format::GeoJson,
                vec!["99S0000001_1.geojson", "99S0000001_1_2.geojson"],
            ),
            (Format::Dxf, vec!["99S0000001_1.dxf", "99S0000001_1_2.dxf"]),
        ] {
            // The same levering twice: two files, the second named apart.
            let bytes = separately(&[src, src], format, Look::Clean).unwrap();
            let zip = zip::ZipArchive::new(std::io::Cursor::new(bytes)).unwrap();
            let mut got: Vec<String> = zip
                .file_names()
                .filter_map(Result::ok)
                .map(|n| n.to_string())
                .collect();
            got.sort_unstable();
            assert_eq!(got, names, "{format:?}");
        }
        for code in ["geopackage", "qgis", "arcgis", "geojson", "dxf"] {
            assert!(Format::from_code(code).is_some(), "{code}");
        }
    }
}
