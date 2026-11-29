//! Writes every export of a set of leveringen into a folder: per levering, and all together.
//!
//! cargo run --release -p openklic-export --example export -- <out dir> <zip, folder or folder of zips>...
//!
//! For each levering, and for all of them at once: `<name>.gpkg`, `<name>_qgis.zip` (QGIS), `<name>_arcgis.zip`
//! (ArcGIS Pro), `<name>_shapefile.zip`, `<name>.geojson` and `<name>.dxf`. With `--together` only the combined set;
//! with `--pmkl` styled as Kadaster's PMKL instead of the page's clean look. With `--documents`
//! also the downloads that carry the documents' files, organised: `<name>_documenten.zip` and
//! `<name>_gpkg_documenten.zip` (the GeoPackage with a folder `documenten` beside it) and
//! `<name>_qgis_documenten.zip` and `<name>_arcgis_documenten.zip` (the same with the QGIS
//! project or the ArcGIS layer file), from the
//! leveringen given as zips.

use std::path::{Path, PathBuf};
use std::time::Instant;

use openklic_export::bundle::{Bundle, Contents, Options};
use openklic_export::{Look, Source};
use openklic_imkl::{Limits, read_dir, read_zip_from};

fn inputs(arg: &Path) -> Vec<PathBuf> {
    if arg.is_dir() {
        let mut zips: Vec<PathBuf> = std::fs::read_dir(arg)
            .map(|rd| {
                rd.filter_map(Result::ok)
                    .map(|e| e.path())
                    .filter(|p| p.extension().is_some_and(|e| e.eq_ignore_ascii_case("zip")))
                    .collect()
            })
            .unwrap_or_default();
        if !zips.is_empty() {
            zips.sort();
            return zips;
        }
    }
    vec![arg.to_path_buf()]
}

fn write_all(out: &Path, sources: &[Source<'_>], look: Look) {
    let name = openklic_export::file_name(sources);
    let t = Instant::now();
    let gpkg = openklic_export::geopackage(sources, look).expect("a GeoPackage");
    let t_gpkg = t.elapsed().as_millis();
    let arcgis = openklic_export::arcgis(sources, &name, look).expect("the ArcGIS zip");
    let t_arcgis = t.elapsed().as_millis() - t_gpkg;
    let shapefile = openklic_export::shapefile(sources, &name, look).expect("the shapefile zip");
    let t_shp = t.elapsed().as_millis() - t_gpkg - t_arcgis;
    let geojson = openklic_export::geojson::geojson(sources);
    let t_geojson = t.elapsed().as_millis() - t_gpkg - t_arcgis - t_shp;
    let dxf = openklic_export::dxf::dxf(sources, look);
    let t_dxf = t.elapsed().as_millis() - t_gpkg - t_arcgis - t_shp - t_geojson;
    let qgis = openklic_export::qgis(sources, &name, look).expect("the QGIS zip");
    for (file, bytes) in [
        (format!("{name}.gpkg"), gpkg.as_slice()),
        (format!("{name}_qgis.zip"), qgis.as_slice()),
        (format!("{name}_arcgis.zip"), arcgis.as_slice()),
        (format!("{name}_shapefile.zip"), shapefile.as_slice()),
        (format!("{name}.geojson"), geojson.as_bytes()),
        (format!("{name}.dxf"), dxf.as_bytes()),
    ] {
        std::fs::write(out.join(&file), bytes).expect("write");
    }
    let mb = |n: usize| n as f64 / 1e6;
    println!(
        "{name}: gpkg {:.1} MB {t_gpkg} ms, arcgis {:.1} MB {t_arcgis} ms, shapefile {:.1} MB {t_shp} ms, geojson {:.1} MB {t_geojson} ms, dxf {:.1} MB {t_dxf} ms",
        mb(gpkg.len()),
        mb(arcgis.len()),
        mb(shapefile.len()),
        mb(geojson.len()),
        mb(dxf.len()),
    );
}

/// The downloads with the documents' files, copied from the leveringen's zips (`zips`, one per
/// source; None for a levering read from a folder, whose files are then named as not copied).
fn write_documents(out: &Path, sources: &[Source<'_>], zips: &[Option<&Path>], look: Look) {
    let name = openklic_export::file_name(sources);
    for (contents, file) in [
        (Contents::Documents, format!("{name}_documenten.zip")),
        (Contents::GeoPackage, format!("{name}_gpkg_documenten.zip")),
        (Contents::Qgis, format!("{name}_qgis_documenten.zip")),
        (Contents::ArcGis, format!("{name}_arcgis_documenten.zip")),
    ] {
        let t = Instant::now();
        let how = Options {
            contents,
            look,
            apart: false,
            organised: true,
        };
        let sink = std::io::BufWriter::new(std::fs::File::create(out.join(&file)).expect("create"));
        let mut bundle = Bundle::new(sources, &name, how, sink).expect("start the download");
        for (i, zip) in zips.iter().enumerate() {
            if let Some(zip) = zip {
                bundle
                    .add(i, &std::fs::read(zip).expect("read the levering's zip"))
                    .expect("copy the documents");
            }
        }
        let mut sink = bundle.finish().expect("finish the download");
        std::io::Write::flush(&mut sink).expect("write");
        let mb = std::fs::metadata(out.join(&file)).map_or(0.0, |m| m.len() as f64 / 1e6);
        println!("{file}: {mb:.1} MB in {} ms", t.elapsed().as_millis());
    }
}

fn main() {
    let mut args: Vec<String> = std::env::args().skip(1).collect();
    let together = args.iter().any(|a| a == "--together");
    let documents = args.iter().any(|a| a == "--documents");
    let look = if args.iter().any(|a| a == "--pmkl") {
        Look::Pmkl
    } else {
        Look::Clean
    };
    args.retain(|a| a != "--together" && a != "--pmkl" && a != "--documents");
    let mut args = args.into_iter();
    let out = PathBuf::from(args.next().expect("an output folder"));
    std::fs::create_dir_all(&out).expect("create the output folder");
    let limits = Limits::default();
    let mut read = Vec::new();
    for path in args.flat_map(|a| inputs(Path::new(&a))) {
        let lev = if path.is_dir() {
            read_dir(&path, &limits)
        } else {
            std::fs::File::open(&path)
                .map_err(|e| openklic_imkl::ReadError::Io(e.to_string()))
                .and_then(|f| read_zip_from(std::io::BufReader::new(f), &limits))
        };
        match lev {
            Ok(lev) => {
                let map = openklic_layers::map(&lev);
                let zip = path.is_file().then(|| path.clone());
                read.push((lev, map, zip));
            }
            Err(e) => println!("{}: {e}", path.display()),
        }
    }
    let sources: Vec<Source<'_>> = read
        .iter()
        .map(|(levering, map, _)| Source {
            levering,
            map,
            leave_out: &[],
        })
        .collect();
    let zips: Vec<Option<&Path>> = read.iter().map(|(_, _, z)| z.as_deref()).collect();
    if !together {
        for (s, z) in sources.iter().zip(&zips) {
            write_all(&out, std::slice::from_ref(s), look);
            if documents {
                write_documents(&out, std::slice::from_ref(s), std::slice::from_ref(z), look);
            }
        }
    }
    if sources.len() > 1 || together {
        write_all(&out, &sources, look);
        if documents {
            write_documents(&out, &sources, &zips, look);
        }
    }
}
