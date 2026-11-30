#!/usr/bin/env bash
# Builds the web page into dist/site: the engine as WebAssembly with its JavaScript glue and the
# page's own files. The result is static files with relative paths; any static host serves it
# (GitHub Pages, here). Beside it, dist/example holds the synthetic levering of the reading crate's
# test data as a zip, for tools/web-check.mjs; the page itself offers no example.
#
#   bash tools/build-web.sh            then serve dist/site, e.g. `python -m http.server -d dist/site`
#
# Needs: the wasm32-unknown-unknown target (`rustup target add wasm32-unknown-unknown`), the
# wasm-bindgen CLI at the version crates/wasm pins (`cargo install wasm-bindgen-cli --version …`),
# and Python 3 (for the example zip).
set -euo pipefail
cd "$(dirname "$0")/.."

out=dist/site
pinned=$(sed -n 's/^wasm-bindgen = "=\(.*\)"/\1/p' crates/wasm/Cargo.toml)
have=$(wasm-bindgen --version | awk '{print $2}')
if [ "$pinned" != "$have" ]; then
  echo "wasm-bindgen CLI is $have; crates/wasm pins $pinned (cargo install wasm-bindgen-cli --version $pinned)" >&2
  exit 1
fi

# SQLite (for the GeoPackage download) is C, compiled to WebAssembly by clang: wasi-sdk's on a machine
# that has it in ~/toolchains, else the system's clang.
if [ -z "${CC_wasm32_unknown_unknown:-}" ]; then
  if [ -x "$HOME/toolchains/wasi-sdk/bin/clang.exe" ]; then
    winpath() { if command -v cygpath >/dev/null 2>&1; then cygpath -m "$1"; else printf '%s' "$1"; fi; }
    export CC_wasm32_unknown_unknown=$(winpath "$HOME/toolchains/wasi-sdk/bin/clang.exe")
    export AR_wasm32_unknown_unknown=$(winpath "$HOME/toolchains/wasi-sdk/bin/llvm-ar.exe")
  elif command -v clang >/dev/null 2>&1; then
    export CC_wasm32_unknown_unknown=clang
    export AR_wasm32_unknown_unknown=$(command -v llvm-ar || echo llvm-ar)
  fi
fi
cargo build --release --target wasm32-unknown-unknown -p openklic-wasm
rm -rf "$out"
mkdir -p "$out"
cp -r web/index.html web/style.css web/favicon.svg web/js web/img "$out/"
# Google Search Console's proof that the site is ours; it must be served as is, at the root.
cp web/google*.html "$out/"
# The engine: reading, the map and every download, one module.
wasm-bindgen --target web --no-typescript --out-dir "$out/pkg" \
  target/wasm32-unknown-unknown/release/openklic_wasm.wasm

# The first Python that runs: on Windows `python3` may be the Microsoft Store's stub.
py=""
for p in python3 py python; do
  if "$p" -c "" >/dev/null 2>&1; then py=$p; break; fi
done
[ -n "$py" ] || { echo "no Python 3 found (needed for the example zip)" >&2; exit 1; }
mkdir -p dist/example
"$py" - dist/example/Levering_99S0000001_1.zip crates/imkl/tests/data/99S0000001_1 <<'PY'
import os, sys, zipfile
out, src = sys.argv[1], sys.argv[2]
with zipfile.ZipFile(out, "w", zipfile.ZIP_DEFLATED) as z:
    for name in sorted(os.listdir(src)):
        z.write(os.path.join(src, name), "99S0000001_1/" + name)
PY

echo "built $out: $(du -sh "$out" | cut -f1)"
