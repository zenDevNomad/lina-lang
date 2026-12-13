---
title: Lina literals
description: Write values in Lina's own literal syntax, with their dates, metadata and namespaces, and read them back.
sidebar:
  order: 15
---

| | |
| --- | --- |
| Media type | `application/lina` |
| Short name | `lina` |
| File extension | `.lina` |

The `application/lina` format writes a value as a Lina literal: objects, arrays, strings, numbers, dates between bars and metadata after `as`. Nothing is lost on the way, so it is the format to look at a value while you develop a script, and to keep test data that JSON cannot hold, such as dates and periods.

## Writing Lina literals

```json title="order.json" test="write" input
{ "id": 7, "customer": "Ana" }
```

```lina title="show.lina" test="write"
output application/lina
---
{ id: payload.id, customer: upper(payload.customer), due: |2026-11-01| }
```

```lina title="Output" test="write" output
{
  id: 7,
  customer: "ANA",
  due: |2026-11-01|
}
```

When the script declares namespaces, the output starts with a `%lina 0.1` header that declares them, one directive per line, and keys use their prefixes.

### Writer properties

| Property | Values | Default | Meaning |
| --- | --- | --- | --- |
| `indent` | String | two spaces | The text of one indentation level; `""` writes the value on one line. |
| `ignoreSchema` | Boolean | `false` | Leave out the `as Type {…}` metadata. |
| `maxCollectionSize` | Number | no limit | Write at most this many members of each object and array; a negative number means no limit. |

## Reading Lina literals

The reader takes the literals the writer produces, so every output reads back to the same value: binaries with their metadata, ranges as `1 to 3`, dates, regexes and namespaced keys included. A function has no literal form, so writing one is an error. Expressions other than literals, such as `1 + 2`, are an error.

```lina title="in.lina" test="read" input
{ id: 7, due: |2026-11-01| }
```

```lina title="read.lina" test="read"
input payload application/lina
output application/json
---
{ id: payload.id, day: payload.due.day }
```

```json title="Output" test="read" output
{
  "id": 7,
  "day": 1
}
```

The reader has no properties.

## Next steps

- [JSON](/lina/formats/json/): the usual format for data exchange.
- [Data formats overview](/lina/formats/)
