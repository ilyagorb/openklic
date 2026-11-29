//! Damaged input (docs/verification.md): no input crashes the reader, hangs it or
//! makes it eat memory, and every damaged input comes out as a `ReadError` or as a levering whose
//! report says what was wrong.
//!
//! `cargo fuzz` needs a nightly toolchain and libFuzzer, which this project's Windows GNU toolchain
//! does not have, so this is a seeded mutation test on stable Rust. Synthetic leveringen
//! (`tests/data`, and zips built from them in memory) are damaged in many small ways: bits
//! flipped, cut short, ranges deleted, duplicated or spliced from another seed, XML and zip
//! tokens put in, zip header fields overwritten, elements nested very deep. Each result is read
//! on a worker thread with a time limit, while a counting allocator measures what that one read
//! allocates at its peak. Then:
//! - no panic, no hang (the time limit), no memory beyond a budget proportional to the input;
//! - a GML that an independent XML parser (roxmltree) finds not well-formed is refused; the one
//!   class of error it may accept is a namespace error, since the reader goes by local names;
//! - a levering that is read serialises to valid JSON, and its report's counts add up.
//!
//! Every run is reproducible from its seed. Settings, by environment:
//! - `OPENKLIC_ROBUSTNESS_ITERATIONS`: inputs per run (default 3000; 400 in a debug build);
//! - `OPENKLIC_ROBUSTNESS_SECONDS`: run for this long instead;
//! - `OPENKLIC_ROBUSTNESS_SEED`: the first seed (default 1);
//! - `OPENKLIC_ROBUSTNESS_OUT`: where failing inputs are written (default: the system's temp
//!   directory), never inside the repository;
//! - `OPENKLIC_CORPUS`: for the ignored test, the real corpus, mutated in place by path only.
//!
//! A long run: `cargo test --release -p openklic-imkl --test robustness -- --nocapture`, with
//! `OPENKLIC_ROBUSTNESS_SECONDS=600`. Over the corpus: add `--ignored` and `OPENKLIC_CORPUS`.

use std::io::{Cursor, Read, Write};
use std::panic::{self, AssertUnwindSafe};
use std::path::{Path, PathBuf};
use std::sync::mpsc;
use std::thread;
use std::time::{Duration, Instant};

use openklic_imkl::{Levering, Limits, MAX_ISSUES, ReadError, read_zip, to_json};
use zip::CompressionMethod;
use zip::write::SimpleFileOptions;

// --------------------------------------------------------------------------- counting allocator

/// Counts, per thread and only while switched on, the bytes a thread has allocated and not freed,
/// and the peak of that. The worker switches it on around one read, so the peak is what that
/// read needed, whatever the test harness's other threads do.
mod counting {
    use std::alloc::{GlobalAlloc, Layout, System};
    use std::cell::Cell;

    thread_local! {
        static ON: Cell<bool> = const { Cell::new(false) };
        static NOW: Cell<isize> = const { Cell::new(0) };
        static PEAK: Cell<isize> = const { Cell::new(0) };
    }

    pub struct Counting;

    fn add(delta: isize) {
        // `try_with`: a thread's locals are gone while it exits, and it may still free memory.
        let _ = ON.try_with(|on| {
            if on.get() {
                let now = NOW.get() + delta;
                NOW.set(now);
                if now > PEAK.get() {
                    PEAK.set(now);
                }
            }
        });
    }

    // A global allocator is unsafe by its nature; this one hands every call to the system
    // allocator unchanged and only counts. It exists only in this test binary.
    #[allow(unsafe_code)]
    unsafe impl GlobalAlloc for Counting {
        unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
            // SAFETY: the caller's contract for `alloc` is passed on as it is.
            let p = unsafe { System.alloc(layout) };
            if !p.is_null() {
                add(layout.size().cast_signed());
            }
            p
        }

        unsafe fn alloc_zeroed(&self, layout: Layout) -> *mut u8 {
            // SAFETY: as `alloc`.
            let p = unsafe { System.alloc_zeroed(layout) };
            if !p.is_null() {
                add(layout.size().cast_signed());
            }
            p
        }

        unsafe fn dealloc(&self, ptr: *mut u8, layout: Layout) {
            // SAFETY: as `alloc`.
            unsafe { System.dealloc(ptr, layout) };
            add(-layout.size().cast_signed());
        }

        unsafe fn realloc(&self, ptr: *mut u8, layout: Layout, new_size: usize) -> *mut u8 {
            // SAFETY: as `alloc`.
            let p = unsafe { System.realloc(ptr, layout, new_size) };
            if !p.is_null() {
                add(new_size.cast_signed() - layout.size().cast_signed());
            }
            p
        }
    }

    pub fn start() {
        NOW.set(0);
        PEAK.set(0);
        ON.set(true);
    }

    /// Switches counting off and returns the peak since `start`.
    pub fn stop() -> usize {
        ON.set(false);
        PEAK.get().max(0).cast_unsigned()
    }
}

#[allow(unsafe_code)]
#[global_allocator]
static ALLOCATOR: counting::Counting = counting::Counting;

// --------------------------------------------------------------------------- randomness

/// splitmix64: small, fast and the same on every platform, so a seed reproduces a run anywhere.
struct Rng(u64);

impl Rng {
    fn next(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        z ^ (z >> 31)
    }

    fn below(&mut self, n: usize) -> usize {
        if n == 0 {
            0
        } else {
            usize::try_from(self.next() % n as u64).unwrap_or(0)
        }
    }

    fn chance(&mut self, percent: u64) -> bool {
        self.next() % 100 < percent
    }

    fn pick<'a, T>(&mut self, items: &'a [T]) -> &'a T {
        &items[self.below(items.len())]
    }

    /// A length that is usually small and sometimes large.
    fn length(&mut self, max: usize) -> usize {
        let cap = match self.below(4) {
            0 => 4,
            1 => 64,
            2 => 1024,
            _ => max,
        };
        1 + self.below(cap.min(max).max(1))
    }
}

// --------------------------------------------------------------------------- seeds

const DATA: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/data/99S0000001_1");
const GI_NAME: &str = "99S0000001_1/GI_gebiedsinformatielevering_99S0000001_1_V2.xml";
const LI_NAME: &str = "99S0000001_1/LI_99S0000001_1.xml";

fn synthetic_gml() -> Vec<u8> {
    std::fs::read(format!(
        "{DATA}/GI_gebiedsinformatielevering_99S0000001_1_V2.xml"
    ))
    .expect("the synthetic levering is in tests/data")
}

fn synthetic_li() -> Vec<u8> {
    std::fs::read(format!("{DATA}/LI_99S0000001_1.xml")).expect("the synthetic LI is in tests/data")
}

fn zip_of(entries: &[(&str, &[u8])], method: CompressionMethod) -> Vec<u8> {
    let mut w = zip::ZipWriter::new(Cursor::new(Vec::new()));
    let opts = SimpleFileOptions::default().compression_method(method);
    for (name, data) in entries {
        w.start_file(*name, opts).expect("start a zip entry");
        w.write_all(data).expect("write a zip entry");
    }
    w.finish().expect("finish a zip").into_inner()
}

/// What is mutated: the text of a delivery file (zipped up again after each mutation, so the zip
/// is sound and the damage reaches the XML reader), or the bytes of a whole zip.
#[derive(Clone)]
enum Seed {
    /// A delivery file's text, read back through a zip with these other entries beside it.
    Text {
        name: String,
        /// Where the text goes in the zip.
        entry: String,
        text: Vec<u8>,
        others: Vec<(String, Vec<u8>)>,
    },
    /// The bytes of a zip; `unpacked` is what its delivery files hold, for the memory budget.
    Zip {
        name: String,
        bytes: Vec<u8>,
        unpacked: usize,
    },
}

impl Seed {
    fn name(&self) -> &str {
        match self {
            Self::Text { name, .. } | Self::Zip { name, .. } => name,
        }
    }
}

