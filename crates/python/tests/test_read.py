"""The Python face: what programs that read leveringen through it rely on.

Run with the wheel installed:  python -m pytest crates/python/tests
The leveringen here are synthetic; real ones never enter this repository. With OPENKLIC_CORPUS
set, the corpus is read too.
"""

import glob
import io
import json
import os
import subprocess
import sys
import threading
import zipfile

import pytest

import openklic

HERE = os.path.dirname(os.path.abspath(__file__))
DATA = os.path.join(HERE, "..", "..", "imkl", "tests", "data", "99S0000001_1")
SYNTHETIC_GML = os.path.join(DATA, "GI_gebiedsinformatielevering_99S0000001_1_V2.xml")
SYNTHETIC_LI = os.path.join(DATA, "LI_99S0000001_1.xml")

GML = """<?xml version="1.0" encoding="UTF-8"?>
<gml:FeatureCollection xmlns:gml="http://www.opengis.net/gml/3.2"
    xmlns:xlink="http://www.w3.org/1999/xlink"
    xmlns:xsi="http://www.w3.org/2001/XMLSchema-instance"
    xmlns:imkl="http://www.geostandaarden.nl/imkl/wibon"
    xmlns:net="http://inspire.ec.europa.eu/schemas/net/4.0"
    xsi:schemaLocation="http://www.geostandaarden.nl/imkl/wibon http://register.geostandaarden.nl/gmlapplicatieschema/imkl/2.0.0/imkl-wibon.xsd">
  <gml:boundedBy><gml:Envelope srsName="urn:ogc:def:crs:EPSG::28992">
    <gml:lowerCorner>1 2</gml:lowerCorner><gml:upperCorner>3 4</gml:upperCorner></gml:Envelope></gml:boundedBy>
  <gml:featureMember>
    <imkl:UtilityLink gml:id="nl.imkl-KL9.ul1">
      <net:centrelineGeometry><gml:LineString srsName="urn:ogc:def:crs:EPSG::28992">
        <gml:posList>155000.001 463000.002 155001.5 463002.25</gml:posList></gml:LineString></net:centrelineGeometry>
    </imkl:UtilityLink>
  </gml:featureMember>
  <gml:featureMember>
    <imkl:Waterleiding gml:id="nl.imkl-KL9.w1">
      <net:inNetwork xlink:href="nl.imkl-KL9.net"/>
      <net:link xlink:href="nl.imkl-KL9.ul1"/>
      <imkl:pipeDiameter uom="urn:ogc:def:uom:OGC::mm">110</imkl:pipeDiameter>
      <imkl:validTo xsi:nil="true" nilReason="unknown"/>
    </imkl:Waterleiding>
  </gml:featureMember>
</gml:FeatureCollection>
"""


def _zip(entries):
    buf = io.BytesIO()
    with zipfile.ZipFile(buf, "w", zipfile.ZIP_DEFLATED) as zf:
        for name, data in entries:
            zf.writestr(name, data)
    return buf.getvalue()


def _levering(extra=()):
    return _zip([("9_1/GI_gebiedsinformatielevering_9_1_V2.xml", GML),
                 ("9_1/bronnen/KL9/a.pdf", b"%PDF"), *extra])


def _synthetic():
    with open(SYNTHETIC_GML, "rb") as g, open(SYNTHETIC_LI, "rb") as li:
        return _zip([("99S0000001_1/GI_gebiedsinformatielevering_99S0000001_1_V2.xml", g.read()),
                     ("99S0000001_1/LI_99S0000001_1.xml", li.read()),
                     ("99S0000001_1/GB_99S0000001_1.kkv_x", b"viewer helper")])


def _same_as_json(source):
    """`read` must be exactly `json.loads(read_json(...))`: json.dumps tells 1 from 1.0, -0.0
    from 0.0, and one key order from another, which == on dicts does not."""
    direct = openklic.read(source)
    via_json = json.loads(openklic.read_json(source))
    assert json.dumps(direct) == json.dumps(via_json)
    return direct


