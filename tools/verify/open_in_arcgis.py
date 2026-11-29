"""The ArcGIS download opened in ArcGIS Pro through arcpy: what ArcGIS reads of the GeoPackage
(or of a folder of shapefiles, an unzipped shapefile download),
and whether the layer file's layers find their data, with which renderer and labels.

ArcGIS Pro 3.6 reads a table of mixed geometry as lines only and drops its points, which is why a class with points and lines is a layer per kind.

Usage, with ArcGIS Pro's Python (Windows), on the unzipped download:
    "C:\\Program Files\\ArcGIS\\Pro\\bin\\Python\\envs\\arcgispro-py3\\python.exe" \\
        tools/verify/open_in_arcgis.py file.gpkg|folder [file.lyrx [out.png [x,y,width]]]
With `out.png` it adds the layer file to a map in a copy of ArcGIS Pro's blank project and
exports a layout of it, all of it or the RD box around x, y.
"""
import os
import shutil
import sys
import tempfile

import arcpy

BLANK = r"C:\Program Files\ArcGIS\Pro\Resources\ArcToolBox\Services\routingservices\data\Blank.aprx"

gpkg = sys.argv[1]
arcpy.env.workspace = gpkg
problems = 0
for fc in arcpy.ListFeatureClasses() or []:
    d = arcpy.Describe(fc)
    n = int(arcpy.management.GetCount(fc)[0])
    print(f"  {fc}: {d.shapeType}, {d.spatialReference.factoryCode}, {n} rows")
for t in arcpy.ListTables() or []:
    print(f"  table {t}: {int(arcpy.management.GetCount(t)[0])} rows")

if len(sys.argv) > 2:
    lf = arcpy.mp.LayerFile(sys.argv[2])
    for lyr in lf.listLayers():
        if lyr.isGroupLayer:
            print("group", lyr.name)
            continue
        info = ""
        if not lyr.isBroken and lyr.supports("SYMBOLOGY"):
            r = lyr.symbology.renderer
            info = r.type + (f" {sum(len(g.items) for g in r.groups)} classes"
                             if r.type == "UniqueValueRenderer" else "")
        problems += lyr.isBroken
        if not lyr.isBroken:
            # The layer's own field descriptions: its aliases, which its attribute table shows.
            cim = lyr.getDefinition("V3")
            fds = cim.featureTable.fieldDescriptions or []
            longer = sum(1 for fd in fds if fd.alias and fd.alias != fd.fieldName)
            info += f", {longer} fields with a longer name"
            # The GeoPackage's layers list an object's documents in their pop-up.
            media = [m.__class__.__name__ for m in (cim.popupInfo.mediaInfos if cim.popupInfo else [])]
            info += f", pop-up {media}"
        print(f"  layer {lyr.name}: broken {lyr.isBroken}, {info}, labels "
              f"{lyr.showLabels if lyr.supports('SHOWLABELS') else None}")

if len(sys.argv) > 3:
    aprx_path = os.path.join(tempfile.mkdtemp(), "check.aprx")
    shutil.copy(BLANK, aprx_path)
    aprx = arcpy.mp.ArcGISProject(aprx_path)
    m = aprx.createMap("KLIC")
    m.spatialReference = arcpy.SpatialReference(28992)
    m.addLayer(arcpy.mp.LayerFile(sys.argv[2]))
    lay = aprx.createLayout(200, 150, "MILLIMETER")
    mf = lay.createMapFrame(arcpy.Extent(0, 0, 200, 150), m)
    ext = None
    for lyr in m.listLayers():
        if lyr.isFeatureLayer and not lyr.isBroken:
            e = arcpy.Describe(lyr).extent
            ext = e if ext is None else arcpy.Extent(min(ext.XMin, e.XMin), min(ext.YMin, e.YMin),
                                                     max(ext.XMax, e.XMax), max(ext.YMax, e.YMax))
    if len(sys.argv) > 4:
        x, y, w = (float(v) for v in sys.argv[4].split(","))
        ext = arcpy.Extent(x - w / 2, y - w * 0.375, x + w / 2, y + w * 0.375)
    if ext is not None:
        mf.camera.setExtent(ext)
    lay.exportToPNG(sys.argv[3], resolution=150)
    print("rendered", sys.argv[3])

sys.exit(1 if problems else 0)
