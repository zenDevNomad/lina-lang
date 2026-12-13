---
module: lina::core::Dates
---

The module builds dates and times from their parts, moves a value to the
start of its day, hour, week, month or year, and reads today's date from
the clock.

The functions keep the kind of value they are given. A `LocalDateTime` or
`LocalTime` has no zone and stays local. A `DateTime` keeps its zone, and
when a function moves it to another time of day, the offset is the one the
zone has at the new time, so a day that starts before a daylight saving
change gets the offset in force at midnight. In the hour that repeats when
clocks go back, a date-time keeps its own offset: the start of the hour of
`2024-10-27T02:30:00+01:00[Europe/Berlin]` is `02:00:00+01:00`, not the
first `02:00` an hour earlier. A `Time` keeps its offset.

To add or subtract years, months or days, add a period from
[`lina::core::Periods`](/lina/reference/stdlib/lina-core-periods/); month
and year arithmetic there ends on the last day of a shorter month.

# Functions

## `atBeginningOfDay`

Returns the same date at midnight, `00:00:00`. A `LocalDateTime` stays
local; a `DateTime` keeps its zone, and the offset is the one the zone has
at midnight of that day, which may differ from the offset of the value
given on a day when daylight saving time starts or ends.

A `Date` has no time of day and is rejected, as is `null`.

### Parameters

| Name | Description |
| --- | --- |
| `dateTime` | The `DateTime` or `LocalDateTime` to move to midnight. |

### Examples

The time of an order is dropped and the date kept.

```lina
atBeginningOfDay("2024-03-15T17:45:10" as LocalDateTime)
```

```json output
"2024-03-15T00:00:00"
```

A `DateTime` with a fixed offset keeps it.

```lina
atBeginningOfDay("2024-03-15T17:45:10-05:00" as DateTime)
```

```json output
"2024-03-15T00:00:00-05:00"
```

In Berlin, summer time starts at 02:00 on 31 March 2024, so midnight of
that day has the winter offset `+01:00`, not the `+02:00` of the afternoon.

```lina
output application/json
var delivered = ("2024-03-31T15:45:10Z" as DateTime) >> "Europe/Berlin"
---
{
  delivered: delivered,
  dayStart: atBeginningOfDay(delivered)
}
```

```json output
{
  "delivered": "2024-03-31T17:45:10+02:00",
  "dayStart": "2024-03-31T00:00:00+01:00"
}
```

## `atBeginningOfHour`

Returns the same hour with the minutes, seconds and fractions of a second
set to zero. It takes a `DateTime`, a `LocalDateTime`, a `LocalTime` or a
`Time` and returns a value of the same type; a `Time` keeps its offset and
a `DateTime` its zone. A `Date` and `null` are rejected.

### Parameters

| Name | Description |
| --- | --- |
| `value` | The date-time or time to truncate to the hour. |

### Examples

A delivery slot starts at the full hour.

```lina
atBeginningOfHour("2024-03-15T17:45:10" as LocalDateTime)
```

```json output
"2024-03-15T17:00:00"
```

A `Time` keeps its offset, and fractions of a second are dropped as well.

```lina
output application/json
---
{
  time: atBeginningOfHour("09:45:10-05:00" as Time),
  stamp: atBeginningOfHour("2024-03-15T09:45:10.123Z" as DateTime)
}
```

```json output
{
  "time": "09:00:00-05:00",
  "stamp": "2024-03-15T09:00:00Z"
}
```

In the hour that repeats when clocks go back, a date-time stays in its own
pass through that hour.

```lina
output application/json
---
{
  first: atBeginningOfHour("2024-10-27T02:30:00+02:00[Europe/Berlin]" as DateTime),
  second: atBeginningOfHour("2024-10-27T02:30:00+01:00[Europe/Berlin]" as DateTime)
}
```

```json output
{
  "first": "2024-10-27T02:00:00+02:00",
  "second": "2024-10-27T02:00:00+01:00"
}
```

## `atBeginningOfMonth`

Returns the first day of the month. A `Date` stays a `Date`; a
`LocalDateTime` or `DateTime` also moves to midnight. A `DateTime` keeps
its zone, with the offset the zone has on the first of the month. `null`
is rejected.

### Parameters

| Name | Description |
| --- | --- |
| `value` | The `Date`, `DateTime` or `LocalDateTime` to move to the first of its month. |

### Examples

The billing month of an invoice date.

```lina
atBeginningOfMonth("2024-03-15" as Date)
```

```json output
"2024-03-01"
```

A `DateTime` in a zone with daylight saving time gets the offset of the
first of the month: `+01:00` in Berlin on 1 March, although the value given
has `+02:00`.

```lina
atBeginningOfMonth(("2024-03-31T15:45:10Z" as DateTime) >> "Europe/Berlin")
```

```json output
"2024-03-01T00:00:00+01:00"
```

## `atBeginningOfWeek`

Returns the Sunday on or before the date. Weeks start on Sunday whatever
the locale, and the Sunday itself is returned unchanged. The week may
start in the previous month or year. A `Date` stays a `Date`; a
`LocalDateTime` or `DateTime` also moves to midnight, and a `DateTime`
keeps its zone. `null` is rejected.

