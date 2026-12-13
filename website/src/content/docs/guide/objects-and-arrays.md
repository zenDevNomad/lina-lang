---
title: Objects and arrays
description: Build and reshape objects, update nested fields, and transform, group, sort and join arrays.
sidebar:
  order: 10
---

Most transformations take an object or an array apart and build a new one. This page collects the tools for that: object literals with computed and conditional fields, targeted updates, and the array functions you use every day.

## Building objects

Besides plain `key: value` fields, an object literal can have:

- a **dynamic key** in parentheses, `(expression): value`, whose expression must give a String (or a Key), or a template key, `` `line-${n}`: value ``; for a number key write `` (`${n}`): value `` or `(n as String): value`;
- a **spread**, `(other)` on its own, which copies in all fields of another object (or of an array of objects);
- a **conditional field**, `(key: value) if condition`, which is left out when the condition is false.

```lina test="build"
output application/json
var column = "sku"
var defaults = { currency: "EUR", status: "open" }
var express = true
---
{
  (column): "P-100",
  `line-${2}`: true,
  (defaults),
  (rush: "yes") if express,
  (gift: "no") if !express
}
```

```json title="Output" test="build" output
{
  "sku": "P-100",
  "line-2": true,
  "currency": "EUR",
  "status": "open",
  "rush": "yes"
}
```

Objects keep their fields in the order you write them, and a key may appear more than once. That matters for `++`: `{ status: "open" } ++ { status: "closed" }` holds **both** fields. To replace a field, use `with` or remove it first with `--`.

## Changing nested fields

`with { path: value }` sets fields by path and creates whatever is missing on the way. `update { … }` is the more powerful form: each case names a path, can bind the current value (`name at .path`), can apply only when a condition holds, and can reach into every array item with `[*]`. The cases apply one after the other, so a later case sees what the earlier ones changed.

```json title="order.json" test="update" input
{
  "id": 7,
  "customer": { "name": "Ada", "address": { "city": "Leeds" } },
  "lines": [{ "sku": "P1", "qty": 2 }, { "sku": "P2", "qty": 0 }],
  "status": "pending"
}
```

```lina test="update"
output application/json
---
{
  moved: payload with { customer.address.city: "York", note: "checked" },
  queued: payload update {
    s at .status if s == "pending" -> "queued",
    q at .lines[*].qty -> max([q, 1])
  }
}
```

```json title="Output" test="update" output
{
  "moved": {
    "id": 7,
    "customer": {
      "name": "Ada",
      "address": {
        "city": "York"
      }
    },
    "lines": [
      {
        "sku": "P1",
        "qty": 2
      },
      {
        "sku": "P2",
        "qty": 0
      }
    ],
    "status": "pending",
    "note": "checked"
  },
  "queued": {
    "id": 7,
    "customer": {
      "name": "Ada",
      "address": {
        "city": "Leeds"
      }
    },
    "lines": [
      {
        "sku": "P1",
        "qty": 2
      },
      {
        "sku": "P2",
        "qty": 1
      }
    ],
    "status": "queued"
  }
}
```

A path ending in `!` (`.note! -> "new"`) creates the field when it is missing; without `!`, a case whose path does not exist changes nothing.

## Working with the fields of an object

| Expression | Result |
| --- | --- |
| `{ a: 1, b: 2 } mapObject (value, key) -> { (upper(key)): value * 10 }` | `{ "A": 10, "B": 20 }` |
| `{ a: 1, b: null, c: 3 } filterObject (value) -> value != null` | `{ "a": 1, "c": 3 }` |
| `{ a: 1, b: 2 } pluck (value, key) -> [key, value]` | `[["a", 1], ["b", 2]]` |
| `keysOf({ a: 1, b: 2 })` | `["a", "b"]` |
| `valuesOf({ a: 1, b: 2 })` | `[1, 2]` |
| `{ id: 7, status: "open" } -- ["status"]` | `{ "id": 7 }` |

`mapObject` returns an object built from the objects its lambda returns; `pluck` returns an array. `entriesOf` gives `{ key, value, attributes }` records, and `pick`, `omit`, `mapValues`, `deepMerge` and `fromEntries` are in [`lina::Prelude`](/lina/reference/stdlib/lina-prelude/).

## Conditional array items

`(item) if condition` in an array literal keeps the item only when the condition is true, the same form as a conditional field. The item is not computed otherwise:

```lina test="conditional-items"
output application/json indent=false
var order = { express: true, giftWrap: false }
---
["base", ("express") if order.express, ("gift wrap") if order.giftWrap]
```

```json title="Output" test="conditional-items" output
["base","express"]
```

## Transforming arrays

`map`, `filter` and `flatMap` are written between the array and a lambda. The lambda may take a second parameter, the index. Because a lambda body runs as far right as it can, wrap each lambda in parentheses when you chain steps:

```lina test="pipeline"
output application/json
var sales = [
  { region: "north", rep: "Ada", amount: 120 },
  { region: "south", rep: "Bo", amount: 75.5 },
  { region: "north", rep: "Cy", amount: 30 }
]
---
sales
  filter ((sale) -> sale.amount > 50)
  map ((sale, index) -> `${index + 1}. ${sale.rep}: ${sale.amount}`)
```

```json title="Output" test="pipeline" output
[
  "1. Ada: 120",
  "2. Bo: 75.5"
]
```

The same steps read shorter with `$`, the item, and `$$`, its index. A shorthand operand ends at the next operator, so a chain needs no parentheses:

```lina test="pipeline-dollar"
output application/json
var sales = [
  { region: "north", rep: "Ada", amount: 120 },
  { region: "south", rep: "Bo", amount: 75.5 },
  { region: "north", rep: "Cy", amount: 30 }
]
---
{
  report: sales filter $.amount > 50 map "$($$ + 1). $($.rep): $($.amount)",
  byRegion: sales groupBy $.region mapObject ($$): sum($ map $.amount),
  top: (sales maxBy $.amount).rep
}
```

```json title="Output" test="pipeline-dollar" output
{
  "report": [
    "1. Ada: 120",
    "2. Bo: 75.5"
  ],
  "byRegion": {
    "north": 150,
    "south": 75.5
  },
  "top": "Ada"
}
```

In `mapObject`, `$` is the value and `$$` the key; `($$): …` without braces is an object of that one field. See [Shorthand lambdas](/lina/guide/variables-and-functions/#shorthand-lambdas-with-) for the rules.

## Sorting, grouping and aggregating

```lina test="aggregate"
output application/json
var sales = [
  { region: "north", rep: "Ada", amount: 120 },
  { region: "south", rep: "Bo", amount: 75.5 },
  { region: "north", rep: "Cy", amount: 30 },
  { region: "south", rep: "Bo", amount: 10 }
]
---
{
  biggestFirst: (sales orderBy (sale) -> -sale.amount) map (sale) -> sale.amount,
  reps: (sales distinctBy (sale) -> sale.rep) map (sale) -> sale.rep,
  byRegion: sales groupBy ((sale) -> sale.region) mapObject ((rows, region) -> {
    (region): sum(rows map (row) -> row.amount)
  }),
  total: sales reduce (sale, running = 0) -> running + sale.amount,
  anyLarge: sales some (sale) -> sale.amount > 100,
  top: (sales maxBy (sale) -> sale.amount).rep
}
```

```json title="Output" test="aggregate" output
{
  "biggestFirst": [
    120,
    75.5,
    30,
    10
  ],
  "reps": [
    "Ada",
    "Bo",
    "Cy"
  ],
  "byRegion": {
    "north": 150,
    "south": 85.5
  },
  "total": 235.5,
  "anyLarge": true,
  "top": "Ada"
}
```

`groupBy` returns an object whose keys are the group names, in the order the groups first appear. `reduce` takes the item and an accumulator whose default value is the starting point.

Other array functions you will meet often:

| Expression | Result |
| --- | --- |
| `flatten([[1, 2], [3], []])` | `[1, 2, 3]` |
| `zip(["a", "b"], [1, 2])` | `[["a", 1], ["b", 2]]` |
| `partition([1, 2, 3, 4, 5], (n) -> isEven(n))` | `{ "success": [2, 4], "failure": [1, 3, 5] }` |
| `[1, 2, 3, 4][-2 to -1]` | `[3, 4]` |
| `take([1, 2, 3, 4], 2)` | `[1, 2]` |
| `distinct([1, 2, 2, 3])` | `[1, 2, 3]` |
| `[1, 2] ++ [3]`, `[1, 2, 3] -- [2]` | `[1, 2, 3]`, `[1, 3]` |
| `[1, 2] contains 2` | `true` |

## Joining two arrays

`join` pairs the items of two arrays whose keys are equal; `leftJoin` also keeps the left items without a partner. Each result has the left item under `l` and the right one under `r`:

```lina test="join"
output application/json
var orders = [{ id: "A-1", customerId: 1 }, { id: "A-2", customerId: 3 }]
var customers = [{ id: 1, name: "Ada" }, { id: 2, name: "Grace" }]
---
leftJoin(orders, customers, (order) -> order.customerId, (customer) -> customer.id)
  map (pair) -> { order: pair.l.id, customer: pair.r.name ?? "unknown" }
```

```json title="Output" test="join" output
[
  {
    "order": "A-1",
    "customer": "Ada"
  },
  {
    "order": "A-2",
    "customer": "unknown"
  }
]
```

`outerJoin` keeps unmatched items from both sides. These and `sumBy`, `countBy`, `splitAt`, `indexWhere` and more are in [`lina::core::Arrays`](/lina/reference/stdlib/lina-core-arrays/).

## Next steps

- [Modules](/lina/guide/modules/): put reusable functions in their own files.
- [Selectors](/lina/guide/selectors/): read deeply nested values.
- The [cookbook](/lina/cookbook/) has recipes for grouping, pivoting, deduplicating and joining.
