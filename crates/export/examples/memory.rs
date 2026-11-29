//! What reading leveringen costs in memory: the heap kept by each levering's records and map,
//! and the peak while reading, counted by a global allocator.
//!
//! cargo run --release -p openklic-export --example memory -- <zip or folder of zips>...

use std::alloc::{GlobalAlloc, Layout, System};
use std::sync::atomic::{AtomicUsize, Ordering};

struct Counting;
static NOW: AtomicUsize = AtomicUsize::new(0);
static PEAK: AtomicUsize = AtomicUsize::new(0);

// SAFETY: forwards to the system allocator; only counts.
#[allow(unsafe_code)]
unsafe impl GlobalAlloc for Counting {
    unsafe fn alloc(&self, l: Layout) -> *mut u8 {
        let n = NOW.fetch_add(l.size(), Ordering::Relaxed) + l.size();
        PEAK.fetch_max(n, Ordering::Relaxed);
        // SAFETY: the caller's layout, as given.
        unsafe { System.alloc(l) }
    }
    unsafe fn dealloc(&self, p: *mut u8, l: Layout) {
        NOW.fetch_sub(l.size(), Ordering::Relaxed);
        // SAFETY: allocated above with this layout.
        unsafe { System.dealloc(p, l) }
    }
}

#[global_allocator]
static A: Counting = Counting;

fn mb(n: usize) -> f64 {
    n as f64 / 1e6
}

fn main() {
    let mut zips: Vec<std::path::PathBuf> = Vec::new();
    for a in std::env::args().skip(1) {
        let p = std::path::PathBuf::from(a);
        if p.is_dir() {
            let mut z: Vec<_> = std::fs::read_dir(&p)
                .unwrap()
                .filter_map(Result::ok)
                .map(|e| e.path())
                .filter(|p| p.extension().is_some_and(|e| e.eq_ignore_ascii_case("zip")))
                .collect();
            z.sort();
            zips.extend(z);
        } else {
            zips.push(p);
        }
    }
    let mut kept = Vec::new();
    let mut zip_bytes = 0;
    for z in &zips {
        let bytes = std::fs::read(z).unwrap();
        zip_bytes += bytes.len();
        let before = NOW.load(Ordering::Relaxed);
        PEAK.store(before, Ordering::Relaxed);
        let lev = openklic_imkl::read_zip(&bytes, &openklic_imkl::Limits::default()).unwrap();
        let after_lev = NOW.load(Ordering::Relaxed);
        let map = openklic_layers::map(&lev);
        let after_map = NOW.load(Ordering::Relaxed);
        println!(
            "{}: zip {:.1} MB, records {:.1} MB, map {:.1} MB, peak while reading {:.1} MB above what was kept",
            z.file_name().unwrap().to_string_lossy(),
            mb(bytes.len()),
            mb(after_lev - before),
            mb(after_map - after_lev),
            mb(PEAK.load(Ordering::Relaxed) - before),
        );
        drop(bytes);
        kept.push((lev, map));
    }
    println!(
        "all {}: zips {:.0} MB, kept {:.0} MB",
        zips.len(),
        mb(zip_bytes),
        mb(NOW.load(Ordering::Relaxed))
    );

    // What the records are made of.
    #[derive(Default)]
    struct Tally {
        features: usize,
        properties: usize,
        names: std::collections::HashSet<String>,
        name_bytes: usize,
        texts: usize,
        text_bytes: usize,
        positions: usize,
        map_positions: usize,
    }
    fn walk(props: &[openklic_imkl::Property], t: &mut Tally) {
        for p in props {
            t.properties += 1;
            t.name_bytes += p.name.len();
            if !t.names.contains(&p.name) {
                t.names.insert(p.name.clone());
            }
            match &p.value {
                openklic_imkl::Value::Text(s) | openklic_imkl::Value::Href(s) => {
                    t.texts += 1;
                    t.text_bytes += s.len();
                }
                openklic_imkl::Value::Geometry(g) => t.positions += g.geometry.positions().len(),
                openklic_imkl::Value::Elements(e) => walk(e, t),
                _ => {}
            }
        }
    }
    let mut t = Tally::default();
    for (lev, map) in &kept {
        t.features += lev.features.len();
        for f in &lev.features {
            walk(&f.properties, &mut t);
        }
        for f in &map.features {
            for s in &f.shapes {
                t.map_positions += s.geometry.positions().len();
            }
        }
    }
    println!(
        "records: {} features, {} properties ({} distinct names, {:.0} MB of name text), \
         {} texts and references ({:.0} MB), {} positions; the map holds {} positions again",
        t.features,
        t.properties,
        t.names.len(),
        mb(t.name_bytes),
        t.texts,
        mb(t.text_bytes),
        t.positions,
        t.map_positions
    );
    println!(
        "sizes: Property {} bytes, Value {} bytes, Pos {} bytes, String {} bytes",
        std::mem::size_of::<openklic_imkl::Property>(),
        std::mem::size_of::<openklic_imkl::Value>(),
        std::mem::size_of::<openklic_imkl::Pos>(),
        std::mem::size_of::<String>()
    );
}