fn synthetic_seeds() -> Vec<Seed> {
    let gml = synthetic_gml();
    let li = synthetic_li();
    let png: &[u8] = b"\x89PNG\r\n\x1a\n synthetic";
    let pdf: &[u8] = b"%PDF-1.4 synthetic";
    let helper: &[u8] = b"viewer helper";
    // The same levering as IMKL 1.2.1, for the 1.2/2.0 transition pair.
    let gml12 = String::from_utf8(gml.clone())
        .expect("UTF-8")
        .replace(
            "imkl/2.0.0/imkl-wibon.xsd",
            "imkl2015/1.2.1/imkl2015-wion.xsd",
        )
        .into_bytes();
    let unpacked = gml.len() + li.len();
    let mut seeds = vec![
        Seed::Text {
            name: "gml".into(),
            entry: GI_NAME.into(),
            text: gml.clone(),
            others: vec![("99S0000001_1/bronnen/KL9999/brief.pdf".into(), pdf.to_vec())],
        },
        Seed::Text {
            name: "li".into(),
            entry: LI_NAME.into(),
            text: li.clone(),
            others: vec![],
        },
        Seed::Text {
            name: "li beside gml".into(),
            entry: LI_NAME.into(),
            text: li.clone(),
            others: vec![(GI_NAME.into(), gml.clone())],
        },
    ];
    for (name, method) in [
        ("zip deflated", CompressionMethod::Deflated),
        ("zip stored", CompressionMethod::Stored),
    ] {
        seeds.push(Seed::Zip {
            name: name.into(),
            bytes: zip_of(
                &[
                    (GI_NAME, &gml),
                    (LI_NAME, &li),
                    ("99S0000001_1/GB_99S0000001_1.png", png),
                    ("99S0000001_1/bronnen/KL9999/brief.pdf", pdf),
                    ("99S0000001_1/GB_99S0000001_1.kkv_x", helper),
                ],
                method,
            ),
            unpacked,
        });
    }
    seeds.push(Seed::Zip {
        name: "zip transition".into(),
        bytes: zip_of(
            &[
                (
                    "99S0000001_1/GI_gebiedsinformatielevering_99S0000001_1.xml",
                    &gml12,
                ),
                (GI_NAME, &gml),
            ],
            CompressionMethod::Deflated,
        ),
        unpacked: 2 * gml.len(),
    });
    seeds.push(Seed::Zip {
        name: "zip lone xml".into(),
        bytes: zip_of(
            &[("levering/levering.xml", &gml)],
            CompressionMethod::Stored,
        ),
        unpacked: gml.len(),
    });
    seeds
}

// --------------------------------------------------------------------------- mutations

/// Tokens put into XML text: markup, entities, attributes the reader reads, geometry pieces,
/// numbers that are not, and characters XML forbids.
const XML_TOKENS: &[&str] = &[
    "<",
    ">",
    "</",
    "/>",
    "<a>",
    "</a>",
    "<a/>",
    "=",
    "\"",
    "'",
    " ",
    "\n",
    "\r",
    "\t",
    "&",
    "&amp;",
    "&lt;",
    "&#0;",
    "&#1;",
    "&#65;",
    "&#x110000;",
    "&#xD800;",
    "&#99999999999;",
    "&undefined;",
    "&#",
    "&#x;",
    "<![CDATA[",
    "]]>",
    "<![CDATA[x]]>",
    "<!--",
    "-->",
    "<!-- c -->",
    "<!-- a -- b -->",
    "<?pi x?>",
    "<?xml version=\"1.0\"?>",
    "<!DOCTYPE x [<!ENTITY e \"eeeeeeee\">]>",
    "<!DOCTYPE x SYSTEM \"http://example.org/x.dtd\">",
    "&e;",
    " x=\"1\"",
    " x=1",
    " x",
    " x=\"<\"",
    " gml:id=\"dup\"",
    " xlink:href=\"nl.imkl-KL9999.nowhere\"",
    " xlink:href=\"\"",
    " xlink:href=\"#\"",
    " xlink:href=\"a&amp;b\"",
    " xsi:nil=\"true\"",
    " xsi:nil=\"false\"",
    " xsi:nil=\"1\"",
    " nilReason=\"unknown\"",
    " uom=\"urn:ogc:def:uom:OGC::m\"",
    " srsName=\"urn:ogc:def:crs:EPSG::7415\"",
    " srsName=\"EPSG:4326\"",
    " srsName=\"\"",
    " srsName=\"EPSG:99999999999999999999\"",
    " srsDimension=\"3\"",
    " srsDimension=\"1\"",
    " srsDimension=\"0\"",
    " srsDimension=\"18446744073709551617\"",
    " xmlns=\"\"",
    " xmlns:gml=\"http://example.org/other\"",
    " xmlns:q=\"\"",
    "<gml:featureMember>",
    "</gml:featureMember>",
    "<gml:featureMembers>",
    "</gml:featureMembers>",
    "<gml:boundedBy>",
    "</gml:boundedBy>",
    "<gml:pos>1 2</gml:pos>",
    "<gml:pos>1</gml:pos>",
    "<gml:pos>1 2 3 4 5</gml:pos>",
    "<gml:posList>1 2 3</gml:posList>",
    "<gml:posList></gml:posList>",
    "<gml:Point><gml:pos>1 2</gml:pos></gml:Point>",
    "<gml:Point/>",
    "<gml:LineString><gml:posList>0 0 1 1</gml:posList></gml:LineString>",
    "<gml:LineString/>",
    "<gml:Curve><gml:segments>",
    "</gml:segments></gml:Curve>",
    "<gml:Curve/>",
    "<gml:LineStringSegment>",
    "<gml:Arc><gml:posList>0 0 1 1 2 0</gml:posList></gml:Arc>",
    "<gml:Polygon/>",
    "<gml:Polygon><gml:exterior/></gml:Polygon>",
    "<gml:exterior>",
    "<gml:interior>",
    "<gml:interior/>",
    "<gml:LinearRing>",
    "<gml:Ring/>",
    "<gml:curveMember/>",
    "<gml:surfaceMember/>",
    "<gml:surfaceMembers/>",
    "<gml:pointMember/>",
    "<gml:pointMembers/>",
    "<gml:MultiSurface/>",
    "<gml:MultiCurve/>",
    "<gml:MultiPoint/>",
    "<gml:Envelope/>",
    "<gml:Envelope><gml:lowerCorner>1 2</gml:lowerCorner></gml:Envelope>",
    "<gml:Surface><gml:patches/></gml:Surface>",
    "<gml:name>n</gml:name>",
    "NaN",
    "inf",
    "-inf",
    "1e309",
    "-1e309",
    "1e-400",
    "-0",
    "0x10",
    "1.",
    ".",
    "--1",
    "99999999999999999999999999999999",
    "\u{0}",
    "\u{1}",
    "\u{1F}",
    "\u{7F}",
    "\u{85}",
    "\u{FEFF}",
    "\u{FFFE}",
    "\u{FFFF}",
    "\u{10FFFF}",
    "é",
    "\u{200B}",
];

/// Names in the reader's vocabulary, swapped for one another.
const NAMES: &[&str] = &[
    "Point",
    "LineString",
    "Curve",
    "Polygon",
    "Surface",
    "MultiSurface",
    "MultiPolygon",
    "MultiCurve",
    "MultiLineString",
    "MultiPoint",
    "Envelope",
    "Arc",
    "Circle",
    "CompositeCurve",
    "posList",
    "pos",
    "segments",
    "LineStringSegment",
    "exterior",
    "interior",
    "LinearRing",
    "Ring",
    "curveMember",
    "curveMembers",
    "surfaceMember",
    "surfaceMembers",
    "pointMember",
    "pointMembers",
    "patches",
    "PolygonPatch",
    "featureMember",
    "featureMembers",
    "boundedBy",
    "FeatureCollection",
    "lowerCorner",
    "upperCorner",
    "href",
    "nil",
    "id",
    "srsName",
    "srsDimension",
    "uom",
    "nilReason",
    "schemaLocation",
    "28992",
    "7415",
    "gml:",
    "xlink:",
    "true",
    "false",
    "\"",
    "'",
];

/// Byte sequences that are not UTF-8.
const NOT_UTF8: &[&[u8]] = &[
    b"\xC3",
    b"\xFF",
    b"\xFE\xFF",
    b"\xED\xA0\x80",
    b"\xF4\x90\x80\x80",
    b"\xC0\x80",
    b"\x80",
];

