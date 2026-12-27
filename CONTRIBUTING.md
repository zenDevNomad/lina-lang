# Contributing to Lina

Thank you for helping. Most work starts from a failing case, so write one first.

## Ground rules

- **Original work only.** Never copy source code, documentation text or examples from other projects into this repository. Write your own inputs and scripts.
- **No client code.** Do not commit scripts or data from customer projects.
- **Developer Certificate of Origin.** Every commit must be signed off (`git commit -s`), certifying the [DCO 1.1](https://developercertificate.org/): you wrote the change or have the right to submit it under the Apache-2.0 license.

## Building and testing

Rustup reads the workspace toolchain from `rust-toolchain.toml`. For the full local CI run you also need Node.js 22.23.4 or newer and npm, Google Chrome, Python 3 with pytest and PyYAML, JDK 25 or newer, Maven 3.9 and Wasmtime. Install the extra Rust targets and tools once.

```sh
rustup toolchain install
rustup toolchain install 1.95.0 --profile minimal
rustup target add wasm32-unknown-unknown
(cd fuzz && rustup toolchain install)
cargo install --locked --version 0.13.1 cargo-fuzz
cargo install --locked --version 0.9.2 cargo-about --features cli
cargo install --locked --version 0.20.2 cargo-deny
```

Run the individual checks while you work.

```sh
cargo build --workspace
cargo test --workspace --no-fail-fast
cargo clippy --workspace --all-targets -- -D warnings
cargo doc --workspace --locked --no-deps
cargo fmt --all --check
cargo deny --locked check
cargo deny --manifest-path fuzz/Cargo.toml --locked check
cargo run -p xtask -- corpus   # the corpus in tests/corpus
```

`cargo run -p xtask -- ci` runs the same checks as CI. `cargo run -p xtask -- java` builds and tests the JVM bindings, and `cargo run -p xtask -- website` builds the documentation site in `website/` (Astro Starlight) and runs its checks and example tests, after checking that the generated standard library reference matches the registry. To work on the site, run `npm ci` and `npm run dev` in `website/`; see `website/README.md`.

## Adding behaviour

1. Find or write a case in `tests/corpus/<area>/<case>/`: a `script.lina` formatted with `lina fmt`, its inputs, and the result it must give in `expected.out` (the exact output bytes) or `expected.err` (the error code). [tests/corpus/README.md](tests/corpus/README.md) describes the layout and how to add a case.
2. Make it pass: `cargo run -p xtask -- corpus --case <case>`. Keep changes focused: one behaviour per commit.
3. Run the whole corpus with `cargo run -p xtask -- corpus` before you open a pull request. Every case must pass.

New builtins are added in one place: the registry entry in `crates/lina-runtime/src/stdlib/<module>.rs`, with its signature and documentation, and chained after it its effects (`.effects(Effects::CLOCK)`; pure by default), how it streams (`.streams(...)`; not by default), how it takes `null` when its signature does not say it (`.nulls(...)`), and an example with its result (`.example(code, result)`, or `.example_call(code)` when the result varies). Check the example's result by hand: `crates/lina/tests/builtin_examples.rs` checks it, and `cargo run -p xtask -- stdlib-docs` puts it in the reference. The compiler, the stream planner, the language server and the reference read the entry.

## Pull requests

- CI must be green.
- Describe what changed and why; link the cases that show it.
- Breaking changes before 1.0 are allowed but must be listed in `CHANGELOG.md` under an `## Unreleased` heading at the top.
