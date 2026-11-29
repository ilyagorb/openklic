"""Works the QGIS download of the fabricated levering in QGIS desktop as a user does, and grabs
each step as a picture: the map with Identify Features, Identify Results with its menu, the
feature form with the object's documents, and a document chosen in one of its lists.

Started by QGIS itself (`--code`), on the unzipped QGIS download with the documents:

    set DEMO_PROJECT=<folder>\\99G0000010_1.qgs
    set DEMO_OUT=<folder for the pictures>
    "C:\\Program Files\\QGIS 3.44.10\\bin\\qgis-ltr.bat" --profiles-path <empty folder> --lang en_US
        --nologo --code tools\\demo\\capture_qgis.py

Writes `<step>.png` for each step (the main window; a menu or dialog over it as its own picture)
and `steps.json` with where each sits on the main window, for make_slides.py; then quits QGIS.
"""
import json
import os
import traceback

from qgis.core import QgsFeatureRequest, QgsPointXY, QgsProject
from qgis.PyQt.QtCore import QPoint, Qt, QTimer
from qgis.PyQt.QtGui import QContextMenuEvent
from qgis.PyQt.QtTest import QTest
from qgis.PyQt.QtWidgets import QApplication, QDockWidget, QGroupBox, QLabel, QListView, QScrollArea, QToolButton, QTreeWidget
from qgis.utils import iface

OUT = os.environ["DEMO_OUT"]
PROJECT = os.environ["DEMO_PROJECT"]
# The cable along the Dorpsstraat, and the list of documents shown open in its form.
CABLE = "kabel2"
OPEN = "Geleverd bij dit net"
steps = {}


def log(text):
    with open(os.path.join(OUT, "capture.log"), "a", encoding="utf-8") as f:
        f.write(text + "\n")


def at(widget):
    """Where a widget sits on the main window, in the main window's pixels."""
    p = widget.mapTo(iface.mainWindow(), QPoint(0, 0)) if widget.window() is iface.mainWindow() \
        else widget.mapToGlobal(QPoint(0, 0)) - iface.mainWindow().mapToGlobal(QPoint(0, 0))
    return [p.x(), p.y(), widget.width(), widget.height()]


def grab(name, extra=None):
    w = iface.mainWindow()
    w.grab().save(os.path.join(OUT, name + ".png"))
    steps[name] = {"ratio": w.devicePixelRatioF(), **(extra or {})}
    log("grabbed " + name)


def later(ms, f):
    def run():
        try:
            f()
        except Exception:
            log(traceback.format_exc())
            finish()
    QTimer.singleShot(ms, run)


def cable():
    layer = QgsProject.instance().mapLayersByName("Elektriciteitskabel")[0]
    feature = next(layer.getFeatures(QgsFeatureRequest().setFilterExpression(f"\"gml_id\" = '{CABLE}'")))
    return layer, feature


def open_project():
    iface.addProject(PROJECT)
    w = iface.mainWindow()
    w.showNormal()
    w.resize(1280, 760)
    for dock in w.findChildren(QDockWidget):
        if dock.objectName() not in ("Layers",):
            dock.hide()
    later(2500, frame_map)


def frame_map():
    iface.messageBar().clearWidgets()
    canvas = iface.mapCanvas()
    layer, feature = cable()
    # The streets, with the cable in the middle.
    c = feature.geometry().boundingBox().center()
    canvas.zoomScale(1000)
    # The cable in the upper half, the streets below it.
    canvas.setCenter(QgsPointXY(c.x(), c.y() - canvas.extent().height() * 0.22))
    canvas.refresh()
    # Identify Features works on the current layer, as QGIS starts it.
    iface.setActiveLayer(layer)
    iface.actionIdentify().trigger()
    later(2500, lambda: click_cable(layer, feature))


def click_cable(layer, feature):
    canvas = iface.mapCanvas()
    # A point on the cable, on the screen.
    g = feature.geometry()
    p = g.interpolate(g.length() * 0.62).asPoint()
    screen = canvas.getCoordinateTransform().transform(QgsPointXY(p.x(), p.y()))
    click = QPoint(round(screen.x()), round(screen.y()))
    cursor = at(canvas)[:2]
    grab("1-map", {"cursor": [cursor[0] + click.x(), cursor[1] + click.y()],
                   "identify": at_action(iface.actionIdentify())})
    QTest.mouseClick(canvas.viewport(), Qt.LeftButton, Qt.NoModifier, click)
    later(2000, results)


def at_action(action):
    for b in iface.mainWindow().findChildren(object):
        if hasattr(b, "defaultAction") and callable(b.defaultAction) and b.defaultAction() is action and b.isVisible():
            return at(b)
    return None