fn find_all(hay: &[u8], needle: &[u8]) -> Vec<usize> {
    if needle.is_empty() || hay.len() < needle.len() {
        return Vec::new();
    }
    hay.windows(needle.len())
        .enumerate()
        .filter_map(|(i, w)| (w == needle).then_some(i))
        .collect()
}

/// The most a mutation lets an input grow to, so that a run stays quick. Large inputs are the
/// business of their own tests below.
const MAX_GROWN: usize = 4 * 1024 * 1024;

fn insert(data: &mut Vec<u8>, at: usize, piece: &[u8]) {
    let at = at.min(data.len());
    data.splice(at..at, piece.iter().copied());
}

/// One mutation that any bytes can take.
fn mutate_bytes(rng: &mut Rng, data: &mut Vec<u8>, donors: &[&[u8]]) -> &'static str {
    let len = data.len();
    match rng.below(9) {
        0 => {
            for _ in 0..rng.length(8) {
                let i = rng.below(len.max(1));
                if let Some(b) = data.get_mut(i) {
                    *b ^= 1 << rng.below(8);
                }
            }
            "flip bits"
        }
        1 => {
            let i = rng.below(len.max(1));
            if let Some(b) = data.get_mut(i) {
                *b = *rng.pick(&[
                    0x00, 0xFF, 0x7F, 0x80, b'<', b'>', b'&', b'"', b'/', b':', b' ',
                ]);
            }
            "set a byte"
        }
        2 => {
            data.truncate(rng.below(len));
            "cut short"
        }
        3 => {
            let at = rng.below(len);
            let n = rng.length(len - at.min(len)).min(len - at.min(len));
            data.drain(at..at + n);
            "delete a range"
        }
        4 => {
            let from = rng.below(len);
            let n = rng
                .length(len.saturating_sub(from))
                .min(len.saturating_sub(from));
            let piece = data[from..from + n].to_vec();
            let at = rng.below(len + 1);
            insert(data, at, &piece);
            "duplicate a range"
        }
        5 => {
            // Splice: the head of this input and the tail of another.
            let donor = *rng.pick(donors);
            let cut = rng.below(len + 1);
            let from = rng.below(donor.len() + 1);
            data.truncate(cut);
            data.extend_from_slice(&donor[from..]);
            "splice with another seed"
        }
        6 => {
            // Repeat a range many times: long runs, large inputs.
            let from = rng.below(len);
            let n = rng.length(256).min(len.saturating_sub(from)).max(1);
            let piece = data[from..(from + n).min(len)].to_vec();
            let times = 1 + rng.below((MAX_GROWN / piece.len().max(1)).clamp(1, 20_000));
            let at = rng.below(len + 1);
            let run: Vec<u8> = piece.repeat(times);
            insert(data, at, &run);
            "repeat a range"
        }
        7 => {
            let bad = *rng.pick(NOT_UTF8);
            let at = rng.below(len + 1);
            insert(data, at, bad);
            "insert bytes that are not UTF-8"
        }
        _ => {
            data.reverse();
            if rng.chance(50) {
                data.truncate(rng.below(len + 1));
            }
            "reverse"
        }
    }
}

/// One mutation that knows the input is XML text.
fn mutate_xml(rng: &mut Rng, data: &mut Vec<u8>) -> &'static str {
    let len = data.len();
    match rng.below(7) {
        0 | 1 => {
            let tok = rng.pick(XML_TOKENS).as_bytes();
            let at = rng.below(len + 1);
            insert(data, at, tok);
            "insert an XML token"
        }
        2 => {
            // Put a token where markup already is: inside a tag, or just after one.
            let marks: Vec<usize> = data
                .iter()
                .enumerate()
                .filter_map(|(i, b)| matches!(b, b'<' | b'>' | b' ' | b'"').then_some(i))
                .collect();
            if marks.is_empty() {
                return "no markup";
            }
            let at = *rng.pick(&marks) + usize::from(rng.chance(50));
            let tok = rng.pick(XML_TOKENS).as_bytes();
            insert(data, at, tok);
            "insert a token at markup"
        }
        3 => {
            // Swap one name of the reader's vocabulary for another.
            let from = rng.pick(NAMES).as_bytes();
            let hits = find_all(data, from);
            if hits.is_empty() {
                return "no name to swap";
            }
            let at = *rng.pick(&hits);
            let to = rng.pick(NAMES).as_bytes();
            data.splice(at..at + from.len(), to.iter().copied());
            "swap a name"
        }
        4 => {
            // Replace a number with one that is not quite.
            let digits: Vec<usize> = data
                .iter()
                .enumerate()
                .filter_map(|(i, b)| b.is_ascii_digit().then_some(i))
                .collect();
            if digits.is_empty() {
                return "no number";
            }
            let start = *rng.pick(&digits);
            let end = data[start..]
                .iter()
                .position(|b| !(b.is_ascii_digit() || *b == b'.'))
                .map_or(data.len(), |n| start + n);
            let to = rng.pick(&[
                "",
                "0",
                "-1",
                "1e308",
                "1e309",
                "NaN",
                "inf",
                "1 2",
                "1.2.3",
                "\u{0}",
                "١٢",
                "99999999999999999999999",
            ]);
            data.splice(start..end, to.bytes());
            "replace a number"
        }
        5 => {
            // Nest an element very deep at some point.
            let depth = rng.length(200_000);
            let mut piece = b"<a>".repeat(depth);
            if rng.chance(50) {
                piece.extend(b"</a>".repeat(depth));
            }
            let at = rng.below(len + 1);
            insert(data, at, &piece);
            "nest deep"
        }
        _ => {
            // Remove one tag: an end tag goes missing, or a start tag.
            let opens = find_all(data, b"<");
            if opens.is_empty() {
                return "no tag";
            }
            let at = *rng.pick(&opens);
            let end = data[at..]
                .iter()
                .position(|b| *b == b'>')
                .map_or(data.len(), |n| at + n + 1);
            data.drain(at..end);
            "remove a tag"
        }
    }
}

/// One mutation that knows the input is a zip: overwrite a numeric field of a header (sizes,
/// offsets, counts, name lengths, the method) with a value at an edge.
fn mutate_zip(rng: &mut Rng, data: &mut [u8]) -> &'static str {
    // (signature, offsets of its 2- and 4-byte fields)
    const LOCAL: (&[u8], &[(usize, usize)]) = (
        b"PK\x03\x04",
        &[
            (4, 2),
            (6, 2),
            (8, 2),
            (14, 4),
            (18, 4),
            (22, 4),
            (26, 2),
            (28, 2),
        ],
    );
    const CENTRAL: (&[u8], &[(usize, usize)]) = (
        b"PK\x01\x02",
        &[
            (4, 2),
            (6, 2),
            (8, 2),
            (10, 2),
            (16, 4),
            (20, 4),
            (24, 4),
            (28, 2),
            (30, 2),
            (32, 2),
            (34, 2),
            (38, 4),
            (42, 4),
        ],
    );
    const END: (&[u8], &[(usize, usize)]) = (
        b"PK\x05\x06",
        &[(4, 2), (6, 2), (8, 2), (10, 2), (12, 4), (16, 4), (20, 2)],
    );
    let (sig, fields) = *rng.pick(&[LOCAL, CENTRAL, CENTRAL, END]);
    let hits = find_all(data, sig);
    if hits.is_empty() {
        return "no zip header";
    }
    let at = *rng.pick(&hits);
    let (off, width) = *rng.pick(fields);
    let len = data.len() as u64;
    let any = rng.next();
    let value: u64 = *rng.pick(&[
        0,
        1,
        2,
        8,
        12,
        99,
        0x7FFF,
        0xFFFF,
        0x7FFF_FFFF,
        0xFFFF_FFFF,
        len,
        len + 1,
        len.saturating_sub(1),
        100 * 1024 * 1024,
        300 * 1024 * 1024,
        any,
    ]);
    let bytes = value.to_le_bytes();
    for (k, b) in bytes.iter().take(width).enumerate() {
        if let Some(slot) = data.get_mut(at + off + k) {
            *slot = *b;
        }
    }
    "overwrite a zip header field"
}

// --------------------------------------------------------------------------- the worker

