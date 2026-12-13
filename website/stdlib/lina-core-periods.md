---
module: lina::core::Periods
---

The module builds `Period` values from numbers and measures the period
between two dates. Adding a period to a date, time or date-time with `+`
moves it; subtracting with `-` moves it back.

There are two kinds of period. A date-based period, written like `P1Y2M3D`,
counts calendar years, months and days; `years`, `months`, `period`,
`between` and `days` with a whole number make one. A time-based duration,
written like `PT1H30M`, counts hours, minutes and seconds; `hours`,
`minutes`, `seconds`, `duration` and `days` with a fraction make one.

The two kinds differ in how they move a value:

- Adding months or years keeps the day of the month. When the target month
  is shorter, the result is its last day: 31 January plus one month is
  29 February in a leap year and 28 February otherwise, and 29 February
  plus one year is 28 February.
- Adding days to a `DateTime` in a zone with daylight saving time keeps the
  time on the clock; adding 24 hours keeps the elapsed time, so the clock
  time can move by an hour.
- A `Date` has no time of day, so adding a time-based duration to it fails.
  A `LocalTime` or `Time` wraps around midnight.

A period can also combine both kinds, as in `|P1MT2H|` or
`|P1Y2M3DT4H5M6S|`; adding it moves by the date part first and then by
the time part. Days next to a time part count as 24 hours, so `|P1DT2H|`
is the duration `PT26H`.

Two periods add up and subtract component by component (`|P1M| + |PT2H|`
is `|P1MT2H|`), and subtracting two dates gives a date-based period of
days: `|2024-03-01| - |2024-02-01|` is `P29D`.

# Functions

## `between`

Returns the date-based period from `startDateInclusive` to
`endDateExclusive`: first the whole months, then the days that are left.
More than twelve months are given as years and months, so the result has
the form `P1Y2M5D`. Note the order of the arguments: the end date comes
first, unlike `daysBetween(from, to)`, so `between(|2024-12-25|,
|2024-03-15|)` is positive.

When the end comes before the start, every part of the result is negative,
as in `P-9M-10D`. Equal dates give `P0D`. Both arguments must be Dates:
convert a date-time or ISO text with `as Date` first. `null` is rejected.

### Parameters

| Name | Description |
| --- | --- |
| `endDateExclusive` | The later date, where the period ends. |
| `startDateInclusive` | The earlier date, where the period starts. |

### Examples

The age of an open invoice on Christmas Day.

```lina
import Periods from "lina::core::Periods"
---
Periods.between("2024-12-25" as Date, "2024-03-15" as Date)
```

```json output
"P9M10D"
```

With the dates the other way round, the parts are negative.

```lina
import Periods from "lina::core::Periods"
---
Periods.between("2024-03-15" as Date, "2024-12-25" as Date)
```

```json output
"P-9M-10D"
```

Months are counted first. From 29 February 2024 to 28 February 2025 is not
a whole year, because 2025 has no 29 February.

```lina
import Periods from "lina::core::Periods"
output application/json
---
{
  monthEnd: Periods.between("2024-03-01" as Date, "2024-01-31" as Date),
  leapDay: Periods.between("2025-02-28" as Date, "2024-02-29" as Date)
}
```

```json output
{
  "monthEnd": "P1M1D",
  "leapDay": "P11M30D"
}
```

## `days`

Returns a period of `nDays` days. A whole number gives a date-based period
such as `P10D`, which moves a date by calendar days. A fraction gives a
time-based duration of 24 hours per day, so `1.5` gives `PT36H`; such a
duration cannot be added to a `Date`.

The count may be negative. It must be a number: text fails (convert it
with `as Number`), and so does `null`.

### Parameters

| Name | Description |
| --- | --- |
| `nDays` | The number of days. May be negative or have a fraction. |

### Examples

The payment due date ten days after the invoice date.

```lina
import Periods from "lina::core::Periods"
---
("2024-03-15" as Date) + Periods.days(10)
```

```json output
"2024-03-25"
```

A fraction gives a duration in hours.

```lina
import Periods from "lina::core::Periods"
output application/json
---
{
  period: Periods.days(1.5),
  pickup: ("2024-03-15T10:00:00" as LocalDateTime) + Periods.days(1.5)
}
```

```json output
{
  "period": "PT36H",
  "pickup": "2024-03-16T22:00:00"
}
```

