---
module: lina::Core
---

# Functions

## `log`

Writes `prefix` and `value` to standard error and returns `value`
unchanged, so any expression can be wrapped in `log` without changing the
result. The entry has the info level. In the default text format the line
reads `prefix - value`, with the value written in Lina syntax; with
`lina run --log-format json` each call is one JSON object per line.

`log` only writes to standard error. The script's output is the returned
value, so the log line never ends up in the output document. The level
variants are `logDebug`, `logInfo`, `logWarn`, `logError` and `logWith`.

The prefix must be text; any other value fails, also in the level
variants.

### Parameters

| Name | Description |
| --- | --- |
| `prefix` | A label written before the value. |
| `value` | The value to log and return. |

### Examples

`log` returns its value. The line `order total - 42.5` goes to standard
error.

```lina
log("order total", 42.5)
```

```json output
42.5
```

```text warning
order total - 42.5
```

Wrapped around a field, `log` shows an intermediate result without
changing the output.

```json input
{ "lines": [{ "sku": "A1", "qty": 2 }, { "sku": "B2", "qty": 5 }] }
```

```lina
output application/json
---
{ units: sum(log("quantities", payload.lines map (line) -> line.qty)) }
```

```json output
{
  "units": 7
}
```

```text warning
quantities - [
  2,
  5
]
```

## `logDebug`

Logs `value` at the debug level, with `prefix` as its label, and returns
`value` unchanged. The level is only visible in the JSON log format
(`--log-format json`); the text format writes `prefix - value` for every
level. Debug entries are not filtered out.

### Parameters

| Name | Description |
| --- | --- |
| `prefix` | A label written before the value. |
| `value` | The value to log and return. |

### Examples

The function returns the value; the log entry goes to standard error.

```lina
logDebug("cart size", 3)
```

```json output
3
```

```text warning
cart size - 3
```

With `--log-format json`, the entry carries the level.

```lina args="--log-format json"
logDebug("cart size", 3)
```

```json output
3
```

```text warning
{"event":"log","level":"debug","prefix":"cart size","value":3}
```

## `logError`

Logs `value` at the error level, with `prefix` as its label, and returns
`value` unchanged. Logging an error does not stop the script; use `fail`
for that.

### Parameters

| Name | Description |
| --- | --- |
| `prefix` | A label written before the value. |
| `value` | The value to log and return. |

### Examples

An object is logged in Lina syntax and returned as it is.

```lina
logError("failed order", { id: "ORD-17", reason: "no stock" })
```

```json output
{
  "id": "ORD-17",
  "reason": "no stock"
}
```

```text warning
failed order - {
  id: "ORD-17",
  reason: "no stock"
}
```

## `logInfo`

Logs `value` at the info level, with `prefix` as its label, and returns
`value` unchanged. It behaves exactly like `log`.

### Parameters

| Name | Description |
| --- | --- |
| `prefix` | A label written before the value. |
| `value` | The value to log and return. |

### Examples

With `--log-format json`, the entry has the level `info`.

```lina args="--log-format json"
logInfo("shipped", "ORD-18")
```

```json output
"ORD-18"
```

```text warning
{"event":"log","level":"info","prefix":"shipped","value":"ORD-18"}
```

## `logWarn`

Logs `value` at the warning level, with `prefix` as its label, and returns
`value` unchanged.

### Parameters

| Name | Description |
| --- | --- |
| `prefix` | A label written before the value. |
| `value` | The value to log and return. |

### Examples

A warning inside a mapping leaves the mapped value as it is.

```json input
{ "sku": "A1", "stock": 2 }
```

```lina
output application/json
---
{
  sku: payload.sku,
  stock: if (payload.stock < 5) logWarn("low stock", payload.stock) else payload.stock
}
```

```json output
{
  "sku": "A1",
  "stock": 2
}
```

```text warning
low stock - 2
```

## `logWith`

Logs `value` at the given `level`, with `prefix` as its label, and returns
`value` unchanged. Use it when the level is chosen at run time. The level
is one of `"Debug"`, `"Info"`, `"Warn"` and `"Error"`, spelled exactly so;
any other text, such as `"info"`, fails.

### Parameters

| Name | Description |
| --- | --- |
| `level` | `"Debug"`, `"Info"`, `"Warn"` or `"Error"`. |
| `prefix` | A label written before the value. |
| `value` | The value to log and return. |

### Examples

The level appears in the JSON log format.

```lina args="--log-format json"
logWith("Error", "failed", "ORD-17")
```

```json output
"ORD-17"
```

```text warning
{"event":"log","level":"error","prefix":"failed","value":"ORD-17"}
```

The level names are case-sensitive.

```lina
logWith("info", "order", 1042)
```

```text error
error[LR001]: expected "Debug" | "Info" | "Warn" | "Error", got String `"info"`
```

## `lower`

Returns `text` in lowercase, using the Unicode case rules, so letters
outside ASCII are converted as well. `null` gives `null`.

### Parameters

| Name | Description |
| --- | --- |
| `text` | The text to convert. |

### Examples

Normalize an email address before comparing it.

```lina
lower("Ana.Berg@Example.COM")
```

```json output
"ana.berg@example.com"
```

Accented capitals are converted too.

```lina
lower("ÄÖÜ STRASSE")
```

```json output
"äöü strasse"
```

A missing value stays `null`.

```lina
lower(null)
```

```json output
null
```

## `map`

Calls `mapper` for every item of `items` and returns an array of the
results, in the same order. The mapper receives the item and its index,
which starts at `0`; it may ignore the index. The result always has as many
items as the input. To drop items, use `filter`; to return several items
per input item, use `flatMap`.

A `null` array gives `null`, and an empty array gives an empty array.

### Parameters

