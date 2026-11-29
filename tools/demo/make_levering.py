"""Writes the fabricated levering the page's pictures of the downloads are made from. Every value
in it is made up: the place (Voorbeeldstad), the netbeheerders, the request and the documents,
each of which says on its page that it is an example.

Three netbeheerders on a few streets, with the documents the corpus's leveringen usually hold:
every netbeheerder a general letter without a description; the energy netbeheerder (Voorbeeld
Netbeheer, KL9991: laagspanning and gas lage druk) also a precaution document whose area lies
along a gas pipe, and the profile sketches of two directional drillings on its laagspanning net;
the telecom netbeheerder (Glasvezel Voorbeeld, KL9993) a profile sketch of a crossing; the
water company (Waterbedrijf Voorbeeld, KL9992) its letter alone. As in the corpus, no cable names
a document itself: a click on a cable finds its net's drawings and all its netbeheerder's
documents.

    py tools/demo/make_levering.py <out dir>      (writes Levering_99G0000010_1.zip)
"""
import os
import sys
import zipfile

out = sys.argv[1]
os.makedirs(out, exist_ok=True)

KLIC = "99G0000010"
CL = "http://definities.geostandaarden.nl/imkl2015/id/waarde"
INSPIRE = "http://inspire.ec.europa.eu/codelist"
RD = 'srsName="urn:ogc:def:crs:EPSG::28992"'
NS = ('xmlns:gml="http://www.opengis.net/gml/3.2" xmlns:xlink="http://www.w3.org/1999/xlink" '
      'xmlns:xsi="http://www.w3.org/2001/XMLSchema-instance" xmlns:imkl="http://www.geostandaarden.nl/imkl/wibon" '
      'xmlns:net="http://inspire.ec.europa.eu/schemas/net/4.0" '
      'xmlns:us-net-common="http://inspire.ec.europa.eu/schemas/us-net-common/4.0" '
      'xmlns:us-net-el="http://inspire.ec.europa.eu/schemas/us-net-el/4.0" '
      'xmlns:us-net-ogc="http://inspire.ec.europa.eu/schemas/us-net-ogc/4.0" '
      'xmlns:us-net-wa="http://inspire.ec.europa.eu/schemas/us-net-wa/4.0"')
# The streets are drawn in metres from this corner.
X0, Y0 = 140000, 456000


def pos(points):
    return " ".join("%.2f %.2f" % (X0 + x, Y0 + y) for x, y in points)


def ring(x0, y0, x1, y1):
    return pos([(x0, y0), (x1, y0), (x1, y1), (x0, y1), (x0, y0)])


members = []


def add(xml):
    members.append(xml)


def link(i, points):
    add('<us-net-common:UtilityLink gml:id="%s"><net:centrelineGeometry><gml:LineString %s>'
        '<gml:posList>%s</gml:posList></gml:LineString></net:centrelineGeometry>'
        '</us-net-common:UtilityLink>' % (i, RD, pos(points)))


def line(cls, i, net, points, extra=""):
    link(i + ".link", points)
    add('<imkl:%s gml:id="%s"><net:inNetwork xlink:href="%s"/><net:link xlink:href="%s.link"/>'
        '<us-net-common:currentStatus xlink:href="%s/ConditionOfFacilityValue/functional"/>'
        '<us-net-common:verticalPosition>underground</us-net-common:verticalPosition>%s</imkl:%s>'
        % (cls, i, net, i, INSPIRE, extra, cls))


def utiliteitsnet(i, thema, network_type, depth):
    add('<imkl:Utiliteitsnet gml:id="%s"><us-net-common:utilityNetworkType xlink:href="%s/UtilityNetworkTypeValue/%s"/>'
        '<us-net-common:authorityRole xlink:href="%s/RelatedPartyRoleValue/owner"/>'
        '<imkl:thema xlink:href="%s/Thema/%s"/>'
        '<imkl:standaardDieptelegging uom="urn:ogc:def:uom:OGC::m">%s</imkl:standaardDieptelegging>'
        '</imkl:Utiliteitsnet>' % (i, INSPIRE, network_type, INSPIRE, CL, thema, depth))


