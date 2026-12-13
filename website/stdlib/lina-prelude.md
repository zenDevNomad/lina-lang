---
module: lina::Prelude
---

The module holds helpers for common tasks that the rest of the standard
library writes another way or not at all: date arithmetic by unit, the end
of a day, week, month or year, rounding to a fixed scale, picking and
omitting keys, and base64 and URL text. Its functions are part of the Lina
prelude, so a script calls them without an import.

A few names, such as `divideBy`, `takeWhile`, `toBinary` and `toHex`, exist
in two prelude modules. Here they pick the module by the type of the first
argument, so each call means the function for that type.

# Functions

## `addDays`

Returns the date or date-time `amount` calendar days later, or earlier when
`amount` is negative. The result has the same type as `value`: a `Date`
stays a `Date`, and a `DateTime` keeps its zone and time of day, with the
offset the zone has on the new day. Months
and leap years are counted as on a calendar, so 30 days after January 31st
is March 1st in a leap year.

`amount` must be a whole number; `1.5` is an error. A `null` value gives
`null`.

### Parameters

| Name | Description |
| --- | --- |
| `value` | The date or date-time to move. |
| `amount` | The number of days, negative to go back. |

### Examples

Twenty days after an invoice date gives its due date.

```lina
addDays("2024-03-15" as Date, 20)
```

```json output
"2024-04-04"
```

A negative amount goes back; the offset and the time of day stay the same.

```lina
addDays("2024-03-15T09:30:00+01:00" as DateTime, -15)
```

```json output
"2024-02-29T09:30:00+01:00"
```

A fractional amount is an error.

```lina
addDays("2024-03-15" as Date, 1.5)
```

```text error
`addDays` amount 1.5 is not a whole number
```

## `addHours`

Returns the date-time or time `amount` hours later, or earlier when `amount`
is negative, with the same type as `value`. A date-time moves to the next
or previous day when needed; a time of day wraps around midnight. A plain
`Date` has no hours and is not accepted.

`amount` must be a whole number. A `null` value gives `null`.

### Parameters

| Name | Description |
| --- | --- |
| `value` | The date-time or time to move. |
| `amount` | The number of hours, negative to go back. |

### Examples

Five hours after a late shipment scan is the next day.

```lina
addHours("2024-03-15T21:30:00" as LocalDateTime, 5)
```

```json output
"2024-03-16T02:30:00"
```

A time of day wraps around midnight.

```lina
addHours("23:30:00" as LocalTime, 2)
```

```json output
"01:30:00"
```

A `null` value gives `null`.

```lina
addHours(null, 2)
```

```json output
null
```

## `addMinutes`

Returns the date-time or time `amount` minutes later, or earlier when
`amount` is negative, with the same type as `value`. A time of day wraps
around midnight; a date-time keeps its zone, and its offset is the one the
zone has at the new instant.

`amount` must be a whole number. A `null` value gives `null`.

### Parameters

| Name | Description |
| --- | --- |
| `value` | The date-time or time to move. |
| `amount` | The number of minutes, negative to go back. |

### Examples

A delivery slot starts 45 minutes after the order is picked.

```lina
addMinutes("09:30:00" as LocalTime, 45)
```

```json output
"10:15:00"
```

A negative amount goes back.

```lina
addMinutes("2024-03-15T09:30:00Z" as DateTime, -90)
```

```json output
"2024-03-15T08:00:00Z"
```

A time of day wraps around midnight.

```lina
addMinutes("23:50:00" as LocalTime, 20)
```

```json output
"00:10:00"
```

## `addSeconds`

Returns the date-time or time `amount` seconds later, or earlier when
`amount` is negative, with the same type as `value`. A time of day wraps
around midnight; a time with an offset keeps it.

`amount` must be a whole number. A `null` value gives `null`.

### Parameters

| Name | Description |
| --- | --- |
| `value` | The date-time or time to move. |
| `amount` | The number of seconds, negative to go back. |

### Examples

Adding seconds can cross into the next day.

```lina
addSeconds("2024-03-15T23:59:30" as LocalDateTime, 45)
```

