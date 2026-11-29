//! The Python face of the reading crate: `openklic._engine`, wrapped by `python/openklic`.
//!
//! `read` hands out the records as Python dicts and lists, built here (`convert.rs`) in exactly
//! the shape the crate's JSON has; `read_json` hands out that JSON as text, for those who store or
//! forward it. `geopackage`, `arcgis`, `shapefile`, `geojson` and `dxf` write one levering or several into a
//! file, and `documents` their documents' files into a zip (`openklic-export`). The leveringen
//! are read and written with the interpreter released,
//! so a server can work on several threads at once; only building Python objects needs it.

use std::path::PathBuf;

use openklic_imkl::{Levering, Limits, ReadError, read_dir, read_zip, read_zip_from, to_json};
use pyo3::create_exception;
use pyo3::exceptions::{PyTypeError, PyValueError};
use pyo3::prelude::*;
use pyo3::types::{PyByteArray, PyBytes, PyDict, PyList, PyTuple};

mod convert;

// `openklic.LeveringError`, a ValueError: the levering cannot be read at all. Its `kind` is the
// reading crate's stable code (`too_many_entries`, `suspicious_compression`, `no_delivery`, …),
// so callers can branch on it and word the message themselves.
create_exception!(openklic, LeveringError, PyValueError);

fn levering_error(py: Python<'_>, e: &ReadError) -> PyErr {
    let err = LeveringError::new_err(e.to_string());
    // An exception instance has a __dict__, so this does not fail in practice; if it did, the
    // exception would still reach Python, only without `kind`.
    let _ = err.value(py).setattr("kind", e.kind());
    err
}

enum Source {
    Bytes(Vec<u8>),
    Path(PathBuf),
}

/// What `source` names: the bytes of a zip (`bytes`, `bytearray`, or an open binary file, which
/// is read to its end), or the path of a zip or of the folder it unpacked to.
fn source_of(source: &Bound<'_, PyAny>) -> PyResult<Source> {
    if let Ok(b) = source.cast::<PyBytes>() {
        return Ok(Source::Bytes(b.as_bytes().to_vec()));
    }
    if let Ok(b) = source.cast::<PyByteArray>() {
        return Ok(Source::Bytes(b.to_vec()));
    }
    if let Ok(path) = source.extract::<PathBuf>() {
        return Ok(Source::Path(path));
    }
    if source.hasattr("read")? {
        let data = source.call_method0("read")?;
        return match data.cast::<PyBytes>() {
            Ok(b) => Ok(Source::Bytes(b.as_bytes().to_vec())),
            Err(_) => Err(PyTypeError::new_err(
                "the file gave text, not bytes: open it in binary mode ('rb')",
            )),
        };
    }
    Err(PyTypeError::new_err(format!(
        "a levering is read from bytes, a path, or a file opened in binary mode, not {}",
        source.get_type().name()?
    )))
}

#[allow(clippy::too_many_arguments)]
fn limits_of(
    max_entries: Option<usize>,
    max_unpacked_bytes: Option<u64>,
    max_ratio: Option<u64>,
    ratio_min_bytes: Option<u64>,
    max_xml_bytes: Option<u64>,
) -> Limits {
    let d = Limits::default();
    Limits {
        max_entries: max_entries.unwrap_or(d.max_entries),
        max_unpacked_bytes: max_unpacked_bytes.unwrap_or(d.max_unpacked_bytes),
        max_ratio: max_ratio.unwrap_or(d.max_ratio),
        ratio_min_bytes: ratio_min_bytes.unwrap_or(d.ratio_min_bytes),
        max_xml_bytes: max_xml_bytes.unwrap_or(d.max_xml_bytes),
    }
}

/// Reads the levering with the interpreter released.
fn read_levering(py: Python<'_>, source: &Source, limits: Limits) -> PyResult<Levering> {
    let result = py.detach(move || match source {
        Source::Bytes(b) => read_zip(b, &limits),
        Source::Path(p) if p.is_dir() => read_dir(p, &limits),
        Source::Path(p) => std::fs::File::open(p)
            .map_err(|e| ReadError::Io(format!("{}: {e}", p.display())))
            .and_then(|f| read_zip_from(std::io::BufReader::new(f), &limits)),
    });
    result.map_err(|e| levering_error(py, &e))
}

