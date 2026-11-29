//! Times the reading crate over the corpus, by stage, best of five: the zips read whole
//! (`read_zip`), and the GML alone (`read_gml`) from text already unpacked, so that a change
//! to loading can be measured where it acts.
//!
//! cargo run --release -p openklic-imkl --example bench -- "$OPENKLIC_CORPUS"

use std::io::Read;
use std::path::PathBuf;
use std::time::{Duration, Instant};

use openklic_imkl::{Limits, read_gml, read_zip};

fn best_of_five(mut f: impl FnMut()) -> Duration {
    (0..5)
        .map(|_| {
            let t = Instant::now();
            f();
            t.elapsed()
        })
        .min()
        .unwrap_or_default()
}

fn main() {
    let dir = std::env::args().nth(1).expect("the corpus folder");
    let mut zips: Vec<PathBuf> = std::fs::read_dir(&dir)
        .expect("read the corpus folder")
        .filter_map(Result::ok)
        .map(|e| e.path())
        .filter(|p| p.extension().is_some_and(|e| e.eq_ignore_ascii_case("zip")))
        .collect();
    zips.sort();
    let bytes: Vec<Vec<u8>> = zips
        .iter()
        .map(|z| std::fs::read(z).expect("read a zip"))
        .collect();
    let gmls: Vec<String> = bytes
        .iter()
        .map(|b| {
            let mut archive = zip::ZipArchive::new(std::io::Cursor::new(b)).expect("a zip");
            let name = (0..archive.len())
                .filter_map(|i| {
                    archive
                        .by_index(i)
                        .ok()
                        .map(|f| f.name().unwrap_or_default().to_string())
                })
                .filter(|n| {
                    let b = n.rsplit('/').next().unwrap_or(n).to_ascii_lowercase();
                    b.starts_with("gi_") && b.ends_with(".xml")
                })
                .max_by_key(|n| n.to_ascii_lowercase().ends_with("_v2.xml"))
                .expect("a GI_*.xml");
            let mut s = String::new();
            archive
                .by_name(&name)
                .expect("the GML")
                .read_to_string(&mut s)
                .expect("UTF-8");
            s
        })
        .collect();
    let mb = gmls.iter().map(String::len).sum::<usize>() as f64 / 1e6;
    let limits = Limits::default();
    let whole = best_of_five(|| {
        for b in &bytes {
            drop(read_zip(b, &limits).expect("reads"));
        }
    });
    let gml = best_of_five(|| {
        for g in &gmls {
            drop(read_gml(g).expect("reads"));
        }
    });
    println!(
        "{} leveringen, {mb:.1} MB of GML: read_zip {} ms, read_gml {} ms",
        zips.len(),
        whole.as_millis(),
        gml.as_millis()
    );
}
