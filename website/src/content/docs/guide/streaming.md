---
title: Streaming large inputs
description: Process inputs larger than memory one record at a time, check whether a script streams with lina stream-plan, and keep streaming scripts within the rules.
sidebar:
  order: 15
---

Normally Lina reads the whole input, runs the script and writes the output. For a 10 GB export that is not an option. When a script has the right shape, Lina instead reads one record, runs it through the script, writes the result and moves on, so memory stays flat however large the input is. The output is byte for byte what a normal run would produce.

## Which scripts stream

A script streams when its body is a **pipeline over `payload`**:

1. A head that selects the records: `payload` itself (a JSON array, NDJSON, CSV, a flat file or an Avro file), `payload.a.b` (the JSON array at that path) or `payload.a.*b` (the repeated XML elements `b` inside `a`).
2. Any number of `map`, `filter` and `flatMap` steps. Their lambdas may use the index as a second parameter.
3. Optionally, one function that reduces the records to a single value: `sizeOf`, `sum`, `avg`, `isEmpty`, `[0]`, `reduce`, `contains`, `joinBy`, `find`, `maxBy`, `minBy`, `sumBy`, `countBy`, `firstWith`, `some` or `every`.

Nothing else in the script may refer to `payload`. A declared type of `payload` must describe the records alone (an array type for the head `payload`, or object types whose other fields are optional along a path such as `payload.orders.*order`); each record is then checked and read as its type as it arrives. For XML output, wrap the pipeline as `{ root: { record: pipeline } }`; other outputs are written as JSON, NDJSON or CSV records.

## Checking a script with `lina stream-plan`

`lina stream-plan` tells you whether a script streams, and if not, why:

```lina title="hot.lina" test="ndjson" args="--stream"
output application/x-ndjson
---
payload
  filter ((reading) -> reading.celsius > 30)
  map ((reading, index) -> { sensor: reading.sensor, fahrenheit: reading.celsius * 9 / 5 + 32, row: index })
```

```text
$ lina stream-plan hot.lina
streamable: yes
head: payload
stages: filter -> map
terminal: records
output: application/x-ndjson
payload: a JSON array (at the head's path), NDJSON, CSV, flat file or Avro file, or XML elements at the head's `.*name`, stream record by record
```

A script that needs the whole input at once, such as one that both counts the records and picks the largest, does not:

```text
$ lina stream-plan summary.lina
streamable: no (the body is not a `map`, `filter` or `flatMap` pipeline over `payload`)
```

Add `--json` for a machine-readable answer, for example to assert in CI that an important mapping keeps streaming.

## Running a stream

`lina run --stream` reads the payload record by record when the script streams; without the flag the same script runs the normal way and gives the same output.

```json title="readings.ndjson" test="ndjson" input
{"sensor": "boiler-1", "celsius": 31.5}
{"sensor": "boiler-2", "celsius": 22}
{"sensor": "roof", "celsius": 35}
```

```json title="Output" test="ndjson" output
{"sensor":"boiler-1","fahrenheit":88.7,"row":0}
{"sensor":"roof","fahrenheit":95,"row":1}
```

```sh
lina run --stream -f hot.lina -i payload=readings.ndjson -o hot.ndjson
```

The index counts the records that reach the step, so after a `filter` it numbers the kept records.

A reducing function at the end turns the stream into one value, still in constant memory:

```lina title="total.lina" test="total" args="--stream"
output application/json
---
sum(payload filter ((reading) -> reading.celsius > 30) map ((reading) -> reading.celsius))
```

```json title="readings.ndjson" test="total" input
{"sensor": "boiler-1", "celsius": 31.5}
{"sensor": "boiler-2", "celsius": 22}
{"sensor": "roof", "celsius": 35}
```

```json title="Output" test="total" output
66.5
```

## Turning streaming on in the script

Instead of passing `--stream`, a script can ask for it: `streaming=true` on the payload's input declaration (or `deferred=true` on the output) makes every run stream. This keeps the decision next to the code that relies on it:

```lina title="restock.lina" test="csv"
input payload: Array<{ sku: String, qty: Number }> format application/csv streaming=true
output application/csv
---
payload
  filter ((row) -> row.qty > 0)
  map ((row) -> { sku: row.sku, qty: row.qty })
```

```csv title="stock.csv" test="csv" input
sku,qty
P1,4
P2,0
P3,12
```

```csv title="Output" test="csv" output
sku,qty
P1,4
P3,12
```

CSV cells are text, and the declared type reads each record's `qty` as a Number as the record arrives, so the filter compares numbers. A record whose `qty` is not a number stops the run with `LI006`, the same error a run on the whole file gives.

## What changes when a run streams

- If a later record fails, the output of the earlier records has already been written.
- `log` calls in different steps interleave record by record.
- An input without records at the head's path (an object where an array was expected, a missing field) is run as a whole instead.
- `lina run --trace` reports one `stream` phase in place of separate read, run and write phases.

Limits such as `--timeout` and `--max-output-size` apply as usual; see the [command line reference](/lina/tools/cli/).

## Next steps

- [NDJSON](/lina/formats/ndjson/) and [CSV](/lina/formats/csv/): the formats that stream most naturally.
- [Embedding](/lina/embedding/): stream from your own application.
- [The cookbook](/lina/cookbook/) has a recipe for splitting large files.