/// `read(source, *, max_entries=None, …) -> dict`: the levering's records.
///
/// `source` is the bytes of a levering's zip (or an open binary file), or the path of a zip or
/// of the folder it unpacked to. The limits default to the crate's (`Limits::default()`).
#[pyfunction]
#[pyo3(signature = (source, *, max_entries=None, max_unpacked_bytes=None, max_ratio=None,
                    ratio_min_bytes=None, max_xml_bytes=None))]
fn read<'py>(
    py: Python<'py>,
    source: &Bound<'py, PyAny>,
    max_entries: Option<usize>,
    max_unpacked_bytes: Option<u64>,
    max_ratio: Option<u64>,
    ratio_min_bytes: Option<u64>,
    max_xml_bytes: Option<u64>,
) -> PyResult<Bound<'py, PyDict>> {
    let limits = limits_of(
        max_entries,
        max_unpacked_bytes,
        max_ratio,
        ratio_min_bytes,
        max_xml_bytes,
    );
    let lev = read_levering(py, &source_of(source)?, limits)?;
    convert::Builder::new(py).levering(lev)
}

/// `read_json(source, *, max_entries=None, …) -> str`: the levering as the crate's JSON.
#[pyfunction]
#[pyo3(signature = (source, *, max_entries=None, max_unpacked_bytes=None, max_ratio=None,
                    ratio_min_bytes=None, max_xml_bytes=None))]
fn read_json(
    py: Python<'_>,
    source: &Bound<'_, PyAny>,
    max_entries: Option<usize>,
    max_unpacked_bytes: Option<u64>,
    max_ratio: Option<u64>,
    ratio_min_bytes: Option<u64>,
    max_xml_bytes: Option<u64>,
) -> PyResult<String> {
    let limits = limits_of(
        max_entries,
        max_unpacked_bytes,
        max_ratio,
        ratio_min_bytes,
        max_xml_bytes,
    );
    let lev = read_levering(py, &source_of(source)?, limits)?;
    Ok(py.detach(move || to_json(&lev)))
}

/// One source, or a list or tuple of them.
fn sources_of(sources: &Bound<'_, PyAny>) -> PyResult<Vec<Source>> {
    if let Ok(list) = sources.cast::<PyList>() {
        return list.iter().map(|s| source_of(&s)).collect();
    }
    if let Ok(tuple) = sources.cast::<PyTuple>() {
        return tuple.iter().map(|s| source_of(&s)).collect();
    }
    Ok(vec![source_of(sources)?])
}

/// Reads every levering, writes them with `write`, and puts the result at `path` (returning
/// None) or returns its bytes. Reading and writing happen with the interpreter released.
fn export<'py>(
    py: Python<'py>,
    sources: &Bound<'py, PyAny>,
    path: Option<PathBuf>,
    limits: Limits,
    write: impl FnOnce(&[openklic_export::Source<'_>]) -> Result<Vec<u8>, String> + Send,
) -> PyResult<Option<Bound<'py, PyBytes>>> {
    let mut read = Vec::new();
    for s in sources_of(sources)? {
        read.push(read_levering(py, &s, limits)?);
    }
    if read.is_empty() {
        return Err(PyValueError::new_err("no leveringen given"));
    }
    let bytes = py
        .detach(move || {
            let maps: Vec<openklic_layers::Map> = read.iter().map(openklic_layers::map).collect();
            let sources: Vec<openklic_export::Source<'_>> = read
                .iter()
                .zip(&maps)
                .map(|(levering, map)| openklic_export::Source {
                    levering,
                    map,
                    leave_out: &[],
                })
                .collect();
            write(&sources)
        })
        .map_err(pyo3::exceptions::PyRuntimeError::new_err)?;
    match path {
        Some(p) => {
            std::fs::write(&p, &bytes).map_err(|e| {
                pyo3::exceptions::PyOSError::new_err(format!("{}: {e}", p.display()))
            })?;
            Ok(None)
        }
        None => Ok(Some(PyBytes::new(py, &bytes))),
    }
}

