---
module: lina::Core
---

# Functions

## `++`

Joins two values of the same kind. Two arrays give one array with the items
of `left` followed by those of `right`. Two strings give one string. Two
objects give one object with the fields of `left` followed by those of
`right`. Fields are not merged: a key that appears in both objects appears
twice in the result.

A `Date` followed by a `LocalTime` gives a `LocalDateTime`; a `Date`
followed by a `Time` gives a `DateTime` with the offset of the time.

A `null` on either side fails, as do an array and a string together. Only
strings are joined as text: a number or boolean next to a string fails, so
`"INV-" ++ 42` is an error. Write `"INV-" ++ (42 as String)` or `"INV-$(42)"`.

### Parameters

| Name | Description |
| --- | --- |
| `left` | The first value: an array, object, string or date. |
| `right` | The value to append: of the same kind as `left`, or a time when `left` is a date. |

### Examples

Two arrays of order lines become one.

```lina
[{ sku: "A1", qty: 2 }] ++ [{ sku: "B2", qty: 1 }]
```

```json output
[
  {
    "sku": "A1",
    "qty": 2
  },
  {
    "sku": "B2",
    "qty": 1
  }
]
```

A date and a time with an offset combine into a date-time.

```lina
("2024-03-15" as Date) ++ ("09:30:00+01:00" as Time)
```

```json output
"2024-03-15T09:30:00+01:00"
```

Joining objects keeps both fields when a key repeats. Use `mergeWith` from
`lina::core::Objects` to replace values instead.

```lina
{ id: "C-7", status: "new" } ++ { status: "active" }
```

```json output
{
  "id": "C-7",
  "status": "new",
  "status": "active"
}
```

## `--`

Removes items from an array or fields from an object.

With two arrays, the result keeps the items of `left` that do not appear in
`right`, in their original order; every occurrence is removed. Items are
compared with `==`, so they must have the same type: `"1"` in `right` does
not remove the number `1`. A key and a string of its name are equal.

With an object on the left, `right` names the fields to remove: one name, or
an array of names or keys. Every field with such a name is removed, also
when the key repeats. When `right` is an object, a field is removed only
when `right` has the same key with an equal value.

A `null` on the left gives `null`.

### Parameters

| Name | Description |
| --- | --- |
| `left` | The array or object to remove from. |
| `right` | The items to remove from an array; for an object, the field names or the fields to remove. |

### Examples

Internal fields are removed from a customer record before it is sent on.

```lina
{ id: "C-7", name: "Ada Berg", internalNote: "VIP", score: 91 } -- ["internalNote", "score"]
```

```json output
{
  "id": "C-7",
  "name": "Ada Berg"
}
```

Every occurrence of a removed item goes, in an array.

```lina
["A1", "B2", "A1", "C3"] -- ["A1"]
```

```json output
[
  "B2",
  "C3"
]
```

With an object on the right, only fields whose value matches are removed.

```lina
{ status: "open", priority: "high" } -- { status: "open", priority: "low" }
```

```json output
{
  "priority": "high"
}
```

## `<<`

Returns a new array with `item` added at the end of `items`. The item is
added as one value: an array becomes a nested array, and `null` is added as
`null`. Use `++` to append the items of another array.

A `null` instead of the array fails.

### Parameters

| Name | Description |
| --- | --- |
| `items` | The array to extend. |
| `item` | The value to add at the end. |

### Examples

A new SKU is added to a list.

```lina
["A1", "B2"] << "C3"
```

```json output
[
  "A1",
  "B2",
  "C3"
]
```

An array is added as one nested item, not item by item.

```lina
["A1"] << ["B2", "C3"]
```

```json output
[
  "A1",
  [
    "B2",
    "C3"
  ]
]
```

## `>>`

Does one of two things, depending on its arguments.

With a date-time on the left and a zone on the right, it returns the same
instant as seen in that zone. The zone is a `TimeZone`, a zone name such as
`"Europe/Berlin"`, or an offset such as `"+05:30"`. A `LocalDateTime` is
read as UTC. An unknown zone name fails.

With an array on the right, it returns a new array with `item` added at the
front. The item is added as one value, also when it is `null` or an array.

