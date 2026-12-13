---
title: Data formats
description: The formats Lina reads and writes, how a script chooses them, and how to pass reader and writer properties.
sidebar:
  order: 0
  label: Overview
---

Every format Lina knows reads into the same values (objects, arrays, strings, numbers, booleans, dates, binaries and null) and writes from them. That is why one script can read XML and write CSV: the body works on values, and the header decides the formats.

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

Wherever a media type is expected you can also write the short name. Matching ignores case. Some formats accept more types: any `*/json` or `+json` type is JSON, any `*/xml` or `+xml` type is XML, and any `*/csv` type is CSV. Each format page lists its aliases. The [playground](/lina/playground/) and the CLI support all 15 formats, including Excel, Avro and Protobuf. The playground displays binary output as Base64 and downloads it as bytes.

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

The part before `format` is the input's type. `Any` accepts anything; a more precise type lets the checker catch mistakes, as described in [Types and schemas](/lina/guide/types-and-schemas/). A directive wins over the file extension, so the same script works whatever the file is called.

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

Properties follow the media type as `name=value` pairs, separated by commas. Values are literals: `true`, `false`, numbers, or quoted strings with the usual escapes such as `"\t"`. Each format page lists the reader and writer properties it accepts. An unknown property, or a value of the wrong type, is an error that lists the valid properties:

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

Writers with an `encoding` property (JSON, XML, CSV, YAML, NDJSON, text, properties, URL-encoded, flat files) default to UTF-8 and accept the common charset names, such as `UTF-16`, `ISO-8859-1` and `windows-1252`. Readers expect UTF-8, except XML, which detects its encoding from the byte order mark and the XML declaration, and flat files, which have their own `encoding` property. JSON, CSV, NDJSON and YAML skip a leading UTF-8 byte order mark.

Values read from an input carry metadata about where they came from: `mediaType`, `encoding`, and `raw`, the original bytes. See [Metadata](/lina/guide/metadata/).

## Next steps

- [JSON](/lina/formats/json/), [XML](/lina/formats/xml/) and [CSV](/lina/formats/csv/), the most common formats.
- [Streaming](/lina/guide/streaming/): which formats and scripts process large inputs record by record.
- [Command line](/lina/tools/cli/): `-i`, `--stdin-format` and `-o`.
