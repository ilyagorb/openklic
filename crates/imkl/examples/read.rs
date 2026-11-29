//! Reads leveringen and says what was read; with `--json <dir>`, writes each as JSON.
//!
//! cargo run --release -p openklic-imkl --example read -- [--json <dir>] <zip or folder>...
//!
//! A folder that is not itself a levering (it holds `*.zip` files) is read as a list of them, so
//! `"$OPENKLIC_CORPUS"` reads the whole corpus.

use std::path::{Path, PathBuf};
use std::time::Instant;

use openklic_imkl::{Limits, read_dir, read_zip_from, to_json};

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

fn main() {
    let mut args = std::env::args().skip(1);
    let mut json_dir: Option<PathBuf> = None;
    let mut paths = Vec::new();
    while let Some(a) = args.next() {
        if a == "--json" {
            json_dir = args.next().map(PathBuf::from);
        } else {
            paths.extend(inputs(Path::new(&a)));
        }
    }
    let limits = Limits::default();
    let mut total_features = 0u64;
    // Kadaster's geometry rules over every levering read: rule -> class -> geometries.
    let mut rules: std::collections::BTreeMap<String, std::collections::BTreeMap<String, u64>> =
        std::collections::BTreeMap::new();
    let mut doubtful = 0u64;
    let started = Instant::now();
    for path in &paths {
        let t = Instant::now();
        let result = if path.is_dir() {
            read_dir(path, &limits)
        } else {
            std::fs::File::open(path)
                .map_err(|e| openklic_imkl::ReadError::Io(e.to_string()))
                .and_then(|f| read_zip_from(std::io::BufReader::new(f), &limits))
        };
        let read_ms = t.elapsed().as_millis();
        match result {
            Ok(lev) => {
                let r = &lev.report;
                total_features += r.features_read();
                println!(
                    "{}: IMKL {}, {} features in {} classes, {} issues, {read_ms} ms",
                    path.display(),
                    r.imkl_version.as_deref().unwrap_or("?"),
                    r.features_read(),
                    r.class_counts.len(),
                    r.issues_total,
                );
                for i in r.issues.iter().take(5) {
                    println!("    issue: {} {:?}: {}", i.class, i.id, i.message);
                }
                for n in &r.notes {
                    println!("    note: {n}");
                }
                for d in r.doubtful_positions.iter().take(5) {
                    println!(
                        "    doubtful position: {} {:?}: {}",
                        d.class, d.id, d.message
                    );
                }
                doubtful += r.doubtful_positions_total;
                for (rule, by_class) in &r.geometry_rules {
                    for (class, n) in by_class {
                        *rules
                            .entry(rule.clone())
                            .or_default()
                            .entry(class.clone())
                            .or_default() += n;
                    }
                }
                if let Some(dir) = &json_dir {
                    let _ = std::fs::create_dir_all(dir);
                    let stem = path
                        .file_stem()
                        .map_or_else(|| "levering".into(), |s| s.to_string_lossy().into_owned());
                    let out = dir.join(format!("{stem}.json"));
                    if let Err(e) = std::fs::write(&out, to_json(&lev)) {
                        eprintln!("    cannot write {}: {e}", out.display());
                    }
                }
            }
            Err(e) => println!("{}: {} ({})", path.display(), e, e.kind()),
        }
    }
    println!(
        "{} leveringen, {total_features} features, {} ms",
        paths.len(),
        started.elapsed().as_millis()
    );
    println!("geometries with doubtful positions: {doubtful}");
    for (rule, by_class) in &rules {
        let total: u64 = by_class.values().sum();
        println!("Kadaster's rule {rule}: {total} geometries");
        for (class, n) in by_class {
            println!("    {class}: {n}");
        }
    }
}
