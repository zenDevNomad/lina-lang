---
title: WebAssembly
description: Run Lina in browsers and in Node.js without native code, with the WebAssembly engine and its small JavaScript loader.
sidebar:
  order: 10
---

`crates/lina-wasm` compiles the engine to WebAssembly for `wasm32-unknown-unknown`. The module imports nothing: no files, no network, no clock. The [playground](/lina/playground/) runs on it, and so can your own pages, browser extensions and Node.js programs.

## Building

```sh
rustup target add wasm32-unknown-unknown    # once
cargo run -p xtask -- playground            # writes playground/lina.wasm
```

Copy `playground/lina.wasm` and the loader `playground/lina.js` to your project. Browsers load WebAssembly only over HTTP, not from `file://` URLs.

## The JavaScript API

`lina.js` exports one function, `load`, which takes the module's bytes or a URL and returns an engine with a `run` method. It works in browsers and in Node.js 18 or newer.

```js
import { load } from "./lina.js";

const lina = await load(new URL("./lina.wasm", import.meta.url));
const result = lina.run(
  "output application/json indent=false\n---\n{ total: sum(payload.items map (item) -> item.price) }",
  [{ name: "payload", text: '{"items": [{"price": 1}, {"price": 2.5}]}', mime: "application/json" }],
);
// { ok: true, output: '{"total":3.5}', mime: "application/json", warnings: [], logs: [] }
```

In Node.js, pass the bytes instead of a URL:

```js
import { readFile } from "node:fs/promises";
import { load } from "./lina.js";

const lina = await load(await readFile("lina.wasm"));
```

`run(script, inputs, options)`:

- `script` is the source text.
- `inputs` is an array of `{ name, mime, text }` or `{ name, mime, base64 }`; without a `mime`, the script's `input` directive gives the media type.
- `options` takes `now` (milliseconds since the epoch, the value of `now()`; default `Date.now()`), `seed` (for `random` and `uuid`), `maxSteps` (default 50 million) and the other limits: `maxCallDepth` (default 500), `maxStringBytes`, `maxCollectionLen`, `maxOutputBytes`, `maxJsonDepth` and `maxMemoryBytes`. The JavaScript wrapper supplies the step limit. Direct WebAssembly requests have no step limit by default. The module has no clock or timeout.

The result is `{ ok, output, mime, warnings, logs }` on success. For output that is invalid UTF-8, decode `outputBase64` to recover the exact bytes. On failure `ok` is `false` and `error` holds `code`, `message`, `line`, `column` and `rendered`, the diagnostic with a source excerpt:

```js
lina.run("output application/json\n---\n{ a: }", []).error.code;
// "LP001"
```

Use `options.files` to supply modules, schemas and data for one run. Give each entry a relative `name` and either `text` or `base64`. Later runs cannot see these files.

```js
const result = lina.run(
  'import * from "./lib/Tax.lina"\noutput application/json\n---\nprice(40)',
  [],
  { files: [{ name: "lib/Tax.lina", text: "export var price = (n) -> n + 2" }] },
);
// result.output === "42"
```

## Limits

- Scripts see the bundled modules and the files you pass in. They can read those files with `classpath:` URLs. They cannot open local files or use the network.
- `now()` returns the time from `options.now`. The engine has no clock, so `lina::util::Timer` and `Runtime::wait` fail with `LR009`. Set a `boundary` when writing multipart output or the writer returns `LR007`.
- The default call depth is 500 (`LR010`) because browser stacks are small.

## The ABI

Other WebAssembly hosts can call the module directly. It exports `memory`, `lina_alloc(len)`, `lina_free(ptr, len)`, `lina_run(ptr, len)` and `lina_result_len()`. Write a UTF-8 JSON request (`{ "script", "inputs", "files", "now", "seed", "maxSteps", … }`, with the limits above) into a buffer from `lina_alloc`, call `lina_run`, and read `lina_result_len()` bytes of JSON response at the returned pointer. The response stays valid until the next call. `lina.js` is a 70-line example of exactly this.

For the JVM, `lina-java-wasm` runs a WebAssembly build of the engine as plain bytecode; see [Java](/lina/embedding/java/#the-webassembly-backend).

## Next steps

- [Playground](/lina/tools/playground/): the page built on this engine.
- [Node.js](/lina/embedding/nodejs/): the faster native addon, when native code is fine.
