---
title: Protobuf
description: Read and write Protocol Buffers messages with Lina, using a compiled descriptor set.
sidebar:
  order: 10
---

| | |
| --- | --- |
| Media type | `application/protobuf` (also `application/x-protobuf`, `application/vnd.google.protobuf`) |
| Short name | `protobuf` |
| File extension | `.protobuf` |

The input or output is one message in the Protobuf binary wire format.

## Descriptors

Lina does not read `.proto` files directly. It needs a compiled descriptor set, which `protoc` writes:

```sh
protoc --include_imports --descriptor_set_out=shop.desc shop.proto
```

Two properties are required on both sides: `descriptorUrl` names the descriptor file and `messageType` the full name of the message. Like other schema files, the descriptor is looked up next to the script and in the `--path` directories for `input` and `output` directives, and in the `--path` directories for `read` and `write`. The examples below use this message definition:

```text title="shop.proto"
syntax = "proto3";
package shop;
import "google/protobuf/timestamp.proto";

enum Status { STATUS_UNKNOWN = 0; NEW = 1; PAID = 2; }

message Line {
  string sku = 1;
  int32 quantity = 2;
  double price = 3;
}

message Order {
  int64 id = 1;
  string customer = 2;
  Status status = 3;
  repeated Line lines = 4;
  google.protobuf.Timestamp placed = 7;
  bool rush = 17;
}
```

## Reading messages

A message becomes an object of its fields in declaration order:

- Fields that are not on the wire are left out. In proto3 that includes fields at their default value (`0`, `""`, `false`).
- Repeated fields are arrays, map fields are objects, nested messages are objects.
- Enums give the name of their value; an unknown number stays a number.
- 64-bit integers are exact Numbers, `bytes` fields are Binary.
- Well-known types read as what they stand for: `Timestamp` as a DateTime in UTC, `Duration` as a Period, wrapper types as their value, `Struct` and `Value` as objects and values.
- A singular scalar keeps its last value. When a singular message arrives in parts, Lina combines its fields and appends repeated items. Switching to a different `oneof` member clears the previous member.
- A map key keeps its last value at its first position. This also applies to `Struct`.
- Fields the descriptor does not know are skipped. A known field with an incompatible wire type is an error.

```lina title="order-from-protobuf.lina"
input payload: Any format application/protobuf descriptorUrl="shop.desc", messageType="shop.Order"
output application/json
---
{
  order: payload.id,
  items: sum(payload.lines map (line) -> line.quantity)
}
```

### Reader properties

| Property | Values | Default | Meaning |
| --- | --- | --- | --- |
| `descriptorUrl` | path | | The compiled descriptor set. Required. |
| `messageType` | String | | The full message name, such as `shop.Order`. Required. |

## Writing messages

An object is written as one message. Its keys are the names of the message's fields:

- Values must already have the type of their field. Numeric fields take Numbers (whole numbers in range for integer fields), `string` fields Strings, `bool` fields Booleans, `bytes` fields Binaries and map fields objects. `"5"` for an `int64` field is an error. An enum takes its name or number.
- Null values are not written. Neither are proto3 fields at their default value, unless the field is `optional` or part of a `oneof`.
- A key that is not a field of the message is an error. So is a key that occurs twice in a map, or a field that is set twice (`LR007`).

This round trip writes an order and reads it back with the descriptor compiled from `shop.proto` above:

```lina title="round-trip.lina"
output application/json
var options = { descriptorUrl: "shop.desc", messageType: "shop.Order" }
var order = {
  id: 1042,
  customer: "Ada",
  status: "PAID",
  lines: [{ sku: "A-001", quantity: 2, price: 4.5 }],
  placed: "2024-05-02T08:30:00Z" as DateTime,
  rush: false
}
---
read(write(order, "application/protobuf", options), "application/protobuf", options)
```

```sh
lina run --path . -f round-trip.lina
```

```json title="Output"
{
  "id": 1042,
  "customer": "Ada",
  "status": "PAID",
  "lines": [
    {
      "sku": "A-001",
      "quantity": 2,
      "price": 4.5
    }
  ],
  "placed": "2024-05-02T08:30:00Z"
}
```

`rush: false` is the proto3 default, so it is not written and does not come back.

### Writer properties

| Property | Values | Default | Meaning |
| --- | --- | --- | --- |
| `descriptorUrl` | path | | The compiled descriptor set. Required. |
| `messageType` | String | | The full message name. Required. |

## Next steps

- [Avro](/lina/formats/avro/): schema-based binary records with container files.
- [Numbers, dates and periods](/lina/guide/numbers-dates-periods/): the DateTime and Period values well-known types become.
- [Data formats overview](/lina/formats/): how input and output formats are chosen.
