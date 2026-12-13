---
title: Filter records by a date range
description: Keep the records whose date falls inside a range, parse dates written in other formats, and bucket records by month.
sidebar:
  order: 7
---

## Problem

From a list of support tickets, you need the ones opened in the first quarter of 2025. The range comes in as parameters, so it should not be hard-coded in the filter.

## Solution

```json title="tickets.json" test="range" input
[
  { "id": "T-881", "opened": "2024-12-30T16:05:00Z", "priority": "high" },
  { "id": "T-902", "opened": "2025-01-07T08:41:00Z", "priority": "low" },
  { "id": "T-955", "opened": "2025-03-31T23:10:00Z", "priority": "high" },
  { "id": "T-990", "opened": "2025-04-01T00:02:00Z", "priority": "medium" }
]
```

```lina title="quarter.lina" test="range"
output application/json
var startDay = "2025-01-01" as Date
var endDay = "2025-03-31" as Date
var inRange = (day: Date) -> day >= startDay && day <= endDay
---
payload filter (ticket) -> inRange(ticket.opened as DateTime as Date)
```

```json title="Output" test="range" output
[
  {
    "id": "T-902",
    "opened": "2025-01-07T08:41:00Z",
    "priority": "low"
  },
  {
    "id": "T-955",
    "opened": "2025-03-31T23:10:00Z",
    "priority": "high"
  }
]
```

## How it works

- JSON has no date type, so `as DateTime` turns the text into a date-time value. Comparing values rather than strings works for any format and for different time zones.
- Converting the date-time `as Date` drops the time of day, so the last day of the range counts in full: `T-955`, opened late on 31 March, is kept.
- The bounds and the test live in header variables; the body only states which records to keep.

## Variations

### Take the range from parameters

`-p name=value` passes a string parameter, visible as `params.name`:

```json title="tickets.json" test="params" input
[
  { "id": "T-902", "opened": "2025-01-07T08:41:00Z" },
  { "id": "T-990", "opened": "2025-04-01T00:02:00Z" }
]
```

```lina title="range.lina" test="params" args="-p from=2025-04-01 -p to=2025-06-30"
output application/json
var startDay = params.from as Date
var endDay = params.to as Date
var inRange = (day: Date) -> day >= startDay && day <= endDay
---
payload filter (ticket) -> inRange(ticket.opened as DateTime as Date)
```

```json title="Output" test="params" output
[
  {
    "id": "T-990",
    "opened": "2025-04-01T00:02:00Z"
  }
]
```

```sh
lina run -f range.lina -i payload=tickets.json -p from=2025-04-01 -p to=2025-06-30
```

### Dates in other formats

Pass the pattern as a coercion option when the input does not use ISO dates:

```csv title="deliveries.csv" test="pattern" input
ref,delivered
D-1,28/02/2025
D-2,03/03/2025
D-3,15/04/2025
```

```lina title="march.lina" test="pattern"
output application/json
---
payload
  filter ((row) -> (row.delivered as Date { format: "dd/MM/yyyy" }).month == 3)
  map ((row) -> row.ref)
```

```json title="Output" test="pattern" output
[
  "D-2"
]
```

## Related

- [Numbers, dates and periods](/lina/guide/numbers-dates-periods/)
- [Format numbers and dates](/lina/cookbook/format-numbers-and-dates/)
- [Conditionals and pattern matching](/lina/guide/conditionals-and-matching/)
- [Command line](/lina/tools/cli/) for `-p` parameters