```json output
"2024-03-16T00:00:15"
```

A negative amount goes back, and the offset stays.

```lina
addSeconds("10:00:00+02:00" as Time, -90)
```

```json output
"09:58:30+02:00"
```

## `atEndOfDay`

Returns the same date at 23:59:59. A `DateTime` keeps its zone, with the
offset the zone has at 23:59:59 that day; a `LocalDateTime` stays local. Fractions of a second are dropped.

The function takes date-times only: a plain `Date` or `null` is an error.

### Parameters

| Name | Description |
| --- | --- |
| `value` | The date-time whose day to end. |

### Examples

The end of the day of an order, as the upper bound of a daily report.

```lina
atEndOfDay("2024-03-15T09:30:00" as LocalDateTime)
```

```json output
"2024-03-15T23:59:59"
```

A date-time with an offset keeps it.

```lina
atEndOfDay("2024-03-15T09:30:00+01:00" as DateTime)
```

```json output
"2024-03-15T23:59:59+01:00"
```

## `atEndOfHour`

Returns the same hour at 59 minutes and 59 seconds, with the same type as
`value`. Dates, zones, offsets and the hour stay as they are; fractions of
a second are dropped. A `null` value is an error.

### Parameters

| Name | Description |
| --- | --- |
| `value` | The date-time or time whose hour to end. |

### Examples

The end of the hour of a time of day.

```lina
atEndOfHour("09:30:00" as LocalTime)
```

```json output
"09:59:59"
```

Fractions of a second are dropped.

```lina
atEndOfHour("2024-03-15T09:30:12.5" as LocalDateTime)
```

```json output
"2024-03-15T09:59:59"
```

A time with an offset keeps it.

```lina
atEndOfHour("21:15:40+02:00" as Time)
```

```json output
"21:59:59+02:00"
```

In the hour that repeats when clocks go back, a date-time stays in its own
pass through that hour.

```lina
output application/json
---
{
  first: atEndOfHour("2024-10-27T02:30:00+02:00[Europe/Berlin]" as DateTime),
  second: atEndOfHour("2024-10-27T02:30:00+01:00[Europe/Berlin]" as DateTime)
}
```

```json output
{
  "first": "2024-10-27T02:59:59+02:00",
  "second": "2024-10-27T02:59:59+01:00"
}
```

## `atEndOfMonth`

Returns the last day of the month of `value`. A `Date` stays a `Date`;
a date-time is set to 23:59:59 on that day in its zone, with the offset
the zone has then. February
has 29 days in a leap year. A `null` value is an error.

### Parameters

| Name | Description |
| --- | --- |
| `value` | The date or date-time whose month to end. |

### Examples

The last day of a billing month.

```lina
atEndOfMonth("2024-03-15" as Date)
```

```json output
"2024-03-31"
```

February in a leap year, for a date-time.

```lina
atEndOfMonth("2024-02-10T08:00:00Z" as DateTime)
```

```json output
"2024-02-29T23:59:59Z"
```

## `atEndOfWeek`

Returns the Saturday on or after `value`, the last day of a week that
starts on Sunday. A Saturday gives the same day. A `Date` stays a `Date`;
a date-time is set to 23:59:59 on that day in its zone, with the offset
the zone has then. A `null` value is an error.

### Parameters

| Name | Description |
| --- | --- |
| `value` | The date or date-time whose week to end. |

### Examples

A Wednesday gives the Saturday of the same week.

```lina
atEndOfWeek("2024-03-13" as Date)
```

```json output
"2024-03-16"
```

A Sunday starts a new week, so its week ends six days later.

```lina
atEndOfWeek("2024-03-17T10:00:00" as LocalDateTime)
```

```json output
"2024-03-23T23:59:59"
```

## `atEndOfYear`

Returns December 31st of the year of `value`. A `Date` stays a `Date`;
a date-time is set to 23:59:59 on that day in its zone, with the offset
the zone has then. A `null` value is an error.

### Parameters

| Name | Description |
| --- | --- |
| `value` | The date or date-time whose year to end. |

### Examples

The end of a fiscal year that follows the calendar.

