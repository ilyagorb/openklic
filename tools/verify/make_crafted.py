"""Writes two crafted leveringen for tools/web-validate.mjs. Every value in them is made up.

The corpus is twelve complete oriëntatieverzoeken, so it never shows what the page does with a
levering that is not whole. These do:

- `Levering_99G0000002_1.zip`: a graafmelding that is not complete. One netbeheerder delivered,
  its Belang named through `geraaktBelangBijGraafpolygoon`; one is involved and has not
  delivered. A gas pipe names two UtilityLinks of which one is not in the levering; a kast's
  geometry is in a coordinate system the engine refuses; a water pipe has a status outside the
  codelist; a netbeheerder's website is not a web address; phone numbers written in several
  ways, which the page shows as written; a mantelbuis lies along a link that gives
  heights without `srsDimension`, which reads as positions outside the Netherlands.
- `Levering_99O0000003_1.zip`: the same request as an oriëntatieverzoek, whole.

    python tools/verify/make_crafted.py <out dir>      (a folder outside the repository)
"""
import os
import sys
import zipfile

out = sys.argv[1]
os.makedirs(out, exist_ok=True)

NS = ('xmlns:gml="http://www.opengis.net/gml/3.2" xmlns:xlink="http://www.w3.org/1999/xlink" '
      'xmlns:xsi="http://www.w3.org/2001/XMLSchema-instance" xmlns:imkl="http://www.geostandaarden.nl/imkl/wibon" '
      'xmlns:net="http://inspire.ec.europa.eu/schemas/net/4.0" '
      'xmlns:us-net-common="http://inspire.ec.europa.eu/schemas/us-net-common/4.0"')
CL = "http://definities.geostandaarden.nl/imkl2015/id/waarde"
INSPIRE = "http://inspire.ec.europa.eu/codelist/ConditionOfFacilityValue"
RD = 'srsName="urn:ogc:def:crs:EPSG::28992"'


def doc(members):
    body = "".join("<gml:featureMember>%s</gml:featureMember>" % m for m in members)
    return ('<?xml version="1.0" encoding="UTF-8"?><gml:FeatureCollection %s gml:id="c" '
            'xsi:schemaLocation="http://www.geostandaarden.nl/imkl/wibon '
            'http://register.geostandaarden.nl/gmlapplicatieschema/imkl/2.0.0/imkl-wibon.xsd">'
            '<gml:boundedBy><gml:Envelope %s><gml:lowerCorner>120000 487000</gml:lowerCorner>'
            '<gml:upperCorner>120200 487100</gml:upperCorner></gml:Envelope></gml:boundedBy>%s'
            '</gml:FeatureCollection>' % (NS, RD, body))


def ul(i, coords):
    return ('<us-net-common:UtilityLink gml:id="%s"><net:centrelineGeometry><gml:LineString %s>'
            '<gml:posList>%s</gml:posList></gml:LineString></net:centrelineGeometry>'
            '</us-net-common:UtilityLink>' % (i, RD, coords))


def net(i, thema):
    return ('<imkl:Utiliteitsnet gml:id="%s"><imkl:thema xlink:href="%s/Thema/%s"/>'
            '<imkl:standaardDieptelegging uom="urn:ogc:def:uom:OGC::m">0.6</imkl:standaardDieptelegging>'
            '</imkl:Utiliteitsnet>' % (i, CL, thema))


def cable(cls, i, n, links, status="functional"):
    return ('<imkl:%s gml:id="%s"><net:inNetwork xlink:href="%s"/>'
            '<us-net-common:currentStatus xlink:href="%s/%s"/>%s</imkl:%s>'
            % (cls, i, n, INSPIRE, status,
               "".join('<net:link xlink:href="%s"/>' % l for l in links), cls))


def beheerder(i, code, naam, website=None):
    return ('<imkl:Beheerder gml:id="%s"><imkl:bronhoudercode>%s</imkl:bronhoudercode>'
            '<imkl:organisatie><imkl:Organisatie><imkl:naam>%s</imkl:naam></imkl:Organisatie></imkl:organisatie>'
            '%s</imkl:Beheerder>' % (i, code, naam,
                                    "<imkl:websiteKlic>%s</imkl:websiteKlic>" % website if website else ""))


def belang(i, thema, net_tel, storing):
    return ('<imkl:Belang gml:id="%s"><imkl:omschrijving>Belang %s</imkl:omschrijving>'
            '<imkl:thema xlink:href="%s/Thema/%s"/><imkl:contactNetinformatie><imkl:AanvraagSoortContact>'
            '<imkl:naam>Meldkamer</imkl:naam><imkl:telefoon>%s</imkl:telefoon><imkl:email>net@example.org</imkl:email>'
            '</imkl:AanvraagSoortContact></imkl:contactNetinformatie><imkl:contactBeschadiging><imkl:Contact>'
            '<imkl:naam>Storing</imkl:naam><imkl:telefoon>%s</imkl:telefoon></imkl:Contact>'
            '</imkl:contactBeschadiging></imkl:Belang>' % (i, thema, CL, thema, net_tel, storing))


