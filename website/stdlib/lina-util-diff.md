---
module: lina::util::Diff
---

The module compares two values and reports each place where they differ,
which is useful in tests, for example to compare a mapping's output with
the output it is expected to give.

# Functions

## `diff`

Compares `actual` with `expected` and returns a `Diff`: `matches` is `true`
when the two values are equal, and `diffs` lists one entry per difference,
each with the expected value, the actual value and the path where they
differ. Values are compared by type as well as by content, so the number
`1` and the string `"1"` differ.

Objects are compared key by key in order: the same keys in another order
count as differences unless `diffConfig` sets `unordered: true`. Such a
difference names the key found in the expected key's place and says that
the expected key is at another position. Arrays are always compared item
by item in order.

### Parameters

| Name | Description |
| --- | --- |
| `actual` | The value to check. |
| `expected` | The value it should equal. |
| `diffConfig` | Options. `unordered: true` ignores the order of the keys of objects. Defaults to `{ unordered: false }`, which `null` also stands for. |
| `path` | The name of the root in the reported paths. Defaults to `"(root)"`. |

### Examples

A field with another value is reported with its path.

```lina
import Diff from "lina::util::Diff"
---
Diff.diff({ sku: "A1", qty: 2 }, { sku: "A1", qty: 3 })
```

```json output
{
  "matches": false,
  "diffs": [
    {
      "expected": "3",
      "actual": "2",
      "path": "(root).qty"
    }
  ]
}
```

With `unordered: true`, objects with the same fields in another order match.

```lina
import Diff from "lina::util::Diff"
---
Diff.diff({ a: 1, b: 2 }, { b: 2, a: 1 }, { unordered: true }).matches
```

```json output
true
```

A number and a string with the same digits differ. The last argument names
the root in the paths.

```lina
import Diff from "lina::util::Diff"
---
Diff.diff({ id: 1 }, { id: "1" }, {}, "order").diffs
```

```json output
[
  {
    "expected": "\"1\"",
    "actual": "1",
    "path": "order.id"
  }
]
```

In order, keys that are all there but in another order are reported as out
of place.

```lina
import Diff from "lina::util::Diff"
---
Diff.diff({ a: 1, b: 2 }, { b: 2, a: 1 }).diffs[0]
```

```json output
{
  "expected": "an entry of type Number",
  "actual": "the entry `b` in its place, and `a` at another position (with `unordered: true` the order does not count)",
  "path": "(root).a"
}
```

# Types

## `Diff`

Read `matches` for a Boolean answer. When it is false, inspect `diffs`.
Each entry identifies the `path` that differed and describes the two
values in the strings `expected` and `actual`. For example, a test runner
can display the path alongside its assertion failure.
