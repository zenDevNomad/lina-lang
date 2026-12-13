---
title: Pivot rows and columns
description: Turn long rows into a wide table with one column per category, and unpivot a wide table back into rows.
sidebar:
  order: 6
---

## Problem

A sales feed has one row per month and product. A spreadsheet report needs one row per month with a column per product.

## Solution

```json title="units.json" test="pivot" input
[
  { "month": "2025-01", "product": "espresso", "units": 410 },
  { "month": "2025-01", "product": "filter", "units": 220 },
  { "month": "2025-02", "product": "espresso", "units": 385 },
  { "month": "2025-02", "product": "filter", "units": 260 },
  { "month": "2025-02", "product": "decaf", "units": 40 }
]
```

```lina title="pivot.lina" test="pivot"
output application/csv
var products = payload map ((row) -> row.product) distinctBy ((product) -> product)
---
payload groupBy ((row) -> row.month) pluck (rows, month) -> {
  month: month,
  (products map (product) -> {
    (product): (rows firstWith ((row) -> row.product == product)).units ?? 0
  })
}
```

```csv title="Output" test="pivot" output
month,espresso,filter,decaf
2025-01,410,220,0
2025-02,385,260,40
```

## How it works

- `products` collects every product name once, in order of first appearance. They become the columns.
- `groupBy` makes one group per month, and `pluck` turns each group into one output row.
- Inside the row, `(products map …)` is a spread: the array of one-field objects that `map` returns is merged into the row, giving one column per product.
- `firstWith` finds the row for that product in the month, and `?? 0` fills the gap when a month has no sales for it. Every row therefore has the same columns, which CSV needs.

## Variations

### Unpivot: columns back to rows

To go the other way, turn every column except the key into its own row. `row -- "month"` removes the key column, and `pluck` calls a lambda with each remaining value and its key:

```csv title="wide.csv" test="unpivot" input
month,espresso,filter
2025-01,410,220
2025-02,385,260
```

```lina title="unpivot.lina" test="unpivot"
output application/json
---
payload flatMap (row) ->
  (row -- "month") pluck (units, product) -> {
    month: row.month,
    product: product,
    units: units as Number
  }
```

```json title="Output" test="unpivot" output
[
  {
    "month": "2025-01",
    "product": "espresso",
    "units": 410
  },
  {
    "month": "2025-01",
    "product": "filter",
    "units": 220
  },
  {
    "month": "2025-02",
    "product": "espresso",
    "units": 385
  },
  {
    "month": "2025-02",
    "product": "filter",
    "units": 260
  }
]
```

CSV cells are always read as strings, so `as Number` turns the counts back into numbers.

## Related

- [Group and aggregate records](/lina/cookbook/group-and-aggregate/)
- [CSV](/lina/formats/csv/)
- [Objects and arrays](/lina/guide/objects-and-arrays/)
- [`pluck`](/lina/reference/stdlib/lina-core/#pluck) and [`firstWith`](/lina/reference/stdlib/lina-core-arrays/#firstwith)
