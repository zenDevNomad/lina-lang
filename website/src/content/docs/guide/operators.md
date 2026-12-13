---
title: Operators
description: Arithmetic, concatenation, comparison, logic, null fallback, conversion, and how operators group.
sidebar:
  order: 4
---

## Arithmetic

`+`, `-`, `*` and `/` work on exact decimals, and `%` gives the remainder. A prefix `-` negates.

```lina test="arith"
output application/json
---
{
  total: 7 + 2 * 3,
  grouped: (7 + 2) * 3,
  remainder: 17 % 5,
  negative: -2 * 3,
  share: 10 / 4
}
```

```json title="Output" test="arith" output
{
  "total": 13,
  "grouped": 27,
  "remainder": 2,
  "negative": -6,
  "share": 2.5
}
```

`+` and `-` also work on dates and periods, for example `date + ("P1D" as Period)`; see [Numbers, dates and periods](/lina/guide/numbers-dates-periods/).

## Concatenation and removal

`++` joins two strings, two arrays or two objects. `--` removes: items from an array, or keys from an object.

```lina test="concat"
output application/json
---
{
  label: "INV-" ++ "2041",
  lines: [1, 2] ++ [3],
  merged: { id: 1 } ++ { status: "paid" },
  withoutTwos: [1, 2, 3, 2] -- [2],
  withoutSecret: { user: "lin", token: "x9", role: "admin" } -- ["token"]
}
```

```json title="Output" test="concat" output
{
  "label": "INV-2041",
  "lines": [
    1,
    2,
    3
  ],
  "merged": {
    "id": 1,
    "status": "paid"
  },
  "withoutTwos": [
    1,
    3
  ],
  "withoutSecret": {
    "user": "lin",
    "role": "admin"
  }
}
```

Merging objects with `++` keeps every key from both sides, even when a key appears in both. To replace a field instead, use `with`, described in [Objects and arrays](/lina/guide/objects-and-arrays/).

A single item has operators of its own. `xs << item` and `xs + item` append it, `item >> xs` prepends it, and `xs - item` removes every item equal to it. `record - "key"` removes a field. An array appended this way stays one item: `[1] + [2]` is `[1, [2]]`, while `[1] ++ [2]` is `[1, 2]`.

```lina test="items"
output application/json indent=false
---
[["a", "b"] << "c", "z" >> ["a"], [1, 2, 1] - 1, { id: 7, token: "x9" } - "token"]
```

```json title="Output" test="items" output
[["a","b","c"],["z","a"],[2],{"id":7}]
```

## Ranges

`from to to` is a range: the whole numbers from one number to the other, both included, counting down when the second is smaller. It behaves like an array for selectors and collection operators, and binds more loosely than `+`, so `1 to n - 1` ends at `n - 1`. Inside a selector it picks a slice, as [Selectors](/lina/guide/selectors/) shows.

```lina test="ranges"
output application/json indent=false
var n = 4
---
[1 to n - 1, 3 to 1, 1 to 3 map $ * $]
```

```json title="Output" test="ranges" output
[[1,2,3],[3,2,1],[1,4,9]]
```

## Comparison

`==` and `!=` compare any two values; arrays and objects are equal when their contents are. `<`, `<=`, `>` and `>=` compare numbers, strings (alphabetically) and temporal values. Values of different types are never equal, and they do not order either: `1 == "1"` is `false`, and `"10" > 9` is an error (write `"10" as Number > 9`). Dates and date-times order together. The one exception is a key, which equals a string of its name (`keysOf({a: 1})[0] == "a"`).

```lina test="compare"
output application/json
---
{
  sameLines: [1, 2] == [1, 2],
  sameCustomer: { id: 7 } == { id: 7 },
  mixed: 1 == "1",
  alphabetical: "apple" < "banana",
  later: ("2024-03-02" as Date) > ("2024-03-01" as Date)
}
```

```json title="Output" test="compare" output
{
  "sameLines": true,
  "sameCustomer": true,
  "mixed": false,
  "alphabetical": true,
  "later": true
}
```