In Berlin, summer time starts during the night to 31 March 2024. One day
later is the same time on the clock; 24 hours later is an hour later on the
clock.

```lina
import Periods from "lina::core::Periods"
output application/json
var shipped = ("2024-03-30T12:00:00Z" as DateTime) >> "Europe/Berlin"
---
{
  shipped: shipped,
  oneDay: shipped + Periods.days(1),
  twentyFourHours: shipped + Periods.hours(24)
}
```

```json output
{
  "shipped": "2024-03-30T13:00:00+01:00",
  "oneDay": "2024-03-31T13:00:00+02:00",
  "twentyFourHours": "2024-03-31T14:00:00+02:00"
}
```

## `duration`

Returns a time-based duration from the `days`, `hours`, `minutes` and
`seconds` given. Every field is optional; missing and `null` fields count
as zero, so `{}` gives `PT0S`. The parts are added up and the total is
written in hours, minutes and seconds, so `{ minutes: 90 }` gives `PT1H30M`
and a day counts as 24 hours.

The parts may be negative or have fractions; anything below a nanosecond
is dropped. The argument must be an object, and another field, such as
`minute` for `minutes` or `weeks`, is an error.

### Parameters

| Name | Description |
| --- | --- |
| `duration` | An object with any of `days`, `hours`, `minutes` and `seconds`. |

### Examples

The length of a delivery slot.

```lina
import Periods from "lina::core::Periods"
---
Periods.duration({ hours: 1, minutes: 30 })
```

```json output
"PT1H30M"
```

The parts are added up and carried over: 90 minutes are an hour and a
half, and days become hours.

```lina
import Periods from "lina::core::Periods"
output application/json
---
{
  slot: Periods.duration({ hours: 1, minutes: 90 }),
  transit: Periods.duration({ days: 2, seconds: 0.25 })
}
```

```json output
{
  "slot": "PT2H30M",
  "transit": "PT48H0.25S"
}
```

## `hours`

Returns a time-based duration of `nHours` hours. The count may be negative
or have a fraction; text fails (convert it with `as Number`). The
duration can be added to a `DateTime`, `LocalDateTime`, `Time` or
`LocalTime`, but not to a `Date`. `null` is rejected.

### Parameters

| Name | Description |
| --- | --- |
| `nHours` | The number of hours. May be negative or have a fraction. |

### Examples

An order placed at 09:30 must ship within five hours.

```lina
import Periods from "lina::core::Periods"
---
("2024-03-15T09:30:00" as LocalDateTime) + Periods.hours(5)
```

```json output
"2024-03-15T14:30:00"
```

A fraction is turned into minutes, and more than 24 hours stay hours.

```lina
import Periods from "lina::core::Periods"
output application/json
---
{
  half: Periods.hours(1.5),
  long: Periods.hours(36)
}
```

```json output
{
  "half": "PT1H30M",
  "long": "PT36H"
}
```

A `Date` has no time of day, so hours cannot be added to it.

```lina
import Periods from "lina::core::Periods"
---
("2024-03-15" as Date) + Periods.hours(5)
```

```text error
error[LR001]: cannot add a period of seconds to Date `|2024-03-15|`
```

## `minutes`

Returns a time-based duration of `nMinutes` minutes. The count may be
negative or have a fraction. Text fails (convert it with `as Number`), and
so does `null`.

### Parameters

| Name | Description |
| --- | --- |
| `nMinutes` | The number of minutes. May be negative or have a fraction. |

### Examples

A courier arrives 45 minutes after the pickup time.

```lina
import Periods from "lina::core::Periods"
---
("09:30:00" as LocalTime) + Periods.minutes(45)
```

```json output
"10:15:00"
```

The minutes are carried over into hours, and a fraction gives seconds.

```lina
import Periods from "lina::core::Periods"
output application/json
---
{
  long: Periods.minutes(150),
  short: Periods.minutes(0.5)
}
```

```json output
{
  "long": "PT2H30M",
  "short": "PT30S"
}
```

## `months`

Returns a date-based period of `nMonths` months. The count must be a whole
number and may be negative; a fraction fails. More than twelve months are
not turned into years, so `14` gives `P14M`. Text and `null` fail.

Adding months keeps the day of the month. When the target month is
shorter, the result is its last day.

### Parameters