### Parameters

| Name | Description |
| --- | --- |
| `dateTime` | The date-time to shift. |
| `zone` | The zone to show it in: a `TimeZone`, a zone name or an offset. |
| `item` | The value to add at the front. |
| `array` | The array to extend. |

### Examples

A UTC timestamp shown in New York time keeps the instant and gets the local
offset.

```lina
("2024-03-15T09:30:00Z" as DateTime) >> "America/New_York"
```

```json output
"2024-03-15T05:30:00-04:00"
```

A `LocalDateTime` is read as UTC before it is shifted.

```lina
("2024-03-15T09:30:00" as LocalDateTime) >> "+05:30"
```

```json output
"2024-03-15T15:00:00+05:30"
```

With an array on the right, the item goes in front.

```lina
"ORD-1" >> ["ORD-2", "ORD-3"]
```

```json output
[
  "ORD-1",
  "ORD-2",
  "ORD-3"
]
```

## `abs`

Returns the absolute value of a number: the number without its sign. Text
fails: convert it with `as Number` first. `null` fails.

### Parameters

| Name | Description |
| --- | --- |
| `number` | The number. |

### Examples

A refund recorded as a negative amount gives its size.

```lina
abs(-42.5)
```

```json output
42.5
```

The size of the difference between an invoice total and the payment.

```json input
{ "invoiceTotal": 120.00, "paid": 135.50 }
```

```lina
output application/json
---
{ difference: abs(payload.invoiceTotal - payload.paid) }
```

```json output
{
  "difference": 15.5
}
```

## `avg`

Returns the arithmetic mean of the numbers in `values`: their sum, added
to `0` one by one, divided by their count with `/`. The result therefore has
the scale `/` gives, and is a decimal with up to 34 significant digits when
the division does not come out even; round it with `round` or
`Numbers.toDecimal` for display. Strings are not converted: `avg(["1"])`
fails.

An empty array fails with a division by zero, and a `null` item fails. Use
`if (isEmpty(values)) … else avg(values)` when the array may be empty.

### Parameters

| Name | Description |
| --- | --- |
| `values` | The numbers to average. |

### Examples

The average order value.

```json input
[
  { "id": "ORD-1", "total": 19.99 },
  { "id": "ORD-2", "total": 5.01 },
  { "id": "ORD-3", "total": 12.5 }
]
```

```lina
avg(payload map (order) -> order.total)
```

```json output
12.5
```

A mean that does not come out even keeps many digits.

```lina
avg([1, 2, 2])
```

```json output
1.666666666666666666666666666666667
```

An empty array fails.

```lina
avg([])
```

```text error
error[LR003]: cannot take the average of an empty array
```

## `ceil`

Rounds a number up to the next integer, towards positive infinity. An
integer stays as it is. For negative numbers, rounding up moves towards
zero: `ceil(-1.5)` is `-1`. Text fails: convert it with `as Number`
first. `null` fails.

### Parameters

| Name | Description |
| --- | --- |
| `number` | The number to round. |

### Examples

The number of boxes needed for 41 items at 12 per box.

```lina
ceil(41 / 12)
```

```json output
4
```

A negative number rounds towards zero.

```lina
ceil(-1.5)
```

```json output
-1
```

## `contains`

Returns `true` when `text` contains `toFind`, or when `items` contains
`item`, and `false` otherwise.

For text, `toFind` is a string or a regular expression such as `/\d+/`;
a regex needs to match only part of the text. The comparison is case
sensitive, and an empty string is contained in every text. For an array,
an item is found when it equals `item`: objects and arrays compare by
content, and `1` equals `1.0` but not `"1"`.

A `null` text gives `false`.

### Parameters

| Name | Description |
| --- | --- |
| `text` | The text to search. |
| `toFind` | The string or regex to look for. |
| `items` | The array to search. |
| `item` | The value to look for. |

### Examples

A status list is checked for one value.

```lina
["paid", "shipped"] contains "shipped"
```

```json output
true
```

A regex finds a year-and-number pattern anywhere in an order id.