def belanghebbende(i, beheerder_id, nets, belang_ref, belang_id, geleverd="true", ev="false", bijlagen=()):
    return ('<imkl:Belanghebbende gml:id="%s"><imkl:beheerdersinformatieGeleverd>%s</imkl:beheerdersinformatieGeleverd>'
            '<imkl:betrokkenBijAanvraag>true</imkl:betrokkenBijAanvraag>'
            '<imkl:indicatieEisVoorzorgsmaatregel>%s</imkl:indicatieEisVoorzorgsmaatregel>'
            '<imkl:netbeheerder xlink:href="%s"/>%s<imkl:%s xlink:href="%s"/>%s</imkl:Belanghebbende>'
            % (i, geleverd, ev, beheerder_id,
               "".join('<imkl:utiliteitsnet xlink:href="%s"/>' % n for n in nets), belang_ref, belang_id,
               "".join('<imkl:bijlage xlink:href="%s"/>' % b for b in bijlagen)))


def document(cls, i, location, extra=""):
    """A Bijlage, EisVoorzorgsmaatregelBijlage or ExtraDetailinfo describing a file."""
    return ('<imkl:%s gml:id="%s">%s<imkl:bestandLocatie>%s</imkl:bestandLocatie>'
            '<imkl:bestandMediaType xlink:href="%s/BestandMediaTypeValue/PDF"/></imkl:%s>'
            % (cls, i, extra, location, CL, cls))


# The smallest PDF a viewer opens: one empty page.
PDF = (b"%PDF-1.4\n1 0 obj<</Type/Catalog/Pages 2 0 R>>endobj\n2 0 obj<</Type/Pages/Kids[3 0 R]/Count 1>>endobj\n"
       b"3 0 obj<</Type/Page/Parent 2 0 R/MediaBox[0 0 200 200]>>endobj\ntrailer<</Root 1 0 R>>\n%%EOF\n")


def polygon(cls, i, ring):
    return ('<imkl:%s gml:id="%s"><imkl:geometrie><gml:Polygon %s><gml:exterior><gml:LinearRing>'
            '<gml:posList>%s</gml:posList></gml:LinearRing></gml:exterior></gml:Polygon></imkl:geometrie>'
            '</imkl:%s>' % (cls, i, RD, ring, cls))


def request(klic, soort, polygons, compleet="true"):
    refs = "".join('<imkl:%s xlink:href="%s"/>' % (name, i) for name, i in polygons)
    return [
        '<imkl:GebiedsinformatieLevering gml:id="lev"><imkl:leveringsvolgnummer>1</imkl:leveringsvolgnummer>'
        '<imkl:datumLeveringSamengesteld>2026-11-02T10:00:00+01:00</imkl:datumLeveringSamengesteld>'
        '<imkl:indicatieLeveringCompleet>%s</imkl:indicatieLeveringCompleet></imkl:GebiedsinformatieLevering>' % compleet,
        '<imkl:GebiedsinformatieAanvraag gml:id="aanvraag"><imkl:klicMeldnummer>%s</imkl:klicMeldnummer>'
        '<imkl:aanvraagSoort xlink:href="%s/AanvraagSoortValue/%s"/>'
        '<imkl:aanvraagDatum>2026-11-01T09:00:00+01:00</imkl:aanvraagDatum>%s</imkl:GebiedsinformatieAanvraag>'
        % (klic, CL, soort, refs),
    ]


def write(name, klic, members, files=()):
    folder = "%s_1" % klic
    path = os.path.join(out, name)
    with zipfile.ZipFile(path, "w", zipfile.ZIP_DEFLATED) as z:
        z.writestr("%s/GI_gebiedsinformatielevering_%s_V2.xml" % (folder, folder), doc(members))
        for f in files:
            z.writestr("%s/%s" % (folder, f), PDF)
    print(path)


SQUARE = "120020 487020 120180 487020 120180 487080 120020 487080 120020 487020"