```lina
atEndOfYear("2024-03-15" as Date)
```

```json output
"2024-12-31"
```

A date-time with a fixed offset keeps it.

```lina
atEndOfYear("2024-03-15T10:00:00-05:00" as DateTime)
```

```json output
"2024-12-31T23:59:59-05:00"
```

## `base64Decode`

Decodes base64 text and returns the result as UTF-8 text. Missing `=`
padding at the end is accepted. Text that is not base64, or bytes that are
not valid UTF-8, are an error; use the binary functions for other content.
A `null` value gives `null`.

### Parameters

| Name | Description |
| --- | --- |
| `base64` | The base64 text to decode. |

### Examples

Decoding a reference sent as base64.

```lina
base64Decode("TGluYQ==")
```

```json output
"Lina"
```

The padding may be left out.

```lina
base64Decode("SGVsbG8gV2llbg")
```

```json output
"Hello Wien"
```

Bytes that are not UTF-8 text are an error.

```lina
base64Decode("/w==")
```

```text error
the bytes `base64Decode` decodes are not valid UTF-8
```

## `base64Encode`

Returns the base64 form of the UTF-8 bytes of `text`, with `=` padding.
Characters outside ASCII take more than one byte each. An empty text gives
an empty text, and `null` gives `null`.

### Parameters

| Name | Description |
| --- | --- |
| `text` | The text to encode. |

### Examples

Encoding a short text.

```lina
base64Encode("Lina")
```

```json output
"TGluYQ=="
```

Umlauts and other non-ASCII characters are encoded as UTF-8.

```lina
base64Encode("Grüße")
```

```json output
"R3LDvMOfZQ=="
```

## `dayOfWeek`

Returns the ISO day of the week: 1 for Monday to 7 for Sunday. A date-time
counts its own local date, not the date in UTC. A `null` value is an error.

### Parameters

| Name | Description |
| --- | --- |
| `value` | The date or date-time. |

### Examples

March 15th, 2024 is a Friday.

```lina
dayOfWeek("2024-03-15" as Date)
```

```json output
5
```

A late evening at an offset of `-05:00` is still Sunday, although it is
Monday in UTC.

```lina
dayOfWeek("2024-03-17T23:30:00-05:00" as DateTime)
```

```json output
7
```

## `dayOfYear`

Returns the day of the year, starting at 1 for January 1st. December 31st
is day 366 in a leap year and day 365 otherwise. A `null` value is an
error.

### Parameters

| Name | Description |
| --- | --- |
| `value` | The date or date-time. |

### Examples

The day number of a shipping date.

```lina
dayOfYear("2024-03-15" as Date)
```

```json output
75
```

The last day of a leap year.

```lina
dayOfYear("2024-12-31" as Date)
```

```json output
366
```

## `daysInMonth`

Returns the number of days in the month of `value`, from 28 to 31. A
`null` value is an error.

### Parameters

| Name | Description |
| --- | --- |
| `value` | The date or date-time. |

### Examples

February has 29 days in a leap year.

```lina
daysInMonth("2024-02-10" as Date)
```

```json output
29
```

And 28 days otherwise.

```lina
daysInMonth("2023-02-10" as Date)
```

```json output
28
```

## `deepMerge`

Merges `override` into `base` and returns the merged object. Keys that only
`base` has come first, in their order, then every key of `override`. Where
both sides hold an object under the same key, the two are merged the same
way; otherwise the value of `override` wins, also when it is `null`.
Arrays are replaced, not joined.

A `null` side counts as empty: the result is the other object, or `null`
when both are `null`.

### Parameters

| Name | Description |
| --- | --- |
| `base` | The object with the defaults. |
| `override` | The object whose values win. |

### Examples

Nested objects are merged key by key. `zip` moves after `city` because it
comes from `override`.

```lina
deepMerge(
  { ship: { city: "Graz", zip: "8010" }, currency: "EUR" },
  { ship: { zip: "8020" }, note: "gift" }
)
```

```json output
{
  "currency": "EUR",
  "ship": {
    "city": "Graz",
    "zip": "8020"
  },
  "note": "gift"
}
```