/// One input to read.
struct Job {
    zip: Vec<u8>,
    /// The GML or LI text inside it, when the zip was built here around a mutated text: what the
    /// well-formedness oracle checks.
    text: Option<Vec<u8>>,
    limits: Limits,
}

#[derive(Debug)]
enum Outcome {
    Read {
        features: usize,
        issues: u64,
        reported: usize,
    },
    Refused(ReadError),
    /// The read panicked, or the levering it returned broke an invariant.
    Broken(String),
}

struct Done {
    outcome: Outcome,
    peak: usize,
    elapsed: Duration,
}

/// What a report holds beyond the features: how many lines a reader would see.
fn reported(lev: &Levering) -> usize {
    let r = &lev.report;
    r.attributes_not_kept.len()
        + r.elements_not_kept.len()
        + r.text_not_kept.len()
        + r.root_elements_not_read.len()
        + r.issues.len()
        + r.unresolved_references.len()
        + r.duplicate_ids.len()
        + r.notes.len()
}

/// Checks what a levering that was read must satisfy, and returns what to count of it.
fn check(lev: &Levering) -> Result<Outcome, String> {
    let r = &lev.report;
    let kept = |total: u64| usize::try_from(total).unwrap_or(usize::MAX).min(MAX_ISSUES);
    if r.issues.len() != kept(r.issues_total) {
        return Err(format!(
            "report keeps {} issues of {} (at most {MAX_ISSUES})",
            r.issues.len(),
            r.issues_total
        ));
    }
    if r.unresolved_references.len() != kept(r.unresolved_references_total) {
        return Err(format!(
            "report keeps {} unresolved references of {}",
            r.unresolved_references.len(),
            r.unresolved_references_total
        ));
    }
    let counted: u64 = r.class_counts.values().sum();
    if counted != lev.features.len() as u64 {
        return Err(format!(
            "classCounts add up to {counted}, but {} features were read",
            lev.features.len()
        ));
    }
    let json = to_json(lev);
    if let Err(e) = serde_json::from_str::<serde_json::Value>(&json) {
        return Err(format!("to_json is not valid JSON: {e}"));
    }
    Ok(Outcome::Read {
        features: lev.features.len(),
        issues: r.issues_total,
        reported: reported(lev),
    })
}

/// Reads a job, measuring the read alone (its time and its peak memory), then checks the result.
fn run(job: &Job) -> Done {
    let t = Instant::now();
    counting::start();
    let read = panic::catch_unwind(AssertUnwindSafe(|| read_zip(&job.zip, &job.limits)));
    let peak = counting::stop();
    let elapsed = t.elapsed();
    let outcome = match read {
        Err(p) => Outcome::Broken(format!("panic: {}", panic_message(&*p))),
        Ok(Err(e)) => Outcome::Refused(e),
        Ok(Ok(lev)) => panic::catch_unwind(AssertUnwindSafe(|| check(&lev)))
            .unwrap_or_else(|p| Err(format!("panic in a check: {}", panic_message(&*p))))
            .unwrap_or_else(Outcome::Broken),
    };
    Done {
        outcome,
        peak,
        elapsed,
    }
}

fn panic_message(p: &(dyn std::any::Any + Send)) -> String {
    p.downcast_ref::<&str>()
        .map(|s| (*s).to_string())
        .or_else(|| p.downcast_ref::<String>().cloned())
        .unwrap_or_else(|| "a panic without a message".into())
}

/// A thread that reads one job at a time. Its stack is 1 MiB, the smallest a caller is likely to
/// run the reader on (a Windows main thread, a browser worker).
struct Worker {
    jobs: mpsc::Sender<Job>,
    done: mpsc::Receiver<Done>,
}

impl Worker {
    fn new() -> Self {
        let (jobs, job_rx) = mpsc::channel::<Job>();
        let (done_tx, done) = mpsc::channel::<Done>();
        thread::Builder::new()
            .name("robustness worker".into())
            .stack_size(1 << 20)
            .spawn(move || {
                for job in job_rx {
                    if done_tx.send(run(&job)).is_err() {
                        break;
                    }
                }
            })
            .expect("spawn the worker");
        Self { jobs, done }
    }

    /// Reads one job, or gives up on it after `limit` (the worker is then left behind).
    fn read(&self, job: Job, limit: Duration) -> Option<Done> {
        self.jobs.send(job).ok()?;
        self.done.recv_timeout(limit).ok()
    }
}

// --------------------------------------------------------------------------- oracles

/// What an independent XML parser says about a delivery file's text.
enum Verdict {
    WellFormed,
    /// Not UTF-8: the reader must refuse it.
    NotUtf8,
    /// A namespace error only (an unbound prefix, say): the reader reads local names and may
    /// accept it.
    NamespaceOnly,
    Malformed(String),
}

fn verdict(text: &[u8]) -> Verdict {
    let text = text.strip_prefix(b"\xEF\xBB\xBF").unwrap_or(text);
    let Ok(s) = std::str::from_utf8(text) else {
        return Verdict::NotUtf8;
    };
    let opts = roxmltree::ParsingOptions {
        allow_dtd: true,
        nodes_limit: u32::MAX,
    };
    match roxmltree::Document::parse_with_options(s, opts) {
        Ok(_) => Verdict::WellFormed,
        Err(e) => {
            use roxmltree::Error as E;
            let namespace = matches!(
                e,
                E::InvalidXmlPrefixUri(..)
                    | E::UnexpectedXmlUri(..)
                    | E::UnexpectedXmlnsUri(..)
                    | E::InvalidElementNamePrefix(..)
                    | E::UnknownNamespace(..)
            );
            if namespace {
                Verdict::NamespaceOnly
            } else {
                Verdict::Malformed(e.to_string())
            }
        }
    }
}

/// The memory a read may use: proportional to what it reads, with room for the records (a
/// four-byte `<a/>` becomes a property of a hundred bytes and more) and a fixed floor.
fn budget(input: usize) -> usize {
    16 * 1024 * 1024 + 128 * input
}

/// The time a read may take: generous, since a slow machine must pass, but far below a hang.
fn time_limit(input: usize) -> Duration {
    let scale = if cfg!(debug_assertions) { 20 } else { 1 };
    Duration::from_millis(scale * (2000 + 1000 * (input as u64 / (1024 * 1024))))
}

// --------------------------------------------------------------------------- the campaign

struct Failure {
    seed: u64,
    what: String,
    input: Vec<u8>,
}

#[derive(Default)]
struct Tally {
    runs: u64,
    read: u64,
    read_with_report: u64,
    refused: std::collections::BTreeMap<&'static str, u64>,
    namespace_only_read: u64,
    max_ratio: f64,
    max_ratio_seed: u64,
    max_ms: u128,
    max_ms_seed: u64,
}

fn out_dir() -> PathBuf {
    std::env::var_os("OPENKLIC_ROBUSTNESS_OUT").map_or_else(
        || std::env::temp_dir().join("openklic-robustness"),
        PathBuf::from,
    )
}

fn env_u64(name: &str) -> Option<u64> {
    std::env::var(name).ok().and_then(|v| v.trim().parse().ok())
}

/// Builds one damaged input from a seed.
fn damage(seed: &Seed, rng: &mut Rng, donors: &[&[u8]]) -> (Job, usize, Vec<&'static str>) {
    let mut steps = Vec::new();
    let rounds = 1 + rng.below(4);
    match seed {
        Seed::Text {
            entry,
            text,
            others,
            ..
        } => {
            let mut t = text.clone();
            for _ in 0..rounds {
                steps.push(if rng.chance(65) {
                    mutate_xml(rng, &mut t)
                } else {
                    mutate_bytes(rng, &mut t, donors)
                });
            }
            let method = if rng.chance(70) {
                CompressionMethod::Stored
            } else {
                CompressionMethod::Deflated
            };
            let mut entries: Vec<(&str, &[u8])> = vec![(entry.as_str(), t.as_slice())];
            entries.extend(others.iter().map(|(n, d)| (n.as_str(), d.as_slice())));
            let unpacked = entries.iter().map(|(_, d)| d.len()).sum::<usize>();
            let zip = zip_of(&entries, method);
            (
                Job {
                    zip,
                    text: Some(t),
                    limits: Limits::default(),
                },
                unpacked,
                steps,
            )
        }
        Seed::Zip {
            bytes, unpacked, ..
        } => {
            let mut z = bytes.clone();
            for _ in 0..rounds {
                steps.push(if rng.chance(40) {
                    mutate_zip(rng, &mut z)
                } else {
                    mutate_bytes(rng, &mut z, donors)
                });
            }
            let len = z.len();
            (
                Job {
                    zip: z,
                    text: None,
                    limits: Limits::default(),
                },
                (*unpacked).max(len),
                steps,
            )
        }
    }
}