```lina
"ORD-2024-0042" contains /\d{4}-\d{4}/
```

```json output
true
```

The search is case sensitive.

```lina
"Invoice INV-17" contains "invoice"
```

```json output
false
```

## `daysBetween`

Returns the number of calendar days from `from` to `to`. The result is
negative when `to` is earlier than `from`.

Both arguments must be Dates. Text and date-times are not dates: convert
them with `as Date`, which keeps a date-time's own calendar date, so 23:00
on one day and 01:00 on the next are one day apart. `null` fails.

### Parameters

| Name | Description |
| --- | --- |
| `from` | The start date. |
| `to` | The end date. |

### Examples

The days between an invoice date and its due date. February 2024 has 29
days.

```lina
daysBetween("2024-02-01" as Date, "2024-03-01" as Date)
```

```json output
29
```

How many days late each payment arrived; an early payment gives a negative
number.

```json input
[
  { "invoice": "INV-1", "due": "2024-03-15", "paid": "2024-03-18" },
  { "invoice": "INV-2", "due": "2024-03-15", "paid": "2024-03-10" }
]
```

```lina
payload map (row) -> {
  invoice: row.invoice,
  daysLate: daysBetween(row.due as Date, row.paid as Date)
}
```

```json output
[
  {
    "invoice": "INV-1",
    "daysLate": 3
  },
  {
    "invoice": "INV-2",
    "daysLate": -5
  }
]
```

Two date-times two hours apart but on different dates count as one day
once they are converted to their dates.

```lina
daysBetween(
  ("2024-03-01T23:00:00" as LocalDateTime) as Date,
  ("2024-03-02T01:00:00" as LocalDateTime) as Date
)
```

```json output
1
```

## `distinctBy`

Removes duplicates. The `criteria` lambda computes a value for each item;
an item is kept only when no earlier item gave an equal value. The kept
items stay in their original order.

For an array, the lambda gets the item and its index. For an object, it
gets the value and the key of each field, and the result is an object with
the kept fields. Values compare as `==` does: `1` equals `1.0` but not
`"1"`, and objects with the same fields in another order differ.

A `null` input gives `null`.

### Parameters

| Name | Description |
| --- | --- |
| `items` | The array to remove duplicates from. |
| `criteria` | A lambda that gives the value to compare: called with the item and its index, or with the value and key of a field. |
| `object` | The object to remove duplicate fields from. |
| `value` | A `null` input. |

### Examples

One order per customer: the first one is kept.

```json input
[
  { "order": "ORD-1", "customer": "C-7" },
  { "order": "ORD-2", "customer": "C-9" },
  { "order": "ORD-3", "customer": "C-7" }
]
```

```lina
payload distinctBy (row) -> row.customer
```

```json output
[
  {
    "order": "ORD-1",
    "customer": "C-7"
  },
  {
    "order": "ORD-2",
    "customer": "C-9"
  }
]
```

Email addresses that differ only in case count as one when the lambda
lowers them.

```lina
["ada@example.com", "Ada@Example.com", "bo@example.com"] distinctBy (email) -> lower(email)
```

```json output
[
  "ada@example.com",
  "bo@example.com"
]
```

For an object, fields whose value repeats are removed.

```lina
{ mon: "open", tue: "closed", wed: "open" } distinctBy (status) -> status
```

```json output
{
  "mon": "open",
  "tue": "closed"
}
```

## `endsWith`

Returns `true` when `text` ends with `suffix`, and `false` otherwise. The
comparison is case sensitive. Every text ends with the empty string. A
`null` text gives `false`.

### Parameters

| Name | Description |
| --- | --- |
| `text` | The text to check. |
| `suffix` | The ending to look for. |

### Examples

A file name is checked for its extension.

```lina
endsWith("invoice-2024-03.pdf", ".pdf")
```

```json output
true
```

The check is case sensitive, so lower the name first to accept any case.

```lina
{
  exact: endsWith("SCAN.PDF", ".pdf"),
  anyCase: endsWith(lower("SCAN.PDF"), ".pdf")
}
```

```json output
{
  "exact": false,
  "anyCase": true
}
```

A missing value gives `false` instead of failing.