macro_rules! export_function {
    ($name:ident, $doc:literal, $write:expr) => {
        #[doc = $doc]
        #[pyfunction]
        #[pyo3(signature = (sources, path=None, *, max_entries=None, max_unpacked_bytes=None,
                                    max_ratio=None, ratio_min_bytes=None, max_xml_bytes=None))]
        #[allow(clippy::too_many_arguments)]
        fn $name<'py>(
            py: Python<'py>,
            sources: &Bound<'py, PyAny>,
            path: Option<PathBuf>,
            max_entries: Option<usize>,
            max_unpacked_bytes: Option<u64>,
            max_ratio: Option<u64>,
            ratio_min_bytes: Option<u64>,
            max_xml_bytes: Option<u64>,
        ) -> PyResult<Option<Bound<'py, PyBytes>>> {
            let limits = limits_of(
                max_entries,
                max_unpacked_bytes,
                max_ratio,
                ratio_min_bytes,
                max_xml_bytes,
            );
            export(py, sources, path, limits, $write)
        }
    };
}

/// A look by its code, `clean` or `pmkl`.
fn look_of(style: &str) -> PyResult<openklic_export::Look> {
    openklic_export::Look::from_code(style)
        .ok_or_else(|| PyValueError::new_err(format!("style is 'clean' or 'pmkl', not {style:?}")))
}

/// An export that carries a style: as `export_function!`, with `style` (`clean`, the page's
/// look, or `pmkl`, Kadaster's).
macro_rules! styled_export_function {
    ($name:ident, $doc:literal, $write:expr) => {
        #[doc = $doc]
        #[pyfunction]
        #[pyo3(signature = (sources, path=None, *, style="clean", max_entries=None,
                                    max_unpacked_bytes=None, max_ratio=None, ratio_min_bytes=None,
                                    max_xml_bytes=None))]
        #[allow(clippy::too_many_arguments)]
        fn $name<'py>(
            py: Python<'py>,
            sources: &Bound<'py, PyAny>,
            path: Option<PathBuf>,
            style: &str,
            max_entries: Option<usize>,
            max_unpacked_bytes: Option<u64>,
            max_ratio: Option<u64>,
            ratio_min_bytes: Option<u64>,
            max_xml_bytes: Option<u64>,
        ) -> PyResult<Option<Bound<'py, PyBytes>>> {
            let look = look_of(style)?;
            let limits = limits_of(
                max_entries,
                max_unpacked_bytes,
                max_ratio,
                ratio_min_bytes,
                max_xml_bytes,
            );
            export(py, sources, path, limits, move |s: &[openklic_export::Source<'_>]| {
                ($write)(s, look)
            })
        }
    };
}

styled_export_function!(
    geopackage,
    "`geopackage(sources, path=None, *, style='clean', …) -> bytes | None`: one levering or a list of them as a GeoPackage in RD New, styled for QGIS (`openklic-export`).",
    openklic_export::geopackage
);
styled_export_function!(
    arcgis,
    "`arcgis(sources, path=None, *, style='clean', …) -> bytes | None`: a zip with the GeoPackage and an ArcGIS Pro layer file (`.lyrx`) that opens it styled.",
    |s: &[openklic_export::Source<'_>], look| openklic_export::arcgis(
        s,
        &openklic_export::file_name(s),
        look
    )
);
styled_export_function!(
    shapefile,
    "`shapefile(sources, path=None, *, style='clean', …) -> bytes | None`: a zip with a shapefile per layer, styled for QGIS (a `.qml` beside each) and ArcGIS Pro (a `.lyrx` for all), and a note on what a shapefile cannot hold.",
    |s: &[openklic_export::Source<'_>], look| openklic_export::shapefile(
        s,
        &openklic_export::file_name(s),
        look
    )
);
export_function!(
    geojson,
    "`geojson(sources, path=None, *, …) -> bytes | None`: the leveringen as one GeoJSON file in RD New (UTF-8).",
    |s: &[openklic_export::Source<'_>]| Ok(openklic_export::geojson::geojson(s).into_bytes())
);
styled_export_function!(
    dxf,
    "`dxf(sources, path=None, *, style='clean', …) -> bytes | None`: the leveringen as a DXF drawing (R2004) in RD New metres, for CAD.",
    |s: &[openklic_export::Source<'_>], look| Ok::<_, String>(
        openklic_export::dxf::dxf(s, look).into_bytes()
    )
);

/// Writes the bundle into `out`, taking each levering's files from where it was read: its bytes,
/// its zip on disk (read one at a time), or its folder.
fn write_bundle<W: std::io::Write>(
    given: &[Source],
    sources: &[openklic_export::Source<'_>],
    how: openklic_export::bundle::Options,
    out: W,
) -> Result<W, String> {
    let mut bundle =
        openklic_export::Bundle::new(sources, &openklic_export::file_name(sources), how, out)?;
    for (index, source) in given.iter().enumerate() {
        match source {
            Source::Bytes(bytes) => bundle.add(index, bytes)?,
            Source::Path(p) if p.is_dir() => bundle.add_folder(index, p)?,
            Source::Path(p) => {
                let bytes = std::fs::read(p).map_err(|e| format!("{}: {e}", p.display()))?;
                bundle.add(index, &bytes)?;
            }
        }
    }
    bundle.finish()
}

/// `documents(sources, path=None, *, organised=True, apart=False, beside=None, style='clean', …)
/// -> bytes | None`: a zip of the documents' files of one levering or a list of them.
///
/// `organised` lays them out as the page's documents viewer groups them, else as the levering
/// has them. `beside` is `geopackage` or `arcgis`: that download with a folder `documenten`
/// beside it, whose table `documenten` says in `pad` where each file lies. `apart` gives each
/// levering a folder of its own. With a path the zip streams to disk, so the files are never all
/// in memory at once.
#[pyfunction]
#[pyo3(signature = (sources, path=None, *, organised=true, apart=false, beside=None, style="clean",
                    max_entries=None, max_unpacked_bytes=None, max_ratio=None,
                    ratio_min_bytes=None, max_xml_bytes=None))]