def results():
    dock = next(d for d in iface.mainWindow().findChildren(QDockWidget) if d.objectName() == "IdentifyResultsDock")
    tree = dock.findChild(QTreeWidget, "lstResults")
    layer_item = tree.topLevelItem(0)
    layer_item.setExpanded(True)
    item = layer_item.child(0)
    tree.setCurrentItem(item)
    rect = tree.visualItemRect(item)
    point = rect.center()
    point.setX(rect.left() + 40)
    where = at(tree.viewport())
    grab("2-results", {"dock": at(dock), "cursor": [where[0] + point.x(), where[1] + point.y()]})
    event = QContextMenuEvent(QContextMenuEvent.Mouse, point, tree.viewport().mapToGlobal(point))
    QApplication.sendEvent(tree.viewport(), event)
    later(800, lambda: menu(tree, point))


def menu(tree, point):
    popup = QApplication.activePopupWidget()
    log("menu: " + " | ".join(a.text() for a in popup.actions()))
    action = next(a for a in popup.actions() if a.text().replace("&", "").startswith("View Feature Form"))
    popup.grab().save(os.path.join(OUT, "2-menu.png"))
    geometry = popup.actionGeometry(action)
    where = at(popup)
    steps["2-menu"] = {"at": where, "ratio": popup.devicePixelRatioF(),
                       "cursor": [where[0] + geometry.left() + 30, where[1] + geometry.center().y()]}
    popup.setActiveAction(action)
    popup.grab().save(os.path.join(OUT, "2-menu-on.png"))
    later(300, lambda: (popup.close(), action.trigger(), later(2500, form)))


def dialogs():
    return [w for w in QApplication.topLevelWidgets()
            if w.isVisible() and w.metaObject().className() == "QgsAttributeDialog"]


def form():
    d = dialogs()[0]
    d.resize(760, 700)
    d.move(iface.mainWindow().mapToGlobal(QPoint(380, 40)))
    later(1500, lambda: arrange(d))


def box(d, title):
    return next(b for b in d.findChildren(QGroupBox) if b.title() == title)


def arrange(d):
    # The lists of documents in view, the net's open: the form's fields above them.
    titles = [b.title() for b in d.findChildren(QGroupBox) if b.title()]
    log("boxes: " + " | ".join(titles))
    for title in titles:
        if title != OPEN:
            # Python sees a plain QGroupBox: its own button folds it.
            button = next(t for t in box(d, title).findChildren(QToolButton) if t.parent() is box(d, title))
            QTest.mouseClick(button, Qt.LeftButton)
    first = box(d, OPEN)
    area = next(a for a in d.findChildren(QScrollArea) if a.widget() and a.widget().isAncestorOf(first))
    later(500, lambda: scroll(d, area, first))


def scroll(d, area, first):
    area.verticalScrollBar().setValue(first.mapTo(area.widget(), QPoint(0, 0)).y() - 10)
    later(800, lambda: grab_form(d, first))


def grab_form(d, first):
    grab_dialog(d, "3-form")
    # In the open list, its first document.
    view = next(v for v in first.findChildren(QListView) if v.isVisible())
    index = view.model().index(0, 0)
    rect = view.visualRect(index)
    where = at(view)
    steps["3-form"]["cursor"] = [where[0] + rect.left() + 60, where[1] + rect.center().y()]
    steps["3-form"]["box"] = at(first)
    QTest.mouseClick(view.viewport(), Qt.LeftButton, Qt.NoModifier, rect.center())
    later(1200, lambda: show_link(d, first))


def show_link(d, first):
    # The document's form beside the list: scrolled to `pad`, a link to the file.
    links = [label for label in first.findChildren(QLabel) if label.isVisible() and "<a" in label.text()] or             [label for label in first.findChildren(QLabel) if "<a" in label.text()]
    log("links: " + "; ".join(label.text() for label in links))
    link = links[0]
    later(800, lambda: grab_document(d, first, link))


def grab_document(d, first, link):
    grab_dialog(d, "4-document")
    r = at(link)
    steps["4-document"]["link"] = r
    steps["4-document"]["box"] = at(first)
    steps["4-document"]["cursor"] = [r[0] + min(80, r[2] // 2), r[1] + r[3] // 2]
    finish()


def grab_dialog(d, name):
    d.grab().save(os.path.join(OUT, name + ".png"))
    grab(name + "-main")
    steps[name] = {"at": at(d), "ratio": d.devicePixelRatioF()}
    log("grabbed " + name)


def finish():
    with open(os.path.join(OUT, "steps.json"), "w", encoding="utf-8") as f:
        json.dump(steps, f, indent=1)
    log("done")
    QTimer.singleShot(500, lambda: os._exit(0))


log("started")
later(2000, open_project)
