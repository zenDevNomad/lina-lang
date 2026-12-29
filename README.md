# Lina

Lina is an open-source language for transforming data between systems. Write a mapping in your browser and run the same `.lina` file from the command line or in an application.

[Open Lina Studio](https://lina.ralsr.de/playground/) · [Take the interactive tutorial](https://lina.ralsr.de/tutorial/) · [Look up a function](https://lina.ralsr.de/reference/) · [Download the CLI](https://lina.ralsr.de/download/)

[Maximilian Ralser](https://ralser.me/en/#lina) created Lina. The source is available under the [Apache License 2.0](LICENSE).

For local development, start with the [quickstart](website/src/content/docs/getting-started/quickstart.md), the [command line](docs/cli.md) or the [language specification](docs/spec/README.md).

## Highlights

- **Predictable semantics.** Numbers are exact decimals, objects keep their key order, and conversions are explicit: `as Number`, `as String`, `toString` and string interpolation.
- **Types where you want them.** Annotations, unions, literal types and schemas from JSON Schema, OpenAPI and XSD. Typed inputs are checked when they are read: text formats such as CSV and XML are converted to the declared types, and typed formats such as JSON must already match.
- **Many formats.** JSON, NDJSON, XML, CSV, YAML, properties, URL-encoded forms, multipart, plain text and binary, fixed-width and COBOL copybook flat files, Excel, Avro and Protobuf.
- **Streaming.** Scripts that process their input record by record run in constant memory over large JSON, NDJSON, CSV, XML, flat-file and Avro inputs (`lina run --stream`, or `streaming=true` on the `payload` input).
- **Embedding.** Compile a script once and reuse it across threads. Set [resource limits and privileges](SECURITY.md#running-untrusted-scripts) before running untrusted code.
- **Tooling.** A formatter, a test runner, a REPL, a debugger, a language server, a VS Code extension, a tree-sitter grammar and Lina Studio in the browser.

## Installing

Install the `lina` command and `lina-lsp`, the language server for editors, with Homebrew on macOS or Linux:

```sh
brew install zendevnomad/tap/lina
```

For Windows, or without Homebrew, [download a signed archive](https://lina.ralsr.de/download/).

For Nix on macOS and Linux, pin the commit that records the signed 0.2.1 downloads. The source tag predates those downloads and still installs 0.2.0.

```sh
nix run github:zenDevNomad/lina-lang/02fb1bb75e258da279074a864b42bf4bb5de91f7 -- --version
```

To build both tools from this checkout, run `cargo install --locked --path crates/lina-cli` and `cargo install --locked --path crates/lina-lsp` with Rust 1.95 or newer.

## A quick example

This script converts CSV to JSON. [Open it in Studio](https://lina.ralsr.de/playground/#example=parcel).

**`parcels.csv`**

```csv
id,grams
007,750
```

**`parcel.lina`**

```lina
type Parcel = {
  id: String, grams: Number
}
input payload: Array<Parcel>
output application/json
---
payload map (p) -> {
  parcelId: p.id,
  weightKg: p.grams / 1000
}
```

```sh
lina check parcel.lina
lina run -f parcel.lina -i payload=parcels.csv
```

```json
[{"parcelId":"007","weightKg":0.75}]
```

The ID stays a string, so `007` keeps both leading zeros. The weight is a number. Try changing `750` to `750g` in the CSV to see which field failed validation. The [quickstart](website/src/content/docs/getting-started/quickstart.md) shows how to run the included test.

## Embedding

The CLI and all bindings use the same engine. [docs/hosts.md](docs/hosts.md) covers the C ABI, Java, Spring Boot, Quarkus, Apache Camel, [MuleSoft](https://lina.ralsr.de/embedding/mulesoft/) ([mule-lina-connector](https://github.com/zenDevNomad/mule-lina-connector), bundled native `lina serve` workers for Anypoint Studio and Anypoint Code Builder), [self-hosted n8n](bindings/n8n), Node.js, Python and WebAssembly. Rust applications can use the [`lina` crate](crates/lina) directly.

## Repository layout

- `crates/`: the Rust workspace: front end, runtime and standard library, formats, CLI, language server, formatter, embedding API, C ABI and WebAssembly build. [docs/architecture.md](docs/architecture.md) describes each crate and the pipeline.
- `bindings/`: the Python, Node and Java bindings and the framework integrations.
- `editors/`: the VS Code extension and editor queries.
- `tree-sitter-lina/`: the tree-sitter grammar.
- `website/` contains the interactive tutorial, Studio, reference, documentation and download pages. The example tests use the CLI and the WebAssembly engine.
- `docs/`: the [language specification](docs/spec/README.md), the [CLI reference](docs/cli.md), [error codes](docs/error-codes.md), the [stability policy](docs/stability.md) and contributor notes.
- `tests/`: the corpus of script cases, the conformance suite for the specification, and performance gates.

## Contributing

Contributions are welcome. [CONTRIBUTING.md](CONTRIBUTING.md) explains how to build, test and add behaviour; `cargo run -p xtask -- ci` runs the same checks as CI. Please read the [code of conduct](CODE_OF_CONDUCT.md), and report security issues as described in [SECURITY.md](SECURITY.md).

Changes are listed in [CHANGELOG.md](CHANGELOG.md).

## License

Lina uses the [Apache License 2.0](LICENSE). See [NOTICE](NOTICE) for third-party credits and license terms.
