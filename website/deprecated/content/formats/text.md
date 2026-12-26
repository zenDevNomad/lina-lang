---
title: Plain text
description: Read a file as one string and write strings, numbers and dates as plain text with Lina.
sidebar:
  order: 6
---

| | |
| --- | --- |
| Media type | `text/plain` |
| Short name | `text` |
| File extension | `.txt` |

## Reading text

The whole input becomes one String. Split it with functions such as `lines` and `splitBy`:

```text title="hosts.txt" test="read" input
# build machines
alpha 10.0.0.4
beta  10.0.0.7

gamma 10.0.0.9
```

```lina title="hosts.lina" test="read"
output application/json
---
lines(payload)
  filter ((line) -> !isBlank(line) && !startsWith(line, "#"))
  map ((line) -> match (words(line)) {
    [host, address] -> { host: host, address: address },
    _ -> { unreadable: line }
  })
```

```json title="Output" test="read" output
[
  {
    "host": "alpha",
    "address": "10.0.0.4"
  },
  {
    "host": "beta",
    "address": "10.0.0.7"
  },
  {
    "host": "gamma",
    "address": "10.0.0.9"
  }
]
```

When the `input` directive declares a type such as `Number` or `Date`, the text is read as that type, even when a line break follows the value; see [Typed text inputs](/lina/guide/script-structure/#typed-text-inputs).

### Reader properties

| Property | Values | Default | Meaning |
| --- | --- | --- | --- |
| `encoding` | charset name | `UTF-8` | The charset of the input. A byte order mark is removed and wins over the default. Bytes that are not valid in the encoding are an error that gives their offset. |

## Writing text

Strings are written as they are, without quotes. Numbers, booleans, dates and other simple values are written as their text, and null writes nothing at all. Arrays and objects cannot be written as plain text: join them into one string first.

```json title="team.json" test="write" input
{ "team": "platform", "members": ["Ana", "Li", "Sam"] }
```

```lina title="banner.lina" test="write"
output text/plain
---
`Team ${upper(payload.team)}: ${payload.members joinBy ", "} (${sizeOf(payload.members)} people)`
```

```text title="Output" test="write" output
Team PLATFORM: Ana, Li, Sam (3 people)
```

### Writer properties

| Property | Values | Default | Meaning |
| --- | --- | --- | --- |
| `encoding` | charset name | `UTF-8` | The output encoding. A character it cannot represent is an error. |

## Next steps

- [Strings](/lina/guide/strings/): splitting, joining and formatting text.
- [Binary](/lina/formats/binary/): bytes that are not text.
- [Data formats overview](/lina/formats/): how input and output formats are chosen.