Arrays and values of different types are replaced, not merged.

```lina
deepMerge({ tags: ["a"], ship: { city: "Graz" } }, { tags: ["b"], ship: "pickup" })
```

```json output
{
  "tags": [
    "b"
  ],
  "ship": "pickup"
}
```

A `null` value in `override` replaces the value of `base`.

```lina
deepMerge({ qty: 1, sku: "A1" }, { qty: null })
```

```json output
{
  "sku": "A1",
  "qty": null
}
```

## `distinct`

Returns the items without repeats, in the order of their first appearance.
Items are compared with `==`, so `1` and `1.0` are the same, but the number
`1` and the string `"1"` are not. Objects are equal only with the same keys
in the same order. A `null` array gives `null`.

### Parameters

| Name | Description |
| --- | --- |
| `items` | The array to remove repeats from. |

### Examples

The SKUs of an order, each once.

```lina
distinct(["A1", "B2", "A1", "C3", "B2"])
```

```json output
[
  "A1",
  "B2",
  "C3"
]
```

Numbers compare by value, but a string never equals a number.

```lina
distinct([1, 1.0, "1"])
```

```json output
[
  1,
  "1"
]
```

## `divideBy`

Splits `items` into chunks of `amount` items each; the last chunk holds
what is left. For an array the chunks are arrays, for an object they are
objects with consecutive entries. A `null` value gives `null`.

### Parameters

| Name | Description |
| --- | --- |
| `items` | The array or object to split. |
| `amount` | The number of items or entries in each chunk. |

### Examples

SKUs in batches of two; the last batch is shorter.

```lina
divideBy(["A1", "B2", "C3", "D4", "E5"], 2)
```

```json output
[
  [
    "A1",
    "B2"
  ],
  [
    "C3",
    "D4"
  ],
  [
    "E5"
  ]
]
```

An object is split into smaller objects.

```lina
divideBy({ sku: "A1", qty: 2, price: 9.5 }, 2)
```

```json output
[
  {
    "sku": "A1",
    "qty": 2
  },
  {
    "price": 9.5
  }
]
```

## `formatDate`

Returns the date or date-time as text in the given pattern, the same as
`value as String { format: pattern }`. The pattern uses letters such as
`yyyy`, `MM`, `dd`, `HH`, `mm`, `EEE` and `xxx`; text in single quotes is
written as it is. A pattern that asks for a field the value lacks, such as
hours of a `Date`, is an error. A `null` value gives `null`.

### Parameters

| Name | Description |
| --- | --- |
| `value` | The date or date-time to format. |
| `pattern` | The pattern of the text. |

### Examples

A date in day, month and year order.

```lina
formatDate("2024-03-15" as Date, "dd.MM.yyyy")
```

```json output
"15.03.2024"
```

A date-time with the weekday, the month name and the offset.

```lina
formatDate("2024-03-15T09:05:00+01:00" as DateTime, "EEE, d MMM yyyy HH:mm xxx")
```

```json output
"Fri, 15 Mar 2024 09:05 +01:00"
```

A `Date` has no hours.

```lina
formatDate("2024-03-15" as Date, "HH:mm")
```

```text error
error[LR001]: `formatDate` pattern `HH:mm` is invalid: the value has no hour of the day
```

## `formatNumber`

Returns the number as plain text with exactly `scale` digits after the
decimal point, rounded with `mode`. Trailing zeros are kept, so the result
suits prices and amounts. The text has no grouping separators and no
exponent.

`mode` is one of `up`, `down`, `ceiling`, `floor`, `halfUp`, `halfDown` and
`halfEven`, and defaults to `halfUp`, which rounds a 5 away from zero.
`scale` must be a whole number from 0 to 1000. A `null` value gives `null`.

### Parameters

| Name | Description |
| --- | --- |
| `value` | The number to format. |
| `scale` | The number of digits after the decimal point. |
| `mode` | The rounding mode. Defaults to `"halfUp"`. |

### Examples

A price with two decimals.

```lina
formatNumber(19.5, 2)
```

```json output
"19.50"
```