```lina
endsWith(null, ".pdf")
```

```json output
false
```

## `entriesOf`

Returns the fields of an object as an array of records, in order. Each
record has the field's `key`, its `value` and its `attributes`, an object
that is empty unless the field has attributes, as XML elements often do.
A key that repeats gives one record per field.

The `key` of each record is a `Key`, not a string: compare it after
`as String`. An empty object gives an empty array, and `null` gives `null`.

### Parameters

| Name | Description |
| --- | --- |
| `object` | The object to list. |

### Examples

The fields of an order line.

```lina
entriesOf({ sku: "A1", qty: 2 })
```

```json output
[
  {
    "key": "sku",
    "value": "A1",
    "attributes": {}
  },
  {
    "key": "qty",
    "value": 2,
    "attributes": {}
  }
]
```

The attributes of an XML element appear in `attributes`.

```xml input
<order id="17" currency="EUR"><total>42.50</total></order>
```

```lina
entriesOf(payload) map (entry) -> {
  name: entry.key as String,
  id: entry.attributes.id,
  currency: entry.attributes.currency
}
```

```json output
[
  {
    "name": "order",
    "id": "17",
    "currency": "EUR"
  }
]
```

## `filter`

Keeps the items for which `criteria` returns `true` and drops the rest. The
order is kept.

For an array, the lambda gets the item and its index, and the result is an
array. For a string, it gets each character and its index, and the result
is the string of the kept characters. The lambda must return a Boolean; a
lambda that returns `null` fails. A `null` input gives `null`.

### Parameters

| Name | Description |
| --- | --- |
| `items` | The array to filter. |
| `criteria` | A lambda that returns `true` for what to keep: called with the item or character and its index. |
| `text` | The string to filter. |
| `value` | A `null` input. |

### Examples

The orders above a threshold.

```json input
[
  { "id": "ORD-1", "total": 5 },
  { "id": "ORD-2", "total": 120 },
  { "id": "ORD-3", "total": 48 }
]
```

```lina
payload filter (order) -> order.total > 40
```

```json output
[
  {
    "id": "ORD-2",
    "total": 120
  },
  {
    "id": "ORD-3",
    "total": 48
  }
]
```

The index picks every other item.

```lina
["A1", "B2", "C3", "D4"] filter (sku, index) -> isEven(index)
```

```json output
[
  "A1",
  "C3"
]
```

On a string, the kept characters form a new string.

```lina
"A1-B2 C3" filter (character) -> character != " " && character != "-"
```

```json output
"A1B2C3"
```

## `filterObject`

Keeps the fields of an object for which `criteria` returns `true` and drops
the rest. The order is kept, and repeated keys are tested one by one.

The lambda gets the value, the key and the index of each field. The key is
a `Key`; it equals a string of its name, so `key == "tax"` works. A `null`
input gives `null`.

### Parameters

| Name | Description |
| --- | --- |
| `object` | The object to filter. |
| `criteria` | A lambda that returns `true` for the fields to keep: called with the value, the key and the index. |
| `value` | A `null` input. |

### Examples

Fields without a value are dropped from a customer record.

```lina
{ name: "Ada Berg", phone: null, email: "ada@example.com" } filterObject (value) -> value != null
```

```json output
{
  "name": "Ada Berg",
  "email": "ada@example.com"
}
```

A field is dropped by its name; the key is compared as a string.

```lina
{ net: 100, tax: 19, fee: 3 } filterObject (value, key) -> (key as String) != "tax"
```

```json output
{
  "net": 100,
  "fee": 3
}
```

## `find`

Returns the indexes of every occurrence, as an array; an empty array when
there is none.

In a string, `matcher` is a string or a regex such as `/\d+/`. With a
string, the indexes are those of each match, which do not overlap: `"aa"`
is found twice in `"aaaa"`, at 0 and 2. With a regex, each match gives an
array: the index of the match, then the index of each capture group, or
`-1` for a group that did not take part. Indexes count characters, so an
emoji counts as one. In an array, the indexes are those of the items
equal to `item`.

