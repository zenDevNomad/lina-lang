# Lina

Lina is an open-source language for transforming data. It reads JSON, XML, CSV, YAML and other formats, reshapes the data with selectors, functions and transform operators such as `map`, `filter` and `groupBy`, and writes the result in any of those formats.

A script is a `.lina` file: a header that declares inputs, output, types and functions, then `---` and the expression that produces the result.

[Try Lina in the playground](https://lina.ralsr.de/playground/) · [Take the interactive tutorial](https://lina.ralsr.de/tutorial/) · [Look up a function](https://lina.ralsr.de/reference/) · [Download the CLI](https://lina.ralsr.de/download/)

[Maximilian Ralser](https://ralser.me/en/#lina) created Lina. The source is available under the [Apache License 2.0](LICENSE).

For local development, start with the [quickstart](website/src/content/docs/getting-started/quickstart.md), the [command line](docs/cli.md) or the [language specification](docs/spec/README.md).

## Highlights

- **Predictable semantics.** Numbers are exact decimals, objects keep their key order, and conversions are explicit: `as Number`, `as String`, `toString` and string interpolation.
- **Types where you want them.** Annotations, unions, literal types and schemas from JSON Schema, OpenAPI and XSD. Typed inputs are checked when they are read: text formats such as CSV and XML are converted to the declared types, and typed formats such as JSON must already match.
- **Many formats.** JSON, NDJSON, XML, CSV, YAML, properties, URL-encoded forms, multipart, plain text and binary, fixed-width and COBOL copybook flat files, Excel, Avro and Protobuf.
- **Streaming.** Scripts that process their input record by record run in constant memory over large JSON, NDJSON, CSV, XML, flat-file and Avro inputs (`lina run --stream`, or `streaming=true` on the `payload` input).
- **Embedding.** Compile a script once and reuse it across threads. Set [resource limits and privileges](SECURITY.md#running-untrusted-scripts) before running untrusted code.
- **Tooling.** A formatter, a test runner, a REPL, a debugger, a language server, a VS Code extension, a tree-sitter grammar and a browser playground.

## Installing

The [signed 0.1.0-rc2 downloads](https://lina.ralsr.de/download/) include the CLI and language server. Homebrew and Scoop currently install 0.1.0-rc1. On macOS or Linux, install both tools with Homebrew.

```sh
brew install zendevnomad/tap/lina
```

On Windows x64, run these commands in PowerShell with Scoop installed.

```powershell
scoop bucket add zendevnomad https://github.com/zenDevNomad/scoop-bucket
scoop install zendevnomad/lina
```

To try Lina with Docker, run `docker run --rm ghcr.io/zendevnomad/lina-lang:0.1.0-rc2 run '6 * 7'`. The result is `42`.

To build the CLI from this checkout with Rust 1.95 or newer, run these commands from the repository root.

```sh
cargo install --locked --path crates/lina-cli
lina --version
```

To try the CLI without installing it, use `cargo run --locked -p lina-cli -- run '6 * 7'`. See [Installation](website/src/content/docs/getting-started/installation.md) for platform and release options.

For in-process use, install the [Python binding from Git](bindings/python/README.md#install-the-preview) or [build a local npm package](bindings/node/README.md#install-from-a-checkout).

## A quick example

`orders.json`:

```json
{
  "orders": [
    { "id": "SO-1001", "customer": "mara ortega", "lines": [{ "qty": 2, "unitPrice": 7.5 }, { "qty": 1, "unitPrice": 14 }] },
    { "id": "SO-1002", "customer": "linnea berg", "lines": [{ "qty": 3, "unitPrice": 11.25 }] }
  ]
}
```

`totals.lina`:

```lina
output application/json
---
payload.orders map (order) -> {
  id: order.id,
  customer: capitalize(order.customer),
  total: sum(order.lines map (line) -> line.qty * line.unitPrice)
}
```

Run it:

```sh
lina run -f totals.lina -i payload=orders.json
```

```json
[
  {
    "id": "SO-1001",
    "customer": "Mara Ortega",
    "total": 29
  },
  {
    "id": "SO-1002",
    "customer": "Linnea Berg",
    "total": 33.75
  }
]
```

For CSV, change the header to `output application/csv`. XML needs a single root element. The [XML recipe](website/src/content/docs/cookbook/xml-namespaces-and-attributes.md#export-nested-orders) shows how to turn the rows into repeated elements under one root.

## Embedding

The CLI and all bindings use the same engine. The [embedding guide](https://lina.ralsr.de/embedding/) (and [docs/hosts.md](docs/hosts.md)) covers the C ABI, Java, Spring Boot, Quarkus, Apache Camel, [MuleSoft](https://lina.ralsr.de/embedding/mulesoft/) ([mule-lina-connector](https://github.com/zenDevNomad/mule-lina-connector), pure-Java WebAssembly or `lina serve` pool for Anypoint Studio and Anypoint Code Builder), Node.js, Python and WebAssembly. Rust applications can use the [`lina` crate](crates/lina) directly.

## Repository layout

- `crates/`: the Rust workspace: front end, runtime and standard library, formats, CLI, language server, formatter, embedding API, C ABI and WebAssembly build. [docs/architecture.md](docs/architecture.md) describes each crate and the pipeline.
- `bindings/`: the Python, Node and Java bindings and the framework integrations.
- `editors/`: the VS Code extension and editor queries.
- `tree-sitter-lina/`: the tree-sitter grammar.
- `website/` contains the interactive tutorial, playground, reference, documentation, film and download pages. The example tests use the CLI and the WebAssembly engine.
- `docs/`: the [language specification](docs/spec/README.md), the [CLI reference](docs/cli.md), [error codes](docs/error-codes.md), the [stability policy](docs/stability.md) and contributor notes.
- `tests/`: the corpus of script cases, the conformance suite for the specification, and performance gates.

## Contributing

Contributions are welcome. [CONTRIBUTING.md](CONTRIBUTING.md) explains how to build, test and add behaviour; `cargo run -p xtask -- ci` runs the same checks as CI. Please read the [code of conduct](CODE_OF_CONDUCT.md), and report security issues as described in [SECURITY.md](SECURITY.md).

Changes are listed in [CHANGELOG.md](CHANGELOG.md).

## License

Lina uses the [Apache License 2.0](LICENSE). See [NOTICE](NOTICE) for third-party credits and license terms.