Rounding can carry into the integer part, and the zeros stay.

```lina
formatNumber(19.995, 2)
```

```json output
"20.00"
```

`halfEven` rounds a 5 to the even neighbour.

```lina
formatNumber(0.125, 2, "halfEven")
```

```json output
"0.12"
```

## `fromEntries`

Builds an object from an array of `{ key, value }` entries, in order. A key
that appears more than once is kept each time, so the object can have
repeated keys. An entry without `value` gets `null`; an entry without
`key` is an error. A `null` array gives `null`.

### Parameters

| Name | Description |
| --- | --- |
| `entries` | The entries, each an object with `key` and `value`. |

### Examples

Building an order line from entries.

```lina
fromEntries([{ key: "sku", value: "A1" }, { key: "qty", value: 2 }])
```

```json output
{
  "sku": "A1",
  "qty": 2
}
```

Repeated keys are all kept.

```lina
fromEntries([{ key: "tag", value: "cold" }, { key: "tag", value: "fragile" }])
```

```json output
{
  "tag": "cold",
  "tag": "fragile"
}
```

## `hoursBetween`

Returns the number of whole hours from `from` to `to`, negative when `to`
is earlier. Partial hours are cut off toward zero. Date-times with offsets
are compared as instants; a `LocalDateTime` counts as UTC. A plain `Date`
or `null` is an error.

### Parameters

| Name | Description |
| --- | --- |
| `from` | The start. |
| `to` | The end. |

### Examples

A shift from 08:00 to 17:30 counts 9 whole hours.

```lina
hoursBetween("2024-03-15T08:00:00" as LocalDateTime, "2024-03-15T17:30:00" as LocalDateTime)
```

```json output
9
```

Swapping the arguments gives a negative count.

```lina
hoursBetween("2024-03-15T17:30:00" as LocalDateTime, "2024-03-15T08:00:00" as LocalDateTime)
```

```json output
-9
```

The same clock time at different offsets is a different instant.

```lina
hoursBetween("2024-03-15T08:00:00+01:00" as DateTime, "2024-03-15T08:00:00Z" as DateTime)
```

```json output
1
```

## `indexBy`

Returns an object that holds each item under the key that `key(item, index)`
gives, which must be text (a String or a Key). Keys are in the order of their first appearance.
When two items give the same key, the later item replaces the earlier one
in its place. A key function that returns `null` is an error. A `null`
array gives `null`.

### Parameters

| Name | Description |
| --- | --- |
| `items` | The array to index. |
| `key` | The function that gives the key of an item. It receives the item and its index. |

### Examples

Customers by their id.

```lina
indexBy([{ id: "A1", qty: 2 }, { id: "B2", qty: 5 }], (item) -> item.id)
```

```json output
{
  "A1": {
    "id": "A1",
    "qty": 2
  },
  "B2": {
    "id": "B2",
    "qty": 5
  }
}
```

For a repeated key the last item wins.

```lina
indexBy([{ sku: "A1", qty: 2 }, { sku: "A1", qty: 7 }, { sku: "B2", qty: 1 }], (line) -> line.sku)
```

```json output
{
  "A1": {
    "sku": "A1",
    "qty": 7
  },
  "B2": {
    "sku": "B2",
    "qty": 1
  }
}
```

A key must be text: write a number key with interpolation.

```lina
indexBy([{ n: 100 }, { n: 200 }], (item, index) -> "$(index)")
```

```json output
{
  "0": {
    "n": 100
  },
  "1": {
    "n": 200
  }
}
```

## `mapValues`

Returns the object with each value replaced by `mapper(value, key, index)`.
Keys, their order and repeated keys stay as they are. A `null` object gives
`null`.

### Parameters

| Name | Description |
| --- | --- |
| `object` | The object whose values to replace. |
| `mapper` | The function that gives the new value. It receives the value, the key and the index of the entry. |

### Examples

Amounts in cents.

```lina
mapValues({ net: 10, tax: 2 }, (v) -> v * 100)
```

```json output
{
  "net": 1000,
  "tax": 200
}
```

Text fields converted to numbers.

