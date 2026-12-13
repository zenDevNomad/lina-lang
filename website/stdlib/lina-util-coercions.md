---
module: lina::util::Coercions
---

The module converts between text and typed values: numbers, booleans,
binaries, dates and times, periods, time zones, regular expressions and
URIs. Each function does what an `as` coercion does, but as a plain
function call that is easy to pass to `map` or to use with a computed
format.

A function that parses fails when the text does not fit. Each of the date,
time and number parsers also has an `OrNull` variant that takes a list of
formatters, tries them in order and returns `null` when none fits, which
suits input whose layout varies from record to record. A formatter is an
object with an optional String `format` and `locale` and no other field;
any other item in the list, and a formatter with another field, is an
error.

## Formats

Without a format, the date and time parsers read ISO 8601 text:

| Function | Accepts | Notes |
| --- | --- | --- |
| `toDate` | `2024-03-15` | A date-time text gives its date. |
| `toDateTime` | `2024-03-15T09:30:00+01:00`, `…Z`, `…+01:00[Europe/Paris]` | Seconds and fractions are optional. Text without an offset is read as UTC. |
| `toLocalDateTime` | `2024-03-15T09:30:00` | An offset is ignored. A date alone fails. |
| `toLocalTime` | `09:30`, `09:30:15.5` | An offset or a date is ignored. |
| `toTime` | `09:30:00+01:00`, `09:30:00Z` | Text without an offset is read as UTC. |

A date or time format is a pattern of letters: `yyyy` year, `MM` month as a
number, `MMM` and `MMMM` its short and full name, `dd` day, `EEE` and
`EEEE` the weekday, `HH` hour from 0 to 23, `kk` hour from 1 to 24 (24 is
midnight), `h` hour from 1 to 12 with `a` for AM or PM, `mm` minutes, `ss`
seconds, `SSS` milliseconds, `Z`, `xxx` or `XXX` an offset such as `+0100`
or `+01:00`, and `VV` a zone name such as `Europe/Berlin`. Text in single
quotes is copied as is.

Parsing with a date format is strict: the whole text must fit the pattern,
and every field must be in its range. A day the month does not have, such
as `31.02.2024`, fails, as does the hour `24` under `HH`. A two-digit year
(`yy`) always reads as a year from 2000 to 2099: `15.03.99` is 15 March
2099. Use `yyyy` for older dates. Letter case does not matter in month and
weekday names.

A number format is a pattern such as `#,##0.00`: `0` is a digit that is
always written, `#` a digit that is written only when needed, `,` the
grouping separator, `.` the decimal separator, `%` multiplies by 100, `E`
starts an exponent, `¤` is the currency symbol of the locale, and a part
after `;` is the pattern for negative numbers.

A value parsed with a format remembers it, and the format and locale stay
attached as metadata: written out unchanged, the value prints in its
original layout. Coerce it with `as String` or format it with `toString` to
get another layout.

## Locales

A locale is a tag such as `de`, `de-CH` or `pt-BR`. The language selects
the names of months and weekdays; names exist for English (`en`), German
(`de`), French (`fr`), Spanish (`es`), Italian (`it`), Portuguese (`pt`),
Dutch (`nl`), Japanese (`ja`) and Russian (`ru`). The language and region
select the number symbols: for example `de` writes `1.234,50`, `de-CH`
`1’234.50`, `de-AT` and `fr` group with a space, and `es-MX` writes
`1,234.50`. Without a locale, `en-US` applies. Another language, such
as `pl`, and a tag that is not well-formed, such as `de_DE`, fail with
`LR001` rather than format or read with other data.

# Functions

## `toArray`

Returns the characters of `text` as an array of one-character strings. The
text is split into characters (Unicode scalar values): an emoji gives one
item, and a letter followed by a combining accent gives two items. An empty string gives an empty array.

The argument must be text: a number or another scalar fails, as does `null`.

### Parameters

| Name | Description |
| --- | --- |
| `text` | The text to split. |

### Examples

The characters of a SKU code.

```lina
toArray("A1B")
```

```json output
[
  "A",
  "1",
  "B"
]
```

An empty string has no characters, and a number is split once it is written as text.

```lina
output application/json
---
{
  empty: sizeOf(toArray("")),
  digits: toArray(2024 as String)
}
```

