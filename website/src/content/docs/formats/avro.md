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

Avro is a compact binary format whose layout is described by a JSON schema. Lina reads Avro object container files (which carry their own schema) and single binary-encoded values (which need a schema), and writes container files. In the [playground](/lina/playground/), include the schema as a project file when the reader or writer needs it.

## The schema

The `schemaUrl` property names a schema file. In `input` and `output` directives it is looked up next to the script and in the module directories given with `--path`; in the `read` and `write` functions it is looked up in the module directories only. The examples on this page use this schema:

```json title="order.avsc" test="write" file="order.avsc"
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

Use each key once in a record or map. The writer reports `LR007` for a duplicate key.

The writer produces a container file with the `null` codec. An array is written as one value per item (unless the schema itself is an array), anything else as one value. A record field without a value takes its schema `default`, or null when its type allows null; otherwise it is an error. A value that does not fit the schema is an error that names where it is, such as `[0].status`. Values must already have the right type, as Lina never converts implicitly: a `string` field takes a String, not `5`; a `bytes` field a Binary; a `timestamp-millis` field a DateTime and a `local-timestamp-millis` field a LocalDateTime. Nothing is rounded or changed to fit: a `decimal` with more decimal places than its scale or more digits than its precision, and a `float` beyond its range, are errors. The same value and schema always produce the same bytes.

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

Run it with `-o orders.avro` to keep the binary output in a file. The schema is the `order.avsc` above, saved next to the script.

This round trip writes two orders with the schema and reads them back, which shows how values come out of Avro:

```json title="order.avsc (the same schema)" test="roundtrip" file="order.avsc"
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
- [Streaming](/lina/guide/streaming/)
- [Data formats overview](/lina/formats/)