A `null` input gives an empty array. Infix, `text find "an"` calls this
function too; with a function on its right, `items find (item) -> …` is
instead the operator that returns the first item a condition accepts.

### Parameters

| Name | Description |
| --- | --- |
| `text` | The string to search. |
| `matcher` | The string or regex to look for. |
| `items` | The array to search. |
| `item` | The value to look for. |
| `value` | A `null` input. |

### Examples

The positions of every occurrence of a SKU in a list of scans.

```lina
find(["A1", "B2", "A1", "C3"], "A1")
```

```json output
[
  0,
  2
]
```

The positions of a substring.

```lina
find("ORD-17, ORD-204", "ORD")
```

```json output
[
  0,
  8
]
```

With a regex, each match gives the index of the match and of its group.

```lina
find("ORD-17, ORD-204", /ORD-(\d+)/)
```

```json output
[
  [
    0,
    4
  ],
  [
    8,
    12
  ]
]
```

## `flatMap`

Calls `mapper` on every item and joins the arrays it returns into one
array, in order. It is `map` followed by `flatten`. The lambda gets the
item and its index.

Only one level is removed: a lambda that returns an array of arrays gives
arrays as items. A result that is not an array is added as one item. A
`null` input gives `null`.

### Parameters

| Name | Description |
| --- | --- |
| `items` | The array to map. |
| `mapper` | A lambda that returns an array for each item: called with the item and its index. |
| `value` | A `null` input. |

### Examples

The lines of all orders in one list.

```json input
[
  { "id": "ORD-1", "lines": [{ "sku": "A1" }, { "sku": "B2" }] },
  { "id": "ORD-2", "lines": [] },
  { "id": "ORD-3", "lines": [{ "sku": "C3" }] }
]
```

```lina
payload flatMap (order) -> order.lines map (line) -> { order: order.id, sku: line.sku }
```

```json output
[
  {
    "order": "ORD-1",
    "sku": "A1"
  },
  {
    "order": "ORD-1",
    "sku": "B2"
  },
  {
    "order": "ORD-3",
    "sku": "C3"
  }
]
```

The index of the item is the second argument.

```lina
["A1", "B2"] flatMap (sku, index) -> [sku, index]
```

```json output
[
  "A1",
  0,
  "B2",
  1
]
```

## `flatten`

Removes one level of nesting: the items of each inner array take its place
in the outer array. Items that are not arrays, `null` among them, stay as
they are. Deeper arrays stay nested; call `flatten` again to remove another
level. Empty inner arrays disappear.

A `null` input gives `null`.

### Parameters

| Name | Description |
| --- | --- |
| `items` | The array of arrays. |

### Examples

The SKUs of several shipments in one list.

```lina
flatten([["A1", "B2"], ["C3"], []])
```

```json output
[
  "A1",
  "B2",
  "C3"
]
```

Only one level is removed, and items that are not arrays are kept.

```lina
flatten([["A1", ["B2"]], "C3"])
```

```json output
[
  "A1",
  [
    "B2"
  ],
  "C3"
]
```

## `floor`

Rounds a number down to the next integer, towards negative infinity. An
integer stays as it is. For negative numbers, rounding down moves away from
zero: `floor(-1.5)` is `-2`. Text fails: convert it with `as Number`
first. `null` fails.

### Parameters

| Name | Description |
| --- | --- |
| `number` | The number to round. |

### Examples

The number of full boxes from 41 items at 12 per box.

```lina
floor(41 / 12)
```

```json output
3
```

A negative number rounds away from zero.

```lina
floor(-1.5)
```

```json output
-2
```

## `groupBy`

Groups the items by the value `criteria` returns. The result is an object
with one field per distinct value, in the order the values first appear.
The value becomes the key, so it must be text (a String or a Key): a
Number, a Boolean or `null` fails; write it as text with `as String` or
interpolation.

For an array, the lambda gets the item and its index, and each group is an
array of items. For a string, it gets each character and its index, and
each group is a string. For an object, it gets the value and the key of
each field, and each group is an object. Items keep their order within a
group. A `null` input gives `null`, and an empty array an empty object.

### Parameters