```json output
{
  "empty": 0,
  "digits": [
    "2",
    "0",
    "2",
    "4"
  ]
}
```

## `toBinary`

Returns the bytes of `text` in the character encoding `encoding`. The
binary remembers the encoding as metadata.

The encoding is named as for `as Binary {encoding}`: `UTF-8`,
`ISO-8859-1` (also `Latin1`), `US-ASCII` (also `ASCII`), `UTF-16`,
`UTF-16BE`, `UTF-16LE`, `UTF-32`, `windows-1252` and the other WHATWG
encoding names, ignoring case. `UTF-16` writes a byte order mark first. A
character the encoding cannot represent is an error, not replaced, so the
bytes always decode back to the text. An unknown name fails.

### Parameters

| Name | Description |
| --- | --- |
| `text` | The text to encode. |
| `encoding` | The name of the character encoding. |

### Examples

The bytes of a name, written in Base64.

```lina
toBase64(toBinary("Lina", "UTF-8"))
```

```json output
"TGluYQ=="
```

The same text takes a different number of bytes in each encoding.

```lina
output application/json
---
{
  utf8: sizeOf(toBinary("Grüße", "UTF-8")),
  latin1: sizeOf(toBinary("Grüße", "ISO-8859-1")),
  utf16: sizeOf(toBinary("Grüße", "UTF-16"))
}
```

```json output
{
  "utf8": 7,
  "latin1": 5,
  "utf16": 12
}
```

ASCII has no `€`, so the text cannot be encoded in it.

```lina
toBinary("5 €", "US-ASCII")
```

```text error
cannot encode the character `€` (U+20AC) in US-ASCII
```

## `toBoolean`

Returns `true` for the text `true` and `false` for the text `false`,
ignoring case. Any other text fails, including `yes`, `1`, an empty string
and text with spaces around it; trim the text first if it may have them.

The argument must be text: a number or another scalar fails, as does `null`.

### Parameters

| Name | Description |
| --- | --- |
| `text` | The text to read. |

### Examples

Case does not matter.

```json input
{ "sku": "A1", "inStock": "TRUE", "discontinued": "False" }
```

```lina
output application/json
---
{
  inStock: toBoolean(payload.inStock),
  discontinued: toBoolean(payload.discontinued)
}
```

```json output
{
  "inStock": true,
  "discontinued": false
}
```

Other words are not booleans.

```lina
toBoolean("yes")
```

```text error
error[LR002]: cannot convert String `"yes"` to Boolean
```

## `toDate`

Parses `text` as a `Date`. Without `format`, the text must be an ISO date
such as `2024-03-15`; an ISO date-time is accepted too and gives its date.
With `format`, the text must match the pattern, and `locale` selects the
language of month and weekday names (see Formats and Locales above). A
`null` format or locale counts as absent.

A date that does not exist fails, such as `2024-02-30`, with or without a
format: a day after the end of the month is not moved back to its last
day. Empty text fails.

### Parameters

| Name | Description |
| --- | --- |
| `text` | The text to parse. |
| `format` | The date pattern, such as `dd.MM.yyyy`. Defaults to ISO 8601. |
| `locale` | The locale of month and weekday names, such as `de`. Defaults to `en-US`. |

### Examples

A German date. The parsed value keeps its format: written out, it prints as
it was read, and `as String` gives the ISO form.

```lina
output application/json
var invoiceDate = toDate("15.03.2024", "dd.MM.yyyy")
---
{
  written: invoiceDate,
  iso: invoiceDate as String,
  month: invoiceDate.month
}
```

```json output
{
  "written": "15.03.2024",
  "iso": "2024-03-15",
  "month": 3
}
```

The locale selects the language of the month name.

```lina
toDate("15. März 2024", "d. MMMM yyyy", "de") as String
```

```json output
"2024-03-15"
```

With a format too, a day after the end of the month fails.

```lina
toDate("2023-02-29", "yyyy-MM-dd") as String
```

```text error
the day of month 29 is out of range (1 to 28)
```

## `toDateOrNull`

Parses `text` as a `Date` with each formatter in `formatters` in turn and
returns the result of the first one that fits, or `null` if none fits. The
result keeps the format and locale of the formatter that fitted. A
formatter without `format` reads ISO dates, and an empty list always gives
`null`.