### Parameters

| Name | Description |
| --- | --- |
| `value` | The `Date`, `DateTime` or `LocalDateTime` to move to the start of its week. |

### Examples

15 March 2024 is a Friday; its week starts on Sunday 10 March.

```lina
atBeginningOfWeek("2024-03-15" as Date)
```

```json output
"2024-03-10"
```

The week of 2 January 2024 starts in the previous year, and a date-time is
moved to midnight.

```lina
output application/json
---
{
  newYear: atBeginningOfWeek("2024-01-02" as Date),
  stamp: atBeginningOfWeek("2024-03-16T10:00:00Z" as DateTime)
}
```

```json output
{
  "newYear": "2023-12-31",
  "stamp": "2024-03-10T00:00:00Z"
}
```

## `atBeginningOfYear`

Returns 1 January of the same year. A `Date` stays a `Date`; a
`LocalDateTime` or `DateTime` also moves to midnight, and a `DateTime`
keeps its zone. `null` is rejected.

### Parameters

| Name | Description |
| --- | --- |
| `value` | The `Date`, `DateTime` or `LocalDateTime` to move to the start of its year. |

### Examples

The start of the fiscal year of an invoice.

```lina
atBeginningOfYear("2024-03-15" as Date)
```

```json output
"2024-01-01"
```

A `DateTime` with a fixed offset keeps it.

```lina
atBeginningOfYear("2024-03-15T17:45:10-05:00" as DateTime)
```

```json output
"2024-01-01T00:00:00-05:00"
```

## `date`

Returns the `Date` with the given `year`, `month` and `day`. All three
fields are required, and another field is an error. Each must be a whole number: text fails (convert it
with `as Number`), and so does a fraction such as `15.7`.

The year must be between -9999 and 9999, the month between 1 and 12 and
the day between 1 and 31, or the
call fails and names the field. A day the month does not have, such as
30 February or 29 February outside a leap year, fails as well: the
function does not roll over into the next month.

### Parameters

| Name | Description |
| --- | --- |
| `parts` | The year, month and day, as a `DateFactory`. |

### Examples

A date from the fields of a form.

```lina
date({ year: 2024, month: 3, day: 15 })
```

```json output
"2024-03-15"
```

Parts must be numbers, so convert parts that arrive as text.

```json input
{ "year": "2024", "month": "02", "day": "29" }
```

```lina
output application/json
---
date({
  year: payload.year as Number,
  month: payload.month as Number,
  day: payload.day as Number
})
```

```json output
"2024-02-29"
```

2023 is not a leap year, so it has no 29 February.

```lina
date({ year: 2023, month: 2, day: 29 })
```

```text error
error[LR002]: the date `2023-02-29` does not exist
```

## `dateTime`

Returns the `DateTime` with the given date, time of day and time zone. All
seven fields are required, and another field is an error. The date fields, `hour` and `minutes` must be
whole numbers; `seconds` may have a fraction, which is kept to the
nanosecond. Text fails: convert it with `as Number`.

The month must be between 1 and 12, the day between 1 and 31, the hour
between 0 and 23, the minutes between 0 and 59, and the seconds at least 0
and below 60. A day the month does not have fails.

`timeZone` is a `TimeZone`: an offset such as `|+01:00|`, or a zone name
such as `"Europe/Berlin" as TimeZone`. Text that names a zone is not
converted, so `timeZone: "Europe/Berlin"` fails with `TypeMismatch`. In a named zone, the offset is the one the
zone has on that date; a local time that occurs twice (when clocks go back)
takes the earlier offset, and one that does not occur (when clocks go
forward) moves forward by the gap.

### Parameters

| Name | Description |
| --- | --- |
| `parts` | The year, month, day, hour, minutes, seconds and time zone, as a `DateTimeFactory`. |

### Examples

A departure time from separate fields.

```lina
dateTime({ year: 2024, month: 3, day: 15, hour: 9, minutes: 30, seconds: 0, timeZone: "+01:00" as TimeZone })
```

```json output
"2024-03-15T09:30:00+01:00"
```

Fractional seconds are kept.

```lina
dateTime({ year: 2024, month: 3, day: 15, hour: 9, minutes: 30, seconds: 12.5, timeZone: |Z| })
```

```json output
"2024-03-15T09:30:12.5Z"
```

A named zone takes its offset on that date.

```lina
dateTime({ year: 2024, month: 7, day: 1, hour: 10, minutes: 0, seconds: 0, timeZone: "Europe/Berlin" as TimeZone })
```

```json output
"2024-07-01T10:00:00+02:00"
```

## `localDateTime`

Returns the `LocalDateTime` with the given date and time of day, without a
time zone. All six fields are required and must be numbers; another field
is an error. As for
`dateTime`, all but `seconds` must be whole, and a fraction of `seconds` is
kept to the nanosecond.

The fields have the same ranges as for `dateTime`: seconds of 60 or more
fail, and so does a day the month does not have.

### Parameters

| Name | Description |
| --- | --- |
| `parts` | The year, month, day, hour, minutes and seconds, as a `LocalDateTimeFactory`. |

