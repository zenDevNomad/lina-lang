# Changelog

See the [stability policy](docs/stability.md) for how Lina versions work.

## 0.2.1 (2026-12-27)

Patch release adding a media-type alias for the literal format and updating the website and Spring Boot documentation. Existing scripts keep the same results and language level. Leave `%lina 0.1` in your scripts and upgrade `lina` and `lina-lsp` together.

### Formats

- The literal format (`application/lina`) now accepts its short two-letter media-type alias in `output` directives, `read`, `write` and `Runtime.dataFormatsDescriptor()`.

### Website and documentation

- Added the Spring Boot 4 starter guide and updated the homepage runtime cards and format showcase.

## 0.2.0 (2026-12-26)

Repeated filters can now look up matching records by key. Existing scripts keep the same results and language level. Leave `%lina 0.1` in your scripts and upgrade `lina` and `lina-lsp` together.

### Faster joins and field access

- A filter such as `products filter $.ownerId == user.id` inside a loop over users can build one index for the products. Filter selectors, `firstWith`, `some`, `indexWhere`, `countBy` and `splitWhere` share this optimization. Conditions joined by `&&` can narrow the matches further.
- Reading a field such as `item.meta.score` from a local variable or parameter avoids copying the intermediate records.
- A single `lina run` invocation can let the operating system reclaim values at exit. Watch mode and long-running hosts continue to free values between runs.

### Rust embedding

- `Inputs::leak` opts into retaining values until process exit. Use it only for a process that ends after one run.

## 0.1.0 (2026-12-22)