def netbeheerder(n, code, naam, themas, nets, bijlagen, ev):
    add('<imkl:Beheerder gml:id="beheerder%d"><imkl:bronhoudercode>%s</imkl:bronhoudercode>'
        '<imkl:organisatie><imkl:Organisatie><imkl:naam>%s</imkl:naam></imkl:Organisatie></imkl:organisatie>'
        '<imkl:websiteKlic>https://example.org/klic</imkl:websiteKlic></imkl:Beheerder>' % (n, code, naam))
    add('<imkl:Belang gml:id="belang%d"><imkl:omschrijving>Netten van %s</imkl:omschrijving>%s'
        '<imkl:contactNetinformatie><imkl:AanvraagSoortContact><imkl:naam>Netinformatie</imkl:naam>'
        '<imkl:telefoon>0000-000000</imkl:telefoon><imkl:email>net@example.org</imkl:email>'
        '</imkl:AanvraagSoortContact></imkl:contactNetinformatie>'
        '<imkl:contactBeschadiging><imkl:Contact><imkl:naam>Storingsdienst</imkl:naam>'
        '<imkl:telefoon>0800-0000000</imkl:telefoon></imkl:Contact></imkl:contactBeschadiging></imkl:Belang>'
        % (n, naam, "".join('<imkl:thema xlink:href="%s/Thema/%s"/>' % (CL, t) for t in themas)))
    add('<imkl:Belanghebbende gml:id="bh%d"><imkl:beheerdersinformatieGeleverd>true</imkl:beheerdersinformatieGeleverd>'
        '<imkl:betrokkenBijAanvraag>true</imkl:betrokkenBijAanvraag>'
        '<imkl:indicatieEisVoorzorgsmaatregel>%s</imkl:indicatieEisVoorzorgsmaatregel>'
        '<imkl:netbeheerder xlink:href="beheerder%d"/>%s'
        '<imkl:geraaktBelangBijGraafpolygoon xlink:href="belang%d"/>%s</imkl:Belanghebbende>'
        % (n, "true" if ev else "false", n,
           "".join('<imkl:utiliteitsnet xlink:href="%s"/>' % x for x in nets), n,
           "".join('<imkl:bijlage xlink:href="%s"/>' % b for b in bijlagen)))


def document(cls, i, location, extra):
    add('<imkl:%s gml:id="%s">%s<imkl:bestandLocatie>%s</imkl:bestandLocatie>'
        '<imkl:bestandMediaType xlink:href="%s/BestandMediaTypeValue/PDF"/></imkl:%s>'
        % (cls, i, extra, location, CL, cls))


def pdf(title, lines):
    """A one-page PDF that says what it stands in for."""
    def esc(s):
        return s.replace("\\", "\\\\").replace("(", "\\(").replace(")", "\\)")
    text = ["BT /F1 22 Tf 60 760 Td (%s) Tj ET" % esc(title),
            "BT /F1 11 Tf 60 730 Td (VOORBEELD: een verzonnen document, gemaakt voor de uitleg van OpenKLIC.) Tj ET"]
    for k, l in enumerate(lines):
        text.append("BT /F1 12 Tf 60 %d Td (%s) Tj ET" % (690 - 18 * k, esc(l)))
    text.append("0.8 0.1 0.1 RG 4 w 40 40 515 762 re S")
    stream = "\n".join(text).encode("latin-1")
    objects = [
        b"<</Type/Catalog/Pages 2 0 R>>",
        b"<</Type/Pages/Kids[3 0 R]/Count 1>>",
        b"<</Type/Page/Parent 2 0 R/MediaBox[0 0 595 842]/Resources<</Font<</F1 5 0 R>>>>/Contents 4 0 R>>",
        b"<</Length %d>>stream\n" % len(stream) + stream + b"\nendstream",
        b"<</Type/Font/Subtype/Type1/BaseFont/Helvetica/Encoding/WinAnsiEncoding>>",
    ]
    body = b"%PDF-1.4\n"
    offsets = []
    for n, o in enumerate(objects, 1):
        offsets.append(len(body))
        body += b"%d 0 obj\n" % n + o + b"\nendobj\n"
    xref = len(body)
    body += b"xref\n0 %d\n0000000000 65535 f \n" % (len(objects) + 1)
    body += b"".join(b"%010d 00000 n \n" % o for o in offsets)
    body += b"trailer<</Size %d/Root 1 0 R>>\nstartxref\n%d\n%%%%EOF\n" % (len(objects) + 1, xref)
    return body