```lina
mapValues({ price: "9.50", qty: "2" }, (v) -> v as Number)
```

```json output
{
  "price": 9.5,
  "qty": 2
}
```

The mapper also receives the key and the index.

```lina
mapValues({ net: 10, tax: 2 }, (v, k, i) -> `${k}#${i}=${v}`)
```

```json output
{
  "net": "net#0=10",
  "tax": "tax#1=2"
}
```

## `minutesBetween`

Returns the number of whole minutes from `from` to `to`, negative when `to`
is earlier. Partial minutes are cut off toward zero. Date-times with
offsets are compared as instants; a `LocalDateTime` counts as UTC. A plain
`Date` or `null` is an error.

### Parameters

| Name | Description |
| --- | --- |
| `from` | The start. |
| `to` | The end. |

### Examples

The length of a delivery window.

```lina
minutesBetween("2024-03-15T08:00:00" as LocalDateTime, "2024-03-15T09:45:00" as LocalDateTime)
```

```json output
105
```

Seconds short of a full minute do not count.

```lina
minutesBetween("2024-03-15T08:00:00" as LocalDateTime, "2024-03-15T09:45:59" as LocalDateTime)
```

```json output
105
```

## `offsetSeconds`

Returns the UTC offset of a `DateTime` or `Time` in seconds: positive east
of UTC, negative west of it, and 0 for `Z`. A value without an offset, such
as a `LocalDateTime`, or `null` is an error.

### Parameters

| Name | Description |
| --- | --- |
| `value` | The date-time or time with an offset. |

### Examples

One hour east of UTC.

```lina
offsetSeconds("2024-03-15T09:30:00+01:00" as DateTime)
```

```json output
3600
```

A negative offset with half an hour.

```lina
offsetSeconds("09:30:00-03:30" as Time)
```

```json output
-12600
```

## `omit`

Returns the object without the entries whose key name is in `keys`. The
other entries keep their order. Every entry with a listed key goes, also a
repeated one; names that the object lacks are ignored. A `null` object
gives `null`.

### Parameters

| Name | Description |
| --- | --- |
| `object` | The object to remove entries from. |
| `keys` | The key names to remove. |

### Examples

Dropping an internal field before sending an order.

```lina
omit({ sku: "A1", qty: 2, internal: true }, ["internal"])
```

```json output
{
  "sku": "A1",
  "qty": 2
}
```

Repeated keys all go, and missing names are ignored.

```lina
omit({ sku: "A1", note: "x", note: "y" }, ["note", "missing"])
```

```json output
{
  "sku": "A1"
}
```

## `pick`

Returns the entries whose key name is in `keys`, in the order of the object,
not of `keys`. Repeated keys are all kept; names that the object lacks are
ignored. A `null` object gives `null`.

### Parameters

| Name | Description |
| --- | --- |
| `object` | The object to take entries from. |
| `keys` | The key names to keep. |

### Examples

The order of `keys` does not matter; the object's order is kept.

```lina
pick({ sku: "A1", qty: 2, internal: true }, ["qty", "sku"])
```

```json output
{
  "sku": "A1",
  "qty": 2
}
```

Repeated keys are all kept, and missing names are ignored.

```lina
pick({ sku: "A1", tag: "a", tag: "b" }, ["tag", "price"])
```

```json output
{
  "tag": "a",
  "tag": "b"
}
```

## `quarter`

Returns the quarter of the year of `value`, from 1 (January to March) to 4
(October to December). A `null` value is an error.

### Parameters

| Name | Description |
| --- | --- |
| `value` | The date or date-time. |

### Examples

August is in the third quarter.

```lina
quarter("2024-08-15" as Date)
```

```json output
3
```

The last second of the year is in the fourth.

```lina
quarter("2024-12-31T23:59:59" as LocalDateTime)
```

```json output
4
```

## `scaleOf`

Returns the number of digits after the decimal point, as the number was
written or computed. Trailing zeros count: `1.2300` has scale 4, and an
integer has scale 0. A computed number keeps the scale of the arithmetic,
so `2.50 * 2` has scale 2 although it prints as `5`. A `null` value gives
`null`.

### Parameters

| Name | Description |
| --- | --- |
| `value` | The number. |

### Examples

The trailing zero of a price counts.

```lina
scaleOf(19.950)
```

```json output
3
```

An integer has scale 0.

```lina
scaleOf(5)
```

```json output
0
```

A product keeps the scale of its factors.

```lina
scaleOf(2.50 * 2)
```

```json output
2
```

## `secondsBetween`

Returns the number of whole seconds from `from` to `to`, negative when `to`
is earlier. Fractions of a second are cut off toward zero. Date-times with
offsets are compared as instants; a `LocalDateTime` counts as UTC. A plain
`Date` or `null` is an error.

### Parameters

| Name | Description |
| --- | --- |
| `from` | The start. |
| `to` | The end. |

### Examples

The duration of a call.

```lina
secondsBetween("2024-03-15T09:00:00" as LocalDateTime, "2024-03-15T09:02:30" as LocalDateTime)
```

```json output
150
```

Offsets are taken into account: 09:00 at `+01:00` is 08:00 in UTC.

```lina
secondsBetween("2024-03-15T09:00:00+01:00" as DateTime, "2024-03-15T08:00:10Z" as DateTime)
```

```json output
10
```

## `takeWhile`

Returns the leading items for which `condition` holds, and stops at the
first item for which it does not. For an array the result is an array; for
an object, the condition receives each value and key and the result is an
object with the leading entries. When the first item fails, the result is
empty. A `null` value is an error.

### Parameters

| Name | Description |
| --- | --- |
| `items` | The array or object to take from. |
| `condition` | The test for each item. For an object it receives the value and the key. |

### Examples

The leading even numbers; `6` is not taken because `5` stops the run.

```lina
takeWhile([2, 4, 5, 6], (n) -> isEven(n))
```

```json output
[
  2,
  4
]
```

For an object, the entries up to the first `null` value.

```lina
takeWhile({ sku: "A1", qty: 2, note: null, price: 3 }, (v, k) -> v != null)
```

```json output
{
  "sku": "A1",
  "qty": 2
}
```

## `toBinary`

Has two meanings, chosen by the type of the first argument. For a number it
returns the number written in base 2 as text, with a leading `-` for a
negative number. For a text it returns the bytes of `text` in `encoding`,
as a `Binary`. A `null` value gives `null`.

A number with a fraction is an error, and so is an unknown encoding.

### Parameters

| Name | Description |
| --- | --- |
| `number` | The whole number to write in base 2. |
| `text` | The text to encode. |
| `encoding` | The character encoding of the bytes, such as `"UTF-8"` or `"ISO-8859-1"`. |
| `value` | `null`, which gives `null`. |

### Examples

Ten in base 2.

```lina
toBinary(10)
```

```json output
"1010"
```

A negative number keeps its sign.

```lina
toBinary(-5)
```

```json output
"-101"
```

The bytes of a text depend on the encoding: `ü` and `ß` take two bytes each
in UTF-8 and one in ISO-8859-1.

```lina
{
  utf8: toHex(toBinary("Grüße", "UTF-8")),
  latin1: toHex(toBinary("Grüße", "ISO-8859-1"))
}
```

```json output
{
  "utf8": "4772C3BCC39F65",
  "latin1": "4772FCDF65"
}
```

## `toHex`

Has two meanings, chosen by the type of the first argument. For a number it
returns the number written in base 16 as text, in lowercase and with a
leading `-` for a negative number. For a `Binary` it returns the bytes as
hexadecimal text, two uppercase digits per byte. A `null` value gives
`null`. A number with a fraction is an error.

### Parameters

| Name | Description |
| --- | --- |
| `number` | The whole number to write in base 16. |
| `content` | The bytes to write as hexadecimal text. |
| `value` | `null`, which gives `null`. |

### Examples

A number in base 16.

```lina
toHex(255)
```

```json output
"ff"
```

A negative number keeps its sign.

```lina
toHex(-255)
```

```json output
"-ff"
```

Bytes are written with uppercase digits.

```lina
toHex(toBinary("A1", "UTF-8"))
```

```json output
"4131"
```

## `urlDecode`

Decodes percent-encoded text, as `lina::core::URL::decodeURIComponent`
does. `%` followed by two hexadecimal digits becomes that byte, and the
bytes are read as UTF-8. A `+` becomes a space. A `%` that does not start
a valid escape is an error, and so is `null`.

### Parameters

| Name | Description |
| --- | --- |
| `text` | The percent-encoded text. |

### Examples

A product name from a query string.

```lina
urlDecode("blue%20mug%26cup")
```

```json output
"blue mug&cup"
```

`+` is a space, and escapes of UTF-8 bytes form one character.

```lina
urlDecode("a+b%C3%BC")
```

```json output
"a bü"
```

A lone `%` is an error.

```lina
urlDecode("100%")
```

```text error
error[LR002]: `100%` is not valid URL encoding: a `%` must be followed by two hexadecimal digits of UTF-8 text
```

## `urlEncode`

Returns `text` percent-encoded as a URI component, as
`lina::core::URL::encodeURIComponent` does. Letters, digits and
`- _ . ! ~ * ' ( )` stay as they are; every other character is written as
the `%XX` escapes of its UTF-8 bytes, including `/`, `?`, `&`, `=` and the
space. A `null` value is an error.

