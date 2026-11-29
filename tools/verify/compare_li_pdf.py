"""The PDF check of docs/verification.md: Kadaster's
own overview of a levering, `LI_<id>.pdf`, against the engine's records.

Kadaster writes the PDF from its own data, and the engine reads the GML: two descriptions of one
delivery that share no code. Per levering the PDF states, and this script compares with the
records:
- the melding: its meldnummer, ordernummer/positienummer, referentie, whether the levering is
  complete and when it was put together, the nearest address, the leveringsvolgnummer
  (GebiedsinformatieAanvraag, GebiedsinformatieLevering);
- every netbeheerder with a belang in the area, by its KL code and name (Belanghebbende ->
  Beheerder), and whether it is involved ("Niet betrokken": `betrokkenBijAanvraag` false);
- per involved netbeheerder, the themas it delivered (the themas of the Belanghebbende's
  Utiliteitsnetten), and per thema row the contact for net information (name, phone, e-mail) and
  the number for damage (the Belang of that thema: `contactNetinformatie`,
  `contactBeschadiging`), each of which must appear in the row as the PDF prints it.

A row's thema is recognised only when the row starts with the name of a thema the levering's
records hold, compared as lower-case letters (`riool vrijverval` is `rioolVrijverval`): a thema
the records lack cannot be matched, and shows up as a row that was not recognised.

Usage (from the repository root, with an interpreter that has pypdf), after writing the engine's JSON as tools/verify/README.md says:
    python tools/verify/compare_li_pdf.py --engine-json DIR [--out FILE] [--only NAME ...]
The corpus is found through OPENKLIC_CORPUS. Real deliveries are read in place and never copied;
the result JSON, which names netbeheerders and contacts, must be written outside this repository.
"""
import argparse
import io
import json
import os
import re
import sys
import tempfile
import time
import zipfile

from pypdf import PdfReader



def default_out():
    return os.path.join(tempfile.gettempdir(), "openklic-verify", "compare_li_pdf.json")


def refuse_inside_repo(path):
    repo = os.path.abspath(os.path.join(os.path.dirname(__file__), "..", ".."))
    p = os.path.abspath(path)
    if os.path.commonpath([repo.lower(), p.lower()]) == repo.lower():
        sys.exit(f"refusing to write {p}: results name real deliveries and stay outside the repo")


def letters(s):
    """A name compared as lower-case letters only: `riool vrijverval` ~ `rioolVrijverval`."""
    return re.sub(r"[^a-z]", "", s.lower())


def squash(s):
    """Text compared with all whitespace removed: the PDF breaks and spaces lines its own way."""
    return re.sub(r"\s+", "", s or "")


# ------------------------------------------------------------------------------------- the PDF

def pdf_text(zip_path):
    with zipfile.ZipFile(zip_path) as zf:
        names = [n for n in zf.namelist()
                 if n.rsplit("/", 1)[-1].upper().startswith("LI_") and n.lower().endswith(".pdf")]
        if not names:
            return None, None
        reader = PdfReader(io.BytesIO(zf.read(names[0])))
        return names[0], "\n".join(page.extract_text() or "" for page in reader.pages)


# A netbeheerder's code: KL for most, WS for a waterschap (WS0616 in the corpus).
HEADER_LINE = re.compile(r"^\s*([A-Z]{2}\d{4})\s+(.*?)\s*$")
TABLE_HEAD = re.compile(r"^\s*thema\s+contact\s+netinformatie\s+schade/storing\s*$")
FOOTER = re.compile(r"^\s*(KLIC-melding\s+\S+\s+-\s+\d+\s+\*|Contactgegevens voor netbeheerder)")


