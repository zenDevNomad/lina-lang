---
title: Merge objects deeply
description: Combine default settings with overrides, nested objects included, and understand how ++ treats duplicate keys.
sidebar:
  order: 4
---

## Problem

A service has default settings and a per-environment file that overrides some of them, including single fields inside nested objects. You want the effective configuration.

## Solution

```json title="defaults.json" test="deep" input
{
  "timeoutMs": 5000,
  "retry": { "attempts": 3, "backoffMs": 200 },
  "tags": ["base"]
}
```

```json title="production.json" test="deep" input="overrides"
{
  "retry": { "attempts": 5 },
  "tags": ["eu"],
  "region": "eu-central"
}
```

```lina title="effective.lina" test="deep"
output application/json
---
deepMerge(payload, overrides)
```

```json title="Output" test="deep" output
{
  "timeoutMs": 5000,
  "retry": {
    "backoffMs": 200,
    "attempts": 5
  },
  "tags": [
    "eu"
  ],
  "region": "eu-central"
}
```

```sh
lina run -f effective.lina -i payload=defaults.json -i overrides=production.json
```

## How it works

- `deepMerge` combines two objects key by key. Where both sides have an object, it merges those too; otherwise the override wins.
- Arrays are values like any other: `tags` from the override replaces the default list rather than being appended to it.
- Keys only the base has come first, followed by the keys of the override. That is why `backoffMs` precedes `attempts` in the result.

## Variations

### Shallow merge

`mergeWith` replaces whole top-level values, so `retry` loses its `backoffMs`:

```lina title="shallow.lina" test="shallow"
output application/json
var defaults = { timeoutMs: 5000, retry: { attempts: 3, backoffMs: 200 } }
---
mergeWith(defaults, { retry: { attempts: 5 } })
```

```json title="Output" test="shallow" output
{
  "timeoutMs": 5000,
  "retry": {
    "attempts": 5
  }
}
```

### Why not `++`?

`++` concatenates the fields of two objects without removing anything. Lina objects may hold the same key twice, so the result has two `retry` fields, and a selector returns the first:

```lina title="concat.lina" test="concat"
output application/json
var merged = { retry: 3, region: "us" } ++ { retry: 5 }
---
{ merged: merged, first: merged.retry, all: merged.*retry }
```

```json title="Output" test="concat" output
{
  "merged": {
    "retry": 3,
    "region": "us",
    "retry": 5
  },
  "first": 3,
  "all": [
    3,
    5
  ]
}
```

Use `++` to append fields you know are new, and `deepMerge` or `mergeWith` when the same key may appear on both sides.

## Related

- [Objects and arrays](/lina/guide/objects-and-arrays/)
- [Convert YAML configuration](/lina/cookbook/convert-yaml-config/)
- [`mergeWith`](/lina/reference/stdlib/lina-core-objects/#mergewith) and [`deepMerge`](/lina/reference/stdlib/lina-prelude/#deepmerge)