### Parameters

| Name | Description |
| --- | --- |
| `text` | The text to encode. |

### Examples

Spaces and `&` are escaped.

```lina
urlEncode("blue mug & cup")
```

```json output
"blue%20mug%20%26%20cup"
```

Characters outside ASCII are written as their UTF-8 bytes, and URL
delimiters are escaped too.

```lina
urlEncode("Grüße/äöü?x=1")
```

```json output
"Gr%C3%BC%C3%9Fe%2F%C3%A4%C3%B6%C3%BC%3Fx%3D1"
```

## `withOffset`

Returns the same instant seen in another zone, as `value >> zone` does. The
zone is an offset such as `"+05:30"` or `"Z"`, a zone name such as
`"America/New_York"`, or a `TimeZone` value. A zone name gives the offset
that applies on that date. A `LocalDateTime` counts as UTC. An unknown
zone or `null` is an error.

### Parameters

| Name | Description |
| --- | --- |
| `value` | The date-time to convert. |
| `zone` | The offset or zone name to convert to. |

### Examples

A UTC timestamp in India.

```lina
withOffset("2024-03-15T09:30:00Z" as DateTime, "+05:30")
```

```json output
"2024-03-15T15:00:00+05:30"
```

A zone name applies daylight saving time where it is in effect.