| Name | Description |
| --- | --- |
| `items` | The array to transform. |
| `mapper` | The function applied to each item, with the item and its index. |
| `value` | `null`, which gives `null`. |

### Examples

Pick one field from each order line.

```json input
[{ "sku": "A1", "qty": 2 }, { "sku": "B2", "qty": 5 }]
```

```lina
output application/json
---
payload map (line) -> line.sku
```

```json output
[
  "A1",
  "B2"
]
```

The second parameter is the index, here used to number the lines from 1.

```json input
[{ "sku": "A1", "qty": 2 }, { "sku": "B2", "qty": 5 }]
```

```lina
output application/json
---
payload map (line, index) -> { line: index + 1, sku: line.sku }
```

```json output
[
  {
    "line": 1,
    "sku": "A1"
  },
  {
    "line": 2,
    "sku": "B2"
  }
]
```

`null` gives `null` without calling the mapper.

```lina
null map (n) -> n * 2
```

```json output
null
```

## `mapObject`

Calls `mapper` for every entry of `object` and merges the objects it
returns into one object. The mapper receives the value, the key and the
index of the entry. Because each call returns an object, it can rename the
key, change the value, return several fields or return `{}` to drop the
entry.

Entries keep their order. Keys are not merged: if two calls return the same
key, the result holds both fields. A `null` object gives `null`.

### Parameters

| Name | Description |
| --- | --- |
| `object` | The object whose entries are mapped. |
| `mapper` | The function applied to each entry, with the value, the key and the index; it returns an object. |
| `value` | `null`, which gives `null`. |

### Examples

Rename every key; a key in parentheses is computed.

```lina
{ net: 10, tax: 2 } mapObject (value, key) -> { (upper(key)): value }
```

```json output
{
  "NET": 10,
  "TAX": 2
}
```

Returning `{}` drops an entry.

```json input
{ "A1": 0, "B2": 5, "C3": 12 }
```

```lina
output application/json
---
payload mapObject (stock, sku) -> if (stock > 0) { (sku): stock } else {}
```

```json output
{
  "B2": 5,
  "C3": 12
}
```

Totals per customer, after `groupBy`.

```json input
[
  { "customer": "C-1", "total": 30 },
  { "customer": "C-2", "total": 70 },
  { "customer": "C-1", "total": 15 }
]
```

```lina
output application/json
---
payload groupBy ((order) -> order.customer)
  mapObject (orders, customer) -> { (customer): sum(orders map (o) -> o.total) }
```

```json output
{
  "C-1": 45,
  "C-2": 70
}
```

## `match`

Matches `matcher` against the whole of `text`. When it matches, the result
is an array with the whole match first and then each capture group; a group
that took no part in the match is `null`. When the regex matches only part
of the text, or not at all, the result is an empty array. A `null` text
gives `null`.

Call it infix, `text match regex`: without a `{` after it, `match` is this
function. To find matches anywhere in the text, use `scan`; for a plain yes
or no, use `matches`.

### Parameters

| Name | Description |
| --- | --- |
| `text` | The text to match. |
| `matcher` | The regular expression, usually a literal such as `/\d+/`. |

### Examples

Extract the number from an order ID.

```lina
"ORD-1042" match /ORD-(\d+)/
```

```json output
[
  "ORD-1042",
  "1042"
]
```

Split a date into its parts. An optional group that did not match is
`null`.

```lina
"2024-03" match /(\d{4})-(\d{2})(-\d{2})?/
```

```json output
[
  "2024-03",
  "2024",
  "03",
  null
]
```

The regex must cover the whole text: trailing text means no match.

```lina
isEmpty("ORD-1042 (copy)" match /ORD-(\d+)/)
```

```json output
true
```

## `matches`

Returns `true` when `matcher` matches the whole of `text`, and `false`
otherwise, including when only part of the text matches. A `null` text
gives `false`. Inline flags such as `(?i)` at the start of the pattern
change how it matches.

### Parameters

| Name | Description |
| --- | --- |
| `text` | The text to test. |
| `matcher` | The regular expression, usually a literal such as `/\d+/`. |

### Examples

Check the format of a SKU.

```lina
"A7-2024" matches /[A-Z]\d-\d{4}/
```

```json output
true
```

The whole text must match, so extra characters give `false`.

```lina
"A7-2024 x" matches /[A-Z]\d-\d{4}/
```

```json output
false
```

`(?i)` ignores case, and `null` gives `false`.

```lina
output application/json
---
{
  ignoreCase: "inv-7" matches /(?i)INV-\d+/,
  missing: null matches /INV-\d+/
}
```

```json output
{
  "ignoreCase": true,
  "missing": false
}
```

## `max`

Returns the largest item of `values`, or `null` when the array is empty.
Numbers compare by value, strings in code point order (so uppercase letters
come before lowercase ones), and dates and times chronologically. Items
compare as with `>`: items of different types (a string and a number, for
example; dates and date-times do compare), a `null` item, arrays and
objects cannot be compared and make the call fail, as does a `null`
argument. A `null`
written in the array is reported before the script runs.

### Parameters

| Name | Description |
| --- | --- |
| `values` | The array to search. |

### Examples

The highest price.

```lina
max([19.99, 5.5, 42])
```

```json output
42
```

The latest due date.

```lina
max(["2024-03-01" as Date, "2024-01-15" as Date])
```

```json output
"2024-03-01"
```

An empty array gives `null`.

```lina
max([])
```

```json output
null
```

## `maxBy`

Returns the item of `items` for which `criteria` gives the largest result,
or `null` when the array is empty. The criteria usually selects a field,
such as a quantity or a date. When several items share the largest result,
the first of them is returned. A `null` array fails.

### Parameters

