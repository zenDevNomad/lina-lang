---
title: Validate input against a schema
description: Use a JSON Schema as the contract of an input, so bad data is rejected before the mapping runs and mistakes in the script are caught before deployment.
sidebar:
  order: 11
---

## Problem

Orders come from many partners, and some send malformed data. You already have a JSON Schema for orders and want Lina to enforce it, both on the incoming data and on your own script.

## Solution

Keep the schema next to the script and declare it as the contract of `payload`:

```json title="order.schema.json" test="valid" file="order.schema.json"
{
  "type": "object",
  "required": ["orderId", "items"],
  "properties": {
    "orderId": { "type": "string" },
    "express": { "type": "boolean" },
    "items": {
      "type": "array",
      "items": {
        "type": "object",
        "required": ["sku", "qty"],
        "properties": {
          "sku": { "type": "string" },
          "qty": { "type": "integer", "minimum": 1 }
        }
      }
    }
  }
}
```

```lina title="units.lina" test="valid"
schema Order from "./order.schema.json" format application/json
input payload schema Order
output application/json
---
{
  id: payload.orderId,
  units: sum(payload.items map (item) -> item.qty)
}
```

A valid order runs as usual:

```json title="order.json" test="valid" input
{ "orderId": "SO-1001", "items": [{ "sku": "BOLT-M8", "qty": 200 }, { "sku": "NUT-M8", "qty": 150 }] }
```

```json title="Output" test="valid" output
{
  "id": "SO-1001",
  "units": 350
}
```

An order that breaks the contract is rejected before the body runs, with the path to the bad value:

```json title="order.schema.json" test="invalid" file="order.schema.json"
{
  "type": "object",
  "required": ["orderId", "items"],
  "properties": {
    "orderId": { "type": "string" },
    "items": {
      "type": "array",
      "items": {
        "type": "object",
        "properties": { "sku": { "type": "string" }, "qty": { "type": "integer" } }
      }
    }
  }
}
```

```lina title="units.lina" test="invalid"
schema Order from "./order.schema.json" format application/json
input payload schema Order
output application/json
---
sum(payload.items map (item) -> item.qty)
```

```json title="bad-order.json" test="invalid" input
{ "orderId": "SO-1002", "items": [{ "sku": "BOLT-M8", "qty": "lots" }] }
```

```text title="Error" test="invalid" error
error[LI006]: the input `payload` failed input validation: at `.items[0].qty`: expected Number, got "lots"
```

The command exits with code 3, the code for bad input, so a pipeline can tell bad data from a broken script.

## How it works

- `schema Order from "./order.schema.json" format application/json` turns the JSON Schema into a Lina type named `Order`. The path is relative to the script.
- `input payload schema Order` makes that type the contract of the input. Lina checks the data against it when the input is read.
- Because the type is known, the checker can also test the script itself. Run `lina check` in CI to catch mistakes before any data arrives.

## Catch mistakes in the script

With a declared type, an operation that cannot work for every allowed value is an error. Here `express` is optional and a boolean, so adding `1` to it is refused:

```json title="order.schema.json" test="check" file="order.schema.json"
{
  "type": "object",
  "required": ["orderId"],
  "properties": {
    "orderId": { "type": "string" },
    "express": { "type": "boolean" }
  }
}
```

```lina title="priority.lina" test="check" cmd="check"
schema Order from "./order.schema.json" format application/json
input payload schema Order
output application/json
---
{
  id: payload.orderId,
  priority: payload.express + 1
}
```

```text title="lina check priority.lina" test="check" error
error[LC017]: `+` cannot be applied to `Boolean | Null` and `1`: it fails for `Boolean` and `1`
```

Selecting a field the schema does not declare, such as a misspelled `payload.orderID`, gives the warning `LC019`. `lina analyze --strict` turns such warnings into errors.

## Variations

- **OpenAPI:** point at a component schema with a JSON Pointer: `schema Customer from "./api.yaml#/components/schemas/Customer" format application/json`.
- **XML:** an XSD works the same way: `schema Invoice from "./invoice.xsd" format application/xml`.
- **Inline types:** for small contracts, write the type in the script: `input payload: { orderId: String, items: Array<{ sku: String, qty: Number }> }`.

## Related

- [Types and schemas](/lina/guide/types-and-schemas/)
- [Errors and debugging](/lina/guide/errors-and-debugging/)
- [Error codes](/lina/reference/error-codes/)
- [Command line](/lina/tools/cli/) for `lina check` and exit codes
