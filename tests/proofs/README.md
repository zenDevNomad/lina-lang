# Streaming proofs

[FilterMap.antt](src/FilterMap.antt) models a Lina pipeline with an indexed filter and an indexed map. The model uses [AnTT](https://github.com/anthropics/rattle/tree/3237c1496bb7566637d2bacf51c67d8c984d4e56/antt), the proof assistant in Rattle. It has no imports, declared axioms, native extensions or proof holes.

- `equivalent` shows that streaming and materializing give the same ordered output for every finite input, every pair of starting indices, any counter update and any pure, total predicate and mapper. The filter advances on every row. The map advances only on a match.
- `countPreserved` shows that replacing each array element with a placeholder preserves the array's length.
- `projectedPipeline` combines these results. If the callbacks can observe all other fields but only the length of one array, streaming with that array projected gives the same output as materializing the original input. The property can be applied once per counted field.
- `firstMatch` shows that filling each selected slot once while scanning every entry returns the same value as stopping at the first matching key. This holds for duplicates and missing keys. A present null fills the slot.

## Scope

The proofs cover the model. The link to the Rust implementation is tested. The proofs assume the callbacks receive only the permitted observations. They do not establish that the planner classifies every program correctly, the parser accepts exactly the right inputs, limits fire at the right moment, or the connector transports bytes correctly. Side effects, callback errors and resource exhaustion are outside the model.

[Stage::feed and projected_fields](../../crates/lina-runtime/src/stream.rs) implement the counters and classify field uses. The [borrowed reader](../../crates/lina-formats/src/json/reader/window.rs) validates skipped values, counts elements directly, and tracks filled slots separately from their contents. The [ordinary reader](../../crates/lina-formats/src/json/reader.rs) can substitute placeholders for counted elements. The [streaming tests](../../crates/lina/src/stream.rs) compare both execution paths with an independent expected output for all 511 keep/drop patterns through eight rows. Other tests cover direct and dynamic reads, duplicate keys, non-array fields and malformed nested data.

## Reproduce

From the repository root, set `RATTLE` to an absolute path to a separate checkout of the linked revision. The compiler for the Rattle language is unnecessary.

```sh
(cd "$RATTLE/antt" && cargo build --locked --release -p antt -p antt-core)
export PATH="$RATTLE/antt/target/release:$PATH"
cargo test --locked -p ralsr-lina --lib stream::tests
cd tests/proofs
antt check --no-cache src
work=$(mktemp -d)
antt print --no-cache src/FilterMap.antt > "$work/FilterMap.core.antt"
antt-core --kernel both --show lina.FilterMap.projectedPipeline \
  --show lina.FilterMap.firstMatch \
  --show lina.FilterMap.equivalent --show lina.FilterMap.countPreserved \
  "$work/FilterMap.core.antt"
```

The second kernel requires Linux. On macOS use `--kernel new` for the local recheck and pass the same core file to `antt-core --kernel both` on Linux. For a negative control, change the drop branch of `step` in a scratch copy from `rest j` to `rest (next j)`. The checker should reject `oneRow` because the map index would skip a position.
