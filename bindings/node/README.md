# Lina for Node.js

Compile and run Lina scripts from Node.js. The binding is a native module built with [napi-rs](https://napi.rs) on the `lina` facade crate, with every data format of the command line (including XLSX, Avro and Protobuf).

```js
const lina = require('@ralsr/lina');

const script = lina.compile('%lina 0.1\noutput application/json\n---\n{ total: sum(payload.items.price) }');
const result = script.run({ payload: lina.input('{"items": [{"price": 2}, {"price": 3.5}]}', 'application/json') });
result.text; // '{\n  "total": 5.5\n}'
```

## Install from a checkout

With Node.js 18 or newer and Rust installed, run these commands from the repository root. The resulting npm package contains a native module for the machine that built it.

```sh
cd bindings/node
npm run build
npm test
npm pack
```

In your application directory, run `npm install /path/to/ralsr-lina-0.1.0-rc4.tgz` with the path printed by `npm pack`. Then check that the binding prints `42`.

```sh
node -e "console.log(require('@ralsr/lina').compile('6 * 7').run({}).text)"
```

## Building and testing

You need Rust (the toolchain in `rust-toolchain.toml`) and Node.js 18 or later.

```sh
cd bindings/node
npm run build        # cargo build --release, then copies the library to lina.node
npm run build:debug  # the same with a debug build
npm test             # node --test
```

The crate is not a member of the Lina workspace: it has its own `Cargo.lock` and `target/`. `LINA_NODE_LIBRARY=/path/to/lib.node` makes `index.js` load another build.

## Compiling

`compile` and `engine.compile` accept `timeoutMs` and `maxMemoryBytes` for compilation. Run limits are separate.

- `compile(source, options)` compiles with an engine of its own. Options: `name` (the script's name in errors, such as `orders.lina`), `moduleRoots` (directories that `import a::B` reads `a/B.lina` from, and that `readUrl("classpath://data/x.json")` reads `data/x.json` from, as `lina run` reads them from `--path`) and `strictTypes`.
- `new Engine({ moduleRoots, strictTypes })` compiles many scripts with the same settings: `engine.compile(source, { name })`.
- `script.toBytes()` returns the compiled script, imported modules included; `lina.load(bytes)` or `engine.load(bytes)` loads it again without the sources. Bytes load only into the same Lina version (`LI093` otherwise).
- `script.outputMediaType` is the media type the script writes (`application/json` without an `output` directive), `script.inputs` the inputs it declares or uses as `[{ name, mime }]`, and `script.source` its text.

## Running

`script.run(inputs, options)` returns a `Result`:

| Property | Value |
| --- | --- |
| `mime` | The output media type |
| `bytes` | The output as a `Buffer`; `null` when the script writes `application/java` |
| `text` | The bytes as UTF-8 text; `null` for `application/java` |
| `value` | For `application/java`, the result as a JavaScript value; otherwise `undefined` |

`script.evaluate(inputs, options)` returns the result as a JavaScript value whatever the output directive. `runAsync` and `evaluateAsync` do the same on the libuv thread pool and return promises; a compiled script may run on several threads at once.

### Inputs

`inputs` is an object (or `Map`) of input names (`payload`, `vars`, `attributes`, …) to inputs:

- `lina.input(data, mime)`: bytes in a data format. `data` is a string (encoded as UTF-8), `Buffer` or `Uint8Array`. Without `mime` the script's `input` directive must declare one; a declared media type wins over `mime`.
- In `run` only, `{ data, mime }` (an object with no other keys) and `[data, mime]` (a two-element array of data and a string) are shorthands for `input(data, mime)`.
- Any other JavaScript value is a native value, passed without a data format. In `evaluate`, every value except an `input(...)` is native. `lina.value(x)` marks a value as native explicitly, for values that look like the shorthands.
- `input(bytes, lina.VALUE_MEDIA_TYPE)` passes bytes already in Lina's native value encoding (`application/vnd.lina.value`, see [docs/hosts.md](../../docs/hosts.md#native-values)); `lina.encodeValue(x)` and `lina.decodeValue(bytes)` convert.

### Native values

| JavaScript | Lina | Back to JavaScript |
| --- | --- | --- |
| `null`, `undefined` | Null | `null` |
| `boolean` | Boolean | `boolean` |
| `number` (safe integers) | Number (integer) | `number`; integers beyond 2^53 as `bigint` |
| `number` (others) | Number (floating-point); NaN and the infinities become the Strings `NaN`, `Infinity`, `-Infinity` | `number` |
| `bigint` | Number (integer) | `number` when safe, else `bigint` |
| `lina.Decimal` | Number (decimal) | a `number` when the number prints as the same value (`2.5`, `1.50` as `1.5`), a whole number as `number` or `bigint`, else a `Decimal` (`1 / 3`, `12345678901234567890.25`) |
| `string` | String | `string` |
| `Buffer`, `Uint8Array`, `ArrayBuffer` | Binary | `Buffer` |
| arrays, `Set` | Array | array |
| plain objects (own enumerable keys; `undefined` properties are left out), `Map` (keys with `String`) | Object | plain object; of repeated keys the last wins |
| `Date` | DateTime in UTC | `Date` (the instant: the zone and digits beyond milliseconds are dropped) |
| `lina.LocalDate` | Date | `LocalDate` |
| `lina.LocalTime` | LocalTime | `LocalTime` |
| `lina.OffsetTime` | Time | `OffsetTime` |
| `lina.LocalDateTime` | LocalDateTime | `LocalDateTime` |
| `lina.TimeZone` | TimeZone | `TimeZone` |
| `lina.Period` | Period (`P1Y2M3D`) | `Period` |
| `lina.Duration` | Period (`PT1H30M`) | `Duration` |

Ranges become arrays of integers; Uri, Regex, Key and Namespace values become strings; metadata and XML attributes are dropped. A function or type result fails with `LR007`. A value that contains itself, nests deeper than 1,000 levels, or holds a function or symbol is refused with `LI090`. The temporal classes are frozen, validate their fields, and print as ISO 8601 with `toString()` and `toJSON()`. JavaScript orders integer-like object keys first, so an object such as `{ b: 1, "2": 2 }` comes back as `{ "2": 2, b: 1 }`.

### Options

Set `untrusted: true` in the options of `run`, `evaluate` or their async forms to deny access to host resources, nested scripts, properties and the environment.

| Option | Meaning | Default |
| --- | --- | --- |
| `maxCallDepth` | Nested function calls, counting recursion | 10,000 |
| `maxSteps` | Evaluation steps (calls and items processed by builtins) | unlimited |
| `maxStringBytes` | The longest string a builtin may build | 256 MiB |
| `maxCollectionLen` | The most items an array or object may hold | 10^8 |
| `maxOutputBytes` | The most bytes the output may have | unlimited |
| `maxJsonDepth` | The deepest nesting of arrays and objects the JSON reader accepts, for inputs and `read` | 1,000 |
| `maxMemoryBytes` | The most heap memory the run may hold, in bytes: what Lina allocates on the run's thread while it runs. Inputs passed as JavaScript values do not count; inputs passed as bytes count once parsed. | unlimited |
| `timeoutMs` | Wall-clock limit of the run | none |
| `timeZone` | IANA name, offset (`+02:00`), `UTC` or `system` | UTC |
| `now` | `now()` fixed to a `Date` or epoch milliseconds | the system clock, read once per run |
| `randomSeed` | Seed of `random`, `randomInt`, `uuid` (number, bigint or string, modulo 2^64) | system entropy |
| `properties` | Answers of `prop(name)`; values are converted with `String` | none |
| `log` | `'none'`, `'stderr'`, or a function called with `{ level, prefix, text }` for each `log` call once the run ends (also when it fails) | `'none'` |
| `signal` | An `AbortSignal`; aborting ends the run with `LR011` | none |

Limits of `0` keep the default. Exceeding a limit ends the run with `LR010`; the timeout or an abort with `LR011`. Scripts cannot catch either.

## Errors

Every error from Lina is a `LinaError` (a subclass of `Error`):

| Property | Value |
| --- | --- |
| `code` | A stable code: `LP001` syntax, `LC…` compile, `LR001`–`LR009` runtime and data formats, `LR010` limit, `LR011` timeout or cancel, `LR012` regex backtracking limit, `LI…` host errors; see [docs/hosts.md](../../docs/hosts.md#error-codes) |
| `kind` | `syntax`, `compile`, `runtime`, `format`, `io`, `argument` (bad options or inputs, `LI090`/`LI091`) or `internal` (a panic in Lina, `LI099`) |
| `line`, `column` | 1-based location in the script, or `null` when the error is not located in it (for example in an imported module) |
| `module` | The script or module the error is in |
| `help` | A hint, or `null` |
| `dataPath` | Where in the data the error happened, such as `payload.items[2].price`, or `null` |
| `rendered` | The error with a source excerpt, as the `lina` command prints it |

```js
try {
  lina.compile('%lina 0.1\n---\n{ a: }');
} catch (error) {
  if (error instanceof lina.LinaError) console.error(error.rendered);
}
```

## Platforms

The build script copies `liblina_node.dylib` (macOS), `liblina_node.so` (Linux) or `lina_node.dll` (Windows). It is tested on macOS with Node.js 24.

`index.js` loads, in order: `LINA_NODE_LIBRARY`, `lina.node` next to it (a local build), then the prebuilt package `@ralsr/lina-<platform>`, where the platform is `linux-x64-gnu`, `linux-arm64-gnu`, `darwin-x64`, `darwin-arm64`, `win32-x64` or `win32-arm64`. A release publishes `@ralsr/lina` with those packages as optional dependencies, so npm installs only the one for the machine; see [docs/releasing.md](../../docs/releasing.md). There is no prebuilt module for musl (Alpine) yet.