def parse_pdf(text, themas):
    """The PDF's facts. `themas` are the thema names a row may start with."""
    facts = {}
    for key, pattern in [
        ("meldnummer", r"Het meldnummer van de KLIC-melding\s+(\S+)"),
        ("ordernummer", r"Het ordernummer van de KLIC-melding\s+(\S+)"),
        ("referentie", r"De referentie van de KLIC-melding\s+(.+)"),
        ("status", r"De status van de levering\s+(.+?)\s+-\s+(\d\d-\d\d-\d{4})"),
        ("adres", r"Dichtstbijzijnd adres\s+(.+)"),
        ("volgnummer", r"Onderwerp\s*\n\s*KLIC-melding\s+\S+\s+-\s+(\d+)"),
    ]:
        m = re.search(pattern, text)
        if m:
            facts[key] = m.groups() if len(m.groups()) > 1 else m.group(1).strip()
    by_letters = sorted(((letters(t), t) for t in themas), key=lambda x: -len(x[0]))
    blocks = []
    section = None
    current = None
    for line in text.splitlines():
        if "nog niet geleverd" in line:
            section = "not delivered"
            continue
        if "hebben geleverd" in line:
            section = "delivered"
            continue
        m = HEADER_LINE.match(line)
        if m:
            current = {"code": m.group(1), "header": m.group(2), "section": section,
                       "not_involved": m.group(2).endswith("Niet betrokken"), "rows": [],
                       "unrecognised": [], "table": False}
            blocks.append(current)
            continue
        if current is None or FOOTER.match(line) or not line.strip():
            continue
        if TABLE_HEAD.match(line):
            current["table"] = True
            continue
        if line.strip().isdigit():
            # What is left of a page footer ("2 van" on one line, "3" on the next).
            continue
        if not current["table"]:
            # The header wrapped: a long website address goes on the next line.
            current["header"] += " " + line.strip()
            current["not_involved"] = current["header"].endswith("Niet betrokken")
            continue
        row_letters = letters(line)
        thema = next((t for lt, t in by_letters if lt and row_letters.startswith(lt)), None)
        if thema is not None:
            current["rows"].append({"thema": thema, "text": line.strip()})
        elif current["rows"]:
            # A row the PDF wrapped onto the next line.
            current["rows"][-1]["text"] += " " + line.strip()
        else:
            current["unrecognised"].append(line.strip())
    return facts, blocks


# ------------------------------------------------------------------------------------- records

def prop(feature, name):
    return [p for p in feature.get("properties", []) if p["name"] == name]


def text_of(feature, *path):
    """The text at a path of local names, or None."""
    props = feature.get("properties", [])
    for i, name in enumerate(path):
        p = next((q for q in props if q["name"] == name), None)
        if p is None:
            return None
        if i == len(path) - 1:
            return p.get("text")
        props = p.get("elements", [])
    return None


def last(url):
    return url.rsplit("/", 1)[-1] if url else None


def engine_facts(lev):
    by_id = {f["id"]: f for f in lev["features"] if f.get("id")}
    of = lambda cls: [f for f in lev["features"] if f["class"] == cls]  # noqa: E731
    aanvraag = (of("GebiedsinformatieAanvraag") or [{}])[0]
    levering = (of("GebiedsinformatieLevering") or [{}])[0]
    facts = {
        "meldnummer": text_of(aanvraag, "klicMeldnummer"),
        "ordernummer": text_of(aanvraag, "ordernummer"),
        "positienummer": text_of(aanvraag, "positienummer"),
        "referentie": text_of(aanvraag, "referentie"),
        "compleet": text_of(levering, "indicatieLeveringCompleet"),
        "datum": (text_of(levering, "datumLeveringSamengesteld") or "")[:10],
        "volgnummer": text_of(levering, "leveringsvolgnummer"),
        "adres": {k: text_of(aanvraag, "locatieWerkzaamheden", "Adres", k) for k in
                  ("openbareRuimteNaam", "huisnummer", "huisletter", "postcode",
                   "woonplaatsNaam")},
    }
    beheerders = {}
    themas = set()
    for f in of("Belang") + of("Utiliteitsnet"):
        themas.update(last(p.get("href")) for p in prop(f, "thema") if p.get("href"))
    for bh in of("Belanghebbende"):
        ref = next((p.get("href") for p in prop(bh, "netbeheerder")), None)
        beheerder = by_id.get(ref, {})
        code = text_of(beheerder, "bronhoudercode")
        nets = [by_id.get(p.get("href")) for p in prop(bh, "utiliteitsnet")]
        belangen = [by_id.get(p.get("href")) for p in prop(bh, "geraaktBelangBijOrientatiepolygoon")]
        contacts = {}
        for b in filter(None, belangen):
            for t in (last(p.get("href")) for p in prop(b, "thema")):
                contacts.setdefault(t, []).append({
                    "netinformatie": {k: text_of(b, "contactNetinformatie",
                                                 "AanvraagSoortContact", k)
                                      for k in ("naam", "telefoon", "email")},
                    "storing": text_of(b, "contactBeschadiging", "Contact", "telefoon"),
                })
        beheerders[code] = {
            "naam": text_of(beheerder, "organisatie", "Organisatie", "naam"),
            "betrokken": text_of(bh, "betrokkenBijAanvraag") == "true",
            "geleverd": text_of(bh, "beheerdersinformatieGeleverd") == "true",
            "net_themas": sorted({last(p.get("href")) for n in filter(None, nets)
                                  for p in prop(n, "thema") if p.get("href")}),
            "belang_themas": sorted({t for t in contacts}),
            "contacts": contacts,
        }
    return facts, beheerders, themas