| Name | Description |
| --- | --- |
| `items` | The array to search. |
| `criteria` | A function that returns the value to compare for an item. It also gets the item's index, as in `orderBy`. |

### Examples

The order line with the largest quantity. `B2` and `C3` tie, and the first
one wins.

```json input
[{ "sku": "A1", "qty": 2 }, { "sku": "B2", "qty": 9 }, { "sku": "C3", "qty": 9 }]
```

```lina
output application/json
---
payload maxBy (line) -> line.qty
```

```json output
{
  "sku": "B2",
  "qty": 9
}
```

An empty array gives `null`.

```lina
[] maxBy (line) -> line.qty
```

```json output
null
```

## `min`

Returns the smallest item of `values`, or `null` when the array is empty.
Items compare as in `max`: numbers by value, strings in code point order,
dates chronologically. Items that cannot be compared, such as a `null`
item, and a `null` argument make the call fail.

### Parameters

| Name | Description |
| --- | --- |
| `values` | The array to search. |

### Examples

The lowest price.

```lina
min([19.99, 5.5, 42])
```

```json output
5.5
```

Strings compare in code point order.

```lina
min(["pear", "apple", "plum"])
```

```json output
"apple"
```

An empty array gives `null`.

```lina
min([])
```

```json output
null
```

## `minBy`

Returns the item of `items` for which `criteria` gives the smallest result,
or `null` when the array is empty. When several items share the smallest
result, the first of them is returned. A `null` array fails.

### Parameters

| Name | Description |
| --- | --- |
| `items` | The array to search. |
| `criteria` | A function that returns the value to compare for an item. It also gets the item's index, as in `orderBy`. |

### Examples

The invoice that is due first.

```json input
[{ "id": "INV-1", "due": "2024-03-01" }, { "id": "INV-2", "due": "2024-01-15" }]
```

```lina
output application/json
---
payload minBy (invoice) -> invoice.due as Date
```

```json output
{
  "id": "INV-2",
  "due": "2024-01-15"
}
```

With a tie, the first item wins.

```lina
[{ sku: "A1", qty: 2 }, { sku: "B2", qty: 2 }] minBy (line) -> line.qty
```

```json output
{
  "sku": "A1",
  "qty": 2
}
```

## `mod`

Returns the remainder of dividing `dividend` by `divisor`. The result has
the sign of the dividend, so `-17 mod 5` is `-2`, not `3`. Decimals work as
well as integers. A divisor of `0` fails with a division by zero.

### Parameters

| Name | Description |
| --- | --- |
| `dividend` | The number to divide. |
| `divisor` | The number to divide by. |

### Examples

Every third order line goes to a second warehouse.

```lina
to(1, 6) map (line) -> if ((line mod 3) == 0) "WH-2" else "WH-1"
```

```json output
[
  "WH-1",
  "WH-1",
  "WH-2",
  "WH-1",
  "WH-1",
  "WH-2"
]
```

The sign follows the dividend, and decimals keep their fraction.

```lina
output application/json
---
{ negative: -17 mod 5, negativeDivisor: 17 mod -5, decimal: 7.5 mod 2 }
```

```json output
{
  "negative": -2,
  "negativeDivisor": 2,
  "decimal": 1.5
}
```

## `namesOf`

Returns the keys of `object` as an array of strings, in order. Namespaces
are left out, so `inv#id` gives `"id"`. A key that appears twice is listed
twice. A `null` object gives `null`. `keysOf` returns the keys themselves,
with their namespaces.

### Parameters

| Name | Description |
| --- | --- |
| `object` | The object whose key names are returned. |

### Examples

The field names of a record.

```lina
namesOf({ sku: "A1", qty: 2, price: 19.99 })
```

```json output
[
  "sku",
  "qty",
  "price"
]
```

Namespaced keys lose their namespace.

```lina
ns inv http://shop.example/invoice
---
namesOf({ inv#id: "INV-7", total: 120 })
```

```json output
[
  "id",
  "total"
]
```

## `now`

Returns the date and time the run started, as a `DateTime` with an offset.
Every call in the same run returns the same value, so timestamps written by
one run agree with each other.

### Examples

A timestamp for a record; the result depends on when the script runs, for
example `"2024-03-10T14:30:00.123Z"`.

```lina norun
{ id: "ORD-7", createdAt: now() }
```

All calls in a run see the same instant.

```lina
now() == now()
```

```json output
true
```

## `onNull`

Returns `value` when it is not `null`, and otherwise the result of calling
`callback`. The callback is only called when it is needed. Only `null`
counts as missing: `false`, `0` and `""` are returned as they are.
`callback` must be a function without parameters, also when `value` is not
`null`: `onNull("a", (x) -> x)` and `onNull(null, "n/a")` fail with
`TypeMismatch`, and a constant after infix `onNull`, as in
`x onNull "n/a"`, is a compile error (`LC024`). `x default "n/a"` gives a
fixed fallback.

### Parameters

| Name | Description |
| --- | --- |
| `value` | The value to check. |
| `callback` | A function without parameters that computes the fallback. |

### Examples

A missing email falls back to a placeholder.

```json input
{ "customer": "C-1", "email": null }
```

```lina
output application/json
---
{ email: onNull(payload.email, () -> "unknown") }
```

```json output
{
  "email": "unknown"
}
```

Values other than `null` are kept, even when they are empty.

```lina
output application/json
---
{ empty: onNull("", () -> "n/a"), off: onNull(false, () -> true) }
```

```json output
{
  "empty": "",
  "off": false
}
```

## `orderBy`

Sorts `items` in ascending order of the result of `criteria`, and returns
the sorted array. The sort is stable: items with equal results keep their
original order. For a descending order, negate a numeric criteria or
reverse the result with `[-1 to 0]`. Strings sort in code point order, so
uppercase letters come before lowercase ones. Criteria results of different
types cannot be compared and make the call fail.