`a ~= b` compares after converting one side to the other's type, so `1 ~= "1"` is `true`; arrays and objects compare item by item. `value is Type` tests a type; see [Testing a type with `is`](/lina/guide/conditionals-and-matching/#testing-a-type-with-is).

```lina test="similar"
output application/json indent=false
---
{ number: 1 ~= "1", items: [1, "2"] ~= ["1", 2], different: "a" ~= "b", typed: "7" is Number }
```

```json title="Output" test="similar" output
{"number":true,"items":true,"different":false,"typed":false}
```

## Logic

`&&` (and), `||` (or) and the prefix `!` (not) work on booleans, and only on booleans: `!"false"` is an error, `!("false" as Boolean)` is `true`. `&&` and `||` evaluate their right side only when they need it.

```lina test="logic"
output application/json
var qty = 3
---
{
  inRange: qty > 0 && qty < 10,
  special: qty == 0 || qty > 100,
  notEmpty: !(qty == 0)
}
```

```json title="Output" test="logic" output
{
  "inRange": true,
  "special": false,
  "notEmpty": true
}
```

## Null fallback

`a ?? b` gives `a`, or `b` when `a` is `null`. `default` means the same and reads well in some places: `payload.currency default "EUR"`. See [Null handling](/lina/guide/null-handling/).

## Conversion with `as`

`value as Type` converts a value, for example `"42" as Number`. Operators never convert by themselves: `"42" + 1` and `"10" > 9` are errors whose help shows the `as` to write. `as` binds tighter than every operator except selectors and calls, so `price as Number * qty` converts `price` and then multiplies. See [Values and types](/lina/guide/values-and-types/#converting-with-as).

## Shifting time zones

`dateTime >> zone` gives the same instant seen from another time zone:

```lina test="shift"
output application/json
---
("2024-03-01T12:00:00Z" as DateTime) >> "+02:00"
```

```json title="Output" test="shift" output
"2024-03-01T14:00:00+02:00"
```

## Precedence

Operators lower in this table bind tighter. Operators on the same row group from left to right.

| Level | Operators |
| --- | --- |
| 1 (loosest) | `match`, `if … else`, lambdas `(x) -> …` (only at the start of an expression) |
| 2 | `map`, `filter`, `flatMap`, `reduce`, `groupBy`, `orderBy` and the other collection operators, infix calls `a f b`, `<~` |
| 3 | `with { … }` |
| 4 | `default` |
| 5 | `??` |
| 6 | `\|\|` |
| 7 | `&&` |
| 8 | `==` `!=` `~=` |
| 9 | `<` `<=` `>` `>=`, `is Type`, `to` |
| 10 | `+` `-` `++` `--` `>>` `<<` |
| 11 | `*` `/` `%` |
| 12 | prefix `!` and `-` |
| 13 | `as Type` |
| 14 (tightest) | selectors, calls, postfix `?` and `!` |

A few consequences worth knowing:

```lina test="precedence"
output application/json
---
{
  remainderFirst: 10 + 7 % 3,
  notFirst: !true == false,
  fallbackThenMap: null ?? [1, 2] map (n) -> n * 2
}
```

```json title="Output" test="precedence" output
{
  "remainderFirst": 11,
  "notFirst": true,
  "fallbackThenMap": [
    2,
    4
  ]
}
```

### Lambdas reach to the right

A lambda's body is a full expression, so it extends as far right as it can. In this chain, `filter` becomes part of the first lambda's body instead of applying to the result of `map`, and the script quietly computes something else:

```lina
[1, 2, 3] map (n) -> n * 10 filter (m) -> m > 10   // not what it looks like
```

Wrap each lambda in parentheses when you chain collection operators:

```lina test="chain"
output application/json
---
[1, 2, 3]
  map ((n) -> n * 10)
  filter ((m) -> m > 10)
```

```json title="Output" test="chain" output
[
  20,
  30
]
```

A shorthand lambda with `$` needs no parentheses: its body ends at the next operator, so `[1, 2, 3] map $ * 10 filter $ > 10` gives `[20, 30]` too.

## Next steps

- [Variables and functions](/lina/guide/variables-and-functions/): `map`, `filter` and the other collection operators.
- [Conditionals and pattern matching](/lina/guide/conditionals-and-matching/).