def test_reads_records_as_written():
    lev = _same_as_json(_levering())
    assert lev["format"] == "openklic-imkl/1"
    assert lev["packageRoot"] == "9_1/"
    assert lev["report"]["imklVersion"] == "2.0.0"
    assert lev["boundedBy"]["type"] == "Envelope"
    ul, w = lev["features"]
    assert ul["properties"][0]["geometry"]["coordinates"] == [
        [155000.001, 463000.002], [155001.5, 463002.25]]
    assert w["class"] == "Waterleiding" and w["id"] == "nl.imkl-KL9.w1"
    props = {p["name"]: p for p in w["properties"]}
    assert props["inNetwork"]["href"] == "nl.imkl-KL9.net"
    assert props["pipeDiameter"] == {"name": "pipeDiameter", "uom": "urn:ogc:def:uom:OGC::mm",
                                     "text": "110"}
    assert props["validTo"]["nil"] == "unknown"
    assert "9_1/bronnen/KL9/a.pdf" in lev["entries"]
    # The one reference that names no feature of this levering is reported, and kept.
    assert lev["report"]["unresolvedReferencesTotal"] == 1
    assert lev["report"]["unresolvedReferences"] == [
        {"class": "Waterleiding", "id": "nl.imkl-KL9.w1", "property": "inNetwork",
         "href": "nl.imkl-KL9.net"}]


def test_the_synthetic_levering_is_the_same_both_ways():
    lev = _same_as_json(_synthetic())
    assert len(lev["features"]) == 19
    assert lev["leveringsinformatie"]["class"] == "LeveringsInformatie"
    assert lev["report"]["notes"] == ["1 Kadaster viewer helper files (.kkv_) are not read"]
    point = next(f for f in lev["features"] if f["class"] == "DiepteTovMaaiveld")
    assert openklic.get(point, "ligging")["geometry"] == {
        "type": "Point", "coordinates": [120020.5, 487015.25, -0.8], "epsg": 7415}


def test_every_source_kind_reads_the_same(tmp_path):
    data = _synthetic()
    z = tmp_path / "l.zip"
    z.write_bytes(data)
    with zipfile.ZipFile(z) as zf:
        zf.extractall(tmp_path / "out")
    expected = json.dumps(openklic.read(data))
    sources = [bytearray(data), str(z), z, io.BytesIO(data)]
    for source in sources:
        lev = openklic.read(source)
        assert json.dumps(lev) == expected, type(source)
    with open(z, "rb") as f:
        assert json.dumps(openklic.read(f)) == expected
    # The unpacked folder: the same records, the entries as the folder lists them.
    folder = openklic.read(tmp_path / "out" / "99S0000001_1")
    assert len(folder["features"]) == 19


def test_a_wrong_source_is_a_type_error():
    with pytest.raises(TypeError, match="binary mode"):
        openklic.read(io.StringIO("text"))
    with pytest.raises(TypeError, match="not int"):
        openklic.read(42)


def _kind(source, **limits):
    with pytest.raises(openklic.LeveringError) as e:
        openklic.read(source, **limits)
    assert isinstance(e.value, ValueError)
    with pytest.raises(openklic.LeveringError) as e2:
        openklic.read_json(source, **limits)
    assert e2.value.kind == e.value.kind
    return e.value.kind


def test_hostile_zips_are_refused_before_unpacking():
    # a zip bomb: a large entry that compresses far beyond what GML does
    assert _kind(_levering([("9_1/bomb.bin", b"\0" * (4 * 1024 * 1024))])) == \
        "suspicious_compression"
    # too many entries
    many = _zip([("e%d.txt" % i, b"x") for i in range(30)])
    assert _kind(many, max_entries=20) == "too_many_entries"
    # too large in total once unpacked (an incompressible-looking total, under the ratio)
    assert _kind(_levering([("9_1/big.bin", os.urandom(300_000))]),
                 max_unpacked_bytes=200_000) == "too_large_unpacked"