fn campaign(seeds: &[Seed], first_seed: u64, iterations: u64, seconds: Option<u64>) -> Tally {
    let donors: Vec<&[u8]> = seeds
        .iter()
        .map(|s| match s {
            Seed::Text { text, .. } => text.as_slice(),
            Seed::Zip { bytes, .. } => bytes.as_slice(),
        })
        .collect();
    let mut worker = Worker::new();
    let mut tally = Tally::default();
    let mut failures: Vec<Failure> = Vec::new();
    let started = Instant::now();
    let mut n = 0u64;
    loop {
        let more = match seconds {
            Some(s) => started.elapsed() < Duration::from_secs(s),
            None => n < iterations,
        };
        if !more || failures.len() >= 10 {
            break;
        }
        let seed = first_seed + n;
        n += 1;
        let mut rng = Rng(seed);
        let s = &seeds[rng.below(seeds.len())];
        let (job, size, steps) = damage(s, &mut rng, &donors);
        if std::env::var_os("OPENKLIC_ROBUSTNESS_VERBOSE").is_some() {
            eprintln!("seed {seed}: {} after {}", s.name(), steps.join(", "));
        }
        let zip_copy = job.zip.clone();
        // Asked only of what the reader accepts (which nests at most 128 deep): roxmltree's
        // own parser overflows its stack on a document nested 200,000 deep.
        let text = job.text.clone();
        let limit = time_limit(size.max(zip_copy.len()));
        let what = format!("{} after {}", s.name(), steps.join(", "));
        let Some(done) = worker.read(job, limit) else {
            failures.push(Failure {
                seed,
                what: format!("no answer within {limit:?}: {what}"),
                input: zip_copy,
            });
            // The worker is stuck on that input; carry on with a new one.
            worker = Worker::new();
            continue;
        };
        tally.runs += 1;
        let ratio = done.peak as f64 / size.max(zip_copy.len()).max(1) as f64;
        if ratio > tally.max_ratio {
            tally.max_ratio = ratio;
            tally.max_ratio_seed = seed;
        }
        if done.elapsed.as_millis() > tally.max_ms {
            tally.max_ms = done.elapsed.as_millis();
            tally.max_ms_seed = seed;
        }
        let mut fail = |why: String| {
            failures.push(Failure {
                seed,
                what: format!("{why}: {what}"),
                input: zip_copy.clone(),
            });
        };
        if done.peak > budget(size.max(zip_copy.len())) {
            fail(format!(
                "used {} MB for an input of {} kB",
                done.peak / (1024 * 1024),
                size.max(zip_copy.len()) / 1024
            ));
        }
        match done.outcome {
            Outcome::Broken(why) => fail(why),
            Outcome::Refused(e) => *tally.refused.entry(e.kind()).or_default() += 1,
            Outcome::Read {
                reported, issues, ..
            } => {
                tally.read += 1;
                if reported > 0 || issues > 0 {
                    tally.read_with_report += 1;
                }
                match text.as_deref().map(verdict) {
                    Some(Verdict::Malformed(e)) => {
                        fail(format!(
                            "read a delivery file that is not well-formed ({e})"
                        ));
                    }
                    Some(Verdict::NotUtf8) => fail("read a delivery file that is not UTF-8".into()),
                    Some(Verdict::NamespaceOnly) => tally.namespace_only_read += 1,
                    Some(Verdict::WellFormed) | None => {}
                }
            }
        }
    }
    let dir = out_dir();
    if !failures.is_empty() {
        let _ = std::fs::create_dir_all(&dir);
    }
    for f in &failures {
        let path = dir.join(format!("seed-{}.zip", f.seed));
        let _ = std::fs::write(&path, &f.input);
        eprintln!("FAIL seed {}: {} ({})", f.seed, f.what, path.display());
    }
    eprintln!(
        "robustness: {} inputs from seed {first_seed} in {:.1} s: {} read ({} with something \
         reported, {} with namespace errors only), refused {:?}; peak memory at most {:.1}x the \
         input (seed {}), slowest {} ms (seed {})",
        tally.runs,
        started.elapsed().as_secs_f64(),
        tally.read,
        tally.read_with_report,
        tally.namespace_only_read,
        tally.refused,
        tally.max_ratio,
        tally.max_ratio_seed,
        tally.max_ms,
        tally.max_ms_seed,
    );
    assert!(
        failures.is_empty(),
        "{} damaged inputs broke the reader; they are in {}",
        failures.len(),
        dir.display()
    );
    tally
}

#[test]
fn damaged_synthetic_leveringen_never_break_the_reader() {
    let default = if cfg!(debug_assertions) { 400 } else { 3000 };
    let iterations = env_u64("OPENKLIC_ROBUSTNESS_ITERATIONS").unwrap_or(default);
    let seconds = env_u64("OPENKLIC_ROBUSTNESS_SECONDS");
    let first = env_u64("OPENKLIC_ROBUSTNESS_SEED").unwrap_or(1);
    let tally = campaign(&synthetic_seeds(), first, iterations, seconds);
    // The run must reach the XML reader, not only the zip reader, and some inputs must get
    // through it to the records and the report.
    let xml = tally.refused.get("xml").copied().unwrap_or(0);
    assert!(
        tally.read + xml > tally.runs / 4,
        "too few inputs reached the XML reader"
    );
    assert!(
        tally.read > tally.runs / 20,
        "too few inputs were read at all"
    );
}

/// The same over the real corpus: run only locally, by path, never committed or copied
/// (`OPENKLIC_CORPUS`). The unchanged corpus is read first, to measure what it needs.
#[test]
#[ignore = "needs OPENKLIC_CORPUS; run with --ignored --release"]
fn damaged_corpus_leveringen_never_break_the_reader() {
    let Some(dir) = std::env::var_os("OPENKLIC_CORPUS") else {
        eprintln!("OPENKLIC_CORPUS is not set; nothing to do");
        return;
    };
    let mut zips: Vec<PathBuf> = std::fs::read_dir(&dir)
        .expect("read OPENKLIC_CORPUS")
        .filter_map(Result::ok)
        .map(|e| e.path())
        .filter(|p| p.extension().is_some_and(|e| e.eq_ignore_ascii_case("zip")))
        .collect();
    zips.sort();
    assert!(!zips.is_empty(), "no zips in OPENKLIC_CORPUS");
    let worker = Worker::new();
    let mut seeds = Vec::new();
    for z in &zips {
        let bytes = std::fs::read(z).expect("read a corpus zip");
        let (gi_name, gi) = delivery_file(&bytes);
        let job = Job {
            zip: bytes.clone(),
            text: None,
            limits: Limits::default(),
        };
        let done = worker
            .read(job, time_limit(gi.len()))
            .expect("the corpus reads in time");
        assert!(
            matches!(done.outcome, Outcome::Read { .. }),
            "{}: {:?}",
            z.display(),
            done.outcome
        );
        eprintln!(
            "{}: {:.1} MB of GML, peak {:.1} MB ({:.1}x), {} ms",
            z.file_name().unwrap_or_default().to_string_lossy(),
            gi.len() as f64 / 1e6,
            done.peak as f64 / 1e6,
            done.peak as f64 / gi.len() as f64,
            done.elapsed.as_millis()
        );
        assert!(done.peak <= budget(gi.len()));
        let name = z
            .file_stem()
            .unwrap_or_default()
            .to_string_lossy()
            .into_owned();
        seeds.push(Seed::Text {
            name: format!("{name} gml"),
            entry: gi_name,
            text: gi.clone(),
            others: vec![],
        });
        seeds.push(Seed::Zip {
            name: format!("{name} zip"),
            bytes,
            unpacked: gi.len(),
        });
    }
    drop(worker);
    let iterations = env_u64("OPENKLIC_ROBUSTNESS_ITERATIONS").unwrap_or(240);
    let seconds = env_u64("OPENKLIC_ROBUSTNESS_SECONDS");
    let first = env_u64("OPENKLIC_ROBUSTNESS_SEED").unwrap_or(1);
    campaign(&seeds, first, iterations, seconds);
}

