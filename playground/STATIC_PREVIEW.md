# Package a local static preview

Build the fixed Rust WASI lesson and serve its static files under a project
subpath. Run from the repository root using Rust with the `wasm32-wasip1`
target and Python 3.

```sh
site=$(mktemp -d)
mkdir "$site/landing"
sh playground/stage-preview.sh "$site/landing/playground"
python3 -m http.server 8765 --bind 127.0.0.1 --directory "$site"
```

Open `http://127.0.0.1:8765/landing/playground/` with the trailing slash.
Use a new destination inside the staging directory for each build. The
staging command creates the HTML, stylesheet, browser modules, built WASM,
and shared beacon in a six-file directory. The running lesson needs only
those files from the same origin. Serve the staged directory to keep source
files and local configuration outside the preview.

Run the automated smoke from the same shell after stopping the preview server.
It requires Node.js 22 or newer, starts its own loopback server, and uses Chromium.

```sh
npm --prefix playground ci --ignore-scripts
playground/node_modules/.bin/playwright install --only-shell chromium
NEREUS_PREVIEW_ROOT="$site" npm --prefix playground run test:preview
```

Set `PLAYWRIGHT_CHROMIUM_EXECUTABLE` to use an installed Chromium binary.
The smoke checks the staged file allowlist, MIME types, and all three preset
WASI results at the nested URL. The browser runs the bundled guest and keeps
lesson progress in the current page. The proof covers local static serving.
Public hosting needs separate release approval and verification on the chosen
host.