def test_other_failures_have_kinds(tmp_path):
    assert _kind(b"not a zip") == "zip"
    assert _kind(_zip([("a.pdf", b"%PDF")])) == "no_delivery"
    assert _kind(_zip([("GI_x.xml", "<a><b>")])) == "xml"
    assert _kind(_zip([("GI_x.xml", "<a></b>")])) == "xml"
    assert _kind(_zip([("GI_x.xml", b"<a>\xff</a>")])) == "not_utf8"
    assert _kind(str(tmp_path / "missing.zip")) == "io"


def test_threads_read_side_by_side():
    data = _synthetic()
    expected = json.dumps(openklic.read(data))
    results, errors = [], []

    def work():
        try:
            for _ in range(20):
                results.append(json.dumps(openklic.read(data)))
        except Exception as e:  # noqa: BLE001 - reported below
            errors.append(e)

    threads = [threading.Thread(target=work) for _ in range(8)]
    for t in threads:
        t.start()
    for t in threads:
        t.join()
    assert not errors
    assert len(results) == 160 and all(r == expected for r in results)


def test_the_helpers_follow_the_records():
    lev = openklic.read(_synthetic())
    by_id = openklic.index(lev)
    cable = by_id["nl.imkl-KL9999.kabel1"]
    assert openklic.get(cable, "inspireId", "Identifier", "localId")["text"] == "kabel1"
    assert openklic.get(cable, "nothing") is None
    links = [p["href"] for p in openklic.get_all(cable, "link")]
    assert [by_id[h]["class"] for h in links] == ["UtilityLink", "UtilityLink"]
    curve = openklic.get(by_id[links[1]], "centrelineGeometry")["geometry"]
    assert curve["type"] == "LineString" and len(curve["coordinates"]) == 4


def test_the_command_line(tmp_path):
    z = tmp_path / "Levering_99S0000001_1.zip"
    z.write_bytes(_synthetic())
    # JSON is UTF-8 whatever the console; a summary is in the console's own encoding.
    run = lambda *a: subprocess.run([sys.executable, "-m", "openklic", *a],  # noqa: E731
                                    capture_output=True, text=True, encoding="utf-8",
                                    errors="replace")
    out = run(str(z))
    assert out.returncode == 0, out.stderr
    assert "IMKL 2.0.0, 19 features" in out.stdout and "issue:" in out.stdout
    out = run("--json", str(z))
    lev = json.loads(out.stdout)
    assert lev["format"] == "openklic-imkl/1"
    aanvraag = next(f for f in lev["features"] if f["class"] == "GebiedsinformatieAanvraag")
    assert "—" in openklic.get(aanvraag, "omschrijvingWerkzaamheden")["text"]
    out = run("--json-dir", str(tmp_path / "j"), str(tmp_path))
    assert out.returncode == 0
    assert (tmp_path / "j" / "Levering_99S0000001_1.json").exists()
    bad = tmp_path / "bad.zip"
    bad.write_bytes(b"not a zip")
    out = run(str(bad))
    assert out.returncode == 1 and "(zip)" in out.stderr


def test_a_geopackage(tmp_path):
    data = _synthetic()
    raw = openklic.geopackage(data)
    assert raw[:16] == b"SQLite format 3\x00"
    target = tmp_path / "klic.gpkg"
    assert openklic.geopackage(data, target) is None
    assert target.read_bytes() == raw
    import sqlite3

    con = sqlite3.connect(target)
    tables = {r[0] for r in con.execute("SELECT table_name FROM gpkg_contents")}
    assert {"Elektriciteitskabel", "Kast", "netbeheerders", "melding", "layer_styles"} <= tables
    assert con.execute('SELECT thema, netbeheerder FROM "Elektriciteitskabel"').fetchone() == \
        ("laagspanning", "KL9999")
    con.close()


