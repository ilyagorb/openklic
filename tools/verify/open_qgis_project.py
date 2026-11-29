"""The QGIS download's project opened in QGIS, headless: every layer and table found, the layers
styled, the project's CRS, every relation valid, and per relation what an object finds, with each
document's `pad` resolved from the project's folder as QGIS opens it.

Usage, with the Python that comes with QGIS (Windows), on the unzipped download:
    "C:\\Program Files\\QGIS 3.44.10\\bin\\python-qgis-ltr.bat" tools/verify/open_qgis_project.py file.qgs
OPENKLIC_QGIS_PREFIX overrides QGIS's prefix path (default: QGIS 3.44.10's); for QGIS 4 it is
`C:\\Program Files\\QGIS 4.0.2\\apps\\qgis`, with that version's `python-qgis.bat`.
Exits 1 when a layer is missing, a relation is invalid, or a `pad` names no file.
"""
import os
import sys

from qgis.core import QgsApplication, QgsProject

QgsApplication.setPrefixPath(
    os.environ.get("OPENKLIC_QGIS_PREFIX", r"C:\Program Files\QGIS 3.44.10\apps\qgis-ltr"), True)
app = QgsApplication([], False)
app.initQgis()

path = sys.argv[1]
folder = os.path.dirname(os.path.abspath(path))
p = QgsProject.instance()
problems = []
if not p.read(path):
    sys.exit(f"QGIS could not read {path}")
print(f"{p.title()}: CRS {p.crs().authid() or 'none'}")
if p.crs().authid() != "EPSG:28992":
    problems.append(f"the project's CRS is {p.crs().authid() or 'none'}")
for layer in sorted(p.mapLayers().values(), key=lambda l: l.name()):
    style = layer.renderer().type() if layer.isSpatial() else "table"
    print(f"  {layer.name():45} valid {layer.isValid()} {layer.featureCount():7} rows "
          f"{layer.crs().authid() or '-':10} {style}")
    if not layer.isValid():
        problems.append(f"{layer.name()} finds no data")
    elif layer.isSpatial() and style != "RuleRenderer":
        problems.append(f"{layer.name()} has no style of its own ({style})")

relations = p.relationManager().relations().values()
print(f"{len(relations)} relations")
for r in relations:
    if not r.isValid():
        problems.append(f"relation {r.id()}: {r.validationError()}")
# Through every relation, every document's pad: a file in the project's folder.
found = files = 0
shown = set()
for r in relations:
    for f in r.referencedLayer().getFeatures():
        docs = list(r.getRelatedFeatures(f))
        found += len(docs)
        for d in docs:
            if d["pad"]:
                files += 1
                if not os.path.isfile(os.path.join(folder, d["pad"])):
                    problems.append(f"{r.name()}: pad {d['pad']} is no file")
        if docs and r.name() not in shown:
            shown.add(r.name())
            print(f"  e.g. {r.referencedLayer().name()} {f['gml_id']} -> {r.name()}: "
                  + "; ".join(str(d["bestandsnaam"]) for d in docs[:3]))
print(f"documents found through the relations: {found}, {files} with a file")
from qgis.core import QgsExpression, QgsExpressionContext, QgsExpressionContextUtils
from qgis.PyQt.QtCore import QUrl
# `pad` of each table of documents: a link, resolved from the project's folder.
for name in ("documenten", "documenten_per_object"):
    layer = p.mapLayersByName(name)[0]
    widget = layer.editorWidgetSetup(layer.fields().indexOf("pad"))
    if widget.type() != "ExternalResource" or widget.config().get("RelativeStorage") != 1:
        problems.append(f"{name}: pad is no link relative to the project")
    # The columns the relations match on show what they hold, not a reference to some parent.
    for key in ("levering", "netbeheerder", "net", "object"):
        i = layer.fields().indexOf(key)
        if i >= 0 and layer.editorWidgetSetup(i).type() != "TextEdit":
            problems.append(f"{name}: {key} shows as {layer.editorWidgetSetup(i).type()}")
for line in problems[:20]:
    print("PROBLEM", line)
sys.exit(1 if problems else 0)