/// The GML entry of a zip and its bytes.
fn delivery_file(zip_bytes: &[u8]) -> (String, Vec<u8>) {
    let mut archive = zip::ZipArchive::new(Cursor::new(zip_bytes)).expect("a corpus zip");
    let names: Vec<String> = archive
        .file_names()
        .filter_map(Result::ok)
        .map(|n| n.to_string())
        .collect();
    let base = |n: &str| n.rsplit('/').next().unwrap_or(n).to_ascii_lowercase();
    let name = names
        .iter()
        .find(|n| base(n).starts_with("gi_") && base(n).ends_with("_v2.xml"))
        .or_else(|| {
            names
                .iter()
                .find(|n| base(n).starts_with("gi_") && base(n).ends_with(".xml"))
        })
        .expect("a GI_*.xml")
        .clone();
    let mut out = Vec::new();
    archive
        .by_name(&name)
        .expect("the GI entry")
        .read_to_end(&mut out)
        .expect("read the GI entry");
    (name, out)
}

// --------------------------------------------------------------------------- named cases

/// Reads one zip on the worker and returns what happened.
fn read_once(zip: Vec<u8>, limits: Limits) -> Done {
    read_once_sized(zip, limits, 0)
}

/// As `read_once`, with the time limit set by what the zip unpacks to.
fn read_once_sized(zip: Vec<u8>, limits: Limits, unpacked: usize) -> Done {
    let size = zip.len().max(unpacked);
    let worker = Worker::new();
    worker
        .read(
            Job {
                zip,
                text: None,
                limits,
            },
            time_limit(size),
        )
        .expect("an answer within the time limit")
}

fn gml_zip(text: &[u8]) -> Vec<u8> {
    zip_of(&[(GI_NAME, text)], CompressionMethod::Stored)
}

fn refused(done: &Done) -> Option<&'static str> {
    match &done.outcome {
        Outcome::Refused(e) => Some(e.kind()),
        _ => None,
    }
}

#[test]
fn every_truncation_of_a_zip_is_refused() {
    for method in [CompressionMethod::Deflated, CompressionMethod::Stored] {
        let zip = zip_of(
            &[(GI_NAME, &synthetic_gml()), (LI_NAME, &synthetic_li())],
            method,
        );
        let stride = if cfg!(debug_assertions) { 7 } else { 1 };
        for cut in (0..zip.len()).step_by(stride) {
            let done = read_once(zip[..cut].to_vec(), Limits::default());
            assert!(
                refused(&done).is_some(),
                "{method:?} cut at {cut} of {}: {:?}",
                zip.len(),
                done.outcome
            );
        }
    }
}

#[test]
fn every_truncation_of_the_gml_is_refused() {
    let gml = synthetic_gml();
    // Up to the root's end tag the document is incomplete; past it only a newline remains.
    let end = find_all(&gml, b"</gml:FeatureCollection>")[0] + "</gml:FeatureCollection>".len();
    let stride = if cfg!(debug_assertions) { 11 } else { 1 };
    let worker = Worker::new();
    for cut in (0..end).step_by(stride) {
        let job = Job {
            zip: gml_zip(&gml[..cut]),
            text: None,
            limits: Limits::default(),
        };
        let done = worker.read(job, time_limit(cut)).expect("in time");
        assert_eq!(
            refused(&done),
            Some("xml"),
            "cut at {cut}: {:?} (…{})",
            done.outcome,
            String::from_utf8_lossy(&gml[cut.saturating_sub(40)..cut])
        );
    }
    let done = read_once(gml_zip(&gml[..end]), Limits::default());
    assert!(
        matches!(done.outcome, Outcome::Read { .. }),
        "{:?}",
        done.outcome
    );
}

/// Wraps an element into the synthetic GML's first feature.
fn with_in_first_feature(piece: &str) -> Vec<u8> {
    let gml = String::from_utf8(synthetic_gml()).expect("UTF-8");
    gml.replacen(
        "<imkl:leveringsvolgnummer>",
        &format!("{piece}<imkl:leveringsvolgnummer>"),
        1,
    )
    .into_bytes()
}

#[test]
fn deep_nesting_is_refused_quickly_and_in_little_memory() {
    let deep = 1_000_000;
    let open = "<a>".repeat(deep);
    let both = format!("{open}{}", "</a>".repeat(deep));
    let gml = String::from_utf8(synthetic_gml()).expect("UTF-8");
    let cases: Vec<(&str, Vec<u8>)> = vec![
        ("inside a feature", with_in_first_feature(&both)),
        ("unclosed, inside a feature", with_in_first_feature(&open)),
        (
            "a root element that is not a feature member",
            gml.replacen(
                "<gml:featureMember>",
                &format!("{both}<gml:featureMember>"),
                1,
            )
            .into_bytes(),
        ),
        (
            "inside a feature member, as the feature",
            gml.replacen(
                "<gml:featureMember>",
                &format!("<gml:featureMember>{both}"),
                1,
            )
            .into_bytes(),
        ),
        ("as the whole document", both.clone().into_bytes()),
    ];
    for (what, text) in cases {
        let done = read_once(gml_zip(&text), Limits::default());
        assert!(
            done.peak <= budget(text.len()),
            "{what}: {} MB",
            done.peak / (1024 * 1024)
        );
        assert!(
            !matches!(done.outcome, Outcome::Broken(_)),
            "{what}: {:?}",
            done.outcome
        );
    }
    // In the leveringsinformatie, which is read as one tree.
    let li = String::from_utf8(synthetic_li()).expect("UTF-8").replacen(
        "<lev:Klicnummer>",
        &format!("{both}<lev:Klicnummer>"),
        1,
    );
    let done = read_once(
        zip_of(&[(LI_NAME, li.as_bytes())], CompressionMethod::Stored),
        Limits::default(),
    );
    assert_eq!(refused(&done), Some("xml"), "{:?}", done.outcome);
}

/// A GML of many features, all alike.
fn many_features(n: usize, filler: &str) -> Vec<u8> {
    let mut s = String::from(
        "<?xml version=\"1.0\"?>\n<gml:FeatureCollection xmlns:gml=\"http://www.opengis.net/gml/3.2\" \
         xmlns:imkl=\"http://www.geostandaarden.nl/imkl/wibon\">\n",
    );
    for i in 0..n {
        s.push_str(&format!(
            "<gml:featureMember><imkl:Kast gml:id=\"k{i}\"><imkl:label>{filler}</imkl:label>\
             <imkl:geometry><gml:Point srsName=\"EPSG:28992\"><gml:pos>{i}.5 1.25</gml:pos>\
             </gml:Point></imkl:geometry></imkl:Kast></gml:featureMember>\n"
        ));
    }
    s.push_str("</gml:FeatureCollection>\n");
    s.into_bytes()
}

#[test]
fn a_huge_levering_reads_in_time_and_in_proportion() {
    // Bigger than any real levering (the corpus's largest GML is about 31 MB) in a release build.
    let n = if cfg!(debug_assertions) {
        20_000
    } else {
        400_000
    };
    let gml = many_features(n, "label");
    if let Some(dir) = std::env::var_os("OPENKLIC_ROBUSTNESS_DUMP") {
        // For timing the same input outside this test (never inside the repository).
        let _ = std::fs::write(Path::new(&dir).join("many_features.xml"), &gml);
    }
    let done = read_once_sized(
        zip_of(&[(GI_NAME, &gml)], CompressionMethod::Deflated),
        Limits::default(),
        gml.len(),
    );
    assert!(
        matches!(done.outcome, Outcome::Read { features, .. } if features == n),
        "{:?}",
        done.outcome
    );
    assert!(
        done.peak <= budget(gml.len()),
        "{} MB",
        done.peak / (1024 * 1024)
    );
    eprintln!(
        "{n} features, {:.1} MB of GML: {} ms, peak {:.1} MB",
        gml.len() as f64 / 1e6,
        done.elapsed.as_millis(),
        done.peak as f64 / 1e6
    );
    // One text of 64 MB.
    let big = "x".repeat(if cfg!(debug_assertions) { 4 } else { 64 } << 20);
    let gml = many_features(1, &big);
    let done = read_once_sized(gml_zip(&gml), Limits::default(), gml.len());
    assert!(
        matches!(done.outcome, Outcome::Read { .. }),
        "{:?}",
        done.outcome
    );
    assert!(done.peak <= budget(gml.len()));
}

