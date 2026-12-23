---
title: Avro
description: Read and write Apache Avro data with Lina, using a schema file.
sidebar:
  order: 9
---

| | |
| --- | --- |
| Media type | `application/avro` (also `avro/binary`, `application/x-avro-binary`) |
| Short name | `avro` |
| File extension | `.avro` |

Avro is a compact binary format whose layout is described by a JSON schema. Lina reads container files, which carry their own schema, and single binary-encoded values, which need one. It writes container files.

## The schema

The `schemaUrl` property names a schema file. In `input` and `output` directives it is looked up next to the script and in the module directories given with `--path`; in the `read` and `write` functions it is looked up in the module directories only. The examples on this page use this schema:

```json title="order.avsc" test="write roundtrip" file="order.avsc"
{
  "type": "record",
  "name": "Order",
  "namespace": "shop",
  "fields": [
    {"name": "id", "type": "long"},
    {"name": "note", "type": ["null", "string"], "default": null},
    {"name": "status", "type": {"type": "enum", "name": "Status", "symbols": ["NEW", "PAID"]}},
    {"name": "amount", "type": {"type": "bytes", "logicalType": "decimal", "precision": 9, "scale": 2}},
    {"name": "placed", "type": {"type": "int", "logicalType": "date"}},
    {"name": "tags", "type": {"type": "array", "items": "string"}}
  ]
}
```

## Reading Avro

Input that starts with the container file marker is read as an array of all its values, decoded with the schema stored in the file. The `null`, `deflate` and `snappy` codecs are supported. Any other input is read as one binary-encoded value, which needs `schemaUrl`.

| Avro type | Lina value |
| --- | --- |
| `null`, `boolean` | Null, Boolean |
| `int`, `long`, `float`, `double` | Number |
| `string`, `enum` | String (an enum gives its symbol) |
| `bytes`, `fixed` | Binary |
| `record`, `map` | Object (record fields in schema order) |
| `array` | Array |
| union | the value of the branch that is present |
| `decimal` | Number with the schema's scale |
| `uuid` | String |
| `date` | Date |
| `time-millis`, `time-micros` | LocalTime |
| `timestamp-millis`, `timestamp-micros` | DateTime in UTC |
| `local-timestamp-millis`, `local-timestamp-micros` | LocalDateTime |

```lina title="orders-from-avro.lina"
input payload: Any format application/avro
output application/json
---
payload filter ((order) -> order.status == "PAID")
```

Container files stream: a `map` or `filter` pipeline over an Avro payload reads one block at a time. See [Streaming](/lina/guide/streaming/).

### Reader properties

| Property | Values | Default | Meaning |
| --- | --- | --- | --- |
| `schemaUrl` | path | | The schema for a single binary-encoded value. Container files use the schema they carry. |
| `streaming` | Boolean | `false` | Read the payload record by record when the script can stream. See [Streaming](/lina/guide/streaming/). |

## Writing Avro

The writer produces an uncompressed container file. An array is written as one value per item, unless the schema itself is an array; anything else is written as one value.

- **Types:** a value must already have the type of its field. A `string` field takes a String, not `5`; a `bytes` field takes a Binary, a `timestamp-millis` field a DateTime and a `local-timestamp-millis` field a LocalDateTime. The error for a value that does not fit names its place, such as `[0].status`.
- **Precision:** nothing is rounded. A `decimal` with more decimal places or digits than its schema allows, or a `float` out of range, is an error.
- **Missing fields:** a record field without a value takes its schema `default`, or null when its type allows null. Otherwise it is an error.
- **Repeated keys:** a key that occurs twice in a record or map is an error (`LR007`).

```json title="orders.json" test="write" input
[
  { "id": 7, "status": "NEW", "amount": 19.9, "placed": "2024-05-02", "tags": ["web"] }
]
```

```lina title="orders-to-avro.lina" test="write"
output application/avro schemaUrl="order.avsc"
---
payload map (order) -> {
  id: order.id,
  status: order.status,
  amount: order.amount,
  placed: order.placed as Date,
  tags: order.tags
}
```

Save `order.avsc` next to the script, and run it with `-o orders.avro` to write the binary output to a file.

This round trip writes two orders and reads them back:

```lina title="round-trip.lina" test="roundtrip" args="--path ."
output application/json
var orders = [
  { id: 1, status: "PAID", amount: 12.34, placed: "2024-03-05" as Date, tags: ["gift"] },
  { id: 2, note: "rush", status: "NEW", amount: 5, placed: "2024-03-06" as Date, tags: [] }
]
---
read(write(orders, "application/avro", { schemaUrl: "order.avsc" }), "application/avro")
```

```json title="Output" test="roundtrip" output
[
  {
    "id": 1,
    "note": null,
    "status": "PAID",
    "amount": 12.34,
    "placed": "2024-03-05",
    "tags": [
      "gift"
    ]
  },
  {
    "id": 2,
    "note": "rush",
    "status": "NEW",
    "amount": 5,
    "placed": "2024-03-06",
    "tags": []
  }
]
```

The first order has no `note`, so the field takes its default, null. `--path .` makes the script's directory a module directory, where `write` finds the schema.

### Writer properties

| Property | Values | Default | Meaning |
| --- | --- | --- | --- |
| `schemaUrl` | path | | The schema to write with. Required. |

## Next steps

- [Protobuf](/lina/formats/protobuf/): another schema-based binary format.
- [Streaming](/lina/guide/streaming/): process large files in constant memory.
- [Data formats overview](/lina/formats/): how input and output formats are chosen.
