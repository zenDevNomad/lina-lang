# Lina Architecture

This page is a map of the code for contributors: which crate does what, and how a script gets from source text to output. The language itself is defined by the [specification](spec/README.md).

## Pipeline

A script goes through these steps:

1. **Lex and parse.** `lina-lexer` turns source text into tokens (`lina-syntax` holds the token kinds). `lina-parser` is a hand-written recursive-descent parser with error recovery. It produces the AST defined in `lina-ast`, alongside a lossless `rowan` syntax tree.
2. **Lower.** `lina-lower` turns the AST into the `lina-tree` tree the runtime executes. Transform keywords (`map`, `filter`, …) and operators such as `++` and `??` become calls of the standard library functions with the same meaning.
3. **Compile and check.** `lina-runtime` resolves names and imports, runs the static type checker (`lina-runtime/src/check`) and compiles the tree into an immutable `Program`. A `Program` is `Send + Sync`, so it is compiled once and can run many times from any thread.
4. **Read inputs.** `lina-formats` reads each input in its declared format (JSON, XML, CSV, YAML, NDJSON, flat files, Avro, Protobuf, XLSX and more) into `lina-value` values. Typed inputs are converted to, or checked against, their declared types.
5. **Evaluate.** The runtime's tree-walking evaluator runs the program under the run's limits, deadline and cancellation flag. Scripts that the streaming planner recognizes process their input record by record instead of holding it in memory.
6. **Write output.** `lina-formats` writes the result in the declared output format.

The standard library lives in `lina-runtime/src/stdlib`. One builtin registry holds each function's signature, documentation, examples, effects, null handling and streaming behaviour; the compiler, the stream planner, the language server and the generated reference documentation all read it.

## Crates

| Crate | Role |
| --- | --- |
| `lina-diagnostics` | Spans, labels and error reporting |
| `lina-syntax` | Token and syntax kinds, `rowan` integration |
| `lina-lexer` | Tokenization |
| `lina-parser` | Parser with error recovery |
| `lina-ast` | The AST the parser produces |
| `lina-tree` | The tree the runtime executes |
| `lina-lower` | Lowers the AST into `lina-tree` |
| `lina-value` | Runtime values: exact numbers, strings, ordered multi-key objects, temporals, binaries |
| `lina-formats` | Readers and writers for every data format |
| `lina-schema` | JSON Schema, OpenAPI and XSD contracts as Lina types |
| `lina-runtime` | Type checker, compiler, evaluator, stream planner and standard library (including the prelude `lina::Prelude`) |
| `lina` (package `ralsr-lina`, not published) | The embedding API: compile once, run many times, streaming |
| `lina-cli` | The `lina` command: run, eval, test, fmt, check, REPL, debugger and more |
| `lina-formatter` | Source formatter that keeps comments |
| `lina-lsp` | The language server |
| `lina-packages` | The `lina.toml` manifest, the `lina.lock` lockfile and fetching dependencies |
| `lina-capi` | C ABI used by the Java binding |
| `lina-wasm` | WebAssembly build for JavaScript and the playground |
| `xtask` | Repository automation: CI gate, corpus, conformance, releases |

Outside `crates/`:

- `bindings/`: Python (`maturin`), Node (`napi-rs`), Java (through `lina-capi`, or through WebAssembly in `java-wasm`) and the Spring Boot, Quarkus and Camel integrations.
- `editors/`: the VS Code extension and the editor tree-sitter queries.
- `tree-sitter-lina/`: the tree-sitter grammar for editors. It is separate from the compiler's parser; the two share token names and node concepts, not code.
- `website/`: the documentation site and the playground.
- `tests/`: the corpus of script cases, the conformance suite for the specification and the performance gates.

## Embedding

Every host goes through the same engine: the CLI, the language server, the bindings and the WebAssembly build all call `lina-runtime` through the `lina` crate or `lina-capi`. There is one implementation of the language. [hosts.md](hosts.md) describes the embedding API, limits and capabilities.