def test_several_leveringen_in_one_file(tmp_path):
    import sqlite3
    import zipfile

    data = _synthetic()
    target = tmp_path / "twee.gpkg"
    openklic.geopackage([data, data], target)
    con = sqlite3.connect(target)
    assert con.execute('SELECT count(*) FROM "Elektriciteitskabel"').fetchone() == (2,)
    assert con.execute("SELECT count(*) FROM melding").fetchone() == (2,)
    con.close()
    with zipfile.ZipFile(io.BytesIO(openklic.arcgis((data,)))) as z:
        assert sorted(z.namelist()) == ["99S0000001_1.gpkg", "99S0000001_1.lyrx", "LEESMIJ.txt"]
        assert json.loads(z.read("99S0000001_1.lyrx"))["type"] == "CIMLayerDocument"
    with zipfile.ZipFile(io.BytesIO(openklic.shapefile((data,)))) as z:
        names = z.namelist()
        assert "99S0000001_1.lyrx" in names and "LEESMIJ.txt" in names
        assert {"Elektriciteitskabel" + e for e in (".shp", ".shx", ".dbf", ".prj", ".cpg", ".qml")} <= set(names)
    doc = json.loads(openklic.geojson([data, data]))
    assert doc["crs"]["properties"]["name"] == "urn:ogc:def:crs:EPSG::28992"
    cables = [f for f in doc["features"] if f["properties"]["klasse"] == "Elektriciteitskabel"]
    assert len(cables) == 2
    drawing = openklic.dxf(data).decode("ascii")
    assert "AC1018" in drawing and "KLIC Laagspanning" in drawing


def test_the_clean_look_or_pmkl(tmp_path):
    import sqlite3

    data = _synthetic()
    qml = {}
    for style in ("clean", "pmkl"):
        target = tmp_path / f"{style}.gpkg"
        openklic.geopackage(data, target, style=style)
        con = sqlite3.connect(target)
        qml[style] = "".join(r[0] for r in con.execute("SELECT styleQML FROM layer_styles"))
        con.close()
    assert qml["clean"] != qml["pmkl"]
    assert openklic.geopackage(data) == openklic.geopackage(data, style="clean")
    assert openklic.dxf(data, style="pmkl") != openklic.dxf(data)
    with pytest.raises(ValueError):
        openklic.dxf(data, style="kadaster")


def _with_documents():
    """The synthetic levering with the letter it names, its overview, and a viewer helper."""
    with open(SYNTHETIC_GML, "rb") as g, open(SYNTHETIC_LI, "rb") as li:
        return _zip([("99S0000001_1/GI_gebiedsinformatielevering_99S0000001_1_V2.xml", g.read()),
                     ("99S0000001_1/LI_99S0000001_1.xml", li.read()),
                     ("99S0000001_1/LI_99S0000001_1.pdf", b"%PDF-1.4 overzicht"),
                     ("99S0000001_1/bronnen/KL9999/brief.pdf", b"%PDF-1.4 brief"),
                     ("99S0000001_1/GB_99S0000001_1.kkv_x", b"viewer helper")])


def _files(raw):
    with zipfile.ZipFile(io.BytesIO(raw)) as z:
        assert z.testzip() is None
        return {n: z.read(n) for n in z.namelist()}


def test_the_documents_organised_or_as_in_the_levering(tmp_path):
    data = _with_documents()
    files = _files(openklic.documents(data))
    letter = next(n for n in files if n.endswith("brief.pdf"))
    assert files[letter] == b"%PDF-1.4 brief"
    assert letter.endswith("Brieven en bijlagen/brief.pdf")
    assert "LEESMIJ.txt" in files
    assert not [n for n in files if ".kkv_" in n or n.endswith(".xml")]

    as_given = _files(openklic.documents(data, organised=False))
    assert as_given["bronnen/KL9999/brief.pdf"] == b"%PDF-1.4 brief"
    assert as_given["LI_99S0000001_1.pdf"] == b"%PDF-1.4 overzicht"

    # To disk, the same zip; from a file on disk and from the folder it unpacked to, the same files.
    target = tmp_path / "documenten.zip"
    assert openklic.documents(data, target) is None
    assert target.read_bytes() == openklic.documents(data)
    source = tmp_path / "Levering_99S0000001_1.zip"
    source.write_bytes(data)
    assert _files(openklic.documents(source)) == files
    with zipfile.ZipFile(source) as z:
        z.extractall(tmp_path / "uitgepakt")
    assert _files(openklic.documents(tmp_path / "uitgepakt" / "99S0000001_1")) == files


