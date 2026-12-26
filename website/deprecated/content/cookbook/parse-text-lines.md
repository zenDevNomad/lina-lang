---
title: Parse lines of text into records
description: Turn a plain-text log or report into structured records with lines, splitBy and regular expressions.
sidebar:
  order: 15
---

## Problem

An application writes a plain-text log. You want each line as a JSON record with date, time, level and message, and you want to notice lines that do not fit the pattern instead of losing them.

## Solution

```text title="app.txt" test="log" input
2025-05-01 10:00:00 [INFO] Server started on port 8080
2025-05-01 10:02:17 [WARN] Slow query: 1840 ms

garbage line
2025-05-01 10:05:42 [ERROR] Payment gateway timeout
```

```lina title="log.lina" test="log"
output application/json
var pattern = /^(\S+) (\S+) \[(\w+)\] (.*)$/
var parse = (line) -> match (line) {
  m matches pattern -> { date: m[1], time: m[2], level: lower(m[3]), message: m[4] },
  _ -> { unparsed: line }
}
---
lines(payload) filter ((line) -> !isBlank(line)) map ((line) -> parse(line))
```

```json title="Output" test="log" output
[
  {
    "date": "2025-05-01",
    "time": "10:00:00",
    "level": "info",
    "message": "Server started on port 8080"
  },
  {
    "date": "2025-05-01",
    "time": "10:02:17",
    "level": "warn",
    "message": "Slow query: 1840 ms"
  },
  {
    "unparsed": "garbage line"
  },
  {
    "date": "2025-05-01",
    "time": "10:05:42",
    "level": "error",
    "message": "Payment gateway timeout"
  }
]
```

## How it works

- A `.txt` input reads as one string. `lines` splits it at line breaks, and the `filter` drops empty lines.
- `/…/` is a regular expression. Its backslashes belong to the pattern, so `\S` matches a character that is not white space.
- In a `match`, the arm `m matches pattern -> …` applies when the whole line matches and binds `m` to the match: `m[0]` is the full text, `m[1]` onwards the groups.
- The `_` arm catches everything else, so a malformed line becomes an `unparsed` record instead of an error.

## Variations

### Split on a delimiter

For simple delimited text, `splitBy` and `trim` are enough:

```text title="tags.txt" test="split" input
rust ; wasm;  data ;cli
```

```lina title="tags.lina" test="split"
output application/json
---
(payload splitBy ";") map ((tag) -> trim(tag)) filter ((tag) -> tag != "")
```

```json title="Output" test="split" output
[
  "rust",
  "wasm",
  "data",
  "cli"
]
```

### Find every occurrence

`scan` returns every match of a pattern with its groups, here all order numbers in a free-text message:

```lina title="scan.lina" test="scan"
output application/json
var note = "Customer asked about SO-1001 and SO-1017, refund for SO-0998."
---
note scan /SO-(\d{4})/ map ((found) -> found[1] as Number)
```

```json title="Output" test="scan" output
[
  1001,
  1017,
  998
]
```

## Related

- [Strings](/lina/guide/strings/)
- [Conditionals and pattern matching](/lina/guide/conditionals-and-matching/)
- [Plain text format](/lina/formats/text/)
- [`lina::core::Strings`](/lina/reference/stdlib/lina-core-strings/)
