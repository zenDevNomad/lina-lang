---
title: Data formats
description: The formats Lina reads and writes, how a script chooses them, and how to pass reader and writer properties.
sidebar:
  order: 0
  label: Overview
---

Lina reads every format into the same kinds of values and writes any format from them. The header of a script names the formats and the body works on the values, so one script can read XML and write CSV.

## Supported formats

| Format | Media type | Short name | File extensions | Streams |
| --- | --- | --- | --- | --- |
| [JSON](/lina/formats/json/) | `application/json` | `json` | `.json` | yes |
| [XML](/lina/formats/xml/) | `application/xml` | `xml` | `.xml` | yes |
| [CSV](/lina/formats/csv/) | `application/csv` | `csv` | `.csv` | yes |
| [YAML](/lina/formats/yaml/) | `application/yaml` | `yaml` | `.yaml`, `.yml` | |
| [NDJSON](/lina/formats/ndjson/) | `application/x-ndjson` | `ndjson` | `.ndjson`, `.jsonl` | yes |
| [Plain text](/lina/formats/text/) | `text/plain` | `text` | `.txt` | |
| [Binary](/lina/formats/binary/) | `application/octet-stream` | `binary` | `.bin` | |
| [Excel](/lina/formats/excel/) | `application/xlsx` | `excel` | `.xlsx` | |
| [Avro](/lina/formats/avro/) | `application/avro` | `avro` | `.avro` | yes |
| [Protobuf](/lina/formats/protobuf/) | `application/protobuf` | `protobuf` | `.protobuf` | |
| [Java properties](/lina/formats/properties/) | `text/x-java-properties` | `properties` | `.properties` | |
| [URL-encoded forms](/lina/formats/url-encoded/) | `application/x-www-form-urlencoded` | `urlencoded` | `.urlencoded` | |
| [Multipart](/lina/formats/multipart/) | `multipart/form-data` | `multipart` | `.multipart` | |
| [Flat files and copybooks](/lina/formats/flat-files/) | `application/flatfile` | `flatfile` | | yes |
| [Lina literals](/lina/formats/lina-literals/) | `application/lina` | `lina` | `.lina` | |

You can write the short name wherever a media type is expected. Matching ignores case. Each format page lists the other media types the format accepts, such as `application/hal+json` for JSON. The command line and the [playground](/lina/playground/) support all of these formats.

## Choosing the input format

For each input, Lina picks the format by the first rule that applies:

1. The script's `input` directive for that input.
2. Otherwise, on the command line, the file extension: `-i payload=orders.csv` reads CSV.
3. Standard input (`-i payload=-`) is JSON unless `--stdin-format` names another format, such as `--stdin-format xml`.

An input with an unknown extension and no directive is an error. Declare its format in the header with `format`, followed by the media type and any reader properties:

```text title="prices.data" test="directive" input
sku|price
A-001|4.50
B-114|12.00
```

```lina title="prices.lina" test="directive"
input payload: Any format application/csv separator="|"
output application/json
---
payload map (row) -> { sku: row.sku, price: row.price as Number }
```

```json title="Output" test="directive" output
[
  {
    "sku": "A-001",
    "price": 4.5
  },
  {
    "sku": "B-114",
    "price": 12
  }
]
```

The part before `format` is the input's type. `Any` accepts anything; a more precise type lets Lina check the data and the script, as described in [Types and schemas](/lina/guide/types-and-schemas/). When you only need the format, the short form `input payload application/csv separator="|"` does the same.

## Choosing the output format

The `output` directive names the output format and its writer properties. Without it, the output is JSON.

```json title="orders.json" test="output" input
[{ "id": "A-17", "total": 21 }, { "id": "A-18", "total": 13 }]
```

```lina title="to-csv.lina" test="output"
output application/csv separator=";", header=false
---
payload
```

```csv title="Output" test="output" output
A-17;21
A-18;13
```

## Properties

Properties follow the media type as `name=value` pairs, separated by commas or spaces. Values are literals: `true`, `false`, numbers, or quoted strings with the usual escapes such as `"\t"`. Each format page lists the reader and writer properties it accepts. An unknown property, or a value of the wrong type, is an error that lists the valid properties:

```lina title="typo.lina" test="unknown"
output application/json indnet=false
---
{ ok: true }
```

```text test="unknown" error
unknown writer property `indnet` for JSON; known properties are
```

The `read` and `write` functions take the same properties as an object, so their values may be computed:

```lina title="compact.lina" test="write-fn"
output application/json
var pretty = false
---
{ body: write({ id: "A-17", total: 21 }, "application/json", { indent: pretty }) }
```

```json title="Output" test="write-fn" output
{
  "body": "{\"id\":\"A-17\",\"total\":21}"
}
```

## Character encodings

Lina reads and writes text as UTF-8 unless you say otherwise. The `encoding` property names another charset, such as `UTF-16`, `ISO-8859-1` or `windows-1252`:

- **Writing:** every text format except multipart and Lina literals has the property.
- **Reading:** CSV, plain text, XML, URL-encoded forms and flat files have it. XML also detects its encoding from the byte order mark or the XML declaration, and multipart uses the `charset` of each part.

A UTF-8 byte order mark at the start of a JSON, NDJSON, YAML, properties or URL-encoded input is skipped. CSV, plain text and XML also recognize UTF-16 and UTF-32 byte order marks and read the input in that encoding. Input that is not valid in its encoding is an error.

Values read from an input carry metadata about where they came from: `mediaType`, `encoding`, and `raw`, the original bytes. See [Metadata](/lina/guide/metadata/).

## Next steps

- [JSON](/lina/formats/json/), [XML](/lina/formats/xml/) and [CSV](/lina/formats/csv/), the most common formats.
- [Streaming](/lina/guide/streaming/): which formats and scripts process large inputs record by record.
- [Command line](/lina/tools/cli/): `-i`, `--stdin-format` and `-o`.