| Name | Description |
| --- | --- |
| `items` | The array to group. |
| `criteria` | A lambda that returns the group of each item: called with the item and its index, a character and its index, or a value and its key. |
| `text` | The string to group. |
| `object` | The object to group. |
| `value` | A `null` input. |

### Examples

Orders grouped by status.

```json input
[
  { "id": "ORD-1", "status": "open" },
  { "id": "ORD-2", "status": "paid" },
  { "id": "ORD-3", "status": "open" }
]
```

```lina
payload groupBy (order) -> order.status
```

```json output
{
  "open": [
    {
      "id": "ORD-1",
      "status": "open"
    },
    {
      "id": "ORD-3",
      "status": "open"
    }
  ],
  "paid": [
    {
      "id": "ORD-2",
      "status": "paid"
    }
  ]
}
```

A key must be text, so write a Boolean result as text to get the keys `"true"` and `"false"`.

```lina
[19.99, 250, 5, 120] groupBy (total) -> (total >= 100) as String
```

```json output
{
  "false": [
    19.99,
    5
  ],
  "true": [
    250,
    120
  ]
}
```

The fields of an object grouped by their value.

```lina
{ ada: "gold", bo: "silver", cy: "gold" } groupBy (tier) -> tier
```

```json output
{
  "gold": {
    "ada": "gold",
    "cy": "gold"
  },
  "silver": {
    "bo": "silver"
  }
}
```

## `indexOf`

Searches from the start of `text` or `items`. The first match has a
zero-based index. An unsuccessful search and a `null` input both give
`-1`.

In text, the search is case sensitive, and the index counts characters,
so an emoji counts as one. In an array, items compare as `==` does:
`1` equals `1.0` but not `"1"`.

### Parameters

| Name | Description |
| --- | --- |
| `text` | The text to search. |
| `toFind` | The substring to look for. |
| `items` | The array to search. |
| `item` | The value to look for. |
| `value` | A `null` input. |

### Examples

The position of the first dash in an order id.

```lina
indexOf("ORD-2024-0042", "-")
```

```json output
3
```

The position of a SKU in a list, and `-1` for one that is missing.

```lina
{
  b2: indexOf(["A1", "B2", "C3"], "B2"),
  d4: indexOf(["A1", "B2", "C3"], "D4")
}
```

```json output
{
  "b2": 1,
  "d4": -1
}
```

A string does not equal the number it spells.

```lina
indexOf([1001, 1002], "1002")
```

```json output
-1
```

## `isBlank`

Returns `true` when `text` is `null`, empty, or made only of whitespace
such as spaces, tabs and line breaks. A text with any other character gives
`false`. The no-break space (U+00A0) does not count as whitespace. Only text
is accepted: numbers, booleans, arrays and objects fail.

### Parameters

| Name | Description |
| --- | --- |
| `text` | The text to check. |

### Examples

A field with only spaces is blank.

```lina
isBlank("   ")
```

```json output
true
```

Blank comments are replaced by a default.

```json input
[
  { "id": "ORD-1", "comment": "Leave at the door" },
  { "id": "ORD-2", "comment": "  " },
  { "id": "ORD-3", "comment": null }
]
```

```lina
payload map (order) -> {
  id: order.id,
  comment: if (isBlank(order.comment)) "none" else order.comment
}
```

```json output
[
  {
    "id": "ORD-1",
    "comment": "Leave at the door"
  },
  {
    "id": "ORD-2",
    "comment": "none"
  },
  {
    "id": "ORD-3",
    "comment": "none"
  }
]
```

## `isDecimal`

Returns `true` when the number has a fractional part that is not zero, and
`false` for whole numbers. The decision is made on the value, not on how
the number is written: `20.0` is not a decimal, `20.50` is. Text fails:
convert it with `as Number` first. `null` fails.

### Parameters

| Name | Description |
| --- | --- |
| `number` | The number to check. |

### Examples

A price with cents is a decimal.

```lina
isDecimal(19.99)
```

```json output
true
```

A zero fraction does not count.

```lina
{ written: isDecimal(20.0), cents: isDecimal(20.50) }
```

```json output
{
  "written": false,
  "cents": true
}
```

## `isEmpty`