### Examples

A pickup time in the local time of a warehouse.

```lina
localDateTime({ year: 2024, month: 3, day: 15, hour: 9, minutes: 30, seconds: 0 })
```

```json output
"2024-03-15T09:30:00"
```

Fractional seconds are kept.

```lina
localDateTime({ year: 2024, month: 3, day: 15, hour: 9, minutes: 30, seconds: 12.5 })
```

```json output
"2024-03-15T09:30:12.5"
```

## `localTime`

Returns the `LocalTime` with the given `hour`, `minutes` and `seconds`,
without an offset. All three fields are required and must be numbers;
another field, such as `minute` for `minutes`, is an error. The
hour and minutes must be whole; a fraction of `seconds` is kept to the
nanosecond.

The hour must be between 0 and 23, the minutes between 0 and 59, and the
seconds at least 0 and below 60.

### Parameters

| Name | Description |
| --- | --- |
| `parts` | The hour, minutes and seconds, as a `LocalTimeFactory`. |

### Examples

The opening time of a store.

```lina
localTime({ hour: 9, minutes: 30, seconds: 15 })
```

```json output
"09:30:15"
```

Fractional seconds are kept, and a fractional hour fails.

```lina
localTime({ hour: 9, minutes: 30, seconds: 14.49 })
```

```json output
"09:30:14.49"
```

```lina
localTime({ hour: 9.5, minutes: 0, seconds: 0 })
```

```text error
the hour must be a whole number, got 9.5
```

## `time`

Returns the `Time` with the given `hour`, `minutes`, `seconds` and offset.
All four fields are required, another field is an error, and the hour,
minutes and seconds must be numbers. As in `localTime`, the hour and minutes must be whole, and a
fraction of `seconds` is kept to the nanosecond.

The hour must be between 0 and 23, the minutes between 0 and 59, and the
seconds at least 0 and below 60. `timeZone` is a `TimeZone`, such as `|-05:00|` or `"Z" as TimeZone`
(text is not converted); it must be a fixed offset, since a `Time` has no date to take a zone's
offset from: a zone name such as `America/New_York` fails. Use `dateTime`
for a named zone.

### Parameters

| Name | Description |
| --- | --- |
| `parts` | The hour, minutes, seconds and time zone, as a `TimeFactory`. |

### Examples

A daily cut-off time in New York winter time.

```lina
time({ hour: 9, minutes: 30, seconds: 0, timeZone: "-05:00" as TimeZone })
```

```json output
"09:30:00-05:00"
```

Fractional seconds are kept.

```lina
time({ hour: 17, minutes: 0, seconds: 15.9, timeZone: |Z| })
```

```json output
"17:00:15.9Z"
```

## `today`

Returns the current date. The date is the one in the time zone of the run:
the system's zone, or the zone set with `lina run --time-zone`. Near
midnight, two zones can give different dates.

The result changes from day to day; pass the reference date in as an input
when the output must be reproducible.

### Examples

The result is a `Date`.

```lina
typeOf(today())
```

```json output
"Date"
```

It is the date part of `now()`, which uses the same zone.

```lina
today() == now() as Date
```

```json output
true
```

## `tomorrow`

Returns the date after today, in the time zone of the run (see `today`).
At the end of a month or year it moves to the first day of the next one.

### Examples

Tomorrow is one day after today.

```lina
daysBetween(today(), tomorrow())
```

```json output
1
```

The result is a `Date`.

```lina
typeOf(tomorrow())
```

```json output
"Date"
```

## `yesterday`

Returns the date before today, in the time zone of the run (see `today`).
On the first day of a month or year it moves to the last day of the
previous one.

### Examples

Yesterday is one day before today.

```lina
daysBetween(yesterday(), today())
```

```json output
1
```

Adding a day to yesterday gives today.

```lina
import Periods from "lina::core::Periods"
---
yesterday() + Periods.days(1) == today()
```

```json output
true
```

# Types

## `DateFactory`

```text
type DateFactory = { year: Number, month: Number, day: Number }
```

The parts `date` takes. The month counts from 1 for January.

## `DateTimeFactory`

```text
type DateTimeFactory = {
  year: Number, month: Number, day: Number,
  hour: Number, minutes: Number, seconds: Number,
  timeZone: TimeZone
}
```

The parts `dateTime` takes; its signature spells the object out. The hour
counts from 0 to 23, and `timeZone` must be a fixed offset.

## `LocalDateTimeFactory`

```text
type LocalDateTimeFactory = {
  year: Number, month: Number, day: Number,
  hour: Number, minutes: Number, seconds: Number
}
```

The parts `localDateTime` takes; its signature spells the object out.

## `LocalTimeFactory`

Pass `localTime` an object with three numbers. For example,
`{ hour: 18, minutes: 5, seconds: 0 }` represents 18:05 on a clock
without a time zone.

## `TimeFactory`

```text
type TimeFactory = { hour: Number, minutes: Number, seconds: Number, timeZone: TimeZone }
```

The parts `time` takes; its signature spells the object out. `timeZone`
must be a fixed offset.
