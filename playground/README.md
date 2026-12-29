# Nereus WASI playground

This browser exercise asks learners to predict the result of Rust's `u8::checked_add` for three preset operand pairs. A repository-owned Rust guest evaluates each pair and writes its result through WASI Preview 1 `fd_write`. The browser compares that output with the prediction and offers a question about the case just run.

Each case counts toward progress the first time its guest run succeeds, even if the prediction differs. Learners can pick any case, follow the next untried case, and revisit cases after completing all three. A final question asks them to compare the results. Progress lasts until the page is reloaded.

## Build and run locally

Use Rust with `rustup` and Python 3. Build from the repository root:

```sh
rustup target add wasm32-wasip1
sh playground/build.sh
python3 -m http.server --bind 127.0.0.1 --directory playground 8765
```

Open `http://127.0.0.1:8765/` in a WebAssembly-capable browser. The build creates `playground/checked-add.wasm` and copies the shared beacon to `playground/lighthouse.svg`. Git ignores both outputs. Serve the page, scripts, stylesheet, beacon, and guest from the same origin.

## Test

Node.js 22 or newer runs the same runner against the built module:

```sh
sh playground/build.sh
node --test playground/runner.test.mjs
```

The pull request workflow also runs the complete exercise in headless Chromium. To run the same checks locally, build the guest and install the locked test dependencies:

```sh
sh playground/build.sh
cd playground
npm ci --ignore-scripts
./node_modules/.bin/playwright install --with-deps --only-shell chromium
npm run test:browser
```

The tests start their own loopback server and close it after the desktop keyboard and emulated mobile touch flows finish. Set `PLAYWRIGHT_CHROMIUM_EXECUTABLE` to an installed Chromium binary if browser downloads are unavailable. Set `NEREUS_WASI_SCREENSHOT_DIR` to save screenshots of both completed flows.

The runner is dedicated to this exercise. It fetches a fixed asset without credentials or redirects, accepts the fixture's exact import and export names and kinds, and instantiates the guest with one page of memory for each run. The host provides only bounded stdout with no file, network, clock or persistence API. The playground is designed for its bundled guest and preset cases. It provides no editor, guest uploads, or general-purpose sandbox for arbitrary modules.

## Browser lesson design

The exercise opens directly on a single responsive Rust lesson. Learners select a preset
case, read the expression, predict the result, and run it. The result appears below the
form with the guest output, prediction feedback, and a short reflection. Learners can
move to the next untried case or use the operands menu to revisit one. After the third
successful run, a comparison question ties the cases together.

The exercise keeps native select and radio controls, visible keyboard focus, touch-sized
targets, and a live result region. The next-case action focuses the operands menu. Failed
runs can be retried, changing inputs cancels the pending run, and neither grants progress.
A completed case counts once per page load.

The browser controls case selection, prediction, feedback, and progress. The trusted
Rust guest evaluates the preset operands and returns output via the bounded WASI host.
The browser exercise does not load the native CLI, learning engine, storage, or LLM
providers. The runner executes the bundled guest on the main thread and has no CPU
time limit. It is not a general-purpose sandbox.

Keep the exercise build in this repository so the page, host, guest, and browser tests
share one revision. A future release could publish the built static files under a dedicated
path on the official site or on a separate static origin. Either option requires WebAssembly
MIME coverage, a release policy for the built files, and owner approval. An expanded
browser curriculum or integration with native learning sessions would need a separate
design for data and execution boundaries.