Returns `true` for `null`, an empty array, an empty object and the empty
string, and `false` for everything else. A string of spaces is not empty
(use `isBlank` for that), nor is an array that holds `null` or an object
whose fields are `null`. Numbers and booleans are never empty, `0` and
`false` included.

### Parameters

| Name | Description |
| --- | --- |
| `value` | The value to check. |

### Examples

An order without lines.

```lina
isEmpty([])
```

```json output
true
```

What counts as empty.

```lina
{
  nothing: isEmpty(null),
  noFields: isEmpty({}),
  emptyText: isEmpty(""),
  spaces: isEmpty("  "),
  nullItem: isEmpty([null]),
  zero: isEmpty(0)
}
```

```json output
{
  "nothing": true,
  "noFields": true,
  "emptyText": true,
  "spaces": false,
  "nullItem": false,
  "zero": false
}
```

## `isEven`

Returns `true` when the number is an integer divisible by two, zero and
negative numbers included. A number with a fractional part is never even.
A whole number written with a decimal point, such as `4.0`, counts as an
integer. `null` fails.

### Parameters

| Name | Description |
| --- | --- |
| `number` | The number to check. |

### Examples

An even number.

```lina
isEven(42)
```

```json output
true
```

Zero, negative numbers and `4.0` are even; `2.5` is not.

```lina
[0, -4, 4.0, 2.5] map (n) -> isEven(n)
```

```json output
[
  true,
  true,
  true,
  false
]
```

## `isInteger`

Returns `true` when the number has no fractional part, and `false`
otherwise. The decision is made on the value: `42.0` is an integer. Text
fails: convert it with `as Number` first. `null` fails.

### Parameters

| Name | Description |
| --- | --- |
| `number` | The number to check. |

### Examples

A whole number written with a decimal point is an integer.

```lina
isInteger(42.0)
```

```json output
true
```

Quantities are checked for whole units.

```json input
[
  { "sku": "A1", "qty": 3 },
  { "sku": "B2", "qty": 1.5 }
]
```

```lina
payload filter (line) -> !isInteger(line.qty)
```

```json output
[
  {
    "sku": "B2",
    "qty": 1.5
  }
]
```

## `isLeapYear`

Returns `true` when the year of the date is a leap year in the Gregorian
calendar: divisible by 4, except for years divisible by 100 that are not
divisible by 400. For a `DateTime` or `LocalDateTime`, its year is used.

The argument must be a date, not a year number or text: `isLeapYear(2024)`
and `isLeapYear("2024-03-15")` fail, `isLeapYear("2024-03-15" as Date)`
does not. `null` fails.

### Parameters

| Name | Description |
| --- | --- |
| `date` | The date whose year to check. |

### Examples

2024 is a leap year.

```lina
isLeapYear("2024-03-15" as Date)
```

```json output
true
```

Years divisible by 100 are leap years only when they are divisible by 400.

```lina
{
  y1900: isLeapYear("1900-06-01" as Date),
  y2000: isLeapYear("2000-06-01" as Date)
}
```

```json output
{
  "y1900": false,
  "y2000": true
}
```

A year number is not a date, and `isLeapYear(2024)` fails. Build a date
from it instead.

```lina
isLeapYear(date({ year: 2024, month: 1, day: 1 }))
```

```json output
true
```

## `isOdd`

Returns `true` when the number is not even, which is the opposite of
`isEven`. That includes every number with a fractional part: `isOdd(2.5)`
is `true`. Test `isInteger` as well when only odd integers should match.
`null` fails.

### Parameters

| Name | Description |
| --- | --- |
| `number` | The number to check. |

### Examples

An odd number.

```lina
isOdd(7)
```

```json output
true
```

The odd line numbers of a list.

```lina
[1, 2, 3, 4, 5] filter (n) -> isOdd(n)
```

```json output
[
  1,
  3,
  5
]
```

A number with a fraction is not even, so it counts as odd.

```lina
isOdd(2.5)
```

```json output
true
```

## `joinBy`

Joins the items into one string, with `separator` between each pair. The
items and the separator must be text (strings, or keys as their names): a
number, boolean or date among the items fails, so write the items as text
first, `xs map ($ as String) joinBy ", "`.