Lina 0.1.0 is the first regular release. [Try a CSV to JSON mapping](https://lina.ralsr.de/playground/#example=parcel) or [download the CLI and language server](https://lina.ralsr.de/download/).

### Using Lina

- Run a mapping from a file, pipe records through the CLI or embed the engine in an application.
- Check a script before running it. The editor and playground highlight the expression that needs a change.
- The [benchmark reports](https://lina.ralsr.de/benchmarks/) separate command-line timings, which include startup, from requests in a running application.

### Upgrading from RC4

Replace `lina` and `lina-lsp` together. Scripts still use `%lina 0.1` and `lina serve` still uses protocol 2. The mapping language and output are unchanged.

The Python package now installs `tzdata` so named time zones such as `Europe/Berlin` work on Windows.

### Versioning

Version 0.1.0 starts the 0.x series. Patch releases such as 0.1.1 are for compatible fixes. A minor release such as 0.2.0 can introduce breaking changes, which will be listed here.

## 0.1.0-rc4 (2026-12-22)

Lina now points to the field or expression that needs a change. For example, a weight of `750g` in a numeric CSV column produces an error at `payload[0].grams`. Dividing a parcel ID by 1,000 tells you which side of the division needs a number.

### Diagnostics

- Arithmetic errors no longer repeat the same pair of types. For a union, Lina still names the specific pair that failed.
- Input errors include the input name and the full path in one place. The error codes and the structured `data_path` field are unchanged.
- The WebAssembly response includes the end of the source range so editors can mark the complete expression, including text after non-ASCII characters.

### Website and playground

- Try a mapping on the homepage and open the same inputs and script in the playground. Both views show the engine’s own diagnostics.
- The playground keeps a draft in the current tab so you can reload while editing. Error links open the corresponding entry in the reference.
- The [benchmarks](https://lina.ralsr.de/benchmarks/) show command-line runs and warm flows separately. The revised sorting comparison selects just the three output fields before sorting. Earlier results stay in the archive.

### Upgrading

Replace `lina` and `lina-lsp` together. RC4 uses the same `lina serve` protocol as RC3.

## 0.1.0-rc3 (2026-12-21)

Existing JSON mappings can use the faster streaming reader without changes to the script. Run `lina stream-plan mapping.lina` to see whether Lina can process the input one record at a time. The type checker also points more precisely to errors inside strings.

### Upgrading

Replace `lina` and `lina-lsp` together. The downloads include `parcel.lina` and `parcels.csv` so you can run the same example as the browser playground.

**Java applications using `lina serve` must upgrade the client and worker together.** Both now use protocol 2. Clients from the previous release cannot talk to the new worker. The new `run_stream` operation reads and writes chunks and reports whether the worker used a streaming plan.

### Performance & streaming

- Streaming JSON filters and maps select fields and count array elements directly in the input buffer. The reader still validates skipped input and counts enclosing arrays and objects toward the JSON depth limit.
- JSON, NDJSON, XML and CSV transformations allocate fewer temporary values. Streamed reductions reuse accumulators and preserve item metadata.
- Large type unions, local function groups and chains of type aliases compile faster.
- Arithmetic, date and number formatting, schema validation and editor requests do less repeated work.

### Java embedding & serve protocol

- The `compile` and `load` responses can include a versioned projection plan for eligible scalar filters, projections and flat-object pipelines. The worker omits the plan if including it would exceed `--max-message-bytes`.
- Java hosts can pass an immutable `ProjectionPlan` to `JsonProjectionExecutor`. This iterative Java 17 executor validates JSON against RFC 8259 and checks execution budgets. If it cannot guarantee equivalent output within the limits, it returns `null` before emitting any bytes so the host can send the original request to the isolated Rust worker.
- `LinaServeClient` reads response frames incrementally and caps each response at 256 MiB by default.

### Type checker & correctness

- The checker handles recursive arrays, distinguishes quoted keys from nested paths and pinpoints errors inside strings more precisely.
- Dotted paths preserve numeric-looking object keys. Business-day helpers handle negative spans and reject out-of-range dates.
- Array, object, masking and query helpers enforce runtime limits as they build results.

### Playground & benchmarks

- The single-file offline playground runs scripts in a Web Worker. You can stop a run, reset the worker and keep editing offline.
- The benchmarks add warm flows, concurrent load and small requests alongside CLI comparisons. Versioned snapshots preserve earlier measurements.

## 0.1.0-rc2 (2026-12-17)

The second release candidate of 0.1.0, expanding the standard library with 52 new transformation, date, masking, URL, and validation helpers.

### Standard library

- **Object & deep transform utilities (`lina::Prelude`)**: added `renameKeys`, `mapKeysDeep`, `removeNulls`, `removeEmpty`, `flattenObject`, `getPath`, `hasPath`, and `invert`.
- **Array & set utilities (`lina::Prelude`)**: added `ensureArray`, `compact`, `flattenDeep`, `frequencies`, `difference`, `intersection`, `union`, `zipToObject`, and `avgBy`.
- **String utilities (`lina::core::Strings`)**: added `defaultIfBlank`, `normalizeWhitespace`, `slugify`, `truncate`, `equalsIgnoreCase`, `containsIgnoreCase`, `toPascalCase`, `toConstantCase`, and `toTitleCase`.
- **Number utilities (`lina::core::Numbers`)**: added `clamp`, `roundTo`, `safeDivide`, and `median`.
- **Epoch, time zone & business-day utilities (`lina::Prelude`)**: added `toEpochMillis`, `fromEpochMillis`, `toUtc`, `inTimeZone`, `isWeekend`, `isBusinessDay`, `addBusinessDays`, and `businessDaysBetween`.
- **URL query-string utilities (`lina::core::URL`)**: added `toQueryString` and `parseQueryString`.
- **String & multi-field masking (`lina::util::Values`)**: added `maskFirst`, `maskLast`, `maskMiddle`, and `maskFields`.
- **Validation module (`lina::util::Validate`)**: new opt-in module providing `isEmail`, `isUuid`, `isUrl`, `isIpv4`, `isPhoneE164`, `isLuhn`, `isJson`, and `missingFields`.

### Website & playground

- **1-to-1 Benchmarks page**: added verified wall-time, peak-memory, and scaling comparisons across 10 transformation engines with side-by-side scripts.
- **Single-file offline playground**: the browser WebAssembly playground can now be downloaded as a self-contained single HTML file (`lina-playground.html`) that runs offline directly via `file://`.
- **Reference & overview**: updated the reference catalog, Why Lina overview, and embedding documentation for 0.1.0-rc2.

## 0.1.0-rc1 (2026-12-13)

The first release candidate of 0.1.0, the first public release.

### Language

- Scripts are `.lina` files: an optional header (`%lina 0.1`, `input`, `output`, `type`, `schema`, `import`, `ns` and `var` declarations), `---`, and the body expression. A module without a body is a library.
- Exact decimal numbers, strings with interpolation (`"$(expr)"`, `` `${expr}` ``), temporal literals between bars (`|2024-01-15|`, `|10:30:00Z|`, `|P1D|`), regex literals, ranges, binaries, and objects that keep their key order and may repeat keys.
- Selectors for every shape of data: members, multi-value, descendants, attributes, namespaces, metadata, key-value pairs, indexes, ranges, filters and dynamic names, null-safe throughout, with `!` to require a value.
- Transform operators (`map`, `filter`, `flatMap`, `groupBy`, `orderBy`, `reduce`, …), implicit lambdas with `$`, `$$` and `$$$`, and infix calls of any two-argument function.
- `match` with literal, type, array, object, head-tail and regex patterns and guards; `update { … }` with path cases; `x with { … }`; `do { … }` blocks with local declarations.
- Explicit conversions: operators, comparisons, conditions and typed parameters take values of their own type, only a String (or a Key, standing for its name) counts as text, and `as`, `toString` and interpolation convert.
- A type system with unions, intersections, literal types, closed and ordered object types, function types and generics with bounds; `is` tests; a static checker with errors in typed code, warnings elsewhere and a strict mode; language levels and deprecation warnings.
- Typed inputs: text formats such as CSV and XML are converted to the declared types when they are read, and typed formats such as JSON must match them (`LI006`).
- Overloaded functions, parameter defaults, annotations (`@TailRec`, `@Deprecated`, `@Since`, `@Experimental` and declared ones) and tail calls in constant stack depth.
- Errors with stable codes ([docs/error-codes.md](docs/error-codes.md)), `try`/`orElse`, `fail` and `default`, and limits on depth, steps, sizes, output, memory, time and cancellation.

### Standard library

- `lina::Core`, and the prelude `lina::Prelude`, available without an import.
- `lina::core::Arrays`, `lina::core::Binaries`, `lina::core::Dates`, `lina::core::Numbers`, `lina::core::Objects`, `lina::core::Periods`, `lina::core::Strings`, `lina::core::Types` and `lina::core::URL`.
- `lina::util::Coercions`, `lina::util::Diff`, `lina::util::Math`, `lina::util::Timer`, `lina::util::Tree` and `lina::util::Values`.
- `lina::module::Mime` and `lina::module::Multipart`.
- `lina::Crypto`, `lina::Runtime`, `lina::System` and `lina::Test`.
- Every builtin has a signature, documentation and a tested example.

### Formats

- Readers and writers for JSON, NDJSON, XML, CSV, YAML, plain text, binary, URL-encoded forms, multipart, Java properties, Lina literals (`application/lina`), fixed-width and COBOL copybook flat files, Excel, Avro and Protobuf, each with its reader and writer properties.
- Strict reading and writing: malformed input, characters an encoding cannot represent and values a format cannot hold are errors, not silent replacements.
- Record streaming in constant memory for JSON, NDJSON, CSV, XML, flat files and Avro.
- JSON Schema, OpenAPI and XSD documents as Lina types and input contracts.

### Tools

- The `lina` command: `run` (with `--watch`, `--trace`, `--stream` and limits), `check`, `analyze`, `fmt`, `eval`, `stream-plan`, `repl`, `unit` (tests written with `lina::Test`, with coverage, LCOV and JUnit output), `test`, `serve` (a JSON-RPC worker), `dap` (a debug adapter) and `fetch` (packages from paths, git and Maven, with `lina.toml` and `lina.lock`).
- A formatter that keeps every comment.
- A language server (`lina-lsp`) with diagnostics, formatting, hover, completion, signature help, go to definition, references, rename, quick fixes and inlay hints.
- A VS Code extension, a tree-sitter grammar with highlight, locals and fold queries, and configurations for Neovim, Helix and Zed.
- A browser playground (with a single-file offline HTML export), interactive tutorial, 10-engine benchmarks and documentation website.

### Embedding

- The `lina` Rust crate (package `ralsr-lina`, MSRV 1.95): compile once, run many times from any thread, streaming, serializable programs, and a sandbox: every file a script reads (modules, schemas, `readUrl`) is read inside the directories the host grants, following only relative links that stay inside them.
- Limits for every run, set by the host: steps, depth, string and collection sizes, output, time, cancellation and heap memory (`--max-memory`, `max_memory_bytes`; `lina::CountingAllocator` counts the memory of a Rust host). Steps, output, time and memory are unlimited by default; depth, string size, collection size and JSON nesting have defaults (see `lina::Limits`).
- A C API (`lina-capi`) with native values, read callbacks and module resolvers.
- Bindings for Python (`ralsr-lina`), Node (`@ralsr/lina`) and Java (`de.ralsr.lina`, through the Foreign Function and Memory API or WebAssembly), with Apache Camel, Camel Quarkus, Quarkus and Spring Boot integrations.
- A WebAssembly build (`lina-wasm`) for JavaScript hosts, including Excel, Avro and Protobuf support.
