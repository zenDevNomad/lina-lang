---
title: Numbers, dates and periods
description: Exact decimal arithmetic, rounding and number formats, and working with dates, times, time zones and periods.
sidebar:
  order: 8
---

Lina has one number type and a family of temporal types. Numbers are exact decimals, so money adds up the way it does on paper. Dates and times are real values with fields, arithmetic and formatting, not strings that happen to look like dates.

## Numbers are exact decimals

`Number` holds integers and decimals of any size. `0.1 + 0.2` is exactly `0.3`, and a 30-digit integer stays a 30-digit integer. Division that does not terminate is carried to 34 significant digits.

```lina test="exact"
output application/json
---
{
  sum: 0.1 + 0.2,
  quarter: 10 / 4,
  third: 1 / 3,
  big: 123456789012345678901234567890 * 10,
  remainder: 17 % 5
}
```

```json title="Output" test="exact" output
{
  "sum": 0.3,
  "quarter": 2.5,
  "third": 0.3333333333333333333333333333333333,
  "big": 1234567890123456789012345678900,
  "remainder": 2
}
```

Integers print without a trailing `.0`, and decimals print without trailing zeros. Text that holds a number becomes one with `as Number`: `"42.50" as Number` is `42.5`.

A number literal may have an exponent: `1e3` is a thousand and `2.5E-2` is `0.025`. A number written with an exponent keeps it when it is printed unchanged:

```lina test="exponent"
output application/json
---
{ written: 1e3, computed: 1e3 + 1, small: 2.5E-2 * 2 }
```

```json title="Output" test="exponent" output
{
  "written": 1E+3,
  "computed": 1001,
  "small": 0.05
}
```

## Rounding

| Function | What it does | Example | Result |
| --- | --- | --- | --- |
| `round(n)` | Nearest integer, halves away from zero | `round(2.5)` | `3` |
| `floor(n)` | Next integer down | `floor(-2.5)` | `-3` |
| `ceil(n)` | Next integer up | `ceil(2.1)` | `3` |
| `withScale(n, digits, mode)` | Rounds to `digits` fraction digits | `withScale(2.345, 2)` | `2.35` |
| `formatNumber(n, digits, mode)` | Rounds and returns text with exactly `digits` fraction digits | `formatNumber(19.5, 2)` | `"19.50"` |

The optional `mode` of `withScale` and `formatNumber` is one of `up`, `down`, `ceiling`, `floor`, `halfUp` (the default), `halfDown` and `halfEven`. Use `formatNumber` when the output must show the zeros, such as prices in a CSV file; `withScale` returns a number, and numbers drop trailing zeros.

## Formatting numbers as text

`as String` takes a `format` option with a decimal pattern: `#` is an optional digit, `0` a required one, `,` groups thousands and `%` multiplies by 100.

```lina test="format"
output application/json
---
{
  amount: 1234567.891 as String { format: "#,##0.00" },
  rate: 0.075 as String { format: "0.0%" },
  invoice: 42 as String { format: "INV-00000" },
  price: formatNumber(2.345, 2, "halfEven")
}
```

```json title="Output" test="format" output
{
  "amount": "1,234,567.89",
  "rate": "7.5%",
  "invoice": "INV-00042",
  "price": "2.34"
}
```

Other helpers: `abs`, `pow`, `sqrt`, `mod` (the remainder, with the sign of the first number: `mod(-7, 3)` is `-1`), `sum`, `avg`, `min`, `max`, `isInteger`, `isEven` and `isOdd`. Trigonometry and logarithms are in [`lina::util::Math`](/lina/reference/stdlib/lina-util-math/), conversions to hexadecimal and other bases in [`lina::core::Numbers`](/lina/reference/stdlib/lina-core-numbers/).

## Temporal types

| Type | Holds | Literal | From text |
| --- | --- | --- | --- |
| `Date` | A calendar day | `\|2024-02-27\|` | `"2024-02-27" as Date` |
| `LocalTime` | A time of day without a zone | `\|10:15\|` | `"10:15" as LocalTime` |
| `Time` | A time of day with an offset | `\|10:15:00+02:00\|` | `"10:15:00+02:00" as Time` |
| `LocalDateTime` | A date and time without a zone | `\|2024-01-01T08:00:00\|` | `"2024-01-01T08:00:00" as LocalDateTime` |
| `DateTime` | A date and time with an offset or zone | `\|2024-03-10T14:30:00+01:00\|` | `"2024-03-10T14:30:00+01:00" as DateTime` |
| `TimeZone` | An offset | `\|+02:00\|`, `\|Z\|` | `"Europe/Berlin" as TimeZone` |
| `Period` | An amount of time | `\|P1M\|`, `\|PT1H30M\|` | `"P1M" as Period` |

### Temporal literals

A value written between bars is a date, time, time zone or period literal. Its form decides its type, and Lina checks it before the script runs, so `|2023-02-29|` is an error:

```lina test="temporal-literals"
output application/json
---
{
  types: [typeOf(|2024-02-27|), typeOf(|10:15|), typeOf(|10:15:00+02:00|), typeOf(|2024-01-01T08:00:00|), typeOf(|2024-03-10T14:30:00+01:00|), typeOf(|P1M|), typeOf(|+02:00|)],
  arrives: |2024-02-27| + |P3D|,
  meetingEnds: |10:15| + |PT1H30M|,
  inBerlin: |2024-03-10T14:30:00Z| >> |+01:00|,
  sameDay: |2024-02-27| == "2024-02-27" as Date
}
```

