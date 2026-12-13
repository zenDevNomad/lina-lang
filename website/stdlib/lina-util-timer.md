---
module: lina::util::Timer
---

The module reads the system clock and measures how long a function takes,
which helps when looking for the slow part of a large mapping. Except for
`toMilliseconds`, the results change from run to run, so the examples below
check only the type or the sign of a measurement.

# Functions

## `currentMilliseconds`

Returns the number of milliseconds since the Unix epoch,
1970-01-01T00:00:00Z, read from the system clock. The number does not
depend on the time zone of the run. Each call reads the clock again, so
the difference between two calls is the time that passed between them.

### Examples

The result is a number.

```lina cli
import Timer from "lina::util::Timer"
---
typeOf(Timer.currentMilliseconds())
```

```json output
"Number"
```

The clock is later than the start of 2024.

```lina cli
import Timer from "lina::util::Timer"
---
Timer.currentMilliseconds() > Timer.toMilliseconds("2024-01-01T00:00:00Z" as DateTime)
```

```json output
true
```

## `duration`

Calls `valueToMeasure` without arguments and returns an object with two
fields: `time`, the whole number of milliseconds the call took, and
`result`, the value it returned. A fast call often takes `0` milliseconds.

The function must take no parameters. If it fails, `duration` fails with
the same error. `null` is rejected.

### Parameters

| Name | Description |
| --- | --- |
| `valueToMeasure` | The function to call, with no parameters. |

### Examples

The result of the measured function is passed through, and the time is a
number of milliseconds of zero or more.

```lina cli
import Timer from "lina::util::Timer"
output application/json
var measured = Timer.duration(() -> sum([19.99, 5.01]))
---
{
  result: measured.result,
  time: typeOf(measured.time),
  nonNegative: measured.time >= 0
}
```

```json output
{
  "result": 25,
  "time": "Number",
  "nonNegative": true
}
```

The fields are `time` and `result`, in that order.

```lina cli
import Timer from "lina::util::Timer"
---
keysOf(Timer.duration(() -> upper("sku-42")))
```

```json output
[
  "time",
  "result"
]
```

## `time`

Calls `valueToMeasure` without arguments and returns an object with three
fields: `start`, the `DateTime` just before the call, `result`, the value
the call returned, and `end`, the `DateTime` just after it. The date-times
are in the time zone of the run: the system's zone, or the zone set with
`lina run --time-zone`.

The function must take no parameters. If it fails, `time` fails with the
same error. `null` is rejected.

### Parameters

| Name | Description |
| --- | --- |
| `valueToMeasure` | The function to call, with no parameters. |

### Examples

The result is passed through, and the call ends no earlier than it starts.

```lina cli
import Timer from "lina::util::Timer"
output application/json
var measured = Timer.time(() -> upper("lina"))
---
{
  result: measured.result,
  start: typeOf(measured.start),
  inOrder: measured.end >= measured.start
}
```

```json output
{
  "result": "LINA",
  "start": "DateTime",
  "inOrder": true
}
```

The fields are `start`, `result` and `end`, in that order.

```lina cli
import Timer from "lina::util::Timer"
---
keysOf(Timer.time(() -> 1))
```

```json output
[
  "start",
  "result",
  "end"
]
```

## `toMilliseconds`

Returns the number of milliseconds from the Unix epoch,
1970-01-01T00:00:00Z, to `date`. The offset of the date-time counts, so
the same instant gives the same number in every zone. Fractions of a
millisecond round down, toward the past: `1969-12-31T23:59:59.9999Z`
gives `-1`. The number carries the metadata
`unit: "milliseconds"`.

A `LocalDateTime` names no instant, so it fails with `TypeMismatch`, as do
a `Date` and `null`; give it a zone first, as in
`toMilliseconds(t >> "Europe/Berlin")`.

### Parameters

| Name | Description |
| --- | --- |
| `date` | The date-time to convert. |

### Examples

The start of 15 March 2024 in UTC.

```lina
import Timer from "lina::util::Timer"
---
Timer.toMilliseconds("2024-03-15T00:00:00Z" as DateTime)
```

```json output
1710460800000
```

The same instant written with another offset gives the same number, and
fractions of a millisecond are dropped.

```lina
import Timer from "lina::util::Timer"
output application/json
---
{
  berlin: Timer.toMilliseconds("2024-03-15T01:00:00+01:00" as DateTime),
  fraction: Timer.toMilliseconds("2024-03-15T00:00:00.1234Z" as DateTime)
}
```

```json output
{
  "berlin": 1710460800000,
  "fraction": 1710460800123
}
```