# The request: a graafmelding at the Dorpsstraat.
add('<imkl:GebiedsinformatieLevering gml:id="levering"><imkl:leveringsvolgnummer>1</imkl:leveringsvolgnummer>'
    '<imkl:datumLeveringSamengesteld>2026-11-02T10:00:00+01:00</imkl:datumLeveringSamengesteld>'
    '<imkl:indicatieLeveringCompleet>true</imkl:indicatieLeveringCompleet>'
    '<imkl:aanvraag xlink:href="aanvraag"/></imkl:GebiedsinformatieLevering>')
add('<imkl:GebiedsinformatieAanvraag gml:id="aanvraag"><imkl:klicMeldnummer>%s</imkl:klicMeldnummer>'
    '<imkl:referentie>Voorbeeld: nieuwe aansluiting Dorpsstraat</imkl:referentie>'
    '<imkl:aanvraagSoort xlink:href="%s/AanvraagSoortValue/graafmelding"/>'
    '<imkl:aanvraagDatum>2026-11-01T09:00:00+01:00</imkl:aanvraagDatum>'
    '<imkl:soortWerkzaamheden xlink:href="%s/SoortWerkzaamhedenValue/aanleggenAansluitleiding"/>'
    '<imkl:locatieWerkzaamheden><imkl:Adres><imkl:openbareRuimteNaam>Dorpsstraat</imkl:openbareRuimteNaam>'
    '<imkl:huisnummer>14</imkl:huisnummer><imkl:woonplaatsNaam>Voorbeeldstad</imkl:woonplaatsNaam>'
    '</imkl:Adres></imkl:locatieWerkzaamheden>'
    '<imkl:graafpolygoon xlink:href="graaf"/></imkl:GebiedsinformatieAanvraag>' % (KLIC, CL, CL))
add('<imkl:Graafpolygoon gml:id="graaf"><imkl:geometrie><gml:Polygon %s><gml:exterior><gml:LinearRing>'
    '<gml:posList>%s</gml:posList></gml:LinearRing></gml:exterior></gml:Polygon></imkl:geometrie>'
    '</imkl:Graafpolygoon>' % (RD, ring(-10, -90, 250, 100)))

# Voorbeeld Netbeheer: laagspanning and gas lage druk.
netbeheerder(1, "KL9991", "Voorbeeld Netbeheer", ["laagspanning", "gasLageDruk"], ["ls", "gas"],
             ["brief1", "ev1"], ev=True)
utiliteitsnet("ls", "laagspanning", "electricity", "0.6")
utiliteitsnet("gas", "gasLageDruk", "oilGasChemicals", "0.8")
cable = ('<us-net-el:operatingVoltage uom="urn:ogc:def:uom:OGC::V">400</us-net-el:operatingVoltage>'
         '<us-net-el:nominalVoltage uom="urn:ogc:def:uom:OGC::V">230</us-net-el:nominalVoltage>'
         '<imkl:label>LS 4x150 Al</imkl:label>')
line("Elektriciteitskabel", "kabel1", "ls", [(0, 3), (80, 3)], cable)
line("Elektriciteitskabel", "kabel2", "ls", [(80, 3), (130, 4), (180, 3)], cable)
line("Elektriciteitskabel", "kabel3", "ls", [(83, 3), (83, 73)], cable)
line("Elektriciteitskabel", "kabel4", "ls", [(83, 73), (240, 73)], cable)
line("Elektriciteitskabel", "kabel5", "ls", [(183, 3), (183, -60)], cable)
add('<imkl:Kast gml:id="kast1"><net:inNetwork xlink:href="ls"/><net:geometry><gml:Point %s>'
    '<gml:pos>%s</gml:pos></gml:Point></net:geometry></imkl:Kast>' % (RD, pos([(86, 7)])))
