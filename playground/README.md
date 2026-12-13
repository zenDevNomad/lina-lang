# Lina WebAssembly engine and standalone demo

The [full playground](https://lina-lang.up.railway.app/playground/) lives in [website](../website/README.md) and supports multiple inputs and files. This folder contains the shared engine loader, smoke tests and a standalone one-input demo for embedding. Both use `crates/lina-wasm` compiled to WebAssembly.

## Build and open

```sh
rustup target add wasm32-unknown-unknown    # once
cargo run -p xtask -- playground --smoke    # builds playground/lina.wasm, runs smoke.mjs with Node
python3 -m http.server -d playground 8000   # then open http://localhost:8000
```

When building the documentation site, use `cargo run --locked -p xtask -- playground --engine-only --smoke`. The site has its own editor, so this builds the WebAssembly module and its notices and runs the tests without installing Monaco.

The page must be served over HTTP; browsers do not load WebAssembly from `file://` URLs. To publish it, copy `index.html`, `lina.js`, `highlight.js`, `lina.wasm`, `THIRD-PARTY-LICENSES.html` and `vendor/` to any static host.

The script and input panes are [Monaco](https://microsoft.github.io/monaco-editor/) editors with Lina highlighting. `xtask playground` bundles the pinned Monaco editor, DOMPurify and the editor and JSON workers into `vendor/vs`. The page loads them from the same origin. Without npm, or without `vendor/`, the page falls back to plain text areas.

## Opening a script from a link

The standalone demo accepts the script and a single input in its URL fragment.

```text
index.html#script=<base64url>&input=<base64url>&name=payload&mime=application/json
```

`script` and `input` are UTF-8 text in base64url without padding. All parameters except `script` are optional. The website uses [complete projects](../website/src/content/docs/tools/playground.md) that include all inputs and files.

## Files

| File | What it is |
| --- | --- |
| `index.html` | The page: the script and input editors, the output, warnings and `log` output. Ctrl+Enter runs. |
| `highlight.js` | The Monarch tokenizer for Lina and `registerLanguages(monaco)`; `highlight.test.mjs` checks it in Node. |
| `package.json`, `build-editor.mjs` | Pin the editor dependencies and build the local modules. Keep `vendor/` and `node_modules/` out of Git. |
| `lina.js` | `load(bytesOrUrl)` returns `{ run(script, inputs, options) }`; works in browsers and Node. |
| `smoke.mjs` | Node smoke test of the built module. |
| `lina.wasm` | The engine, built by `xtask playground` (not committed). |

## The JavaScript API

```js
import { load } from "./lina.js";
const lina = await load(new URL("./lina.wasm", import.meta.url));
const result = lina.run("%lina 0.1\noutput application/json\n---\npayload.a + 1", [
  { name: "payload", text: '{"a": 1}', mime: "application/json" },
]);
// { ok: true, output: "2", mime: "application/json", warnings: [], logs: [] }
// on failure: { ok: false, error: { code: "LR003", message, line, column, rendered }, ... }
```

An input has a `name`, a `mime` (without one, the script's `input` directive gives the media type) and either `text` or `base64` bytes. `options` takes `now` (milliseconds since the epoch, default `Date.now()`), `seed` (for `random` and `uuid`) and `maxSteps` (default 50 million).

Use `options.files` to supply modules, schemas and data for one run. Give each entry a relative `name` and either `text` or `base64`. Later runs cannot see these files.

```js
const result = lina.run(
  'import * from "./lib/Tax.lina"\noutput application/json\n---\nprice(40)',
  [],
  { files: [{ name: "lib/Tax.lina", text: "export var price = (n) -> n + 2" }] },
);
// result.output === "42"
```

## The WebAssembly ABI

The module imports nothing and exports `memory`, `lina_alloc(len)`, `lina_free(ptr, len)`, `lina_run(ptr, len)` and `lina_result_len()`. `lina_run` reads a UTF-8 JSON request from the buffer and returns a pointer to the JSON response, valid until the next call. Other hosts (wasmtime, Chicory) can use the same calls.

## Limits

- The host supplies the time for `now()` and a random seed. The engine has no clock, so `lina::util::Timer` and `Runtime::wait` fail with `LR009`. Set a `boundary` for multipart output to avoid `LR007`.
- The default call depth is 500 (`LR010`) because browser stacks are small.
- The engine has no access to the network or local file system. Scripts can import bundled modules and use the files in `options.files`.
