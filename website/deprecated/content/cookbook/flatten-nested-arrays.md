---
title: Flatten nested arrays
description: Turn orders with line items into one flat row per line item, keeping fields from the parent record.
sidebar:
  order: 2
---

## Problem

Each order carries an array of line items, but the warehouse system wants one flat row per line, with the order number repeated on every row.

## Solution

```json title="orders.json" test="lines" input
[
  {
    "orderNo": "SO-1001",
    "warehouse": "HAM",
    "lines": [
      { "sku": "BOLT-M8", "qty": 200 },
      { "sku": "NUT-M8", "qty": 200 }
    ]
  },
  {
    "orderNo": "SO-1002",
    "warehouse": "MUC",
    "lines": [
      { "sku": "WASHER-8", "qty": 50 }
    ]
  }
]
```

```lina title="lines.lina" test="lines"
output application/json
---
payload flatMap (order) ->
  order.lines map (line) -> {
    orderNo: order.orderNo,
    warehouse: order.warehouse,
    sku: line.sku,
    qty: line.qty
  }
```

```json title="Output" test="lines" output
[
  {
    "orderNo": "SO-1001",
    "warehouse": "HAM",
    "sku": "BOLT-M8",
    "qty": 200
  },
  {
    "orderNo": "SO-1001",
    "warehouse": "HAM",
    "sku": "NUT-M8",
    "qty": 200
  },
  {
    "orderNo": "SO-1002",
    "warehouse": "MUC",
    "sku": "WASHER-8",
    "qty": 50
  }
]
```

## How it works

- `flatMap` maps each order to an array of rows and concatenates those arrays into one.
- The inner `map` runs inside the outer lambda, so it can still see `order`.
- With a plain `map` you would get an array of arrays, one per order.

## Variations

### Flatten arrays you already have

`flatten` removes one level of nesting from an array of arrays:

```lina title="flatten.lina" test="flatten"
output application/json
---
flatten([[1, 2], [3], [], [4, 5]])
```

```json title="Output" test="flatten" output
[
  1,
  2,
  3,
  4,
  5
]
```

### Collect values from every level

The descendant selector `..` finds a field at any depth. It is handy when the nesting is irregular:

```json title="catalog.json" test="descendants" input
{
  "category": "Fasteners",
  "items": [
    { "sku": "BOLT-M8", "variants": [{ "sku": "BOLT-M8-ZN" }, { "sku": "BOLT-M8-SS" }] },
    { "sku": "NUT-M8" }
  ]
}
```

```lina title="skus.lina" test="descendants"
output application/json
---
payload..sku
```

```json title="Output" test="descendants" output
[
  "BOLT-M8",
  "BOLT-M8-ZN",
  "BOLT-M8-SS",
  "NUT-M8"
]
```

## Related

- [Selectors](/lina/guide/selectors/)
- [Objects and arrays](/lina/guide/objects-and-arrays/)
- [`flatMap`](/lina/reference/stdlib/lina-core/#flatmap) and [`flatten`](/lina/reference/stdlib/lina-core/#flatten)
- [CSV to JSON and back](/lina/cookbook/csv-to-json-and-back/)
