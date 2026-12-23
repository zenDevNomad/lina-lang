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
| `TimeZone` | `\|+02:00\|`, `"Europe/Berlin" as TimeZone` | An offset or a named zone |
| `Period` | `\|P1D\|`, `"P1D" as Period` | A length of time |
| `Range` | `1 to 5` | Whole numbers, both ends included |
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

A string is written between double quotes, single quotes or backticks. All three insert values with `$(expression)` and `$name`, so a literal dollar sign is written `\$`. [Strings](/lina/guide/strings/) covers escapes, interpolation and the string functions.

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

Dates, times and periods have their own types. Write one between bars, such as `|2024-03-01|` or `|P5D|`, or convert a string with `as`. Formats such as JSON and CSV deliver dates as strings.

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

[Numbers, dates and periods](/lina/guide/numbers-dates-periods/) lists all temporal types and their arithmetic.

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

CSV cells and XML text arrive as strings. To convert them all while the input is read, declare the input's type instead of writing `as` for each value; see [Typed text inputs](/lina/guide/script-structure/#typed-text-inputs).

Lina never converts a value on its own. An operator, a condition or a function takes values of its own type: `"1" + 1`, `"10" > 9`, `if ("true") …` and `"total: " ++ 3` are errors, and the error's help shows the conversion to write, such as `"1" as Number`. Only interpolation turns a value into text without `as`: `"total: $(3)"` works for numbers, booleans, dates and other simple values. `null`, arrays, objects and functions fail there too.

## Next steps

- [Selectors](/lina/guide/selectors/): read values out of nested data.
- [Types and schemas](/lina/guide/types-and-schemas/): use types to describe and check data.
