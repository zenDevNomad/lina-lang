---
title: Process large files and split output
description: Transform inputs too big for memory one record at a time, check that a script streams, and split the result into chunks.
sidebar:
  order: 12
---

## Problem

A service writes several gigabytes of log events per day as NDJSON. You need the errors out of it without loading the whole file into memory, and the result should be easy to cut into smaller files.

## Solution

Write the script as a pipeline of `filter` and `map` stages over `payload`, and run it with `--stream`:

```ndjson title="events.ndjson" test="errors" input
{"ts":"2025-05-01T10:00:00Z","level":"info","service":"cart","ms":12}
{"ts":"2025-05-01T10:00:01Z","level":"error","service":"payment","ms":3012}
{"ts":"2025-05-01T10:00:02Z","level":"warn","service":"cart","ms":480}
{"ts":"2025-05-01T10:00:03Z","level":"error","service":"search","ms":95}
```

```lina title="errors.lina" test="errors" args="--stream"
output application/x-ndjson
---
payload
  filter ((event) -> event.level == "error")
  map ((event) -> { at: event.ts, service: event.service, ms: event.ms })
```

```json title="Output" test="errors" output
{"at":"2025-05-01T10:00:01Z","service":"payment","ms":3012}
{"at":"2025-05-01T10:00:03Z","service":"search","ms":95}
```

```sh
lina run --stream -f errors.lina -i payload=events.ndjson -o errors.ndjson
```

## How it works

- With `--stream`, Lina reads one record, runs it through the stages and writes the result before reading the next. Memory use stays flat however large the file is.
- A script streams when its body is a pipeline over `payload`: any number of `map`, `filter` and `flatMap` stages, optionally ending in one aggregate such as `sum` or `sizeOf`. Nothing else in the script may refer to `payload`.
- The output is the same as without `--stream`; only memory use differs.
- NDJSON output writes one record per line, so the output streams too and every line stands on its own.

## Check that a script streams

`lina stream-plan` explains whether, and how, a script streams, without running it:

```text
$ lina stream-plan errors.lina
streamable: yes
head: payload
stages: filter -> map
terminal: records
output: application/x-ndjson
payload: a JSON array (at the head's path), NDJSON, CSV, flat file or Avro file, or XML elements at the head's `.*name`, stream record by record
```

A script that needs all records at once, such as one that groups them, does not stream, and the plan says why:

```text
$ lina stream-plan by-service.lina
streamable: no (the body is not a `map`, `filter` or `flatMap` pipeline over `payload`)
```

Run `stream-plan` in CI for scripts that must handle large inputs, so a change that breaks streaming is noticed.

## Variations

### Aggregate while streaming

An aggregate at the end of the pipeline still streams. This adds up the duration of all errors:

```ndjson title="events.ndjson" test="sum" input
{"level":"info","ms":12}
{"level":"error","ms":3012}
{"level":"error","ms":95}
```

```lina title="error-time.lina" test="sum" args="--stream"
output application/json
---
sum(payload filter ((event) -> event.level == "error") map ((event) -> event.ms))
```

```json title="Output" test="sum" output
3107
```

### Split the output into chunks

Because NDJSON has one record per line, standard tools can cut it into files of a fixed size:

```sh
lina run --stream -f errors.lina -i payload=events.ndjson | split -l 100000 - errors-part-
```

CSV output streams as well and can be split the same way after its header line.

## Related

- [Streaming](/lina/guide/streaming/)
- [NDJSON format](/lina/formats/ndjson/)
- [Command line](/lina/tools/cli/) for `--stream` and `lina stream-plan`
