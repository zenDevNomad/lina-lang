---
title: Strings
description: String literals and templates, joining and splitting, padding and case, and regular expressions.
sidebar:
  order: 9
---

Text is the most common thing a transformation touches: names to clean up, codes to pad, lines to split. This page covers how to write strings and the functions you will reach for most.

## Literals and templates

A string is written in double quotes, single quotes or backticks. Backtick strings may span several lines. Every string can insert values: `$(expression)` inserts the value of any expression, and `$name` the value of a variable. Backtick strings are also templates, where `${expression}` does the same.

```lina test="literals"
output application/json
var customer = { first: "Ada", last: "Lovelace", city: "london" }
---
{
  greeting: `Dear ${customer.first} ${customer.last},`,
  shipping: `Ships to ${upper(customer.city)} (${sizeOf(customer.city)} letters)`,
  quoted: 'single quotes "work" too',
  escaped: "tab\there\nsecond line",
  literalDollar: `costs \${price}`,
  multiline: `line one
line two`
}
```

```json title="Output" test="literals" output
{
  "greeting": "Dear Ada Lovelace,",
  "shipping": "Ships to LONDON (6 letters)",
  "quoted": "single quotes \"work\" too",
  "escaped": "tab\there\nsecond line",
  "literalDollar": "costs ${price}",
  "multiline": "line one\nline two"
}
```