Text that is not a date gives `null` rather than an error, but `null` text
is still rejected.

### Parameters

| Name | Description |
| --- | --- |
| `text` | The text to parse. |
| `formatters` | The formatters to try, in order. |

### Examples

Order dates arrive in two layouts; text in neither gives `null`.

```json input
{
  "orders": [
    { "id": "A-1", "placed": "2024-03-15" },
    { "id": "A-2", "placed": "15/03/2024" },
    { "id": "A-3", "placed": "unknown" }
  ]
}
```

```lina
output application/json
var formats = [{ format: "yyyy-MM-dd" }, { format: "dd/MM/yyyy" }]
---
payload.orders map ((order) -> {
  id: order.id,
  placed: toDateOrNull(order.placed, formats) as String default null
})
```

```json output
[
  {
    "id": "A-1",
    "placed": "2024-03-15"
  },
  {
    "id": "A-2",
    "placed": "2024-03-15"
  },
  {
    "id": "A-3",
    "placed": null
  }
]
```

A formatter can name a locale. The first formatter below expects English
month names, so the second one fits.

```lina
toDateOrNull("15 marzo 2024", [{ format: "d MMMM yyyy" }, { format: "d MMMM yyyy", locale: "es" }]) as String
```

```json output
"2024-03-15"
```

## `toDateTime`

Parses text as a `DateTime`, or turns a number of seconds or milliseconds
since the Unix epoch into one.

With text, `formatOrUnit` is the pattern and `locale` the locale of names.
Without a pattern, the text must be an ISO date-time; an offset, `Z` or a
zone in brackets is optional, and text without one is read as UTC. With a
pattern, the text must contain an offset or a zone (`Z`, `XXX` or `VV`), or
the call fails.

With a number, `formatOrUnit` is the unit: `"seconds"` (the default) or
`"milliseconds"`. Fractions are cut off, and the result is in UTC.

### Parameters

| Name | Description |
| --- | --- |
| `value` | The text to parse, or the number of seconds or milliseconds since 1970-01-01T00:00:00Z. |
| `formatOrUnit` | For text, the pattern; for a number, `"seconds"` or `"milliseconds"`. Defaults to ISO 8601 and seconds. |
| `locale` | The locale of month and weekday names in the text. Defaults to `en-US`. |

### Examples

Epoch timestamps from a payment provider, in seconds and in milliseconds.

```lina
output application/json
---
{
  seconds: toDateTime(1710495000),
  millis: toDateTime(1710495000123, "milliseconds")
}
```

```json output
{
  "seconds": "2024-03-15T09:30:00Z",
  "millis": "2024-03-15T09:30:00.123Z"
}
```

ISO text without an offset is read as UTC; a zone in brackets is accepted.

```lina
output application/json
---
{
  noOffset: toDateTime("2024-03-15T09:30:00"),
  zone: toDateTime("2024-03-15T09:30:00+01:00[Europe/Paris]")
}
```

```json output
{
  "noOffset": "2024-03-15T09:30:00Z",
  "zone": "2024-03-15T09:30:00+01:00"
}
```

A pattern with an offset, and the same instant in UTC.

```lina
toDateTime("2024-03-15 09:30 +0100", "yyyy-MM-dd HH:mm Z") >> "UTC"
```

```json output
"2024-03-15T08:30:00Z"
```

## `toDateTimeOrNull`

Parses `text` as a `DateTime` with each formatter in `formatters` in turn
and returns the result of the first one that fits, or `null` if none fits.
A formatter without `format` reads ISO date-times. A pattern without an
offset or zone never fits, because a `DateTime` needs one. The result keeps
the format and locale of the formatter that fitted. `null` text is
rejected.

### Parameters

| Name | Description |
| --- | --- |
| `text` | The text to parse. |
| `formatters` | The formatters to try, in order. |

### Examples

A time stamp with an offset.

```lina
toDateTimeOrNull("2024-03-15 09:30 +0100", [{ format: "yyyy-MM-dd HH:mm Z" }]) as String
```

```json output
"2024-03-15T09:30:00+01:00"
```

An empty formatter reads ISO text, and text that fits no formatter gives
`null`.

```lina
output application/json
var formats = [{ format: "dd/MM/yyyy HH:mm Z" }, {}]
---
{
  iso: toDateTimeOrNull("2024-03-15T09:30:00Z", formats),
  noOffset: toDateTimeOrNull("2024-03-15 09:30", formats)
}
```

