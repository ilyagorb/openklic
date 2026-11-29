"""A GeoPackage opened in QGIS, headless: per layer, which style QGIS applied and whether it labels.

QGIS takes a GeoPackage's default style from its `layer_styles` table; GDAL, which QGIS reads the
file with, does not see that table unless it is registered in `gpkg_contents` once any table
without geometry is. A layer that says `singleSymbol` with a random colour got no style.

Usage, with the Python that comes with QGIS (Windows):
    "C:\\Program Files\\QGIS 3.44.10\\bin\\python-qgis-ltr.bat" tools/verify/open_in_qgis.py \\
        file.gpkg [out.png [x,y,width]]
With `out.png` it renders the layers, all of the file or the RD box around x, y.
OPENKLIC_QGIS_PREFIX overrides QGIS's prefix path (default: QGIS 3.44.10's).
"""
import os
import sys

from qgis.core import (QgsApplication, QgsExpressionContextUtils, QgsMapRendererParallelJob,
                       QgsMapSettings, QgsProject, QgsRectangle, QgsRenderContext, QgsVectorLayer)
from qgis.PyQt.QtCore import QSize
from qgis.PyQt.QtGui import QColor

QgsApplication.setPrefixPath(
    os.environ.get("OPENKLIC_QGIS_PREFIX", r"C:\Program Files\QGIS 3.44.10\apps\qgis-ltr"), True)
app = QgsApplication([], False)
app.initQgis()

def undrawn(lyr):
    """How many features no rule of the layer's style draws."""
    r = lyr.renderer()
    ctx = QgsRenderContext()
    ctx.expressionContext().appendScopes(QgsExpressionContextUtils.globalProjectLayerScopes(lyr))
    r.startRender(ctx, lyr.fields())
    missed = 0
    for f in lyr.getFeatures():
        ctx.expressionContext().setFeature(f)
        missed += not r.willRenderFeature(f, ctx)
    r.stopRender(ctx)
    return missed


path = sys.argv[1]
# A GeoPackage's layers, or the shapefiles of a folder (an unzipped shapefile download), each
# with the style QGIS finds for it: the GeoPackage's layer_styles, or the .qml beside a .shp.
if os.path.isdir(path):
    sources = [(os.path.join(path, f), f[:-4]) for f in sorted(os.listdir(path)) if f.lower().endswith(".shp")]
else:
    probe = QgsVectorLayer(path, "probe", "ogr")   # kept: its provider dies with it
    sources = [(f"{path}|layername={s.split('!!::!!')[1]}", s.split("!!::!!")[1])
               for s in probe.dataProvider().subLayers()]
layers = []
unstyled = 0
missed_total = 0
for source, name in sources:
    lyr = QgsVectorLayer(source, name, "ogr")
    if not lyr.isValid() or not lyr.isSpatial():
        continue
    _, ok = lyr.loadDefaultStyle()
    r = lyr.renderer()
    kind = r.type() if r else None
    rules = len(r.rootRule().children()) if kind == "RuleRenderer" else 0
    unstyled += kind != "RuleRenderer"
    missed = undrawn(lyr) if kind == "RuleRenderer" else lyr.featureCount()
    missed_total += missed
    aliases = sum(1 for i, f in enumerate(lyr.fields()) if lyr.attributeAlias(i) not in ("", f.name()))
    print(f"  {name}: {lyr.featureCount()} features, {lyr.crs().authid()}, style {ok}, "
          f"{kind} {rules} rules, labels {lyr.labelsEnabled()}, {missed} drawn by no rule, "
          f"{aliases} fields with a longer name")
    layers.append(lyr)
print(f"{len(layers)} layers, {unstyled} without the PMKL style, {missed_total} features drawn by no rule")

if len(sys.argv) > 2 and layers:
    QgsProject.instance().addMapLayers(layers, False)
    ms = QgsMapSettings()
    ms.setLayers(layers)
    ext = QgsRectangle()
    for lyr in layers:
        ext.combineExtentWith(lyr.extent())
    if len(sys.argv) > 3:
        x, y, w = (float(v) for v in sys.argv[3].split(","))
        ext = QgsRectangle(x - w / 2, y - w * 0.375, x + w / 2, y + w * 0.375)
    ms.setDestinationCrs(layers[0].crs())
    ms.setExtent(ext)
    ms.setOutputSize(QSize(1600, 1200))
    ms.setBackgroundColor(QColor(255, 255, 255))
    job = QgsMapRendererParallelJob(ms)
    job.start()
    job.waitForFinished()
    job.renderedImage().save(sys.argv[2])
    print("rendered", sys.argv[2])

# QGIS 3.44 crashes in exitQgis() while layers are still alive (exit code 0xC0000005, the
# result already printed), so the process leaves without QGIS's teardown and keeps our verdict.
sys.stdout.flush()
os._exit(1 if unstyled or missed_total else 0)