```json title="Output" test="temporal-literals" output
{
  "types": [
    "Date",
    "LocalTime",
    "Time",
    "LocalDateTime",
    "DateTime",
    "Period",
    "TimeZone"
  ],
  "arrives": "2024-03-01",
  "meetingEnds": "11:45:00",
  "inBerlin": "2024-03-10T15:30:00+01:00",
  "sameDay": true
}
```

A period is `P` followed by years, months and days (`|P1Y2M3D|`), and optionally `T` with hours, minutes and seconds (`|PT1H30M|`, `|PT1.5S|`). A `|` starts a literal only where a value is expected and directly before a digit, `P`, `Z`, `+` or `-`, so `a || b` and union types such as `String | Null` are unaffected. Region zones such as `Europe/Berlin` have no literal form; convert a string with `as TimeZone`.

Data formats such as JSON and CSV have no date type, so dates arrive as strings. Convert them with `as` once, near the top of the script, and work with real dates from then on. When a value is written out, dates become ISO 8601 text again.

```lina test="dates"
output application/json
var shipped = "2024-02-27" as Date
var stamp = "2024-03-10T14:30:00+01:00" as DateTime
---
{
  arrives: shipped + "P3D" as Period,
  leapYear: isLeapYear(shipped),
  weekday: dayOfWeek(shipped),
  quarter: quarter(shipped),
  daysUntilAudit: daysBetween(shipped, "2024-03-05" as Date),
  endOfMonth: atEndOfMonth(shipped),
  year: stamp.year,
  hour: stamp.hour,
  day: stamp as Date
}
```

```json title="Output" test="dates" output
{
  "arrives": "2024-03-01",
  "leapYear": true,
  "weekday": 2,
  "quarter": 1,
  "daysUntilAudit": 7,
  "endOfMonth": "2024-02-29",
  "year": 2024,
  "hour": 14,
  "day": "2024-03-10"
}
```

`dayOfWeek` counts from Monday as `1`. Fields such as `year`, `month`, `day`, `hour`, `minutes` and `seconds` are selected like object fields. The calendar functions (`atBeginningOfMonth`, `atEndOfWeek`, `addDays`, `daysInMonth`, …) are listed in [`lina::core::Dates`](/lina/reference/stdlib/lina-core-dates/) and [`lina::Prelude`](/lina/reference/stdlib/lina-prelude/).

## Parsing and formatting dates

Both directions take a `format` option with a pattern such as `dd.MM.yyyy` (`yyyy` year, `MM` month, `dd` day, `HH` hour, `mm` minutes, `ss` seconds):

```lina test="patterns"
output application/json
var received = "15/03/2024" as Date { format: "dd/MM/yyyy" }
---
{
  iso: received as String { format: "yyyy-MM-dd" },
  german: received as String { format: "dd.MM.yyyy" },
  stamp: formatDate("2024-03-10T14:30:00Z" as DateTime, "yyyy-MM-dd HH:mm")
}
```

```json title="Output" test="patterns" output
{
  "iso": "2024-03-15",
  "german": "15.03.2024",
  "stamp": "2024-03-10 14:30"
}
```

A date parsed with a format remembers it: written out unchanged, `received` would print as `15/03/2024` again. Format it explicitly when the output needs a particular layout.

## Time zones

`>>` moves a `DateTime` to another zone, keeping the instant. The zone is an IANA name or an offset:

```lina test="zones"
output application/json
var stamp = "2024-03-10T14:30:00+01:00" as DateTime
---
{
  utc: stamp >> "UTC",
  newYork: stamp >> "America/New_York",
  sameInstant: (stamp >> "UTC") == stamp
}
```

```json title="Output" test="zones" output
{
  "utc": "2024-03-10T13:30:00Z",
  "newYork": "2024-03-10T09:30:00-04:00",
  "sameInstant": true
}
```

## Periods and date arithmetic

Adding a `Period` to a date moves it; subtracting two date-times gives the period between them. Month arithmetic clamps to the end of the month. [`lina::core::Periods`](/lina/reference/stdlib/lina-core-periods/) builds periods from numbers:

```lina test="periods"
import Periods from "lina::core::Periods"
output application/json
---
{
  dueDate: ("2024-01-31" as Date) + Periods.months(1),
  reminder: ("2024-03-15" as Date) + Periods.days(10),
  lastYear: ("2024-02-27" as Date) - "P1Y2M" as Period,
  shift: ("2024-03-10T18:00:00Z" as DateTime) - ("2024-03-10T14:30:00Z" as DateTime),
  meeting: Periods.duration({ hours: 1, minutes: 30 }),
  tenure: Periods.between("2024-12-24" as Date, "2024-01-01" as Date)
}
```

```json title="Output" test="periods" output
{
  "dueDate": "2024-02-29",
  "reminder": "2024-03-25",
  "lastYear": "2022-12-27",
  "shift": "PT3H30M",
  "meeting": "PT1H30M",
  "tenure": "P11M23D"
}
```

## The current time

`now()` returns the current `DateTime`, and `today()`, `tomorrow()` and `yesterday()` the current `Date`. A script that calls them gives a different result on every run, which makes it harder to test. Prefer passing the reference date in as an input, or as a parameter with `lina run -p asOf=2024-03-01` (read as `params.asOf`), and keep `now()` for timestamps that only record when the output was made. `lina run --time-zone Europe/Berlin` sets the zone `now()` uses.

## Next steps

- [Strings](/lina/guide/strings/): templates, splitting, padding and regular expressions.
- [Filter by a date range](/lina/cookbook/) and other recipes in the cookbook.
- [Values and types](/lina/guide/values-and-types/): how `as` converts between types.