An empty array gives the empty string. A `null` input gives `null`. A
`null`, array or object among the items fails; filter them out first.

### Parameters

| Name | Description |
| --- | --- |
| `items` | The values to join. |
| `separator` | The text to put between them. |

### Examples

Tags joined with a comma and a space.

```lina
["express", "fragile", "gift"] joinBy ", "
```

```json output
"express, fragile, gift"
```

Only strings are joined: write numbers, booleans and dates as text first.

```lina
["INV-17", 2.50, true, "2024-03-15" as Date] map ($ as String) joinBy "|"
```

```json output
"INV-17|2.5|true|2024-03-15"
```

Missing parts of an address are dropped before the join.

```json input
{ "street": "Hauptstr. 5", "suite": null, "city": "Berlin" }
```

```lina
([payload.street, payload.suite, payload.city] filter (part) -> part != null) joinBy ", "
```

```json output
"Hauptstr. 5, Berlin"
```

## `keysOf`

Returns the keys of an object as an array, in order. A key that repeats
appears once per field. An empty object gives an empty array, and `null`
gives `null`.

The items are `Key` values. They are written as strings, but a `Key` never
equals a string, so `keysOf(order) contains "sku"` is `false`. Convert them
with `as String` before comparing.

### Parameters

| Name | Description |
| --- | --- |
| `object` | The object whose keys to list. |

### Examples

The field names of an order line.

```lina
keysOf({ sku: "A1", qty: 2, price: 9.5 })
```

```json output
[
  "sku",
  "qty",
  "price"
]
```

A key equals a string of its name, so `contains` finds it either way.

```lina
{
  asKeys: keysOf({ sku: "A1" }) contains "sku",
  asStrings: keysOf({ sku: "A1" }) map ((key) -> key as String) contains "sku"
}
```

```json output
{
  "asKeys": true,
  "asStrings": true
}
```

## `lastIndexOf`

Returns the index of the last occurrence of `toFind` in `text`, or of the
last item equal to `item` in `items`. The result is `-1` when there is
none, and `-1` for a `null` input.

In text, the search is case sensitive and the index counts characters.
The empty text is found at the end: `lastIndexOf("abc", "")` is `3`, as
`indexOf("abc", "")` is `0`. In an array, items compare as `==` does.

### Parameters

| Name | Description |
| --- | --- |
| `text` | The text to search. |
| `toFind` | The substring to look for. |
| `items` | The array to search. |
| `item` | The value to look for. |
| `value` | A `null` input. |

### Examples

The last slash of a path separates the folder from the file name.

```lina
lastIndexOf("/exports/2024/03/orders.csv", "/")
```

```json output
16
```

The last position of a SKU in a list of scans.

```lina
lastIndexOf(["A1", "B2", "A1", "C3"], "A1")
```

```json output
2
```

The extension of a file name is the text after its last dot.

```lina
var name = "archive.tar.gz"
---
name[(lastIndexOf(name, ".") + 1) to -1]
```

```json output
"gz"
```

# Types

## `Key`

```text
Key
```

The name of a field in an object, as `keysOf` and `entriesOf` give it and
as the lambdas of `filterObject`, `mapObject` and `groupBy` receive it. A
key can carry a namespace and attributes, as XML element names do. It is
written as a string, but it is a type of its own. A `Key` equals a
`String` of its local name, so `key == "tax"` compares it with the text.

## `Comparable`

```text
type Comparable = String | Number | Boolean | DateTime | LocalDateTime
  | Date | LocalTime | Time | TimeZone
```

A value that can be ordered: what the criteria of `orderBy`, `maxBy` and
`minBy` return, and the items of `max` and `min`. All the values being
compared must be of the same type: a number and a string cannot be
compared, and `null` has no order, so comparing it with anything, even
another `null`, fails.

## `Text`

```text
type Text = String
```

Text, as the items of `joinBy` take it: a String, or a Key, which stands
for its name. Nothing else is converted to text implicitly; turn a number,
date or other value into text with `as String`, `toString` or
interpolation first.
