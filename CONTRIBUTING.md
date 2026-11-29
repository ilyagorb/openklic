# Contributing to OpenKLIC

For people and coding agents alike: how the repository is laid out, the rules it keeps, how to
build and test it, and how a release is made. [docs/design.md](docs/design.md) explains why it is
built the way it is; [ROADMAP.md](ROADMAP.md) lists work worth picking up.

## Layout

```
crates/imkl/      openklic-imkl: a levering in, IMKL records out
crates/layers/    openklic-layers: the records joined into what a map draws
crates/export/    openklic-export: GeoPackage, QGIS project, ArcGIS layer file, shapefiles, DXF,
                  GeoJSON, documents
crates/python/    the Python package `openklic` (PyO3, maturin)
crates/wasm/      the engine for the web page (wasm-bindgen)
web/              the page: plain ES modules, no build step besides the engine
tools/            build, browser checks and benchmarks (tools/README.md)
tools/verify/     the checks against independent witnesses (tools/verify/README.md)
docs/             formats, design and verification
```

## Rules

These hold for every change.

- **The levering never leaves the user's machine.** No upload, no server-side processing, no
  analytics, no cookies, and no fonts or scripts from a CDN. Every dependency is bundled. The
  welcome page makes no outside request. Once a levering is open, PDOK's tiles are the only
  requests that leave the site. `tools/web-check.mjs` fails on anything else.
- **Basemaps need no key and no account.** A basemap that fails to load is a note on the map,
  never a broken page.
- **RD is the truth.** Everything exported, measured or compared is RD New (EPSG:28992). Nothing
  is reprojected ([docs/coordinates.md](docs/coordinates.md)).
- **Honest data.** Nothing the levering says is dropped silently. What the engine does not
  understand is kept as written or counted in the report. Unknown depth is empty, never zero.
  Codelists are bundled (`tools/codelists.mjs` makes `web/js/codelists.js`); an unknown code
  shows as itself.
- **No real KLIC leveringen in this repository.** A levering carries names and contact details and
  is licensed to whoever requested it. Test data is synthetic or published by Kadaster as an
  example; real leveringen stay on disk and are reached by path (`OPENKLIC_CORPUS`).
- **Never read or ship Kadaster's `.kkv_` files.** They are helpers for Kadaster's own viewer.
- **Everything may be distributed under MIT.** Nothing is copied, ported or translated from
  code under the GPL or another licence that does not allow it; reading such code to learn how
  something behaves is fine. Every dependency's licence must allow MIT too: `cargo deny check`
  enforces the allowlist in `deny.toml`.
- **Built to be left alone.** No runtime dependency that needs a key, an account or a renewal; no
  secret in the release pipeline that expires.

## Conventions

- The interface is Dutch, the language of the sector. Code, comments, commits and docs are
  English. Every word the page shows is in `web/js/strings.js`.
- Domain terms stay Dutch where the sector uses them (levering, netbeheerder, graafpolygoon,
  thema).
- Other programs' tools and menus are named in English, as the sector runs QGIS and ArcGIS Pro
  (Identify Features, View Feature Form, Explore, Related Data, layer file), also in Dutch text
  such as a `LEESMIJ.txt`. Never translate them.
- Comments say why, especially where the obvious approach was tried and failed. They describe the
  code as it is, not how it got there; history belongs in commit messages.
- Environment variables are prefixed `OPENKLIC_`.
- A change is finished when its checks pass and the docs say what it changed.

## Building

| what | how |
|---|---|
| the Rust workspace | `cargo test --workspace --exclude openklic-python` |
| the page | `bash tools/build-web.sh`, then serve `dist/site` |
| the Python package | `maturin build --release` in `crates/python` |

The page needs the `wasm32-unknown-unknown` target, the `wasm-bindgen` CLI at the version
`crates/wasm/Cargo.toml` pins, and clang (SQLite is compiled to WebAssembly).

## Checks

CI (`.github/workflows/ci.yml`) runs on every push and pull request: formatting, clippy with
warnings as errors, the tests, `cargo deny`, the Python package on Linux, Windows and macOS with
the oldest and newest supported Python, and the page in headless Chromium with the synthetic
example levering.

Locally, with real leveringen:

- `OPENKLIC_CORPUS=<folder> pytest crates/python/tests`: the Python tests over a corpus as well;
- `node tools/web-check.mjs <zips or folders>`: the page, worked as a user works it;
- `node tools/web-validate.mjs <zips>`: the page's map against the engine's records;
- `tools/verify/`: the checks against GDAL, a raw count and Kadaster's PDF.

The browser tools find Playwright through `OPENKLIC_PLAYWRIGHT` (a `node_modules` folder that has
it) and write screenshots to `OPENKLIC_WEB_OUT`, outside the repository.

**Performance is measured, not assumed.** Measure a change to loading or drawing before and after
on real leveringen (`tools/web-check.mjs` prints the time to open, the longest main-thread task
and the engine's memory; `tools/web-perf.mjs` times frames while the map moves), and put both
numbers in the commit message. In the browser the limits that matter are peak memory (an 8 GB
laptop must cope) and long tasks on the main thread.

## Releasing

**The page** is deployed by CI: a push to `main` whose tests, licence check and page checks pass
puts that same page on GitHub Pages, with the workflow's own token. In the repository's
settings, Pages' source is "GitHub Actions" (once).

**The Python package** is released from a published GitHub release, which runs
`.github/workflows/release.yml`. It builds the wheels (Linux x86_64 and aarch64, Windows x64,
macOS universal2) and the sdist, attaches them and the built page as
`openklic-page-<tag>.zip` to the release, and publishes to PyPI.

1. Raise the version in `crates/python/pyproject.toml` and the crates' `Cargo.toml`.
2. Tag `v<version>` and publish a GitHub release from the tag.

PyPI trusts the workflow through OpenID Connect (a "trusted publisher" for this repository,
workflow `release.yml`, environment `pypi`), so no token is stored anywhere. Every release carries
its built page as a zip, so that version of the page can be redeployed anywhere without
building.

## Once a year

Nothing here needs regular attention, except a look at:

- Kadaster's IMKL versions: a new one announced, an old one retired;
- PDOK's basemap addresses (PDOK has moved services before);
- the page in current Chrome, Edge, Firefox and Safari;
- the GitHub Actions the workflows use, and whether the pinned `wasm-bindgen` still builds with
  current Rust;
- the exports in current QGIS, ArcGIS Pro and AutoCAD (`tools/verify/open_in_qgis.py`,
  `open_qgis_project.py`, `open_in_arcgis.py`, `autocad_audit.ps1`).
