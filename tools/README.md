# Tools

Scripts for building, checking and measuring, run from the repository root (Bash on Windows works
too). The browser tools need Playwright: set `OPENKLIC_PLAYWRIGHT` to a `node_modules` folder that
has it. They write screenshots and downloads to `OPENKLIC_WEB_OUT` (by default the system's temp
folder), never into the repository.

| script | what |
|---|---|
| `build-web.sh` | builds the page into `dist/site`: the engine (reading, the map and every download) as one WebAssembly module, and the page; beside it `dist/example`, the synthetic levering as a zip |
| `web-check.mjs` | opens `dist/site` in headless Chromium and works it as a user would, with the synthetic example and any leveringen given (zips or folders of zips): the welcome page, the map (hover, click, box selection, moving), every tab of the side panel, the documents viewer, every download in both looks and with the documents, several leveringen together and apart, the basemaps, a phone's width, closing a levering. Prints the time to open, the longest main-thread task and the engine's memory. Fails on a console error, a wrong download, a page wider than a phone, or a request that leaves the site for anyone but PDOK |
| `web-validate.mjs` | whether the page shows what the leveringen hold: every feature and position on the map against the engine's JSON; then the crafted leveringen of `verify/make_crafted.py` (what the page says about an incomplete levering, missing documents, misplaced positions); then a WebGL context lost on purpose |
| `web-perf.mjs` | the map's frame times while it moves: the leveringen given opened at once, a full frame timed at PMKL levels 12 to 16, and every frame recorded while dragging and zooming (`OPENKLIC_PERF_ALL=1`: every layer on) |
| `web-compare.mjs` | pictures of the map from two builds at the same spots, for checking a change to drawing by eye (`OPENKLIC_COMPARE_KIND` picks the densest spot of a kind, such as `mantelbuis`) |
| `kadaster-bench.mjs` | the README's speed comparison: each levering opened from the same zip in Kadaster's KLIC-viewer (the installed desktop app, driven through Playwright's Electron support) and in OpenKLIC, cold, a few runs each; prints the median time to a drawn map and the requests each made. Nothing of the viewer is copied or kept |
| `codelists.mjs` | writes `web/js/codelists.js`, the Dutch label of every IMKL 2.0 codelist value, from Geonovum's register; run it when IMKL's lists change (it is the one tool that goes online) |
| `zip-read.mjs` | used by the browser tools: the files of a zip, from its central directory |
| `verify/` | the checks against independent witnesses ([README](verify/README.md)) |
| `demo/` | the slides the download menu's info button beside "Met de documenten" shows: `make_levering.py` writes a fabricated levering (Voorbeeldstad, made-up netbeheerders, documents that say they are examples), `capture_qgis.py` works its QGIS download in QGIS desktop and grabs each step, `make_slides.py` makes `web/img/documenten/qgis-<step>.png` from those pictures and `arcgis-<step>.png` from two screenshots of ArcGIS Pro (steps below) |

The Rust examples measure on real leveringen and write outside the repository:
`cargo run --release -p openklic-export --example export -- <out> <zips>` writes every export per
levering and of all together; `--example memory -- <zips>` gives the memory each levering's
records and map take.

To remake the QGIS slides (Windows, QGIS 3.44): write the levering and its downloads with
the documents, and unzip the QGIS one; then let QGIS run the capture with a fresh profile, and
make the slides with QGIS's Python, which has Pillow.

```
py tools/demo/make_levering.py <dir>/in
cargo run --release -p openklic-export --example export -- <dir>/out <dir>/in/Levering_99G0000010_1.zip --documents
(unzip <dir>/out/99G0000010_1_qgis_documenten.zip into <dir>/q)
set DEMO_PROJECT=<dir>\q\99G0000010_1.qgs
set DEMO_OUT=<dir>\frames
"C:\Program Files\QGIS 3.44.10\bin\qgis-ltr.bat" --profiles-path <dir>\profile --lang en_US --nologo --code tools\demo\capture_qgis.py
"C:\Program Files\QGIS 3.44.10\bin\python-qgis-ltr.bat" tools\demo\make_slides.py qgis <dir>\frames web\img\documenten
```

No script drives ArcGIS Pro, so its slides come from two screenshots of the whole screen
(1920 x 1200), taken by hand on the unzipped ArcGIS download of the same levering: the layer
file on a new map without basemap at 1:881, `1.png` with Explore chosen, `2.png` with the pop-up
of the laagspanning cable along the Dorpsstraat scrolled to its documents. `make_slides.py arcgis
<folder of the two> web\img\documenten` keeps only the parts that show each step;
the screenshots themselves stay out of the repository (they show the user's screen).