#[allow(clippy::too_many_arguments)]
fn documents<'py>(
    py: Python<'py>,
    sources: &Bound<'py, PyAny>,
    path: Option<PathBuf>,
    organised: bool,
    apart: bool,
    beside: Option<&str>,
    style: &str,
    max_entries: Option<usize>,
    max_unpacked_bytes: Option<u64>,
    max_ratio: Option<u64>,
    ratio_min_bytes: Option<u64>,
    max_xml_bytes: Option<u64>,
) -> PyResult<Option<Bound<'py, PyBytes>>> {
    use openklic_export::Contents;
    let contents = match beside {
        None => Contents::Documents,
        Some("geopackage") => Contents::GeoPackage,
        Some("arcgis") => Contents::ArcGis,
        Some(other) => {
            return Err(PyValueError::new_err(format!(
                "beside is 'geopackage', 'arcgis' or None, not {other:?}"
            )));
        }
    };
    let how = openklic_export::bundle::Options {
        contents,
        look: look_of(style)?,
        apart,
        organised,
    };
    let limits = limits_of(
        max_entries,
        max_unpacked_bytes,
        max_ratio,
        ratio_min_bytes,
        max_xml_bytes,
    );
    let given = sources_of(sources)?;
    if given.is_empty() {
        return Err(PyValueError::new_err("no leveringen given"));
    }
    let mut read = Vec::with_capacity(given.len());
    for s in &given {
        read.push(read_levering(py, s, limits)?);
    }
    let file = path
        .as_ref()
        .map(|p| {
            std::fs::File::create(p)
                .map_err(|e| pyo3::exceptions::PyOSError::new_err(format!("{}: {e}", p.display())))
        })
        .transpose()?;
    let written = py.detach(move || {
        let maps: Vec<openklic_layers::Map> = read.iter().map(openklic_layers::map).collect();
        let sources: Vec<openklic_export::Source<'_>> = read
            .iter()
            .zip(&maps)
            .map(|(levering, map)| openklic_export::Source {
                levering,
                map,
                leave_out: &[],
            })
            .collect();
        match file {
            Some(f) => write_bundle(&given, &sources, how, std::io::BufWriter::new(f))
                .and_then(|w| w.into_inner().map_err(|e| e.to_string()))
                .map(|_| None),
            None => write_bundle(&given, &sources, how, Vec::new()).map(Some),
        }
    });
    match written {
        Ok(bytes) => Ok(bytes.map(|b| PyBytes::new(py, &b))),
        Err(e) => {
            // Half a zip is no download.
            if let Some(p) = &path {
                let _ = std::fs::remove_file(p);
            }
            Err(pyo3::exceptions::PyRuntimeError::new_err(e))
        }
    }
}

#[pymodule]
mod _engine {
    #[pymodule_export]
    use super::LeveringError;
    #[pymodule_export]
    use super::arcgis;
    #[pymodule_export]
    use super::documents;
    #[pymodule_export]
    use super::dxf;
    #[pymodule_export]
    use super::geojson;
    #[pymodule_export]
    use super::geopackage;
    #[pymodule_export]
    use super::read;
    #[pymodule_export]
    use super::read_json;
    #[pymodule_export]
    use super::shapefile;
}