With an object, `orderBy` sorts its entries and returns an object; the
criteria receives the value and the key. A `null` value gives `null`.

### Parameters

| Name | Description |
| --- | --- |
| `items` | The array to sort. |
| `object` | The object whose entries are sorted. |
| `value` | `null`, which gives `null`. |
| `criteria` | A function that returns the sort key: of an item and its index, or of a value and its key. |

### Examples

Sort order lines by quantity. `A1` and `C3` have the same quantity and keep
their order.

```json input
[{ "sku": "A1", "qty": 2 }, { "sku": "B2", "qty": 1 }, { "sku": "C3", "qty": 2 }]
```

```lina
output application/json
---
payload orderBy (line) -> line.qty
```

```json output
[
  {
    "sku": "B2",
    "qty": 1
  },
  {
    "sku": "A1",
    "qty": 2
  },
  {
    "sku": "C3",
    "qty": 2
  }
]
```

A negated criteria sorts in descending order.

```lina
[{ name: "Cy", age: 41 }, { name: "Al", age: 29 }] orderBy (person) -> -person.age
```

```json output
[
  {
    "name": "Cy",
    "age": 41
  },
  {
    "name": "Al",
    "age": 29
  }
]
```

An object is sorted by its keys.

```lina
{ "SKU-C": 3, "SKU-A": 1, "SKU-B": 2 } orderBy (qty, sku) -> sku
```

```json output
{
  "SKU-A": 1,
  "SKU-B": 2,
  "SKU-C": 3
}
```

## `pluck`

Calls `mapper` for every entry of `object` and returns an array of the
results, in entry order. The mapper receives the value, the key and the
index. Use it to turn an object into a list; `mapObject` is the variant
that returns an object. A `null` object gives `null`.

The key the mapper receives is a `Key`, not a `String`. It works wherever
text is expected, standing for its name.

### Parameters

| Name | Description |
| --- | --- |
| `object` | The object whose entries are mapped. |
| `mapper` | The function applied to each entry, with the value, the key and the index. |
| `value` | `null`, which gives `null`. |

### Examples

Turn the entries of an object into text.

```lina
{ net: 10, tax: 2 } pluck (value, key) -> `${key}=${value}`
```

```json output
[
  "net=10",
  "tax=2"
]
```

Turn an object of totals into an array of records.

```json input
{ "C-1": 45, "C-2": 70 }
```

```lina
output application/json
---
payload pluck (total, customer, index) -> { rank: index + 1, customer: customer, total: total }
```

```json output
[
  {
    "rank": 1,
    "customer": "C-1",
    "total": 45
  },
  {
    "rank": 2,
    "customer": "C-2",
    "total": 70
  }
]
```

## `pow`

Returns `base` raised to `power`. With an integer power the result is
exact, however large, up to 100,000 digits. A fractional power, positive
or negative, is computed in binary floating point and gives an approximate
result (`pow(4, -0.5)` is `0.5`). A negative integer power fails, and so
does a result that is not a real number, such as the cube root of a
negative number, or one outside the range of a double.

### Parameters

| Name | Description |
| --- | --- |
| `base` | The number to raise. |
| `power` | The exponent; an integer one must not be negative. |

### Examples

Integer powers are exact.

```lina
output application/json
---
{ bits: pow(2, 10), interest: pow(1.05, 2), large: pow(10, 30) }
```

```json output
{
  "bits": 1024,
  "interest": 1.1025,
  "large": 1000000000000000000000000000000
}
```

A fractional power gives an approximation.

```lina
pow(2, 0.5)
```

```json output
1.4142135623730951
```

A negative integer power fails.

```lina
pow(2, -1)
```

```text error
error[LR003]: cannot raise 2 to the negative integer power -1
```

## `random`

Returns a pseudo-random number from `0` up to, but not including, `1`. Each
call returns a new number. Scale and round it for other ranges, or use
`randomInt` for integers.

### Examples

The result is always below `1`.

```lina
random() < 1
```

```json output
true
```

A random discount between 0 and 10 percent, for example `7.3`.

```lina norun
round(random() * 100) / 10
```

## `randomInt`

Returns a pseudo-random integer from `0` up to, but not including,
`upperBound`, which must be a whole number of at least `1`: a bound of `0`,
a negative one or a fractional one fails with `InvalidArgument`.

### Parameters

| Name | Description |
| --- | --- |
| `upperBound` | The bound; results are below it. |

### Examples

A dice roll gives a number from 0 to 5.

```lina
randomInt(6) < 6
```

```json output
true
```

Pick a random warehouse, for example `"WH-2"`.

```lina norun
var warehouses = ["WH-1", "WH-2", "WH-3"]
---
warehouses[randomInt(sizeOf(warehouses))]
```

A bound of `1` leaves only `0`; a bound of `0` leaves nothing and fails.

```lina
import { try } from "lina::Runtime"
---
[randomInt(1), try(() -> randomInt(0)).success]
```

```json output
[
  0,
  false
]
```

## `read`

Parses `content` in the data format named by `mime` and returns the value.
Use it for data that arrives embedded in another document, such as a JSON
string inside a JSON field or a CSV attachment. `content` may be text or a
binary. The `properties` are the reader properties of the format, the same
as on an `input` header, for example `separator` for CSV.

Without `mime`, the content is read as Lina syntax, which also accepts
JSON. Malformed content fails with an error that names the format, and a
`null` content fails.

### Parameters

| Name | Description |
| --- | --- |
| `content` | The text or binary to parse. |
| `mime` | The format, as a MIME type such as `"application/json"` or `"application/csv"`. Defaults to Lina syntax. |
| `properties` | Reader properties of the format. Defaults to `{}`, which `null` also stands for. |

