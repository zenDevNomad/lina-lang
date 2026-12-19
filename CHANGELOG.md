# Changelog

All notable changes are listed here. The format follows [Keep a Changelog](https://keepachangelog.com/en/1.1.0/); versions follow the policy in [docs/stability.md](docs/stability.md).

## Unreleased

- `lina serve` and its Java client use protocol 2. `run_stream` accepts a chunked payload and writes chunked output. The worker reports whether it ran a streaming plan. Upgrade the worker and client together.
- Dotted paths keep numeric-looking object keys intact. Business-day calculations handle negative spans and reject out-of-range dates. Array, object, masking and query helpers enforce run limits as they build results.
- The single-file playground runs scripts in a worker. You can stop a run and keep editing offline. The benchmarks now show warm connector flows alongside the CLI results, with separate baselines.

## 0.1.0-rc2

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

## 0.1.0-rc1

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