#[test]
fn a_delivery_file_over_the_limit_is_refused() {
    let gml = many_features(2_000, "label");
    let limits = Limits {
        max_xml_bytes: 64 * 1024,
        ..Limits::default()
    };
    for method in [CompressionMethod::Deflated, CompressionMethod::Stored] {
        let done = read_once(zip_of(&[(GI_NAME, &gml)], method), limits);
        assert_eq!(refused(&done), Some("too_large"), "{:?}", done.outcome);
        assert!(done.peak < 8 * 1024 * 1024, "{} kB", done.peak / 1024);
    }
}

/// Overwrites a little-endian field of every header with this signature.
fn patch(zip: &mut [u8], signature: &[u8], offset: usize, value: u32) {
    for at in find_all(zip, signature) {
        zip[at + offset..at + offset + 4].copy_from_slice(&value.to_le_bytes());
    }
}

#[test]
fn declared_sizes_do_not_make_the_reader_allocate() {
    // A small zip whose headers claim a GML of 300 MB, compressed to 2 MB: within every limit
    // (ratio 150, total under 2000 MB), but the archive holds a few kilobytes.
    let gml = synthetic_gml();
    for method in [CompressionMethod::Deflated, CompressionMethod::Stored] {
        let mut zip = zip_of(&[(GI_NAME, &gml)], method);
        for (sig, compressed, uncompressed) in
            [(&b"PK\x01\x02"[..], 20, 24), (b"PK\x03\x04", 18, 22)]
        {
            patch(&mut zip, sig, compressed, 2 * 1024 * 1024);
            patch(&mut zip, sig, uncompressed, 300 * 1024 * 1024);
        }
        let done = read_once(zip, Limits::default());
        assert!(refused(&done).is_some(), "{method:?}: {:?}", done.outcome);
        assert!(
            done.peak < 16 * 1024 * 1024,
            "{method:?}: {} MB for a zip of {} kB",
            done.peak / (1024 * 1024),
            gml.len() / 1024
        );
    }
}

#[test]
fn an_entry_that_unpacks_to_more_than_it_declares_is_refused() {
    let gml = synthetic_gml();
    for method in [CompressionMethod::Deflated, CompressionMethod::Stored] {
        let mut zip = zip_of(&[(GI_NAME, &gml)], method);
        let small = u32::try_from(gml.len() / 2).expect("small");
        patch(&mut zip, b"PK\x01\x02", 24, small);
        patch(&mut zip, b"PK\x03\x04", 22, small);
        let done = read_once(zip, Limits::default());
        assert_eq!(
            refused(&done),
            Some("zip"),
            "{method:?}: {:?}",
            done.outcome
        );
    }
}

#[test]
fn malformed_xml_is_refused() {
    let gml = String::from_utf8(synthetic_gml()).expect("UTF-8");
    let first = "<imkl:leveringsvolgnummer>1</imkl:leveringsvolgnummer>";
    let swap = |to: &str| gml.replacen(first, to, 1);
    let cases: Vec<(&str, String)> = vec![
        ("an empty file", String::new()),
        ("only whitespace", "  \n ".into()),
        ("only a declaration", "<?xml version=\"1.0\"?>".into()),
        (
            "an end tag that does not match",
            swap("<imkl:leveringsvolgnummer>1</imkl:other>"),
        ),
        ("an end tag with no start", swap("</imkl:x>")),
        (
            "an unquoted attribute",
            swap("<imkl:leveringsvolgnummer x=1>1</imkl:leveringsvolgnummer>"),
        ),
        (
            "an attribute without a value",
            swap("<imkl:leveringsvolgnummer x>1</imkl:leveringsvolgnummer>"),
        ),
        (
            "a duplicated attribute",
            swap("<imkl:leveringsvolgnummer uom=\"a\" uom=\"b\">1</imkl:leveringsvolgnummer>"),
        ),
        (
            "a duplicated gml:id",
            gml.replacen(
                "gml:id=\"nl.imkl-KL9999.levering\"",
                "gml:id=\"a\" gml:id=\"b\"",
                1,
            ),
        ),
        (
            "an undefined entity",
            swap("<imkl:leveringsvolgnummer>&nbsp;</imkl:leveringsvolgnummer>"),
        ),
        (
            "an undefined entity in an attribute",
            swap("<imkl:leveringsvolgnummer uom=\"&x;\">1</imkl:leveringsvolgnummer>"),
        ),
        (
            "a bare ampersand",
            swap("<imkl:leveringsvolgnummer>a & b</imkl:leveringsvolgnummer>"),
        ),
        (
            "a character reference XML forbids",
            swap("<imkl:leveringsvolgnummer>&#0;</imkl:leveringsvolgnummer>"),
        ),
        (
            "a control character",
            swap("<imkl:leveringsvolgnummer>a\u{1}b</imkl:leveringsvolgnummer>"),
        ),
        (
            "a NUL",
            swap("<imkl:leveringsvolgnummer>a\u{0}b</imkl:leveringsvolgnummer>"),
        ),
        (
            "a non-character",
            swap("<imkl:leveringsvolgnummer>a\u{FFFE}b</imkl:leveringsvolgnummer>"),
        ),
        ("text after the root", format!("{gml}trailing")),
        ("a second root", format!("{gml}<gml:FeatureCollection/>")),
        (
            "text before the root",
            gml.replacen("<gml:FeatureCollection", "x<gml:FeatureCollection", 1),
        ),
        ("an unclosed comment", swap("<!-- open")),
        ("an unclosed CDATA section", swap("<![CDATA[ open")),
        (
            "a < in an attribute value",
            swap("<imkl:leveringsvolgnummer uom=\"a<b\">1</imkl:leveringsvolgnummer>"),
        ),
        (
            "an attribute name ending in a colon",
            swap("<imkl:leveringsvolgnummer uom:=\"m\">1</imkl:leveringsvolgnummer>"),
        ),
        (
            "a local name starting with a hyphen",
            swap("<imkl:-leveringsvolgnummer>1</imkl:-leveringsvolgnummer>"),
        ),
        (
            "two colons in a name",
            swap("<imkl:gml:leveringsvolgnummer>1</imkl:gml:leveringsvolgnummer>"),
        ),
        (
            "no space between attributes",
            swap("<imkl:leveringsvolgnummer uom=\"m\"nilReason=\"x\">1</imkl:leveringsvolgnummer>"),
        ),
        (
            "a processing instruction that is not one",
            swap("<?&lt;x ?><imkl:leveringsvolgnummer>1</imkl:leveringsvolgnummer>"),
        ),
    ];
    let mut wrong = Vec::new();
    for (what, text) in &cases {
        let done = read_once(gml_zip(text.as_bytes()), Limits::default());
        if refused(&done) != Some("xml") {
            wrong.push(format!("{what}: {:?}", done.outcome));
        }
    }
    assert!(wrong.is_empty(), "accepted:\n{}", wrong.join("\n"));
}

#[test]
fn the_deepest_levering_read_is_json_its_readers_take() {
    // 31 levels below the feature is the most that is read; its JSON must go back through
    // serde_json, whose default limit is 128 levels. One level more is refused.
    for (levels, read) in [(31, true), (32, false)] {
        let nest = format!(
            "{}x{}",
            "<imkl:n>".repeat(levels),
            "</imkl:n>".repeat(levels)
        );
        let gml = with_in_first_feature(&nest);
        match read_zip(&gml_zip(&gml), &Limits::default()) {
            Ok(lev) => {
                assert!(read, "{levels} levels were read");
                let json = to_json(&lev);
                assert!(serde_json::from_str::<serde_json::Value>(&json).is_ok());
            }
            Err(e) => assert!(!read, "{levels} levels: {e}"),
        }
    }
}

