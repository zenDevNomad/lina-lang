---
title: Group and aggregate records
description: Group sales by a field and compute counts, sums, averages and extremes per group.
sidebar:
  order: 3
---

## Problem

You have a list of sales and need a summary per region: how many sales, the revenue, the average ticket and the largest sale.

## Solution

```json title="sales.json" test="summary" input
[
  { "id": 1, "region": "north", "rep": "Aiko", "amount": 1200 },
  { "id": 2, "region": "south", "rep": "Bruno", "amount": 340.5 },
  { "id": 3, "region": "north", "rep": "Chloé", "amount": 860 },
  { "id": 4, "region": "west", "rep": "Dario", "amount": 99.9 },
  { "id": 5, "region": "south", "rep": "Bruno", "amount": 1500 }
]
```

```lina title="summary.lina" test="summary"
output application/json
var byRegion = payload groupBy (sale) -> sale.region
---
byRegion pluck (sales, region) -> {
  region: region,
  count: sizeOf(sales),
  revenue: sum(sales map (sale) -> sale.amount),
  average: avg(sales map (sale) -> sale.amount),
  largest: (sales maxBy (sale) -> sale.amount).id
}
```

```json title="Output" test="summary" output
[
  {
    "region": "north",
    "count": 2,
    "revenue": 2060,
    "average": 1030,
    "largest": 1
  },
  {
    "region": "south",
    "count": 2,
    "revenue": 1840.5,
    "average": 920.25,
    "largest": 5
  },
  {
    "region": "west",
    "count": 1,
    "revenue": 99.9,
    "average": 99.9,
    "largest": 4
  }
]
```

## How it works

- `groupBy` returns an object: one key per distinct region, each holding the array of sales in that region, in order of first appearance.
- `pluck` turns an object back into an array by calling the lambda with each value and its key.
- `sizeOf`, `sum`, `avg` and `maxBy` aggregate each group. Numbers are exact decimals, so `340.5 + 1500` is exactly `1840.5`.

## Variations

### Count by a key

`countBy` from `lina::core::Arrays` counts the items that satisfy a predicate. To count per key, group first and take the size of each group with `mapObject`:

```lina title="counts.lina" test="counts"
output application/json
var sales = [
  { rep: "Aiko" }, { rep: "Bruno" }, { rep: "Bruno" }, { rep: "Chloé" }, { rep: "Bruno" }
]
---
sales groupBy ((sale) -> sale.rep) mapObject (group, rep) -> { (rep): sizeOf(group) }
```

```json title="Output" test="counts" output
{
  "Aiko": 1,
  "Bruno": 3,
  "Chloé": 1
}
```

### Sort the summary

Put `orderBy` after the aggregation. Negating the number sorts in descending order:

```lina title="ranked.lina" test="ranked"
output application/json
var totals = [
  { region: "north", revenue: 2060 },
  { region: "south", revenue: 1840.5 },
  { region: "west", revenue: 99.9 },
  { region: "east", revenue: 3100 }
]
---
totals orderBy ((row) -> -row.revenue) map ((row) -> row.region)
```

```json title="Output" test="ranked" output
[
  "east",
  "north",
  "south",
  "west"
]
```

## Related

- [Objects and arrays](/lina/guide/objects-and-arrays/)
- [`groupBy`](/lina/reference/stdlib/lina-core/#groupby), [`pluck`](/lina/reference/stdlib/lina-core/#pluck) and [`maxBy`](/lina/reference/stdlib/lina-core/#maxby)
- [Pivot rows and columns](/lina/cookbook/pivot/)
- [Deduplicate records](/lina/cookbook/deduplicate/)