# ------------------------------------------------------------------------------------- compare

def compare(name, zip_path, engine_json):
    t0 = time.perf_counter()
    res = {"input": name, "differences": [], "explained": [], "matched": 0}
    pdf_name, text = pdf_text(zip_path)
    if text is None:
        res["error"] = "no LI_*.pdf in the levering"
        return res
    with open(engine_json, encoding="utf-8") as f:
        lev = json.load(f)
    e_facts, e_beh, themas = engine_facts(lev)
    p_facts, blocks = parse_pdf(text, themas)
    res["pdf"] = pdf_name

    def check(what, pdf, engine, equal):
        if equal:
            res["matched"] += 1
        else:
            res["differences"].append({"what": what, "pdf": pdf, "engine": engine})

    check("meldnummer", p_facts.get("meldnummer"), e_facts["meldnummer"],
          p_facts.get("meldnummer") == e_facts["meldnummer"])
    # The PDF writes ordernummer/positienummer, the positienummer without its leading zeros.
    order, _, pos = (p_facts.get("ordernummer") or "").partition("/")
    e_pos = (e_facts["positienummer"] or "").lstrip("0") or "0"
    check("ordernummer", order, e_facts["ordernummer"], order == e_facts["ordernummer"])
    check("positienummer", pos, e_facts["positienummer"], (pos.lstrip("0") or "0") == e_pos)
    check("referentie", p_facts.get("referentie"), e_facts["referentie"],
          squash(p_facts.get("referentie")) == squash(e_facts["referentie"]))
    status = p_facts.get("status") or (None, None)
    check("levering compleet", status[0], e_facts["compleet"],
          (status[0] == "Levering compleet") == (e_facts["compleet"] == "true"))
    if status[1]:
        d, m, y = status[1].split("-")
        check("datum levering", status[1], e_facts["datum"], f"{y}-{m}-{d}" == e_facts["datum"])
    else:
        check("datum levering", None, e_facts["datum"], False)
    check("leveringsvolgnummer", p_facts.get("volgnummer"), e_facts["volgnummer"],
          p_facts.get("volgnummer") == e_facts["volgnummer"])
    # The PDF writes "street number, [postcode] place", without a house letter.
    a = e_facts["adres"]
    pdf_adres = squash((p_facts.get("adres") or "").replace(",", ""))
    forms = [squash("".join(x or "" for x in parts)) for parts in (
        (a["openbareRuimteNaam"], a["huisnummer"], a["postcode"], a["woonplaatsNaam"]),
        (a["openbareRuimteNaam"], a["huisnummer"], a["woonplaatsNaam"]))]
    check("dichtstbijzijnd adres", p_facts.get("adres"), a, pdf_adres in forms)
    if pdf_adres in forms and a["huisletter"]:
        res["explained"].append({"what": "dichtstbijzijnd adres",
                                 "note": "the PDF leaves out the huisletter", "engine": a})

    pdf_codes = [b["code"] for b in blocks]
    check("netbeheerders (KL codes)", sorted(pdf_codes), sorted(e_beh),
          sorted(pdf_codes) == sorted(e_beh))
    rows = contacts = 0
    for b in blocks:
        e = e_beh.get(b["code"])
        if e is None:
            continue
        code = b["code"]
        check(f"{code} name", b["header"], e["naam"],
              bool(e["naam"]) and squash(b["header"]).startswith(squash(e["naam"])))
        check(f"{code} betrokken", not b["not_involved"], e["betrokken"],
              (not b["not_involved"]) == e["betrokken"])
        if b["section"] == "delivered" and not b["not_involved"]:
            pdf_themas = sorted({r["thema"] for r in b["rows"]})
            check(f"{code} themas", pdf_themas, e["net_themas"], pdf_themas == e["net_themas"])
        elif b["section"] == "not delivered":
            pdf_themas = sorted({r["thema"] for r in b["rows"]})
            check(f"{code} themas (not yet delivered)", pdf_themas, e["belang_themas"],
                  pdf_themas == e["belang_themas"])
        if b["unrecognised"]:
            res["differences"].append({"what": f"{code} lines not recognised",
                                       "pdf": b["unrecognised"], "engine": None})
        for r in b["rows"]:
            rows += 1
            found = squash(r["text"])
            options = e["contacts"].get(r["thema"], [])
            if not options and letters(r["text"]) == letters(r["thema"]):
                # No contact in the row, and no belang of that thema in the records.
                res["matched"] += 1
                contacts += 1
                continue
            # The row's contact is that of one of the belangen of its thema: the contact for net
            # information whole (name, phone, e-mail), and then the number for damage.
            same = [c for c in options
                    if all(squash(v) in found for v in c["netinformatie"].values() if v)]
            check(f"{code} {r['thema']} contact netinformatie", r["text"],
                  [c["netinformatie"] for c in options], bool(same))
            storing = any(c["storing"] and squash(c["storing"]) in found for c in same)
            elsewhere = [c["storing"] for c in options
                         if c["storing"] and squash(c["storing"]) in found]
            if same and not storing and elsewhere:
                # Kadaster's PDF pairs this belang's contact with the number for damage of
                # another belang of the same netbeheerder and thema (Gemeente Amsterdam has
                # several per thema); the number is in the GML, on that other belang.
                res["explained"].append({
                    "what": f"{code} {r['thema']} schade/storing",
                    "note": "the PDF prints the number for damage of another belang of this "
                            "netbeheerder and thema",
                    "pdf": r["text"], "engine": [c["storing"] for c in same],
                    "on another belang": elsewhere})
            else:
                check(f"{code} {r['thema']} schade/storing", r["text"],
                      [c["storing"] for c in same], storing or not same)
            contacts += bool(same) and storing
    res["counts"] = {"netbeheerders pdf": len(pdf_codes), "netbeheerders engine": len(e_beh),
                     "thema rows": rows, "rows with the records' contact": contacts}
    res["seconds"] = round(time.perf_counter() - t0, 2)
    return res