#[test]
fn an_empty_root_is_a_levering_without_features() {
    let text = "<gml:FeatureCollection xmlns:gml=\"g\" gml:id=\"c\"/>";
    let done = read_once(gml_zip(text.as_bytes()), Limits::default());
    assert!(
        matches!(done.outcome, Outcome::Read { features: 0, .. }),
        "{:?}",
        done.outcome
    );
}

#[test]
fn a_folder_reader_survives_deep_folders() {
    let root = std::env::temp_dir().join(format!("openklic-deep-{}", std::process::id()));
    let mut p = root.clone();
    for i in 0..40 {
        p.push(format!("d{i}"));
    }
    if std::fs::create_dir_all(&p).is_ok() {
        let _ = std::fs::write(p.join("GI_x.xml"), synthetic_gml());
        // Too deep for some systems' paths: an answer either way, never a crash.
        let _ = openklic_imkl::read_dir(&root, &Limits::default());
    }
    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn the_synthetic_levering_reads_cleanly() {
    let zip = zip_of(&[(GI_NAME, &synthetic_gml())], CompressionMethod::Deflated);
    let lev = read_zip(&zip, &Limits::default()).expect("the synthetic levering reads");
    let r = &lev.report;
    assert_eq!(r.imkl_version.as_deref(), Some("2.0.0"));
    // The one unreadable geometry is the Arc, put there on purpose.
    assert_eq!(r.issues_total, 1, "{:?}", r.issues);
    assert!(r.issues[0].message.contains("Arc"));
    assert_eq!(lev.features.len(), 19);
    assert_eq!(
        r.unresolved_references_total, 0,
        "{:?}",
        r.unresolved_references
    );
    assert!(r.duplicate_ids.is_empty(), "{:?}", r.duplicate_ids);
    assert!(
        r.attributes_not_kept.is_empty(),
        "{:?}",
        r.attributes_not_kept
    );
    assert!(r.elements_not_kept.is_empty(), "{:?}", r.elements_not_kept);
    assert!(r.text_not_kept.is_empty(), "{:?}", r.text_not_kept);
    let aanvraag = lev
        .of_class("GebiedsinformatieAanvraag")
        .next()
        .expect("aanvraag");
    assert_eq!(
        aanvraag
            .get("omschrijvingWerkzaamheden")
            .and_then(|p| p.text()),
        Some("Een sleuf & een put \u{2014} A")
    );
    assert_eq!(
        aanvraag.get("referentie").and_then(|p| p.text()),
        Some("Proefsleuf <A> & B")
    );
    assert!(Path::new(DATA).is_dir());
}

#[test]
fn references_to_nothing_and_ids_held_twice_are_reported() {
    let gml = String::from_utf8(synthetic_gml())
        .expect("UTF-8")
        .replacen(
            "xlink:href=\"nl.imkl-KL9999.ul2\"",
            "xlink:href=\"nl.imkl-KL9999.weg\"",
            1,
        )
        .replacen(
            "xlink:href=\"nl.imkl-KL9999.bijlage1\"",
            "xlink:href=\"\"",
            1,
        )
        .replacen(
            "gml:id=\"nl.imkl-KL9999.kast1\"",
            "gml:id=\"nl.imkl-KL9999.ul1\"",
            1,
        );
    let lev = read_zip(&gml_zip(gml.as_bytes()), &Limits::default()).expect("reads");
    let r = &lev.report;
    assert_eq!(
        r.unresolved_references_total, 2,
        "{:?}",
        r.unresolved_references
    );
    let first = &r.unresolved_references[0];
    assert_eq!(
        (
            first.class.as_str(),
            first.property.as_str(),
            first.href.as_str()
        ),
        ("Belanghebbende", "bijlage", "")
    );
    let second = &r.unresolved_references[1];
    assert_eq!(
        (
            second.class.as_str(),
            second.id.as_deref(),
            second.property.as_str()
        ),
        ("Elektriciteitskabel", Some("nl.imkl-KL9999.kabel1"), "link")
    );
    assert_eq!(second.href, "nl.imkl-KL9999.weg");
    assert_eq!(r.duplicate_ids.get("nl.imkl-KL9999.ul1"), Some(&2));
    // The references themselves are kept as they are.
    let kabel = lev.of_class("Elektriciteitskabel").next().expect("kabel");
    let links: Vec<&str> = kabel.all("link").filter_map(|p| p.href()).collect();
    assert_eq!(links, ["nl.imkl-KL9999.ul1", "nl.imkl-KL9999.weg"]);
}

#[test]
fn what_the_reader_does_not_keep_is_reported() {
    let gml = String::from_utf8(synthetic_gml()).expect("UTF-8");
    let gml = gml
        // text beside elements, in a feature, a property and a feature member
        .replacen(
            "<imkl:leveringsvolgnummer>",
            "stray<imkl:leveringsvolgnummer>",
            1,
        )
        .replacen("<imkl:Adres>", "<imkl:Adres>los", 1)
        .replacen(
            "<gml:featureMember>\n    <imkl:Belang ",
            "<gml:featureMember>tekst<imkl:Belang ",
            1,
        )
        // an element and an attribute inside a geometry that the geometry reader does not read
        .replacen(
            "<gml:pos>120031.125 487012.000</gml:pos>",
            "<gml:pos foo=\"1\">120031.125 487012.000</gml:pos><gml:extra>x</gml:extra>",
            1,
        )
        // a pos beside a posList: which of the two is the line is anyone's guess, so the
        // geometry is refused and its feature listed (it was read without the pos before)
        .replacen(
            "<gml:posList>120010.000 487010.000 120020.500",
            "<gml:pos>1 2</gml:pos><gml:posList>120010.000 487010.000 120020.500",
            1,
        )
        // a feature member by reference, and an attribute on the root
        .replacen(
            "<gml:featureMembers>",
            "<gml:featureMember xlink:href=\"elders.xml#f1\"/><gml:featureMembers>",
            1,
        )
        .replacen(
            "<gml:FeatureCollection ",
            "<gml:FeatureCollection extra=\"1\" ",
            1,
        );
    let lev = read_zip(&gml_zip(gml.as_bytes()), &Limits::default()).expect("reads");
    let r = &lev.report;
    for (key, n) in [
        ("GebiedsinformatieLevering", 1),
        ("Adres", 1),
        ("featureMember", 1),
    ] {
        assert_eq!(
            r.text_not_kept.get(key),
            Some(&n),
            "{key}: {:?}",
            r.text_not_kept
        );
    }
    assert_eq!(
        r.elements_not_kept.get("Point/extra"),
        Some(&1),
        "{:?}",
        r.elements_not_kept
    );
    assert!(
        r.issues
            .iter()
            .any(|i| i.message.contains("more than once")),
        "{:?}",
        r.issues
    );
    assert_eq!(
        r.attributes_not_kept.get("pos@foo"),
        Some(&1),
        "{:?}",
        r.attributes_not_kept
    );
    assert_eq!(r.attributes_not_kept.get("featureMember@href"), Some(&1));
    assert_eq!(
        r.attributes_not_kept.get("FeatureCollection@extra"),
        Some(&1)
    );
}

#[test]
fn a_zip_holding_one_name_twice_is_refused() {
    // Two GML files, one of them empty of features, under names of one length; then the second
    // is renamed to the first in both its headers. Which one is the delivery is anyone's guess.
    let gml = synthetic_gml();
    let other = GI_NAME.replace("_V2.xml", "_V3.xml");
    let empty = b"<gml:FeatureCollection xmlns:gml=\"g\"/>";
    let mut zip = zip_of(
        &[(GI_NAME, &gml), (&other, empty)],
        CompressionMethod::Stored,
    );
    let at = find_all(&zip, other.as_bytes());
    assert_eq!(
        at.len(),
        2,
        "the name is in the local and the central header"
    );
    for a in at {
        zip[a..a + other.len()].copy_from_slice(GI_NAME.as_bytes());
    }
    let done = read_once(zip, Limits::default());
    assert_eq!(refused(&done), Some("zip"), "{:?}", done.outcome);
}