The escapes are `\n`, `\r`, `\t`, `\b`, `\f`, `\\`, `\"`, `\'`, `` \` ``, `\$`, `\/` and `\uXXXX`. Double- and single-quoted strings must stay on one line.

### Interpolation with `$`

A `$` in any string starts an interpolation:

- `$(expression)` inserts the value of the expression, which may contain strings of its own.
- `$name` inserts the variable `name`. The name starts with a letter and ends at the first character that cannot continue a name, so `"$n items"` reads `n`, and `"$a.b"` is the value of `a` followed by the text `.b`; write `"$(a.b)"` for the field.
- `$`, `$$` and `$$$` on their own insert the parameters of a shorthand lambda, as in `xs map "#$$: $"` (see [Shorthand lambdas](/lina/guide/variables-and-functions/#shorthand-lambdas-with-)).
- In a backtick template, `${expression}` works as well.
- A key that interpolates is computed: `{ "item_$n": true }`.

```lina test="interpolation"
output application/json
var customer = { first: "Ada", last: "Lovelace", city: "london" }
var n = 3
---
{
  greeting: "Dear $(customer.first) $(customer.last),",
  count: "$n items",
  single: 'Hi $(customer.first)',
  template: `Ships to ${upper(customer.city)}, also $(sizeOf(customer.city)) letters`,
  price: "costs \$5",
  key: { "item_$n": true }
}
```

```json title="Output" test="interpolation" output
{
  "greeting": "Dear Ada Lovelace,",
  "count": "3 items",
  "single": "Hi Ada",
  "template": "Ships to LONDON, also 6 letters",
  "price": "costs $5",
  "key": {
    "item_3": true
  }
}
```

Because `$` always interpolates, a literal dollar sign must be escaped as `\$`, in every kind of string. An unescaped `$` that is not part of a shorthand lambda is an error:

```lina test="dollar-unescaped"
---
"costs $5"
```

```text test="dollar-unescaped" error
`$` is not defined
write `\$` for a literal dollar sign
```

## Joining and splitting

`++` concatenates two strings, and only strings: Lina never turns a number, a Boolean or a date into text behind your back, so `"INV-" ++ 42` is an error whose help shows the fix. Say that you want text: `"INV-" ++ (42 as String)`, or interpolate, `"INV-$(42)"`. The same holds for every function that takes text (`upper(3)`, `sizeOf(123)` and `[1, 2] joinBy ","` fail) and for computed keys (`{(1): "a"}` fails; write `{("$(1)"): "a"}`). For lists, `joinBy` and `splitBy` are the pair you need; both read well as infix calls:

```lina test="split"
output application/json
var tags = "red, green ,blue"
---
{
  parts: tags splitBy ",",
  cleaned: (tags splitBy ",") map (tag) -> trim(tag),
  joined: ["a", "b", "c"] joinBy " | ",
  code: "INV-" ++ (42 as String),
  label: "INV-$(42)"
}
```

```json title="Output" test="split" output
{
  "parts": [
    "red",
    " green ",
    "blue"
  ],
  "cleaned": [
    "red",
    "green",
    "blue"
  ],
  "joined": "a | b | c",
  "code": "INV-42",
  "label": "INV-42"
}
```

`lines(text)` splits at line breaks and `words(text)` at whitespace.

## Everyday string functions

All of these are available without an import:

```lina test="everyday"
output application/json
---
{
  padded: leftPad("42", 6, "0"),
  dotted: rightPad("ab", 5, "."),
  title: capitalize("shipping_address"),
  camel: camelize("order_line_id"),
  kebab: dasherize("OrderLineId"),
  firstFour: "Lovelace"[0 to 3],
  lastChar: "Lovelace"[-1],
  user: substringBefore("ada@example.org", "@"),
  domain: substringAfter("ada@example.org", "@"),
  slashes: replaceAll("2024-03-10", "-", "/"),
  isInvoice: startsWith("INV-1", "INV"),
  hasHouse: "warehouse" contains "house",
  length: sizeOf("héllo")
}
```

```json title="Output" test="everyday" output
{
  "padded": "000042",
  "dotted": "ab...",
  "title": "Shipping Address",
  "camel": "orderLineId",
  "kebab": "order-line-id",
  "firstFour": "Love",
  "lastChar": "e",
  "user": "ada",
  "domain": "example.org",
  "slashes": "2024/03/10",
  "isInvoice": true,
  "hasHouse": true,
  "length": 5
}
```

A range index such as `[0 to 3]` selects characters, and a negative index counts from the end. `upper`, `lower`, `trim`, `isBlank`, `repeat`, `pluralize`, `underscore`, `wrapWith` and many more are listed in [`lina::core::Strings`](/lina/reference/stdlib/lina-core-strings/) and [`lina::Core`](/lina/reference/stdlib/lina-core/).

## Regular expressions

A regular expression is written between slashes where a value can start: `/\d+/` matches digits. Inside it, `\/` stands for a slash; every other backslash belongs to the pattern, so nothing needs doubling.

| Task | Expression | Result |
| --- | --- | --- |
| Does the whole text match? | `"AB-1234" matches /[A-Z]{2}-\d{4}/` | `true` |
| Find every match | `"a1b22c333" scan /\d+/` | `[["1"], ["22"], ["333"]]` |
| Split at a pattern | `"a1b22c" splitBy /\d+/` | `["a", "b", "c"]` |
| Where are the matches? | `"a1b22" find /\d+/` | `[[1], [3]]` |

A `/` after a value divides, as in `total / count`. A word after a value calls a function infix, so the `/` after `matches`, `scan` or `replace` starts a regular expression. `toRegex("\\d+")` builds the same value from a string, for a pattern computed while the script runs.

`scan` returns one array per match: the whole match first, then each capture group. `match` returns the match and its groups, and `replace … with …` replaces every match:

```lina test="regex"
output application/json
---
{
  parts: "2024-03-10" match /(\d+)-(\d+)-(\d+)/,
  squeezed: "Order  42   shipped" replace /\s+/ with " ",
  upperSku: "sku-a1" replace /[a-z]+/ with (found) -> upper(found[0]),
  path: "a/b/c" splitBy /\//
}
```

```json title="Output" test="regex" output
{
  "parts": [
    "2024-03-10",
    "2024",
    "03",
    "10"
  ],
  "squeezed": "Order 42 shipped",
  "upperSku": "SKU-A1",
  "path": [
    "a",
    "b",
    "c"
  ]
}
```

The replacement can be a string or a lambda that receives the match (and its groups) and returns the new text. For plain text without a pattern, `replaceAll` is simpler.

## Next steps

- [Objects and arrays](/lina/guide/objects-and-arrays/): reshape the structures around your strings.
- [Numbers, dates and periods](/lina/guide/numbers-dates-periods/): turn text into numbers and dates and back.
- [`lina::core::Strings`](/lina/reference/stdlib/lina-core-strings/): every string function with an example.
