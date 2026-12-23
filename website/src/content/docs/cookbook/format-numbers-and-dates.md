---
title: Format numbers and dates
description: Write amounts with thousands separators, fixed decimals, percentages and locales, and dates in any pattern or time zone.
sidebar:
  order: 11
---

## Problem

An invoice summary must show amounts as `1,234.50`, a tax rate as a percentage, and dates in the customer's notation, rather than the raw values from the source system.

## Solution

```json title="invoice.json" test="format" input
{
  "number": 7,
  "issued": "2025-03-14T09:30:00Z",
  "net": 1234.5,
  "taxRate": 0.075
}
```

```lina title="invoice.lina" test="format"
output application/json
var issued = payload.issued as DateTime
---
{
  number: payload.number as String { format: "INV-000000" },
  issued: issued as String { format: "d MMMM yyyy" },
  net: payload.net as String { format: "#,##0.00" },
  taxRate: payload.taxRate as String { format: "0.0%" },
  tax: (payload.net * payload.taxRate) as String { format: "#,##0.00" }
}
```

```json title="Output" test="format" output
{
  "number": "INV-000007",
  "issued": "14 March 2025",
  "net": "1,234.50",
  "taxRate": "7.5%",
  "tax": "92.59"
}
```

## How it works

- `as String { format: … }` converts a value to text with a pattern. The options object goes right after the type, on the same line.
- Number patterns use `0` for a digit that is always written, `#` for an optional digit, `,` for the grouping separator, and `%` to multiply by 100 and append a percent sign. Literal text such as `INV-` is copied.
- Date patterns use letters such as `yyyy` (year), `MM` or `MMMM` (month as a number or a name), `dd` (day), `HH:mm` (time) and `EEE` (weekday).
- The tax, `92.5875`, is rounded half-up to `92.59` by the pattern.

## Variations

### Other locales

Add a `locale` option to use another language's separators and names:

```lina title="locale.lina" test="locale"
output application/json
var issued = "2025-03-14" as Date
---
{
  de: 1234.5 as String { format: "#,##0.00", locale: "de-DE" },
  fr: issued as String { format: "EEEE d MMMM yyyy", locale: "fr-FR" }
}
```

```json title="Output" test="locale" output
{
  "de": "1.234,50",
  "fr": "vendredi 14 mars 2025"
}
```

### Fixed decimals with a rounding mode

`formatNumber` writes a number with an exact number of fraction digits and lets you choose how to round:

```lina title="rounding.lina" test="rounding"
output application/json
---
{
  halfUp: formatNumber(2.675, 2),
  down: formatNumber(2.675, 2, "down"),
  halfEven: formatNumber(2.665, 2, "halfEven")
}
```

```json title="Output" test="rounding" output
{
  "halfUp": "2.68",
  "down": "2.67",
  "halfEven": "2.66"
}
```

### Change the time zone

`>>` moves a date-time to another offset, keeping the instant:

```lina title="zone.lina" test="zone"
output application/json
var departure = "2025-06-01T22:15:00Z" as DateTime
---
{
  utc: departure as String { format: "yyyy-MM-dd HH:mm" },
  tokyo: (departure >> "+09:00") as String { format: "yyyy-MM-dd HH:mm" }
}
```

```json title="Output" test="zone" output
{
  "utc": "2025-06-01 22:15",
  "tokyo": "2025-06-02 07:15"
}
```

## Related

- [Numbers, dates and periods](/lina/guide/numbers-dates-periods/)
- [Strings](/lina/guide/strings/)
- [Filter records by a date range](/lina/cookbook/filter-by-date-range/)
- [`formatNumber`](/lina/reference/stdlib/lina-prelude/#formatnumber)