```json output
{
  "iso": "2024-03-15T09:30:00Z",
  "noOffset": null
}
```

## `toLocalDateTime`

Parses `text` as a `LocalDateTime`, a date and time without a zone. Without
`format`, the text must be an ISO date-time such as `2024-03-15T09:30:00`;
an offset in it is ignored, and a date alone fails. With `format`, the
text must match the pattern, and `locale` selects the language of names
and of the AM/PM marker.

### Parameters

| Name | Description |
| --- | --- |
| `text` | The text to parse. |
| `format` | The pattern, such as `yyyy-MM-dd HH:mm`. Defaults to ISO 8601. |
| `locale` | The locale of names in the text. Defaults to `en-US`. |

### Examples

A pickup time from a warehouse system.

```lina
toLocalDateTime("2024-03-15 09:30", "yyyy-MM-dd HH:mm") as String
```

```json output
"2024-03-15T09:30:00"
```

A 12-hour clock with an AM/PM marker.

```lina
toLocalDateTime("15/03/2024 9:30 PM", "dd/MM/yyyy h:mm a") as String
```

```json output
"2024-03-15T21:30:00"
```

Without a format, the offset of ISO text is dropped.

```lina
toLocalDateTime("2024-03-15T09:30:00+01:00")
```

```json output
"2024-03-15T09:30:00"
```

## `toLocalDateTimeOrNull`

Parses `text` as a `LocalDateTime` with each formatter in `formatters` in
turn and returns the result of the first one that fits, or `null` if none
fits. A formatter without `format` reads ISO text. The result keeps the
format and locale of the formatter that fitted. `null` text is rejected.

### Parameters

| Name | Description |
| --- | --- |
| `text` | The text to parse. |
| `formatters` | The formatters to try, in order. |

### Examples

A date and time in a European layout.

```lina
toLocalDateTimeOrNull("15/03/2024 09:30", [{ format: "dd/MM/yyyy HH:mm" }]) as String
```

```json output
"2024-03-15T09:30:00"
```

A date without a time does not fit.

```lina
toLocalDateTimeOrNull("15/03/2024", [{ format: "dd/MM/yyyy HH:mm" }])
```

```json output
null
```

## `toLocalTime`

Parses `text` as a `LocalTime`, a time of day without an offset. Without
`format`, the text must be an ISO time such as `09:30` or `09:30:15.5`;
seconds and fractions are optional, and an offset or a date in front is
ignored. With `format`, the text must match the pattern, and `locale`
selects the language of the AM/PM marker. An hour of 24 or more fails.

### Parameters

| Name | Description |
| --- | --- |
| `text` | The text to parse. |
| `format` | The pattern, such as `HH.mm`. Defaults to ISO 8601. |
| `locale` | The locale of names in the text. Defaults to `en-US`. |

### Examples

A store's opening time with a dot between hours and minutes.

```lina
toLocalTime("09.30", "HH.mm") as String
```

```json output
"09:30:00"
```

ISO text keeps fractions of a second and drops an offset.

```lina
output application/json
---
{
  fraction: toLocalTime("09:30:15.5"),
  offset: toLocalTime("09:30+01:00")
}
```

```json output
{
  "fraction": "09:30:15.5",
  "offset": "09:30:00"
}
```

## `toLocalTimeOrNull`

Parses `text` as a `LocalTime` with each formatter in `formatters` in turn
and returns the result of the first one that fits, or `null` if none fits.
A formatter without `format` reads ISO text. The result keeps the format
and locale of the formatter that fitted. `null` text is rejected.

### Parameters

| Name | Description |
| --- | --- |
| `text` | The text to parse. |
| `formatters` | The formatters to try, in order. |

### Examples

A time written without a separator.

```lina
toLocalTimeOrNull("0930", [{ format: "HHmm" }]) as String
```

```json output
"09:30:00"
```

`HH` needs two digits, so a one-digit hour fits only the second formatter.

```lina
toLocalTimeOrNull("9:30", [{ format: "HH:mm" }, { format: "H:mm" }]) as String
```

```json output
"09:30:00"
```

## `toNumber`

Returns a number read from text, or the number a `DateTime` or `Period`
stands for.