# A: a graafmelding that is not complete. One netbeheerder delivered (its Belang named by the
# graafpolygoon, as the schema allows), one is involved and has not delivered yet. A gas cable
# of two links of which one is not in the levering; a kast whose geometry cannot be read; a
# water pipe with a status outside the codelist; phone numbers written in several ways.
# Its documents: a letter, a drawing on the gas net, a precaution document whose EV area (with a
# hole in it) gives its code, and a letter of the other netbeheerder the zip does not hold. A
# mantelbuis whose link gives heights without srsDimension.
write("Levering_99G0000002_1.zip", "99G0000002",
      request("99G0000002", "graafmelding", [("graafpolygoon", "graaf")], compleet="false") + [
          polygon("Graafpolygoon", "graaf", SQUARE),
          belanghebbende("bh1", "b1", ["net1", "net2"], "geraaktBelangBijGraafpolygoon", "belang1", ev="true",
                         bijlagen=["brief1", "ev1"]),
          beheerder("b1", "KL9001", "Gasnet Voorbeeld", "javascript:alert(document.domain)"),
          belang("belang1", "gasHogeDruk", "0612345678", "+31800123456"),
          belanghebbende("bh2", "b2", [], "geraaktBelangBijGraafpolygoon", "belang2", geleverd="false",
                         bijlagen=["vergeten1"]),
          beheerder("b2", "KL9002", "Stroomnet Voorbeeld"),
          belang("belang2", "hoogspanning", "0880001111", "+31-30-1234567"),
          net("net1", "gasHogeDruk"),
          net("net2", "water"),
          ul("ul1", "120030 487050 120100 487050"),
          # ul2 (120100 487050 -> 120170 487050) is named by the cable but is not in the levering.
          cable("OlieGasChemicalienPijpleiding", "gas1", "net1", ["ul1", "ul2"]),
          ul("ul3", "120030 487030 120170 487030"),
          cable("Waterleiding", "water1", "net2", ["ul3"], status="verlaten"),
          # Heights without srsDimension (N1): read two numbers at a time, the second and third
          # positions land far outside the Netherlands. Its first stays inside the square, away
          # from every spot web-validate clicks.
          ul("ul4", "120050 487070 -1.2 120060 487072 -1.3"),
          cable("Mantelbuis", "mantel1", "net2", ["ul4"]),
          '<imkl:Kast gml:id="kast1"><net:inNetwork xlink:href="net1"/><net:geometry>'
          '<gml:Point srsName="urn:ogc:def:crs:EPSG::4258"><gml:pos>52.37 4.89</gml:pos></gml:Point>'
          '</net:geometry></imkl:Kast>',
          document("Bijlage", "brief1", "bronnen/KL9001/brief.pdf",
                   '<imkl:bijlageType xlink:href="%s/BijlageTypeValue/algemeen"/>' % CL),
          document("EisVoorzorgsmaatregelBijlage", "ev1", "bronnen/KL9001/ev.pdf",
                   '<imkl:thema xlink:href="%s/Thema/gasHogeDruk"/><imkl:eisVoorzorgsmaatregel>G_HD_1</imkl:eisVoorzorgsmaatregel>'
                   '<imkl:toelichting>Graven bij gas hoge druk</imkl:toelichting>' % CL),
          document("ExtraDetailinfo", "profiel1", "bronnen/KL9001/profiel.pdf",
                   '<imkl:inNetwork xlink:href="net1"/>'
                   '<imkl:extraInfoType xlink:href="%s/ExtraDetailInfoTypeValue/profielschets"/>' % CL),
          document("Bijlage", "vergeten1", "bronnen/KL9002/vergeten.pdf",
                   '<imkl:bijlageType xlink:href="%s/BijlageTypeValue/algemeen"/>' % CL),
          '<imkl:AanduidingEisVoorzorgsmaatregel gml:id="evgebied1"><imkl:inNetwork xlink:href="net1"/>'
          '<imkl:eisVoorzorgsmaatregel>G_HD_1</imkl:eisVoorzorgsmaatregel><imkl:geometrie>'
          '<gml:Polygon %s><gml:exterior><gml:LinearRing><gml:posList>'
          '120110 487055 120170 487055 120170 487078 120110 487078 120110 487055</gml:posList></gml:LinearRing></gml:exterior>'
          '<gml:interior><gml:LinearRing><gml:posList>'
          '120125 487060 120125 487073 120155 487073 120155 487060 120125 487060</gml:posList></gml:LinearRing></gml:interior>'
          '</gml:Polygon></imkl:geometrie></imkl:AanduidingEisVoorzorgsmaatregel>' % RD,
      ], files=["bronnen/KL9001/brief.pdf", "bronnen/KL9001/ev.pdf", "bronnen/KL9001/profiel.pdf",
                "LI_99G0000002_1.pdf"])

# B: the same request as an orientatieverzoek, complete and clean: the page's answer to compare.
# Its phone numbers have netnummers of three and of four characters.
write("Levering_99O0000003_1.zip", "99O0000003",
      request("99O0000003", "orientatieverzoek", [("orientatiepolygoon", "orient")]) + [
          polygon("Orientatiepolygoon", "orient", SQUARE),
          belanghebbende("bh1", "b1", ["net1"], "geraaktBelangBijOrientatiepolygoon", "belang1"),
          beheerder("b1", "KL9001", "Gasnet Voorbeeld", "https://example.org/klic"),
          belang("belang1", "gasHogeDruk", "0201234567", "0513123456"),
          net("net1", "gasHogeDruk"),
          ul("ul1", "120030 487050 120100 487050"),
          ul("ul2", "120100 487050 120170 487050"),
          cable("OlieGasChemicalienPijpleiding", "gas1", "net1", ["ul1", "ul2"]),
      ])
