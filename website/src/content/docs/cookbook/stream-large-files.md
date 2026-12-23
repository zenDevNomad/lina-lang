---
title: Process large files and split output
description: Transform an input too big for memory one record at a time, and split the result into files of a fixed size.
sidebar:
  order: 18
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
- `lina stream-plan errors.lina` tells you whether a script streams, and why not if it doesn't. Run it in CI for scripts that must handle large inputs. [Streaming](/lina/guide/streaming/) explains its output.

## Variations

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