- **Text or a key:** without a format, the text must be a plain number such
  as `42.50`, `-3` or `1e3`; a leading `+` and a leading or trailing `.` are
  accepted, but grouping separators and spaces are not. With a format in
  `formatOrUnit`, the text is read with the number pattern and the symbols
  of `locale`. The whole text must fit the pattern: `12abc`, `1.5.5`
  read with `#.#`, and `1.234,50` read with English symbols all fail
  rather than give the part that fits. Grouping separators must group the
  integer digits as the pattern does, or be left out, so `12,50` read
  with `#,##0.00` fails; where the locale groups with a no-break space
  (`fr`), a plain space works too.
- **A `DateTime`:** the seconds since the Unix epoch, or the milliseconds
  with `formatOrUnit` set to `"milliseconds"`, rounded down.
- **A `Period`:** a date-based period counts its years and months as months,
  or as whole years with `"years"`; its days are not counted, so `P3D`
  gives `0`. A duration counts seconds, or `"nanos"`, `"milliseconds"`,
  `"minutes"`, `"hours"` or `"days"`, cut off to a whole number.

A `Date` and `null` are rejected.

### Parameters

| Name | Description |
| --- | --- |
| `value` | The text, key, `DateTime` or `Period` to convert. |
| `formatOrUnit` | For text, the number pattern; for a `DateTime` or `Period`, the unit. |
| `locale` | The locale of the separators in the text, such as `de`. Defaults to `en-US`. |

### Examples

Amounts with grouping separators need a pattern, and the locale selects the
separators.

```lina
output application/json
---
{
  plain: toNumber("42.50"),
  english: toNumber("1,234.50", "#,##0.00"),
  german: toNumber("1.234,50", "#,##0.00", "de"),
  negative: toNumber("(1,234.50)", "#,##0.00;(#,##0.00)")
}
```

```json output
{
  "plain": 42.5,
  "english": 1234.5,
  "german": 1234.5,
  "negative": -1234.5
}
```

A date-time as epoch seconds or milliseconds, and periods in a unit.

```lina
output application/json
---
{
  epoch: toNumber("2024-03-15T00:00:00Z" as DateTime),
  epochMillis: toNumber("2024-03-15T00:00:00Z" as DateTime, "milliseconds"),
  months: toNumber("P1Y2M" as Period),
  minutes: toNumber("PT1H30M" as Period, "minutes")
}
```

```json output
{
  "epoch": 1710460800,
  "epochMillis": 1710460800000,
  "months": 14,
  "minutes": 90
}
```

Text that does not fit the pattern as a whole fails, instead of giving
the number read so far.

```lina
toNumber("1.5.5", "#.#")
```

