# tree-sitter-lina

Editors use this grammar to parse `.lina` files as you type. It covers module headers, imports, typed inputs, transforms, updates, lambdas, pattern matching, coercions and type expressions.

See the [editor configurations](../editors/tree-sitter/README.md) for Neovim, Helix and Zed.

## Bindings

The Node.js and Rust bindings both use the package name `tree-sitter-lina`. Build them from this checkout. `npm ci` builds the Node.js binding with `node-gyp-build`. The Rust binding has its own Cargo workspace.

## Checks

Run these commands in `tree-sitter-lina/`.

```sh
npm ci
npm run generate
npm test
npm run test:node
cargo test
```

Edit `grammar.js` or `src/scanner.c` and add a case in `test/corpus/`. Commit the generated files in `src/` with the change. CI regenerates them and checks for differences.

From the repository root, run `cargo run --locked -p xtask -- grammar-parity` to compare syntax acceptance with Lina's parser. The check covers repository scripts, corpus cases, generated inputs and formatter output. It fails on new disagreements. The [known differences](test/expected-failures.txt) concern nesting limits.

## License

The grammar uses the [Apache License 2.0](LICENSE). The generated headers in `src/tree_sitter/` use Tree-sitter's MIT license. See [third-party notices](THIRD-PARTY-NOTICES).