pipe = ('<us-net-common:pipeDiameter uom="urn:ogc:def:uom:OGC::mm">110</us-net-common:pipeDiameter>'
        '<us-net-common:pressure uom="urn:ogc:def:uom:OGC::bar">0.1</us-net-common:pressure>'
        '<us-net-ogc:oilGasChemicalsProductType xlink:href="%s/OilGasChemicalsProductTypeValue/naturalGas"/>' % INSPIRE)
line("OlieGasChemicalienPijpleiding", "gas1", "gas", [(0, -3), (240, -3)], pipe)
line("OlieGasChemicalienPijpleiding", "gas2", "gas", [(77, -3), (77, -80)], pipe)
line("OlieGasChemicalienPijpleiding", "gas3", "gas", [(177, -3), (177, 90)], pipe)
document("Bijlage", "brief1", "bronnen/KL9991/BriefAlgemeen.pdf",
         '<imkl:bijlageType xlink:href="%s/BijlageTypeValue/algemeen"/>' % CL)
document("EisVoorzorgsmaatregelBijlage", "ev1", "bronnen/KL9991/EvOrientatie_gas_lage_druk.pdf",
         '<imkl:bijlageType xlink:href="%s/BijlageTypeValue/eisVoorzorgsmaatregel"/>'
         '<imkl:thema xlink:href="%s/Thema/gasLageDruk"/><imkl:eisVoorzorgsmaatregel>VB_GLD_1</imkl:eisVoorzorgsmaatregel>'
         '<imkl:toelichting>Orientatieverzoek: gas lage druk - graven met de hand</imkl:toelichting>' % (CL, CL))
add('<imkl:AanduidingEisVoorzorgsmaatregel gml:id="evgebied1"><imkl:inNetwork xlink:href="gas"/>'
    '<imkl:eisVoorzorgsmaatregel>VB_GLD_1</imkl:eisVoorzorgsmaatregel><imkl:geometrie><gml:Polygon %s>'
    '<gml:exterior><gml:LinearRing><gml:posList>%s</gml:posList></gml:LinearRing></gml:exterior>'
    '</gml:Polygon></imkl:geometrie></imkl:AanduidingEisVoorzorgsmaatregel>' % (RD, ring(172, 20, 182, 70)))


def drilling(i, location, net, area):
    """A profile sketch on a net, drawn where it lies, without a description (as most are)."""
    document("ExtraDetailinfo", i, location,
             '<imkl:inNetwork xlink:href="%s"/>'
             '<imkl:extraInfoType xlink:href="%s/ExtraDetailInfoTypeValue/profielschets"/>'
             '<imkl:ligging><gml:Polygon %s><gml:exterior><gml:LinearRing><gml:posList>%s</gml:posList>'
             '</gml:LinearRing></gml:exterior></gml:Polygon></imkl:ligging>' % (net, CL, RD, ring(*area)))


drilling("profiel1", "bronnen/KL9991/profielschets_Boring_gestuurd_100214.pdf", "ls", (122, -10, 138, 10))
drilling("profiel2", "bronnen/KL9991/profielschets_Boring_gestuurd_100387.pdf", "ls", (178, 30, 188, 50))

# Waterbedrijf Voorbeeld: water.
netbeheerder(2, "KL9992", "Waterbedrijf Voorbeeld", ["water"], ["water"], ["brief2"], ev=False)
utiliteitsnet("water", "water", "water", "1.0")
water = ('<us-net-common:pipeDiameter uom="urn:ogc:def:uom:OGC::mm">160</us-net-common:pipeDiameter>'
         '<us-net-wa:waterType xlink:href="%s/WaterTypeValue/potable"/>' % INSPIRE)