| Name | Description |
| --- | --- |
| `nMonths` | The whole number of months. May be negative. |

### Examples

A subscription that starts on 31 January renews on the last day of
February, which is the 29th in a leap year.

```lina
import Periods from "lina::core::Periods"
---
("2024-01-31" as Date) + Periods.months(1)
```

```json output
"2024-02-29"
```

The same holds when subtracting months, and in other years.

```lina
import Periods from "lina::core::Periods"
output application/json
---
{
  april: ("2024-03-31" as Date) + Periods.months(1),
  back: ("2024-03-31" as Date) - Periods.months(1),
  common: ("2023-01-31" as Date) + Periods.months(1),
  period: Periods.months(14)
}
```

```json output
{
  "april": "2024-04-30",
  "back": "2024-02-29",
  "common": "2023-02-28",
  "period": "P14M"
}
```

A fraction of a month is rejected.

```lina
import Periods from "lina::core::Periods"
---
Periods.months(1.5)
```

```text error
error[LR001]: the months must be a whole number, got 1.5
```

## `period`

Returns a date-based period from the `years`, `months` and `days` given.
Every field is optional; missing and `null` fields count as zero, so `{}`
gives `P0D`. The fields must be whole numbers and may be negative; a
fraction fails. They are not carried over: `{ years: 1, months: 14 }` gives
`P1Y14M`, and `{ days: 45 }` gives `P45D`.

When the period is added to a date, the years and months are added first
and the days after that, so the month-end rule applies before the days are
counted. The argument must be an object; another field, such as `weeks`,
is an error.

### Parameters

| Name | Description |
| --- | --- |
| `period` | An object with any of `years`, `months` and `days`. |

### Examples

A warranty of one year, two months and three days.

```lina
import Periods from "lina::core::Periods"
---
Periods.period({ years: 1, months: 2, days: 3 })
```

```json output
"P1Y2M3D"
```

From 31 January, one month gives 29 February, and one more day gives
1 March.

```lina
import Periods from "lina::core::Periods"
---
("2024-01-31" as Date) + Periods.period({ months: 1, days: 1 })
```

```json output
"2024-03-01"
```

The fields are kept as they are.

```lina
import Periods from "lina::core::Periods"
---
Periods.period({ years: 1, months: 14 })
```

```json output
"P1Y14M"
```

## `seconds`

Returns a time-based duration of `nSeconds` seconds. The count may be
negative or have a fraction; anything below a nanosecond is dropped. Text
and `null` fail.

### Parameters

| Name | Description |
| --- | --- |
| `nSeconds` | The number of seconds. May be negative or have a fraction. |

### Examples

A `LocalTime` wraps around midnight.

```lina
import Periods from "lina::core::Periods"
---
("23:59:30" as LocalTime) + Periods.seconds(45)
```

```json output
"00:00:15"
```

Seconds are carried over into minutes and hours, and fractions are kept.

```lina
import Periods from "lina::core::Periods"
output application/json
---
{
  long: Periods.seconds(3725),
  millisecond: Periods.seconds(0.001),
  negative: Periods.seconds(-90)
}
```

```json output
{
  "long": "PT1H2M5S",
  "millisecond": "PT0.001S",
  "negative": "PT-1M-30S"
}
```

## `years`

Returns a date-based period of `nYears` years. The count must be a whole
number and may be negative; a fraction fails. Text and `null` fail.

Adding years keeps the month and day. From 29 February, a year that is not
a leap year ends on 28 February.

### Parameters

| Name | Description |
| --- | --- |
| `nYears` | The whole number of years. May be negative. |

### Examples

A contract signed on 29 February 2024 has its first anniversary on
28 February 2025.

```lina
import Periods from "lina::core::Periods"
---
("2024-02-29" as Date) + Periods.years(1)
```

```json output
"2025-02-28"
```

Four years later is a leap year again, and a `DateTime` keeps its time and
offset.

```lina
import Periods from "lina::core::Periods"
output application/json
---
{
  leap: ("2024-02-29" as Date) + Periods.years(4),
  stamp: ("2024-02-29T08:00:00+01:00" as DateTime) + Periods.years(1),
  back: Periods.years(-1)
}
```

```json output
{
  "leap": "2028-02-29",
  "stamp": "2025-02-28T08:00:00+01:00",
  "back": "P-1Y"
}
```