### Examples

Parse a JSON string held in a field.

```json input
{ "id": "ORD-7", "lines": "[{\"sku\": \"A1\", \"qty\": 2}]" }
```

```lina
output application/json
---
{ id: payload.id, lines: read(payload.lines, "application/json") }
```

```json output
{
  "id": "ORD-7",
  "lines": [
    {
      "sku": "A1",
      "qty": 2
    }
  ]
}
```

Reader properties set the CSV separator. CSV values are strings.

```lina
read("sku;qty\nA1;2\nB2;5", "application/csv", { separator: ";" })
```

```json output
[
  {
    "sku": "A1",
    "qty": "2"
  },
  {
    "sku": "B2",
    "qty": "5"
  }
]
```

XML keeps its attributes, which are selected with `.@`.

```lina
var doc = read("<order id=\"7\"><sku>A1</sku></order>", "application/xml")
---
{ id: doc.order.@id, sku: doc.order.sku }
```

```json output
{
  "id": "7",
  "sku": "A1"
}
```

Malformed content fails.

```lina
read("{\"sku\": ", "application/json")
```

```text error
error[LR007]: cannot read `{"sku": ` as JSON: unexpected end of the input, expected a value (line 1, column 9)
```

## `readUrl`

Reads the resource at `url` and parses it like `read`, in the format named
by `mime` with the reader `properties`. Which URLs can be read depends on
the host. A `classpath://` URL names a resource in the host's resource
path, without saying where it is stored: the command line reads it from the
module path (`--path`), and the Java bindings from the JVM class path.
`file:` URLs are read only under the directory given with `--file-root`.
Every other URL, and every URL when the privilege is withheld, is refused
with `LR009`. A resource that does not exist fails with `LR008`.

Without `mime`, the resource is read as Lina syntax, which also accepts
JSON.

### Parameters

| Name | Description |
| --- | --- |
| `url` | The resource to read, such as `classpath://prices.json`. |
| `mime` | The format, as a MIME type. Defaults to Lina syntax. |
| `properties` | Reader properties of the format. Defaults to `{}`, which `null` also stands for. |

### Examples

Look up prices from a file in the module path. The script runs with
`--path .`, and `prices.json` lies in that directory.

```json input="prices"
[{ "sku": "A1", "price": 19.99 }, { "sku": "B2", "price": 5.5 }]
```

```lina args="--path ."
var prices = readUrl("classpath://prices.json", "application/json")
---
prices filter (p) -> p.sku == "B2"
```

```json output
[
  {
    "sku": "B2",
    "price": 5.5
  }
]
```

On the CLI, a missing resource under a configured module path fails with `LR008`.

```lina args="--path ." cli
readUrl("classpath://missing.json", "application/json")
```

```text error
error[LR008]: cannot find the resource `missing.json`
```

Without a module path or file root, the command line refuses the URL.

```lina
readUrl("https://example.com/prices.json", "application/json")
```

```text error
error[LR009]: reading `https://example.com/prices.json` is not allowed
```

## `reduce`

Combines the items of `items` into one value. `reducer` is called for each
item with the item and the accumulator, and its result is the accumulator
for the next item; the last result is returned. The start value comes from
the default of the accumulator parameter, as in `(item, total = 0) -> …`.
Without a default, the first item is the start value and the reducer starts
at the second item.

On an empty array, `reduce` returns the default, or `null` without one.
With a string, the reducer receives one character at a time. A `null`
value gives `null`.

### Parameters

| Name | Description |
| --- | --- |
| `items` | The array to combine. |
| `text` | A string, combined character by character. |
| `value` | `null`, which gives `null`. |
| `reducer` | A function of the item and the accumulator that returns the new accumulator. |

### Examples

Add up prices, starting from `0`.

```lina
[19.99, 5.01, 10] reduce ((price, total = 0) -> total + price)
```

```json output
35
```

Without a start value, the first item starts the accumulator. Here it finds
the largest quantity.

```lina
[3, 9, 4] reduce ((qty, largest) -> if (qty > largest) qty else largest)
```

```json output
9
```

On an empty array, the default is the result.

```lina
[] reduce ((price, total = 0) -> total + price)
```

```json output
0
```

A string is reduced character by character.

```lina
"abc" reduce ((char, reversed = "") -> char ++ reversed)
```

```json output
"cba"
```

## `replace`

Starts a replacement in `text`: it finds every match of `matcher` and
returns a function that `with` completes with the replacement. A string
matcher matches literally, so `"."` replaces dots, not every character. A
regex matcher, such as `/\d+/`, matches a pattern. Every match is
replaced, not only the first. A `null` text gives `null` after `with`.

Write it as `text replace matcher with replacement`: without a `{` after
it, `with` is the function that completes the replacement. For plain text,
`replaceAll` in `lina::core::Strings` is simpler.

### Parameters

| Name | Description |
| --- | --- |
| `text` | The text to change. |
| `matcher` | The text or regular expression to find. |

### Examples

Replace the trailing number of an order ID.

```lina
"ORD-2024-0042" replace /\d+$/ with "0043"
```

```json output
"ORD-2024-0043"
```

A string matcher is literal and replaces every occurrence.

```lina
"10.03.2024" replace "." with "-"
```

```json output
"10-03-2024"
```

A function replacement receives the match and its groups, here to reorder a
date.

```lina
"2024-03-10" replace /(\d+)-(\d+)-(\d+)/ with (m) -> m[3] ++ "." ++ m[2] ++ "." ++ m[1]
```

```json output
"10.03.2024"
```

## `round`

Rounds `number` to the nearest integer. Halves round away from zero, so
`2.5` gives `3` and `-2.5` gives `-3`. To round to decimal places, multiply
first and divide afterwards, or use a `format` when writing the number. A
`null` argument fails.

### Parameters

| Name | Description |
| --- | --- |
| `number` | The number to round. |

### Examples

Halves round away from zero.

```lina
[round(2.5), round(-2.5), round(2.4), round(19.99)]
```

```json output
[
  3,
  -3,
  2,
  20
]
```

Round a price to cents. Numbers are exact decimals, so `2.675` rounds up.

```lina
round(2.675 * 100) / 100
```

```json output
2.68
```

## `scan`

Finds every match of `matcher` in `text` and returns one array per match:
the whole match first, then each capture group. Matches do not overlap and
are listed in order. No match gives an empty array, and a `null` text gives
`null`.

### Parameters

| Name | Description |
| --- | --- |
| `text` | The text to search. |
| `matcher` | The regular expression, usually a literal such as `/\d+/`. |

### Examples

Split stock codes into letter and number.

```lina
"A1 B22 C3" scan /([A-Z])(\d+)/
```

```json output
[
  [
    "A1",
    "A",
    "1"
  ],
  [
    "B22",
    "B",
    "22"
  ],
  [
    "C3",
    "C",
    "3"
  ]
]
```

Without groups, each match is an array with one item. Take the first item
for a flat list.

```lina
("Invoices 7, 12 and 104" scan /\d+/) map (m) -> m[0]
```

```json output
[
  "7",
  "12",
  "104"
]
```

## `sizeOf`

Returns the number of items of an array, entries of an object, bytes of a
binary or characters of a string. A `null` value gives `null`.

Strings are counted in characters (Unicode scalar values): an emoji counts
as one, and a letter followed by a combining accent counts as two.

### Parameters

| Name | Description |
| --- | --- |
| `value` | The array, object, string or binary to measure. |

### Examples

Sizes of the different kinds of value.

```lina
output application/json
---
{
  text: sizeOf("Lina"),
  lines: sizeOf([{ sku: "A1" }, { sku: "B2" }, { sku: "C3" }]),
  fields: sizeOf({ sku: "A1", qty: 2 }),
  bytes: sizeOf("ü" as Binary)
}
```

```json output
{
  "text": 4,
  "lines": 3,
  "fields": 2,
  "bytes": 2
}
```

An emoji counts as one character.

```lina
sizeOf("👍")
```

```json output
1
```

## `splitBy`

Splits `text` at each occurrence of `separator` and returns the parts. A
string separator is literal, so `"."` splits at dots. A regex separator,
such as `/\s*;\s*/`, splits at each match of the pattern. Empty parts in the
middle and at the start are kept, but empty parts at the end are dropped.
An empty separator splits the text into characters. A `null` text gives
`null`.

### Parameters

| Name | Description |
| --- | --- |
| `text` | The text to split. |
| `separator` | The text or regular expression to split at. |

### Examples

Split a CSV header line.

```lina
"sku,qty,price" splitBy ","
```

```json output
[
  "sku",
  "qty",
  "price"
]
```

A regex separator absorbs the spaces around it.

```lina
"A1 ;B2;  C3" splitBy /\s*;\s*/
```

```json output
[
  "A1",
  "B2",
  "C3"
]
```

An empty field in the middle stays, but trailing empty fields are dropped.

```lina
"A1,B2,,C3,," splitBy ","
```

```json output
[
  "A1",
  "B2",
  "",
  "C3"
]
```

## `sqrt`

Returns the square root of `number`, computed in binary floating point.
The root of a perfect square that a double holds exactly is exact; other
roots are approximate, to about 16 significant digits. A number outside the
range of a double fails with numeric overflow (`sqrt(1e400)`), and so do a
negative number and `null`.

### Parameters

| Name | Description |
| --- | --- |
| `number` | The number, zero or greater. |

### Examples

Perfect squares give exact roots; others are approximate.

```lina
[sqrt(144), sqrt(0.25), sqrt(2)]
```

```json output
[
  12,
  0.5,
  1.4142135623730951
]
```

## `startsWith`

Returns `true` when `text` begins with `prefix`. The comparison is exact
and case-sensitive. Every text starts with the empty prefix. A `null` text
gives `false`.

### Parameters

| Name | Description |
| --- | --- |
| `text` | The text to test. |
| `prefix` | The beginning to look for. |

### Examples

Recognize order IDs.

```lina
"ORD-1042" startsWith "ORD-"
```

```json output
true
```

Case matters, and `null` gives `false`.

```lina
output application/json
---
{ lowercase: "ORD-1042" startsWith "ord-", missing: null startsWith "ORD-" }
```

```json output
{
  "lowercase": false,
  "missing": false
}
```

## `sum`

Returns the sum of the numbers in `values`. Numbers are exact decimals, so
`0.1` and `0.2` add up to `0.3`. The sum is a computed number, so it prints
canonically even of one item: `sum([1.50])` is `1.5`. An empty array gives `0`. A `null` array
fails, and so does a `null` item; remove those first, for example with
`filter`.

### Parameters

| Name | Description |
| --- | --- |
| `values` | The numbers to add. |

### Examples

The total of an invoice's lines.

```json input
{ "lines": [{ "sku": "A1", "amount": 19.99 }, { "sku": "B2", "amount": 5.01 }, { "sku": "C3", "amount": 10 }] }
```

```lina
output application/json
---
{ total: sum(payload.lines map (line) -> line.amount) }
```

```json output
{
  "total": 35
}
```

Decimals add up exactly, and an empty array gives `0`.

```lina
[sum([0.1, 0.2]), sum([])]
```

```json output
[
  0.3,
  0
]
```

## `then`

Calls `callback` with `value` and returns its result. Use it at the end of
a chain of operators to work on the whole intermediate result, without a
`var`. When `value` is `null`, `then` returns `null` without calling the
callback. The callback must still be a function of one argument:
`then(null, null)` fails with `TypeMismatch`.

### Parameters

| Name | Description |
| --- | --- |
| `value` | The value to pass on. |
| `callback` | The function that receives the value. |

### Examples

Sum the prices once they are collected.

```lina
[19.99, 5.01] then (prices) -> sum(prices)
```

```json output
25
```

Build a summary from a filtered list.

```json input
[{ "sku": "A1", "qty": 2 }, { "sku": "B2", "qty": 0 }]
```

```lina
output application/json
---
payload filter ((line) -> line.qty > 0) then (lines) -> { count: sizeOf(lines), skus: lines map (l) -> l.sku }
```

```json output
{
  "count": 1,
  "skus": [
    "A1"
  ]
}
```

A `null` value skips the callback.

```lina
null then (value) -> "never called"
```

```json output
null
```

## `to`

Returns the range of numbers from `from` to `to`, both included, in steps
of one. The range counts down when `from` is larger than `to`. With a
fractional start, the steps keep its fraction and stop before passing `to`.
A range is an array and works with `map`, `filter` and the other array
functions. Inside a selector, `0 to 2` selects a slice, as in
`"ORD-1042"[0 to 2]`.

### Parameters

| Name | Description |
| --- | --- |
| `from` | The first number. |
| `to` | The last number. |

### Examples

Label the quarters of a year.

```lina
to(1, 4) map (n) -> "Q$(n)"
```

```json output
[
  "Q1",
  "Q2",
  "Q3",
  "Q4"
]
```

A range can count down.

```lina
to(3, 1)
```

```json output
[
  3,
  2,
  1
]
```

A fractional start keeps its fraction.

```lina
to(1.5, 3.7)
```

```json output
[
  1.5,
  2.5,
  3.5
]
```

## `trim`

Removes whitespace from the start and the end of `text` and returns the
rest. Spaces, tabs and line breaks are removed; whitespace inside the text
stays. A no-break space (U+00A0) is not removed. A `null` text gives
`null`.

### Parameters

| Name | Description |
| --- | --- |
| `text` | The text to trim. |

### Examples

Clean up a name from a form.

```lina
trim("  Ana Berg  ")
```

```json output
"Ana Berg"
```

Tabs and line breaks go too, but inner spaces stay.

```lina
trim("\t Ana   Berg \r\n")
```

```json output
"Ana   Berg"
```

## `typeOf`

Returns the type of `value`, such as `String`, `Number`, `Date`, `Array`,
`Object` or `Null`. The result is a type, which can be compared with a
type name, as in `typeOf(x) == Number`. Written to the output, it becomes
the type's name as text.

### Parameters

| Name | Description |
| --- | --- |
| `value` | Any value. |

### Examples

The types of several values.

```lina
output application/json
---
{
  date: typeOf("2024-03-15" as Date),
  sku: typeOf("A1"),
  qty: typeOf(2),
  note: typeOf(null),
  lines: typeOf([]),
  check: typeOf((x) -> x)
}
```

```json output
{
  "date": "Date",
  "sku": "String",
  "qty": "Number",
  "note": "Null",
  "lines": "Array",
  "check": "Function"
}
```

Compare the result with a type name.

```json input
{ "qty": "2" }
```

```lina
output application/json
---
{ qtyIsNumber: typeOf(payload.qty) == Number }
```

```json output
{
  "qtyIsNumber": false
}
```

## `unzip`

Turns an array of rows into an array of columns: the first items of all
rows, then the second items, and so on. It undoes `zip`. Rows of different
lengths are cut to the shortest, so an empty array or an empty row gives
`[]`. An item that is not an array, or a `null` argument, fails.

### Parameters

| Name | Description |
| --- | --- |
| `items` | The rows, each an array. |

### Examples

Separate SKUs from quantities.

```lina
unzip([["A1", 2], ["B2", 5]])
```

```json output
[
  [
    "A1",
    "B2"
  ],
  [
    2,
    5
  ]
]
```

The shortest row sets the number of columns.

```lina
unzip([["A1", 2, true], ["B2", 5]])
```

```json output
[
  [
    "A1",
    "B2"
  ],
  [
    2,
    5
  ]
]
```

## `upper`

Returns `text` in uppercase, using the Unicode case rules. Some letters
grow: `ß` becomes `SS`, so the result can be longer than the input. `null`
gives `null`.

### Parameters

| Name | Description |
| --- | --- |
| `text` | The text to convert. |

### Examples

Normalize a status code.

```lina
upper("order shipped")
```

```json output
"ORDER SHIPPED"
```

`ß` becomes two letters.

```lina
upper("Straße")
```

```json output
"STRASSE"
```

## `uuid`

Returns a random version-4 UUID as a 36-character string of lowercase
hexadecimal digits and hyphens. Each call returns a new value.

### Examples

An ID for a new record, for example
`"3f6c1a2e-8b4d-4c5e-9f1a-2b3c4d5e6f70"`.

```lina norun
{ id: uuid(), sku: "A1" }
```

Every UUID has the same layout.

```lina
uuid() matches /[0-9a-f]{8}-[0-9a-f]{4}-4[0-9a-f]{3}-[89ab][0-9a-f]{3}-[0-9a-f]{12}/
```

```json output
true
```

## `valuesOf`

Returns the values of `object` as an array, in entry order. Values of
repeated keys are all included, and nested objects are returned as they
are. A `null` object gives `null`.

### Parameters

| Name | Description |
| --- | --- |
| `object` | The object whose values are returned. |

### Examples

The values of a record.

```lina
valuesOf({ sku: "A1", qty: 2 })
```

```json output
[
  "A1",
  2
]
```

Total the quantities of an object keyed by SKU.

```json input
{ "A1": 2, "B2": 5, "C3": 1 }
```

```lina
output application/json
---
sum(valuesOf(payload))
```

```json output
8
```

## `with`

Completes a `replace`, or an `update` from `lina::util::Values`: it calls
`toBeReplaced`, the function they return, with `replacer`, so `replacer` is
what that function takes. After `text replace matcher`, `replacer` is either
a string or a function.
A string replaces each match as it is; `$1` and similar have no special
meaning. A function receives the match as an array, the whole match first
and then the capture groups, and the number of the match, starting at `0`;
it returns the replacement text. Any other replacement, such as a number,
fails with `TypeMismatch`, also when the text is `null`.

Call it infix after a `replace`, `text replace matcher with replacer`:
without a `{` after it, `with` is this function, and with one it updates an
object.

### Parameters

| Name | Description |
| --- | --- |
| `toBeReplaced` | The result of `text replace matcher`, or of `Values.update(value, path)`. |
| `replacer` | The replacement: for `replace`, text or a function of the match and its number; for `update`, the new value or a function of the old one. |

### Examples

Uppercase the letters of a SKU.

```lina
"sku-a1" replace /[a-z]+/ with (m) -> upper(m[0])
```

```json output
"SKU-A1"
```

Pad every number to three digits.

```lina
"Invoice 7 of 12" replace /\d+/ with (m) -> leftPad(m[0], 3, "0")
```

```json output
"Invoice 007 of 012"
```

The second parameter numbers the matches.

```lina
"A? B? C?" replace "?" with (m, n) -> "$(n + 1)"
```

```json output
"A1 B2 C3"
```

## `write`

Writes `value` in the data format named by `mime` and returns the text.
Use it to embed one document in another, such as a JSON string in a field
or a CSV attachment. The `properties` are the writer properties of the
format, the same as on an `output` header, for example `indent` for JSON or
`separator` for CSV. Formats that produce bytes, such as
`application/octet-stream`, return a `Binary`.

Without `mime`, the value is written in Lina syntax. `null` is written as
the format writes it, for JSON the text `null`. A value the format cannot
represent fails, such as a bare string as an XML document.

### Parameters

| Name | Description |
| --- | --- |
| `value` | The value to write. |
| `mime` | The format, as a MIME type such as `"application/json"`. Defaults to Lina syntax. |
| `properties` | Writer properties of the format. Defaults to `{}`, which `null` also stands for. |

### Examples

Embed an order as compact JSON text in a message.

```lina
output application/json
---
{ type: "order", body: write({ sku: "A1", qty: 2 }, "application/json", { indent: false }) }
```

```json output
{
  "type": "order",
  "body": "{\"sku\":\"A1\",\"qty\":2}"
}
```

Write CSV; with a text output, the result is printed as it is.

```lina
output text/plain
---
write([{ sku: "A1", qty: 2 }, { sku: "B2", qty: 5 }], "application/csv")
```

```text output
sku,qty
A1,2
B2,5
```

Writer properties change the separator and drop the header.

```lina
write([{ sku: "A1", qty: 2 }], "application/csv", { header: false, separator: ";" })
```

```json output
"A1;2\n"
```

## `xsiType`

Returns an object with one field, the `xsi:type` attribute, whose value
names the type `name` in `namespace`, as in `inv:Invoice`. The XML writer
declares the type's namespace where the attribute is used, so the
`xsi:type` value resolves in the output. `namespace` must be a namespace
declared with `ns`; a string fails.

In an attribute list, select the field with `.type`. The key needs the
`xsi` prefix, so declare
`ns xsi http://www.w3.org/2001/XMLSchema-instance` as well.

### Parameters

| Name | Description |
| --- | --- |
| `name` | The local name of the type. |
| `namespace` | The namespace of the type, declared with `ns`. |

### Examples

Mark an element as an invoice of a schema type. Both namespaces are
declared on the element.

```lina
ns xsi http://www.w3.org/2001/XMLSchema-instance
ns inv http://shop.example/invoice
output application/xml
---
{ invoice @(xsi#type: xsiType("Invoice", inv).type): { id: "INV-7", total: 120 } }
```

```xml output
<?xml version='1.0' encoding='UTF-8'?>
<invoice xmlns:inv="http://shop.example/invoice" xmlns:xsi="http://www.w3.org/2001/XMLSchema-instance" xsi:type="inv:Invoice">
  <id>INV-7</id>
  <total>120</total>
</invoice>
```

Written as JSON, the result is an object with the field `type`.

```lina
ns inv http://shop.example/invoice
---
xsiType("Invoice", inv)
```

```json output
{
  "type": "inv:Invoice"
}
```

## `zip`

Pairs the items of `left` and `right` by position and returns an array of
two-item arrays. It stops at the end of the shorter array, so extra items
are dropped. A `null` argument fails. `unzip` reverses it.

### Parameters

| Name | Description |
| --- | --- |
| `left` | The first items of the pairs. |
| `right` | The second items of the pairs. |

### Examples

Pair SKUs with quantities; `C3` has no quantity and is dropped.

```lina
zip(["A1", "B2", "C3"], [2, 5])
```

```json output
[
  [
    "A1",
    2
  ],
  [
    "B2",
    5
  ]
]
```

Turn the pairs into records.

```lina
["A1", "B2"] zip [2, 5] map (pair) -> { sku: pair[0], qty: pair[1] }
```

```json output
[
  {
    "sku": "A1",
    "qty": 2
  },
  {
    "sku": "B2",
    "qty": 5
  }
]
```
