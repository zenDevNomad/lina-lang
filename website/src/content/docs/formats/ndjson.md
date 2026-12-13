---
title: NDJSON
description: Newline-delimited JSON (JSON Lines) in Lina, a format for logs, event streams and very large record sets.
sidebar:
  order: 5
---

NDJSON, also known as JSON Lines, holds one JSON document per line. It suits logs and event streams, and Lina can read and write it one record at a time.

| | |
| --- | --- |
| Media type | `application/x-ndjson` (also `application/ndjson`, `application/jsonl`, `application/x-jsonlines`) |
| Short name | `ndjson` |
| File extensions | `.ndjson`, `.jsonl` |

## Reading NDJSON

The input is split into lines. Blank lines are skipped, and each other line is read as one JSON document. The result is an array of those documents. Every line must be complete, valid JSON; an error names the line that failed.

```text title="events.ndjson" test="read" input="payload"
{"at": "2024-05-02T08:00:00Z", "level": "info", "msg": "started"}
{"at": "2024-05-02T08:00:04Z", "level": "warn", "msg": "slow disk"}

{"at": "2024-05-02T08:01:10Z", "level": "error", "msg": "disk full"}
```

```lina title="problems.lina" test="read"
output application/json
---
payload filter ((event) -> event.level != "info") map ((event) -> event.msg)
```

```json title="Output" test="read" output
[
  "slow disk",
  "disk full"
]
```

### Reader properties

| Property | Values | Default | Meaning |
| --- | --- | --- | --- |
| `streaming` | Boolean | `false` | Read the payload line by line when the script can stream. See [Streaming](/lina/guide/streaming/). |

## Writing NDJSON

Each item of an array is written on its own line as compact JSON, followed by a line break. An empty array writes nothing; any other value is written as a single line.

```json title="orders.json" test="write" input
[
  { "id": "A-17", "total": 21, "note": null },
  { "id": "A-18", "total": 13, "note": "gift" }
]
```

```lina title="lines.lina" test="write"
output application/x-ndjson skipNullOn="everywhere"
---
payload
```

```text title="Output" test="write" output
{"id":"A-17","total":21}
{"id":"A-18","total":13,"note":"gift"}
```

### Writer properties

| Property | Values | Default | Meaning |
| --- | --- | --- | --- |
| `skipNullOn` | `"arrays"`, `"objects"`, `"everywhere"` | none | As for JSON. With `"arrays"` or `"everywhere"`, null records are skipped as well. |
| `encoding` | charset name | `UTF-8` | The output encoding. A character it cannot represent is written as a `\uXXXX` escape. |
| `deferred` | Boolean | `false` | On the command line, write lines while the input is still being read, when the script streams. |

## Streaming

Because every line stands alone, NDJSON is the easiest format to stream. A script whose body is a `map` or `filter` pipeline over `payload` reads one line, writes its result and moves on, so memory use stays flat however large the file is. See [Streaming](/lina/guide/streaming/).

## Next steps

- [JSON](/lina/formats/json/)
- [Streaming](/lina/guide/streaming/)
- [Data formats overview](/lina/formats/)
