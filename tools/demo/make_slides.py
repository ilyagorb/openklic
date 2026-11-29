"""Makes the page's slides of a download with the documents: a picture per step, cut to the part
that matters, with a pointer where the user clicks and a ring round what to look at. What each
step says is the page's own text (`docDemo` in web/js/strings.js), not drawn in the picture.

    py tools/demo/make_slides.py qgis <pictures folder> web/img/documenten
    py tools/demo/make_slides.py arcgis <screenshots folder> web/img/documenten

Writes `<kind>-<step>.png` (256 colours, as a screen of a program needs no more), 800 x 560,
into the folder given; the page's DEMOS in web/js/downloads.js names them.

For QGIS, the pictures capture_qgis.py took. For ArcGIS Pro, which no script can drive, two
screenshots of the whole screen (1920 x 1200, ArcGIS Pro maximised, the layer file of the
fabricated levering's ArcGIS download on a map without basemap, at 1:881): `1.png` with Explore
chosen, `2.png` with the pop-up of the laagspanning cable along the Dorpsstraat scrolled to its
documents. Only the parts that show the step are kept: never the title bar or the taskbar.

Needs Pillow.
"""
import json
import os
import sys

from PIL import Image, ImageDraw

WIDTH, HEIGHT = 800, 560
ACCENT = (0, 120, 212)

kind, folder, out = sys.argv[1], sys.argv[2], sys.argv[3]
os.makedirs(out, exist_ok=True)
steps = json.load(open(os.path.join(folder, "steps.json"), encoding="utf-8")) if kind == "qgis" else {}


def px(step, point, origin=(0, 0)):
    """A point in a step's logical pixels, in its picture's pixels, from `origin` (logical)."""
    r = steps[step]["ratio"]
    return ((point[0] - origin[0]) * r, (point[1] - origin[1]) * r)


def cut(picture, box):
    """The part `box` (picture pixels) of a picture, scaled to the slide; and how to map a point."""
    image = picture.crop(box).resize((WIDTH, HEIGHT), Image.LANCZOS)
    scale = WIDTH / (box[2] - box[0])
    return image, lambda p: ((p[0] - box[0]) * scale, (p[1] - box[1]) * scale)


def pointer(image, at, click=False):
    d = ImageDraw.Draw(image)
    x, y = at
    if click:
        for r, w in ((12, 3), (20, 2)):
            d.ellipse([x - r, y - r, x + r, y + r], outline=ACCENT, width=w)
    arrow = [(0, 0), (0, 21), (5, 16), (9, 25), (12, 24), (8, 15), (15, 15)]
    d.polygon([(x + a * 1.1, y + b * 1.1) for a, b in arrow], fill="white", outline="black")


def ring(image, box):
    ImageDraw.Draw(image).rounded_rectangle(box, radius=6, outline=ACCENT, width=3)


def load(name):
    return Image.open(os.path.join(folder, name + ".png")).convert("RGB")


slides = []

if kind == "qgis":
    # 1. Identify Features, a click on the cable.
    image, at = cut(load("1-map"), (370, 0, 1290, 644))
    tool = steps["1-map"]["identify"]
    ring(image, [*at(px("1-map", (tool[0] - 3, tool[1] - 3))),
                 *at(px("1-map", (tool[0] + tool[2] + 3, tool[1] + tool[3] + 3)))])
    pointer(image, at(px("1-map", steps["1-map"]["cursor"])), click=True)
    slides.append(image)

    # 2. Identify Results: a right-click on the object, View Feature Form.
    picture = load("2-results")
    menu = Image.open(os.path.join(folder, "2-menu-on.png")).convert("RGB")
    picture.paste(menu, tuple(round(v) for v in px("2-menu", steps["2-menu"]["at"][:2])))
    image, at = cut(picture, (700, 130, 1600, 760))
    pointer(image, at(px("2-menu", steps["2-menu"]["cursor"])), click=True)
    slides.append(image)

    # 3. The feature form: under its fields, its documents in lists.
    origin = steps["3-form"]["at"][:2]
    top = round((steps["3-form"]["box"][1] - origin[1]) * steps["3-form"]["ratio"]) - 30
    box = (0, top, 950, top + 665)
    image, at = cut(load("3-form"), box)
    lists = steps["3-form"]["box"]
    ring(image, [*at(px("3-form", (lists[0] - 6, lists[1] - 6), origin)),
                 *at(px("3-form", (lists[0] + lists[2] + 6, lists[1] + lists[3] + 36), origin))])
    slides.append(image)

    # 4. A document chosen: its path is a link to the file.
    image, at = cut(load("4-document"), box)
    link = steps["4-document"]["link"]
    ring(image, [*at(px("4-document", (link[0] - 6, link[1] - 4), origin)),
                 *at(px("4-document", (link[0] + link[2] + 6, link[1] + link[3] + 4), origin))])
    pointer(image, at(px("4-document", steps["4-document"]["cursor"], origin)), click=True)
    slides.append(image)

elif kind == "arcgis":
    # 1. Explore, on the Map tab: a click on the cable. The ribbon's left end above the map
    # alone, without the panes beside it.
    screen = load("1")
    ribbon, map_box = (200, 85, 1250, 210), (415, 330, 1398, 0)
    top = round((ribbon[3] - ribbon[1]) * WIDTH / (ribbon[2] - ribbon[0]))
    map_box = (map_box[0], map_box[1], map_box[2],
               map_box[1] + round((HEIGHT - top - 2) * (map_box[2] - map_box[0]) / WIDTH))
    image = Image.new("RGB", (WIDTH, HEIGHT), "white")
    image.paste(screen.crop(ribbon).resize((WIDTH, top), Image.LANCZOS))
    ImageDraw.Draw(image).rectangle([0, top, WIDTH, top + 1], fill=(200, 205, 212))
    image.paste(screen.crop(map_box).resize((WIDTH, HEIGHT - top - 2), Image.LANCZOS), (0, top + 2))
    in_ribbon = lambda p: ((p[0] - ribbon[0]) * WIDTH / (ribbon[2] - ribbon[0]),
                           (p[1] - ribbon[1]) * WIDTH / (ribbon[2] - ribbon[0]))
    in_map = lambda p: ((p[0] - map_box[0]) * WIDTH / (map_box[2] - map_box[0]),
                        top + 2 + (p[1] - map_box[1]) * WIDTH / (map_box[2] - map_box[0]))
    ring(image, [*in_ribbon((203, 88)), *in_ribbon((275, 187))])
    pointer(image, in_map((800, 776)), click=True)
    slides.append(image)

    # 2. The pop-up: under the object's fields, its documents.
    base, at = cut(load("2"), (600, 362, 1568, 1040))
    image = base.copy()
    ring(image, [*at((746, 608)), *at((1540, 918))])
    slides.append(image)

    # 3. With each document, where its file is in the folder documenten.
    image = base.copy()
    ring(image, [*at((790, 715)), *at((1490, 776))])
    slides.append(image)
else:
    sys.exit(f"unknown kind {kind}")

for k, image in enumerate(slides, 1):
    path = os.path.join(out, f"{kind}-{k}.png")
    image.quantize(colors=256, method=Image.MEDIANCUT, dither=Image.NONE).save(path, optimize=True)
    print(f"{path}: {os.path.getsize(path) // 1024} KB")
