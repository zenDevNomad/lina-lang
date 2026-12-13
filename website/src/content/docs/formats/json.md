---
title: JSON
description: Read and write JSON with Lina, and the properties of the JSON reader and writer.
sidebar:
  order: 1
---

JSON is Lina's default format: a script without an `output` directive writes JSON, and a `.json` file is read as JSON.

| | |
| --- | --- |
| Media type | `application/json` (also `text/json`, any `*/json`, and any `+json` suffix such as `application/hal+json`) |
| Short name | `json` |
| File extension | `.json` |

## Reading JSON

The reader maps JSON onto Lina values one to one:

| JSON | Lina value |
| --- | --- |
| object | Object, with its keys in document order; a repeated key stays repeated |
| array | Array |
| string | String |
| number | Number, as an exact decimal (no floating-point rounding) |
| `true`, `false` | Boolean |
| `null` | Null |

Numbers keep every digit: `0.1`, `12345678901234567890123` and `1e30` are read exactly. A number from an input that reaches the writer unchanged is printed as it was written in the input (`1.50` stays `1.50`); a computed number is always printed in its shortest form.

```json title="readings.json" test="read" input
{
  "station": "north-7",
  "readings": [
    { "at": "08:00", "celsius": 11.25 },
    { "at": "09:00", "celsius": 12.5 },
    { "at": "10:00", "celsius": 14.75 },
    { "at": "11:00", "celsius": 13.5 }
  ]
}
```

```lina title="summary.lina" test="read"
output application/json
---
{
  station: payload.station,
  count: sizeOf(payload.readings),
  average: avg(payload.readings map (reading) -> reading.celsius),
  warmest: max(payload.readings map (reading) -> reading.celsius)
}
```

```json title="Output" test="read" output
{
  "station": "north-7",
  "count": 4,
  "average": 13,
  "warmest": 14.75
}
```

### Reader properties

| Property | Values | Default | Meaning |
| --- | --- | --- | --- |
| `streaming` | Boolean | `false` | Read the payload record by record when the script can stream. See [Streaming](/lina/guide/streaming/). |

## Writing JSON

Objects, arrays, strings, numbers, booleans and null are written as their JSON counterparts. Other values are written as JSON strings: dates and times in ISO form (or their `format`), periods, and types by name. Binary values are written as Base64 text (`"aGk="`), or as hexadecimal when their metadata has `base: "16"`; ranges are written as arrays. A function cannot be written.

By default the writer indents with two spaces. There is no newline after the last character.

### Writer properties

| Property | Values | Default | Meaning |
| --- | --- | --- | --- |
| `indent` | Boolean | `true` | Pretty-print with two-space indentation. `false` writes everything on one line. |
| `skipNullOn` | `"arrays"`, `"objects"`, `"everywhere"` | none | Leave out null array items, object entries whose value is null, or both. |
| `duplicateKeyAsArray` | Boolean | `false` | Write a key that occurs several times in one object once, with an array of all its values. |
| `writeAttributes` | Boolean | `false` | Write XML attributes of a key as `"@name"` members and the element text as `"__text"`. |
| `encoding` | charset name | `UTF-8` | The character encoding of the output. A character it cannot represent is written as a `\uXXXX` escape, so nothing is lost. |
| `deferred` | Boolean | `false` | On the command line, write the output while the input is still being read, when the script streams. |

```lina title="compact.lina" test="compact"
output application/json indent=false, skipNullOn="everywhere", duplicateKeyAsArray=true
---
{ sku: "A-001", tag: "new", tag: "sale", note: null, sizes: [1, null, 3] }
```

```json title="Output" test="compact" output
{"sku":"A-001","tag":["new","sale"],"sizes":[1,3]}
```

Compact output has no spaces between tokens.

### Writing XML attributes as JSON

Data that came from XML carries attributes on its keys. With `writeAttributes=true` they appear in the JSON:

```xml title="part.xml" test="attrs" input
<part id="P-9" unit="kg">4.2</part>
```

```lina title="attributes.lina" test="attrs"
output application/json writeAttributes=true
---
payload
```

```json title="Output" test="attrs" output
{
  "part": {
    "@id": "P-9",
    "@unit": "kg",
    "__text": "4.2"
  }
}
```

## Reading JSON from a string

The `read` function parses JSON held in a string, for example a field that contains embedded JSON:

```json title="event.json" test="nested" input
{ "type": "order.created", "body": "{\"id\": \"A-17\", \"total\": 21}" }
```

```lina title="unwrap.lina" test="nested"
output application/json
---
read(payload.body, "application/json").total
```

```json title="Output" test="nested" output
21
```

`read` is strict: it rejects trailing commas, unclosed brackets and text after the value.

## Next steps

- [NDJSON](/lina/formats/ndjson/): one JSON document per line.
- [Values and types](/lina/guide/values-and-types/): the values a reader produces.
- [Data formats overview](/lina/formats/): how input and output formats are chosen.