line("Waterleiding", "water1", "water", [(0, -7), (240, -7)], water)
line("Waterleiding", "water2", "water", [(74, -7), (74, 66), (240, 66)], water)
document("Bijlage", "brief2", "bronnen/KL9992/Algemene_brief_Waterbedrijf.pdf",
         '<imkl:bijlageType xlink:href="%s/BijlageTypeValue/algemeen"/>' % CL)

# Glasvezel Voorbeeld: datatransport.
netbeheerder(3, "KL9993", "Glasvezel Voorbeeld", ["datatransport"], ["data"], ["brief3"], ev=False)
utiliteitsnet("data", "datatransport", "telecommunications", "0.6")
line("Telecommunicatiekabel", "glas1", "data", [(0, 9), (80, 9), (80, 80), (240, 80)],
     '<imkl:label>Glas 2x96</imkl:label>')
document("Bijlage", "brief3", "bronnen/KL9993/BriefAlgemeen.pdf",
         '<imkl:bijlageType xlink:href="%s/BijlageTypeValue/algemeen"/>' % CL)
drilling("profiel3", "bronnen/KL9993/b01560.pdf", "data", (60, 0, 90, 18))

files = {
    "bronnen/KL9991/BriefAlgemeen.pdf": pdf("Algemene brief", [
        "Voorbeeld Netbeheer", "Bij uw graafmelding aan de Dorpsstraat in Voorbeeldstad."]),
    "bronnen/KL9991/EvOrientatie_gas_lage_druk.pdf": pdf("Eis voorzorgsmaatregel", [
        "Voorbeeld Netbeheer, gas lage druk", "Graaf met de hand binnen het aangeduide gebied."]),
    "bronnen/KL9991/profielschets_Boring_gestuurd_100214.pdf": pdf("Profielschets", [
        "Voorbeeld Netbeheer, laagspanning", "Gestuurde boring 100214 onder de Dorpsstraat, tot 2,10 m diep."]),
    "bronnen/KL9991/profielschets_Boring_gestuurd_100387.pdf": pdf("Profielschets", [
        "Voorbeeld Netbeheer, laagspanning", "Gestuurde boring 100387 onder de Molenlaan, tot 1,80 m diep."]),
    "bronnen/KL9992/Algemene_brief_Waterbedrijf.pdf": pdf("Algemene brief", [
        "Waterbedrijf Voorbeeld", "Bij uw graafmelding aan de Dorpsstraat in Voorbeeldstad."]),
    "bronnen/KL9993/BriefAlgemeen.pdf": pdf("Algemene brief", [
        "Glasvezel Voorbeeld", "Bij uw graafmelding aan de Dorpsstraat in Voorbeeldstad."]),
    "bronnen/KL9993/b01560.pdf": pdf("Profielschets b01560", [
        "Glasvezel Voorbeeld", "Kruising van de Kerkweg."]),
    "LI_%s_1.pdf" % KLIC: pdf("Leveringsinformatie", ["KLIC-melding %s" % KLIC, "Voorbeeldstad"]),
}

xml = ('<?xml version="1.0" encoding="UTF-8"?><gml:FeatureCollection %s gml:id="collectie" '
       'xsi:schemaLocation="http://www.geostandaarden.nl/imkl/wibon '
       'http://register.geostandaarden.nl/gmlapplicatieschema/imkl/2.0.0/imkl-wibon.xsd">'
       '<gml:boundedBy><gml:Envelope %s><gml:lowerCorner>%s</gml:lowerCorner>'
       '<gml:upperCorner>%s</gml:upperCorner></gml:Envelope></gml:boundedBy>%s</gml:FeatureCollection>'
       % (NS, RD, pos([(-10, -90)]), pos([(250, 100)]),
          "".join("<gml:featureMember>%s</gml:featureMember>" % m for m in members)))
folder = "%s_1" % KLIC
path = os.path.join(out, "Levering_%s.zip" % folder)
with zipfile.ZipFile(path, "w", zipfile.ZIP_DEFLATED) as z:
    z.writestr("%s/GI_gebiedsinformatielevering_%s_V2.xml" % (folder, folder), xml)
    for name, data in files.items():
        z.writestr("%s/%s" % (folder, name), data)
print(path)
