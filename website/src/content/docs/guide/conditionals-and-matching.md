---
title: Conditionals and pattern matching
description: Choose between values with if/else, and take values apart with match.
sidebar:
  order: 6
---

## `if` and `else`

`if (condition) a else b` is an expression: it has a value, so you can use it anywhere a value fits. The `else` is required. Chain conditions with `else if`:

```lina test="if"
output application/json
---
payload map (score) ->
  if (score >= 90) "A"
  else if (score >= 70) "B"
  else "C"
```

```json title="scores.json" test="if" input
[95, 72, 40]
```

```json title="Output" test="if" output
[
  "A",
  "B",
  "C"
]
```

`if` and `match` must stand at the start of an expression. Inside an operator, wrap them in parentheses: `1 + (if (express) 5 else 0)`.

To include a field only under a condition, use a conditional field instead of `if`; see [Null handling](/lina/guide/null-handling/#conditional-fields).

## `match`

`match (value) { pattern -> result, … }` tries each case in order and gives the result of the first pattern that fits. Cases are separated by commas.

```lina test="match"
output application/json
var describe = (value) -> match (value) {
  null -> "nothing",
  0 -> "zero",
  n: Number -> if (n < 0) "negative" else "positive",
  "" -> "empty text",
  s: String -> `text of ${sizeOf(s)} characters`,
  [first, second] -> `a pair starting with ${first}`,
  { sku, qty } -> `${qty} x ${sku}`,
  _ -> "something else"
}
---
payload map (value) -> describe(value)
```

```json title="values.json" test="match" input
[null, 0, -4, 9, "", "pen", [1, 2], { "sku": "PEN-01", "qty": 3 }, true]
```

```json title="Output" test="match" output
[
  "nothing",
  "zero",
  "negative",
  "positive",
  "empty text",
  "text of 3 characters",
  "a pair starting with 1",
  "3 x PEN-01",
  "something else"
]
```

### Patterns

| Pattern | Matches | Binds |
| --- | --- | --- |
| `_` | anything | nothing, but `$` is the value |
| `name` (lower-case) | anything | the value as `name` |
| `null`, `true`, `42`, `"open"` | that exact value, of the same type (`"42"` does not match `42`) | nothing, but `$` is the value |
| `String`, `Number \| Boolean`, `Order` (upper-case) | values of that type | nothing, but `$` is the value |
| `name: String`, `name: "open"` | values of the type or literal | the value as `name` |
| `(Number) -> String` | functions that take that many parameters | nothing |
| `[a, b]` | arrays of exactly that length | each item |
| `[head, ...tail]` | non-empty arrays | the first item and an array of the rest |
| `{ id, meta: { region } }` | objects with at least those fields | each named field |
| `{ (key): value, ...rest }` | non-empty objects | the first key, its value and an object of the rest |

An identifier that starts with an upper-case letter is a type, which may be one you declared with `type`; any other identifier binds the value. Object patterns allow extra fields, so `{}` matches every object; array patterns do not allow extra items, so `[]` matches only the empty array. Negative numbers cannot be patterns; use a guard instead, and the same for an object type: `o if o is { id: Number } -> …`.

### Head and tail

`[head, ...tail]` takes the first item off an array, and `{ (key): value, ...rest }` the first entry off an object. Together with a case for the empty value, they let a function work through a collection one item at a time:

```lina test="head-tail"
output application/json
var total = (amounts) -> match (amounts) {
  [] -> 0,
  [first, ...others] -> first + total(others)
}
var labels = (fields) -> match (fields) {
  { (name): value, ...rest } -> [`${name}=${value}`] ++ labels(rest),
  _ -> []
}
---
{ total: total(payload.amounts), labels: labels(payload.fields) }
```

```json title="order.json" test="head-tail" input
{ "amounts": [12, 30, 8], "fields": { "sku": "PEN-01", "qty": 3 } }
```

```json title="Output" test="head-tail" output
{
  "total": 50,
  "labels": [
    "sku=PEN-01",
    "qty=3"
  ]
}
```

For most work on whole collections, `map`, `filter` and `reduce` are shorter; see [Variables and functions](/lina/guide/variables-and-functions/#transforming-collections).

### Guards

`name if condition -> result` applies only when the condition holds. A guard needs a name to test: write `a if …`, or `n: Number if …` to test the type as well. A pattern such as `[a, b]` cannot have a guard.

```lina test="guards"
output application/json
---
payload map (amount) -> match (amount) {
  a if a >= 1000 -> "review",
  a if a < 0 -> "refund",
  _ -> "ok"
}
```

```json title="amounts.json" test="guards" input
[250, 1800, -40]
```

```json title="Output" test="guards" output
[
  "ok",
  "review",
  "refund"
]
```

### Regular expressions

`name matches regex -> result` applies when the whole value matches the regular expression, and binds `name` to an array of the match followed by its groups:

```lina test="regex"
output application/json
var parse = (code) -> match (code) {
  m matches /([A-Z]+)-([0-9]+)/ -> { prefix: m[1], number: m[2] as Number },
  _ -> null
}
---
payload map (code) -> parse(code)
```

```json title="codes.json" test="regex" input
["INV-2041", "unknown"]
```

```json title="Output" test="regex" output
[
  {
    "prefix": "INV",
    "number": 2041
  },
  null
]
```

### The matched value as `$`

A case whose pattern binds no name still has the value: `$` is the matched value in a literal, type or `_` case, and the array of the match and its groups in a `matches` case:

```lina test="match-dollar"
output application/json
var describe = (value) -> match (value) {
  0 -> "zero: $",
  matches /([A-Z]+)-([0-9]+)/ -> $[1],
  String -> "text: $",
  _ -> $ * 10
}
---
payload map describe($)
```

```json title="values.json" test="match-dollar" input
[0, "INV-2041", "pen", 7]
```

```json title="Output" test="match-dollar" output
[
  "zero: 0",
  "INV",
  "text: pen",
  70
]
```

The same holds in an [`update`](/lina/guide/objects-and-arrays/#changing-nested-fields) case without a binding: `order update { .total -> $ * 1.2 }` gives `.total` its value times 1.2.

## Testing a type with `is`

`value is Type` is `true` when the value has the type. Any type works, including a literal, an object type and a function type:

```lina test="is"
output application/json
type Line = { sku: String, qty: Number }
---
payload map (value) -> {
  number: value is Number,
  line: value is Line,
  pen: value is "PEN-01",
  oneArgument: value is (Any) -> Any
}
```

```json title="values.json" test="is" input
[3, { "sku": "PEN-01", "qty": 2 }, "PEN-01"]
```

```json title="Output" test="is" output
[
  {
    "number": true,
    "line": false,
    "pen": false,
    "oneArgument": false
  },
  {
    "number": false,
    "line": true,
    "pen": false,
    "oneArgument": false
  },
  {
    "number": false,
    "line": false,
    "pen": true,
    "oneArgument": false
  }
]
```

For a function type, `is` checks only the number of parameters: `((n) -> n * 2) is (Any) -> Any` is `true`.

`is` binds like `<`, so `qty + 1 is Number` tests the sum.

## When no case matches

A value that no case fits stops the script with an error. When the matched value has a known type, the checker warns about cases you forgot. Here the type allows `"closed"`, but no case handles it:

```lina title="status.lina" test="exhaustive" cmd="check"
type Status = "open" | "closed"
var label = (status: Status) -> match (status) {
  "open" -> "Open"
}
---
label("open")
```

```text title="Standard output of lina check status.lina" test="exhaustive" output
ok: status.lina
```

The script compiles, and `lina check` prints the warning on standard error:

```text title="Standard error"
status.lina:2:40: warning[LC023]: this match does not cover every value: no case matches `"closed"`, and such a value fails the run
```

Add the missing case, or a final `_ -> …` case, to silence the warning.

## Next steps

- [Null handling](/lina/guide/null-handling/): conditional fields and defaults.
- [Types and schemas](/lina/guide/types-and-schemas/): declare the types that `match` narrows.