```text error
`1.5.5` does not match the number format `#.#`
```

## `toNumberOrNull`

Reads `text` as a number with each formatter in `formatters` in turn and
returns the result of the first one that fits, or `null` if none fits. A
formatter without `format` reads plain numbers. A formatter with a format
fits only text that matches its pattern as a whole, as for `toNumber`.
`null` text is rejected.

### Parameters

| Name | Description |
| --- | --- |
| `text` | The text to read. |
| `formatters` | The formatters to try, in order. |

### Examples

Text that is not a number gives `null`.

```lina
toNumberOrNull("n/a", [{ format: "#0.00" }])
```

```json output
null
```

A formatter can name a locale.

```lina
toNumberOrNull("1.234,50", [{ format: "#,##0.00", locale: "de" }])
```

```json output
1234.5
```

## `toPeriod`

Parses ISO 8601 text as a `Period`. A date-based period has the form
`P1Y2M10D` and may use weeks, as in `P2W`, which gives `P14D`. A duration
has the form `PT1H30M` or `PT0.5S`. Text with both parts, such as
`P1DT2H`, gives a duration with the days as hours. A leading `-` negates
the period, and the letters may be lower case. Other text fails.

### Parameters

| Name | Description |
| --- | --- |
| `text` | The ISO 8601 period or duration. |

### Examples

A warranty period from a product catalogue.

```lina
toPeriod("P1Y2M10D")
```

```json output
"P1Y2M10D"
```

Weeks become days, and days combined with hours become hours.

```lina
output application/json
---
{
  weeks: toPeriod("P2W"),
  mixed: toPeriod("P1DT2H"),
  negative: toPeriod("-P1D")
}
```

```json output
{
  "weeks": "P14D",
  "mixed": "PT26H",
  "negative": "P-1D"
}
```

## `toRegex`

Compiles `text` into a regular expression, for use with `matches`, `scan`,
`replace` and the other functions that take a `Regex`. A backslash in the
pattern must be written twice inside a string literal, as in `"\\d"`. An
invalid pattern fails with the reason.

### Parameters

| Name | Description |
| --- | --- |
| `text` | The source of the regular expression. |

### Examples

A pattern built from text, used with `scan`.

```lina
"ORD-123 ORD-9" scan toRegex("ORD-(\\d+)")
```

```json output
[
  [
    "ORD-123",
    "123"
  ],
  [
    "ORD-9",
    "9"
  ]
]
```

The pattern may come from the input.

```json input
{ "skuPattern": "^[A-Z]{2}-\\d{4}$", "sku": "AB-1234" }
```

```lina
payload.sku matches toRegex(payload.skuPattern)
```

```json output
true
```

## `toString`

Writes a value as text. The overloads are:

- **An array of strings** is joined without a separator. An array with any
  other item fails.
- **A binary and an encoding** gives the text the bytes encode, with the
  encodings `toBinary` supports. Bytes that are not valid in the encoding
  fail; they are not replaced.
- **A date or time** is written in ISO 8601, or with `format`, a date
  pattern, in the language of `locale`. A pattern letter the value does not
  have, such as `HH` for a `Date`, fails.
- **A number** is written plainly, or with `format`, a number pattern, with
  the symbols of `locale`. Digits beyond the pattern are rounded with
  `roundMode`: `HALF_UP` (the default), `HALF_DOWN`, `HALF_EVEN`, `UP`,
  `DOWN`, `CEILING` or `FLOOR`.
- **A time zone, URI, boolean, period, regular expression or key** gives
  its text.

A result written with a format keeps the format and locale as metadata.
`null` and objects are rejected. The format, locale and rounding mode are
Strings or `null`: a date or a number given as a pattern is an error, and so
is an unknown rounding mode, with or without a format.

### Parameters

| Name | Description |
| --- | --- |
| `arr` | The strings to join. |
| `binary` | The bytes to decode. |
| `encoding` | The character encoding of the bytes, such as `UTF-8`. |
| `date` | The date or time to write. |
| `format` | The date or number pattern. Without it, the value is written in its standard form. |
| `locale` | The locale of names and separators, such as `de` or `fr`. Defaults to `en-US`. |
| `number` | The number to write. |
| `roundMode` | How to round digits the pattern does not keep. Defaults to `HALF_UP`. |
| `data` | The time zone, URI, boolean, period, regular expression or key to write. |

### Examples

An invoice date in German, with the weekday and month names of the locale.

```lina
output application/json
---
{
  short: toString("2024-03-15" as Date, "dd.MM.yyyy"),
  long: toString("2024-03-15" as Date, "EEEE, d. MMMM yyyy", "de")
}
```

```json output
{
  "short": "15.03.2024",
  "long": "Freitag, 15. März 2024"
}
```

An amount with the separators of a locale, and the rounding modes.

```lina
output application/json
---
{
  english: toString(1234.5, "#,##0.00"),
  german: toString(1234.5, "#,##0.00", "de"),
  swiss: toString(1234.5, "#,##0.00", "de-CH"),
  halfUp: toString(2.345, "0.00"),
  down: toString(2.345, "0.00", null, "DOWN"),
  halfEven: toString(2.345, "0.00", null, "HALF_EVEN")
}
```

```json output
{
  "english": "1,234.50",
  "german": "1.234,50",
  "swiss": "1’234.50",
  "halfUp": "2.35",
  "down": "2.34",
  "halfEven": "2.34"
}
```

An array of characters is joined again, and bytes are decoded in their
encoding.

```lina
output application/json
---
{
  joined: toString(["A", "1", "B"]),
  decoded: toString(toBinary("Grüße", "ISO-8859-1"), "ISO-8859-1"),
  flag: toString(true),
  period: toString("P1D" as Period)
}
```

```json output
{
  "joined": "A1B",
  "decoded": "Grüße",
  "flag": "true",
  "period": "P1D"
}
```

## `toTime`

Parses `text` as a `Time`, a time of day with an offset. Without `format`,
the text must be an ISO time such as `09:30:00+01:00` or `09:30:00Z`; text
without an offset is read as UTC, and a date in front is ignored. With
`format`, the text must match the pattern and contain an offset (`Z`,
`xxx` or `XXX`), or the call fails.

### Parameters

| Name | Description |
| --- | --- |
| `text` | The text to parse. |
| `format` | The pattern, such as `HH:mm Z`. Defaults to ISO 8601. |
| `locale` | The locale of names in the text. Defaults to `en-US`. |

### Examples

A cut-off time with an offset.

```lina
toTime("09:30:00+01:00")
```

```json output
"09:30:00+01:00"
```

ISO text without an offset is read as UTC; a pattern gives other layouts.

```lina
output application/json
---
{
  noOffset: toTime("09:30:00"),
  pattern: toTime("09:30 +0100", "HH:mm Z") as String
}
```

```json output
{
  "noOffset": "09:30:00Z",
  "pattern": "09:30:00+01:00"
}
```

## `toTimeOrNull`

Parses `text` as a `Time` with each formatter in `formatters` in turn and
returns the result of the first one that fits, or `null` if none fits. A
formatter without `format` reads ISO text. A pattern without an offset
never fits. The result keeps the format and locale of the formatter that
fitted. `null` text is rejected.

### Parameters

| Name | Description |
| --- | --- |
| `text` | The text to parse. |
| `formatters` | The formatters to try, in order. |

### Examples

A compact time with an offset.

```lina
toTimeOrNull("0930+0100", [{ format: "HHmmZ" }]) as String
```

```json output
"09:30:00+01:00"
```

Without the offset the text does not fit.

```lina
toTimeOrNull("0930", [{ format: "HHmmZ" }])
```

```json output
null
```

## `toTimeZone`

Returns the `TimeZone` that the text `value` names: an offset such as `+05:30` or
`Z`, or a zone name such as `Europe/Berlin`, `UTC` or `CET`. Offsets need
hours and minutes, so `+5` fails, as do unknown names and forms such as
`GMT+2`. Given a `DateTime` or `Time` instead of text, the function returns
its offset.

### Parameters

| Name | Description |
| --- | --- |
| `value` | The zone name or offset, or a `DateTime` or `Time` whose offset to take. |

### Examples

An offset and a zone name.

```lina
output application/json
---
{
  offset: toTimeZone("+05:30"),
  name: toTimeZone("Europe/Berlin")
}
```

```json output
{
  "offset": "+05:30",
  "name": "Europe/Berlin"
}
```

The zone of a customer, used to show an order time in local time.

```json input
{ "placed": "2024-03-15T09:30:00Z", "customerZone": "Asia/Tokyo" }
```

```lina
(payload.placed as DateTime) >> toTimeZone(payload.customerZone)
```

```json output
"2024-03-15T18:30:00+09:00"
```

## `toUri`

Checks that `text` is a valid URI by the generic syntax of RFC 2396,
and returns it unchanged. A scheme, the part
before the first `:`, must start with a letter and contain only letters,
digits, `+`, `-` and `.`. The rest may contain letters, digits, `%`
escapes and the punctuation URIs allow, but no spaces or control
characters, and an IPv6 host needs its closing `]`. Relative references
such as `/orders?id=42` and the empty string are valid. Invalid text fails
with a message that names the part (path, query, authority, ...)
and the position of the first bad character.

### Parameters

| Name | Description |
| --- | --- |
| `text` | The URI to check. |

### Examples

A link to an order.

```lina
toUri("https://shop.example/orders/42")
```

```json output
"https://shop.example/orders/42"
```

A relative reference and a `mailto:` URI are valid as well.

```lina
output application/json
---
[toUri("/orders?id=42"), toUri("mailto:billing@shop.example")]
```

```json output
[
  "/orders?id=42",
  "mailto:billing@shop.example"
]
```

# Types

## `Formatter`

```text
type Formatter = { format?: String, locale?: String }
```

One way to read a value, for the `OrNull` functions. `format` is a date,
time or number pattern; without it, the formatter reads ISO 8601 text or a
plain number. `locale` is a locale tag such as `de` (see Locales above).
Both fields are optional, so `{}` is a valid formatter.