def main():
    ap = argparse.ArgumentParser(description=__doc__.split("\n\n")[0])
    ap.add_argument("--engine-json", required=True, help="directory of the engine's <name>.json")
    ap.add_argument("--out", default=default_out(), help="result JSON (outside the repository)")
    ap.add_argument("--only", nargs="*", help="input names to run (default: all)")
    args = ap.parse_args()
    refuse_inside_repo(args.out)
    corpus = os.environ.get("OPENKLIC_CORPUS") or sys.exit("set OPENKLIC_CORPUS to a folder of leveringen")
    zips = sorted(f for f in os.listdir(corpus) if f.lower().endswith(".zip"))
    t0 = time.perf_counter()
    results = []
    for z in zips:
        name = z[:-4]
        if args.only and name not in args.only:
            continue
        engine_json = os.path.join(args.engine_json, name + ".json")
        if not os.path.exists(engine_json):
            results.append({"input": name, "error": f"no engine JSON {engine_json}"})
            continue
        res = compare(name, os.path.join(corpus, z), engine_json)
        results.append(res)
        if "error" in res:
            print(f"{name}: ERROR {res['error']}")
            continue
        c = res["counts"]
        print(f"{name}: {res['matched']} equal, {len(res['differences'])} different; "
              f"netbeheerders {c['netbeheerders pdf']}/{c['netbeheerders engine']}, "
              f"thema rows {c['thema rows']}, with the records' contact "
              f"{c['rows with the records\' contact']}")
        for d in res["differences"]:
            print(f"   DIFF {d['what']}: pdf {d['pdf']!r} engine {d['engine']!r}")
        for d in res["explained"]:
            print(f"   explained, {d['what']}: {d['note']}")
    total = round(time.perf_counter() - t0, 1)
    equal = sum(r.get("matched", 0) for r in results)
    diff = sum(len(r.get("differences", [])) for r in results)
    print(f"\n{len(results)} leveringen: {equal} facts equal, {diff} different ({total} s)")
    os.makedirs(os.path.dirname(os.path.abspath(args.out)), exist_ok=True)
    with open(args.out, "w", encoding="utf-8") as f:
        json.dump({"check": "compare_li_pdf", "seconds": total, "results": results}, f,
                  indent=1, ensure_ascii=False)
    print(f"result JSON: {args.out}")
    return 1 if diff else 0


if __name__ == "__main__":
    sys.exit(main())