```lina
withOffset("2024-07-15T09:30:00Z" as DateTime, "Europe/Vienna")
```

```json output
"2024-07-15T11:30:00+02:00"
```

A local date-time counts as UTC.

```lina
withOffset("2024-03-15T09:30:00" as LocalDateTime, "+01:00")
```

```json output
"2024-03-15T10:30:00+01:00"
```

## `withScale`

Returns the number rounded to `scale` digits after the decimal point with
`mode`. The result is a number, so trailing zeros do not print:
`withScale(19.995, 2)` prints as `20`. Use `formatNumber` for text with a
fixed number of decimals.

`mode` is one of `up`, `down`, `ceiling`, `floor`, `halfUp`, `halfDown` and
`halfEven`, and defaults to `halfUp`. `scale` must be a whole number from 0
to 1000. A `null` value gives `null`.

### Parameters

| Name | Description |
| --- | --- |
| `value` | The number to round. |
| `scale` | The number of digits after the decimal point. |
| `mode` | The rounding mode. Defaults to `"halfUp"`. |

### Examples

A tax amount rounded to cents.

```lina
withScale(2.345, 2)
```

```json output
2.35
```

`down` cuts off toward zero, `floor` rounds toward negative infinity.

```lina
[withScale(2.345, 2, "down"), withScale(-2.345, 2, "floor")]
```

```json output
[
  2.34,
  -2.35
]
```

Trailing zeros of the result do not print.

```lina
withScale(19.995, 2)
```

```json output
20
```
