---
title: Deduplicate records
description: Remove duplicate values or records, keep the first or the latest record per key, and find the duplicates.
sidebar:
  order: 5
---

## Problem

A sign-up export contains the same person several times, sometimes with different capitalisation of the e-mail address. You want one record per address.

## Solution

```json title="signups.json" test="dedupe" input
[
  { "email": "lea.brandt@example.org", "source": "newsletter" },
  { "email": "kofi@example.net", "source": "webinar" },
  { "email": "Lea.Brandt@example.org", "source": "trade-fair" },
  { "email": "kofi@example.net", "source": "newsletter" }
]
```

```lina title="dedupe.lina" test="dedupe"
output application/json
---
payload distinctBy (signup) -> lower(signup.email)
```

```json title="Output" test="dedupe" output
[
  {
    "email": "lea.brandt@example.org",
    "source": "newsletter"
  },
  {
    "email": "kofi@example.net",
    "source": "webinar"
  }
]
```

## How it works

- `distinctBy` keeps the first item for each distinct value the lambda returns and drops the rest. The order of the kept items does not change.
- The lambda decides what "the same" means: here the lower-cased address, so differences in case do not count.

## Variations

### Distinct plain values

For arrays of plain values, `distinct` compares the values themselves:

```lina title="distinct.lina" test="distinct"
output application/json
---
distinct(["red", "green", "red", "blue", "green"])
```

```json title="Output" test="distinct" output
[
  "red",
  "green",
  "blue"
]
```

### Keep the latest record per key

To keep the newest record instead of the first, sort the newest to the front before deduplicating. ISO dates compare correctly as text:

```json title="prices.json" test="latest" input
[
  { "sku": "TEA-01", "price": 4.2, "validFrom": "2025-01-01" },
  { "sku": "TEA-02", "price": 6.5, "validFrom": "2025-01-01" },
  { "sku": "TEA-01", "price": 4.6, "validFrom": "2025-07-01" }
]
```

```lina title="latest.lina" test="latest"
output application/json
var newestFirst = (payload orderBy ((row) -> row.validFrom))[-1 to 0]
---
newestFirst distinctBy ((row) -> row.sku)
```

```json title="Output" test="latest" output
[
  {
    "sku": "TEA-01",
    "price": 4.6,
    "validFrom": "2025-07-01"
  },
  {
    "sku": "TEA-02",
    "price": 6.5,
    "validFrom": "2025-01-01"
  }
]
```

`orderBy` sorts in ascending order; the range index `[-1 to 0]` then reads the array from the last item back to the first.

### List the duplicates

Group by the key and keep the groups with more than one member:

```json title="signups.json" test="dupes" input
[
  { "email": "lea.brandt@example.org" },
  { "email": "kofi@example.net" },
  { "email": "Lea.Brandt@example.org" }
]
```

```lina title="dupes.lina" test="dupes"
output application/json
---
payload groupBy ((signup) -> lower(signup.email)) filterObject (group) -> sizeOf(group) > 1
```

```json title="Output" test="dupes" output
{
  "lea.brandt@example.org": [
    {
      "email": "lea.brandt@example.org"
    },
    {
      "email": "Lea.Brandt@example.org"
    }
  ]
}
```

## Related

- [Group and aggregate records](/lina/cookbook/group-and-aggregate/)
- [`distinctBy`](/lina/reference/stdlib/lina-core/#distinctby) and [`distinct`](/lina/reference/stdlib/lina-prelude/#distinct)
- [Objects and arrays](/lina/guide/objects-and-arrays/)
