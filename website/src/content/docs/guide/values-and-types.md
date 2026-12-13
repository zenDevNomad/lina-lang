---
title: Values and types
description: The kinds of values a Lina script works with, how to tell them apart, and how to convert between them.
sidebar:
  order: 2
---

Whatever format an input comes in, Lina reads it into a small set of values. Scripts compute with those values, and the writer turns the result back into text or bytes.

| Type | Examples | Notes |
| --- | --- | --- |
| `String` | `"pending"`, `'B-12'`, `"Hi $(name)"`, `` `Hi ${name}` `` | Three quote styles; all interpolate with `$` |
| `Number` | `42`, `19.99`, `0.001` | Exact decimals of any size |
| `Boolean` | `true`, `false` | |
| `Null` | `null` | The absence of a value |
| `Array` | `[1, "two", null]` | Ordered; items of any type |
| `Object` | `{ id: 7, tags: ["new"] }` | Ordered key-value pairs; keys may repeat |
| `Date`, `DateTime`, `LocalDateTime`, `LocalTime`, `Time` | `\|2024-03-01\|`, `"2024-03-01" as Date` | Calendar and clock values |
| `Period` | `\|P1D\|`, `"P1D" as Period` | A length of time |
| `Regex` | `/[0-9]+/` | A regular expression |
| `Function` | `(n) -> n * 2` | Functions are values |
| `Binary` | the content of a `.bin` input | Raw bytes |

`typeOf` tells you which type a value has:

```lina test="typeof"
output application/json
---
{
  text: typeOf("pending"),
  amount: typeOf(19.99),
  flag: typeOf(false),
  missing: typeOf(null),
  lines: typeOf([1, 2]),
  customer: typeOf({ id: 7 }),
  due: typeOf("2024-03-01" as Date),
  pattern: typeOf(/[A-Z]{3}/),
  double: typeOf((n) -> n * 2)
}
```

```json title="Output" test="typeof" output
{
  "text": "String",
  "amount": "Number",
  "flag": "Boolean",
  "missing": "Null",
  "lines": "Array",
  "customer": "Object",
  "due": "Date",
  "pattern": "Regex",
  "double": "Function"
}
```

## Strings

A string is written between double quotes, single quotes or backticks. Every string inserts values with `$(expression)` and `$name`, so a literal dollar sign is written `\$`; backtick strings also take `${expression}`, and they may span lines. The usual escapes (`\n`, `\t`, `\"`, `\\`, `é`) work in all three styles. The [Strings](/lina/guide/strings/) page covers the string functions.

## Numbers

Numbers are exact decimals, not binary floating point, so `0.1 + 0.2` is exactly `0.3`, and very large values keep every digit:

```lina test="numbers"
output application/json
---
{
  sum: 0.1 + 0.2,
  large: 12345678901234567890.5 + 1,
  quotient: 10 / 4,
  remainder: 10 % 4
}
```

```json title="Output" test="numbers" output
{
  "sum": 0.3,
  "large": 12345678901234567891.5,
  "quotient": 2.5,
  "remainder": 2
}
```

Number literals are decimals, optionally with an exponent (`1e3`); there are no hexadecimal literals and no digit separators. See [Numbers, dates and periods](/lina/guide/numbers-dates-periods/).

## Arrays and objects

Arrays hold values in order. Objects hold key-value pairs in the order they were written, and a key may appear more than once, which matters for XML where an element can repeat. Keys that are not plain words are quoted:

```lina test="collections"
output application/json
---
{
  id: "C-104",
  "billing address": { city: "Leeds" },
  orders: [ { id: 1 }, { id: 2 } ]
}
```

```json title="Output" test="collections" output
{
  "id": "C-104",
  "billing address": {
    "city": "Leeds"
  },
  "orders": [
    {
      "id": 1
    },
    {
      "id": 2
    }
  ]
}
```

[Objects and arrays](/lina/guide/objects-and-arrays/) shows how to build, merge and reshape them.

## Dates and times

Temporal values have their own types. Input formats deliver them as strings, and `as` turns a string into a date or time:

| Type | Text form | Meaning |
| --- | --- | --- |
| `Date` | `2024-03-01` | A calendar day |
| `LocalTime` | `10:30:00` | A time of day without a zone |
| `Time` | `10:30:00+01:00` | A time of day with an offset |
| `LocalDateTime` | `2024-03-01T10:30:00` | Day and time without a zone |
| `DateTime` | `2024-03-01T10:30:00Z` | Day and time with a zone or offset |
| `Period` | `P1Y2M`, `PT90M` | A duration in ISO 8601 notation |

```lina test="dates"
output application/json
var shipped = "2024-02-27" as Date
---
{
  shipped: shipped,
  due: shipped + ("P5D" as Period),
  weekday: shipped as String { format: "EEEE" }
}
```

```json title="Output" test="dates" output
{
  "shipped": "2024-02-27",
  "due": "2024-03-03",
  "weekday": "Tuesday"
}
```

## Functions and regular expressions

A lambda such as `(n) -> n * 2` is a value of type `Function`: you can store it in a `var`, pass it to another function or return it. See [Variables and functions](/lina/guide/variables-and-functions/).

A regular expression is written between slashes, `/[A-Z]{3}/`, where a value can start; `toRegex` builds one from a string. See [Regular expressions](/lina/guide/strings/#regular-expressions).

```lina test="regex"
output application/json
var sku = /[A-Z]{3}-[0-9]+/
---
{
  valid: "PEN-104" matches sku,
  codes: "Order PEN-104 and INK-7" scan sku
}
```

```json title="Output" test="regex" output
{
  "valid": true,
  "codes": [
    [
      "PEN-104"
    ],
    [
      "INK-7"
    ]
  ]
}
```

## Converting with `as`

`value as Type` converts a value to another type, or fails with an error when it cannot. An object after the type, on the same line, passes options such as a number or date format:

```lina test="as"
output application/json
---
{
  quantity: "42" as Number,
  label: 7 as String,
  active: "true" as Boolean,
  price: 1234.5 as String { format: "#,##0.00" },
  day: ("2024-03-01" as Date) as String { format: "dd.MM.yyyy" }
}
```

```json title="Output" test="as" output
{
  "quantity": 42,
  "label": "7",
  "active": true,
  "price": "1,234.50",
  "day": "01.03.2024"
}
```

CSV cells and XML text are read as strings, so `as Number` and `as Date` are common when a script works with those formats. When the script declares the input's type, such as `input payload: Array<{ qty: Number }> format application/csv`, the text is converted to the declared types as the input is read, and the script needs no `as`; see [Typed text inputs](/lina/guide/script-structure/#typed-text-inputs).

Lina never converts a value on its own. An operator, a condition or a function takes values of its own type: `"1" + 1`, `"10" > 9`, `if ("true") …` and `"total: " ++ 3` are errors, and the error's help shows the conversion to write, such as `"1" as Number`. Interpolation, `"total: $(3)"`, writes any value as text.

## Next steps

- [Selectors](/lina/guide/selectors/): read values out of nested data.
- [Types and schemas](/lina/guide/types-and-schemas/): use types to describe and check data.
