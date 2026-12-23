---
title: Node.js
description: Compile and run Lina scripts from Node.js with the @ralsr/lina native addon.
sidebar:
  order: 7
---

Use Node.js 18 or newer. From the [0.1.0 release](https://github.com/zenDevNomad/lina-lang/releases/tag/v0.1.0), download `ralsr-lina-0.1.0.tgz` and the native package for your operating system and processor.

Run `node -p "process.platform + '-' + process.arch"` to find your platform. On Linux with glibc, add `-gnu` to that name. On a Mac with Apple silicon, install both files in your application directory like this.

```sh
npm install ./ralsr-lina-0.1.0.tgz ./ralsr-lina-darwin-arm64-0.1.0.tgz
```

## Build from source

For other platforms, or to make a single package for your machine, install Git and Rust 1.95 or newer.

```sh
git clone --branch v0.1.0 --depth 1 https://github.com/zenDevNomad/lina-lang.git
cd lina-lang/bindings/node
npm run build
npm test
npm pack
```

In your application directory, install the local file. Replace the path with the location of the archive you just built.

```sh
npm install /path/to/ralsr-lina-0.1.0.tgz
```

## A first run

```js
const lina = require('@ralsr/lina');

const script = lina.compile(
  'output application/json indent=false\n---\n{ total: sum(payload.items map (item) -> item.price) }',
);
const result = script.run({
  payload: lina.input('{"items": [{"price": 1}, {"price": 2.5}]}', 'application/json'),
});
result.text; // '{"total":3.5}'
```

## Compiling

- `lina.compile(source, options)` compiles with an engine of its own. Options: `name` (shown in errors), `moduleRoots` (directories imports may read), `strictTypes` (type errors in untyped code become errors), and `timeoutMs` and `maxMemoryBytes`, which limit the compilation only.
- `new lina.Engine({ moduleRoots, strictTypes })` compiles many scripts with the same settings: `engine.compile(source, { name })`. It takes the same two limits.
- `script.toBytes()` returns the compiled script; `lina.load(bytes)` loads it again without compiling.
- `script.outputMediaType`, `script.inputs` and `script.source` describe the script.

## Running

`script.run(inputs, options)` returns `{ mime, bytes, text }`. `script.evaluate(inputs, options)` returns the result as JavaScript values instead, whatever the script's output format. `runAsync` and `evaluateAsync` do the same on the libuv thread pool and return promises.

Inputs are an object (or `Map`) from input name to input:

- `lina.input(data, mime)` is data in a format: a string, `Buffer` or `Uint8Array`.
- Any other value is passed as a value: objects, arrays, numbers, strings, booleans, `null`, `bigint`, `Buffer` (Binary) and `Date` (a DateTime in UTC).

```js
const out = await script.evaluateAsync({ payload: { items: [{ price: 2 }, { price: 0.5 }] } });
// { total: 2.5 }
```

Numbers that a JavaScript `number` cannot hold exactly come back as `lina.Decimal`, and dates, times and periods as small immutable classes (`lina.LocalDate`, `lina.Period`, …) that print as ISO 8601.

## Errors

Errors are `lina.LinaError`, a subclass of `Error`, with `code`, `kind`, `line`, `column`, `module`, `help`, `dataPath` and `rendered` (the diagnostic with a source excerpt):

```js
try {
  lina.compile('output application/json\n---\n{ a: }');
} catch (error) {
  if (error instanceof lina.LinaError) console.error(error.code, error.rendered);
}
```

## Options

`run`, `evaluate` and their async forms take these options:

| Option | Meaning | Default |
| --- | --- | --- |
| `timeoutMs` | Wall-clock limit | none |
| `maxCallDepth`, `maxSteps`, `maxStringBytes`, `maxCollectionLen`, `maxOutputBytes`, `maxJsonDepth`, `maxMemoryBytes` | The other limits | see [Limits](/lina/reference/configuration/#limits) |
| `untrusted` | Deny access to resources, nested scripts, properties and the environment | `false` |
| `properties` | An object or `Map` with the values that `prop(name)` returns | none |
| `timeZone` | IANA name, offset, `UTC` or `system` | UTC |
| `now` | `now()` fixed to a `Date` or epoch milliseconds | the system clock |
| `randomSeed` | Seed for `random` and `uuid` | system entropy |
| `log` | `'none'`, `'stderr'`, or a function called with `{ level, prefix, text }` | `'none'` |
| `signal` | An `AbortSignal`; aborting ends the run with `LR011` | none |

## Next steps

- [WebAssembly](/lina/embedding/webassembly/): the engine without a native addon.
- [Configuration](/lina/reference/configuration/): the same options on every host.