def test_the_documents_beside_the_geopackage(tmp_path):
    import sqlite3

    data = _with_documents()
    files = _files(openklic.documents(data, beside="geopackage", organised=False))
    assert files["documenten/bronnen/KL9999/brief.pdf"] == b"%PDF-1.4 brief"
    target = tmp_path / "klic.gpkg"
    target.write_bytes(files["99S0000001_1.gpkg"])
    con = sqlite3.connect(target)
    pads = dict(con.execute("SELECT bestand, pad FROM documenten"))
    con.close()
    assert pads["bronnen/KL9999/brief.pdf"] == "documenten/bronnen/KL9999/brief.pdf"
    assert all(p is None or p in files for p in pads.values())

    arcgis = _files(openklic.documents(data, beside="arcgis"))
    assert "99S0000001_1.lyrx" in arcgis
    assert [n for n in arcgis if n.startswith("documenten/") and n.endswith("brief.pdf")]
    pmkl = openklic.documents(data, beside="geopackage", style="pmkl")
    assert pmkl != openklic.documents(data, beside="geopackage")


def test_the_documents_of_several_leveringen(tmp_path):
    data = _with_documents()
    together = _files(openklic.documents([data, data]))
    assert len([n for n in together if n.endswith("LEESMIJ.txt")]) == 1
    assert len([n for n in together if n.endswith("brief.pdf")]) == 2
    apart = _files(openklic.documents([data, data], apart=True))
    assert len([n for n in apart if n.endswith("LEESMIJ.txt")]) == 2


def test_the_documents_refuse_what_they_cannot_do(tmp_path):
    data = _with_documents()
    with pytest.raises(ValueError):
        openklic.documents(data, beside="qgis")
    with pytest.raises(ValueError):
        openklic.documents(data, style="kadaster")
    with pytest.raises(ValueError):
        openklic.documents([])
    with pytest.raises(openklic.LeveringError):
        openklic.documents(b"not a zip", tmp_path / "x.zip")
    assert not (tmp_path / "x.zip").exists()


def test_the_command_line_writes_every_format(tmp_path):
    import subprocess

    (tmp_path / "Levering_99S0000001_1.zip").write_bytes(_synthetic())
    for option, name in [("--gpkg-dir", "Levering_99S0000001_1.gpkg"),
                         ("--arcgis-dir", "Levering_99S0000001_1_arcgis.zip"),
                         ("--shp-dir", "Levering_99S0000001_1_shapefile.zip"),
                         ("--geojson-dir", "Levering_99S0000001_1.geojson"),
                         ("--dxf-dir", "Levering_99S0000001_1.dxf"),
                         ("--documents-dir", "Levering_99S0000001_1_documenten.zip")]:
        out = subprocess.run([sys.executable, "-m", "openklic", option, str(tmp_path / "o"),
                              str(tmp_path)], capture_output=True, text=True)
        assert out.returncode == 0, out.stderr
        assert (tmp_path / "o" / name).exists()
    out = subprocess.run([sys.executable, "-m", "openklic", "--dxf-dir", str(tmp_path / "t"),
                          "--together", str(tmp_path), str(tmp_path)], capture_output=True,
                         text=True)
    assert out.returncode == 0, out.stderr
    assert (tmp_path / "t" / "KLIC_2_leveringen.dxf").exists()


def test_the_types_describe_the_records():
    from openklic import types

    assert set(types.Levering.__annotations__) == set(openklic.read(_synthetic()))
    assert set(types.Report.__annotations__) == set(openklic.read(_synthetic())["report"])


CORPUS = os.environ.get("OPENKLIC_CORPUS")


@pytest.mark.skipif(not CORPUS, reason="OPENKLIC_CORPUS not set")
def test_the_corpus_reads_without_issues_and_the_same_both_ways():
    zips = sorted(glob.glob(os.path.join(CORPUS, "*.zip")))
    assert zips
    for z in zips:
        lev = _same_as_json(z)
        assert lev["report"]["issuesTotal"] == 0, (z, lev["report"]["issues"][:3])
