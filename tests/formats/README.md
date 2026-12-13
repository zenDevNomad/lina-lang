# Hand-written format cases

Cases for the flat file, Excel, Avro and Protobuf formats. The expected
outputs were produced by Lina and checked by hand, and the binary fixtures they read
were written by independent implementations (openpyxl, fastavro and the
Python Protobuf runtime; see `crates/lina-formats/tests/data`).

Layout, per case: `script.lina`, inputs (every other file, named up to the
first dot), resources the script names under `resources/`, and
`expected.out` (exact output) or `expected.err` (text the first error line
must contain). `crates/lina-cli/tests/formats.rs` runs every case as
`lina run --path <case> -f script.lina -i name=file …`, and again with
`--stream`, which must give the same result.

```sh
cargo test -p lina-cli --test formats
LINA_UPDATE_FORMATS=1 cargo test -p lina-cli --test formats   # rewrite, then review the diff
python3 -I tests/formats/generate.py tests/formats crates/lina-formats/tests/data   # recreate the cases
```

All schemas, copybooks and data are written for these tests.
