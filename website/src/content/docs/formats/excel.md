---
title: Excel
description: Read and write Excel workbooks (.xlsx) with Lina, sheet by sheet.
sidebar:
  order: 8
---

| | |
| --- | --- |
| Media type | `application/xlsx` (also `application/vnd.openxmlformats-officedocument.spreadsheetml.sheet`) |
| Short name | `excel` |
| File extension | `.xlsx` |

Lina reads and writes Office Open XML workbooks (`.xlsx`). The older binary `.xls` format is not supported. In the [playground](/lina/playground/), load an `.xlsx` file into an input or choose **Download output** to save a workbook.

## Reading workbooks

A workbook becomes an object with one entry per sheet, in workbook order, keyed by sheet name. Each sheet is an array of row objects:

- The table starts at the first row and column that hold a value, or at `tableOffset`.
- With `header=true` (the default) the table's first row names the columns. A column without a header name is named by its letter.
- With `header=false` every column is named by its letter: `A`, `B`, and so on.
- Every row has an entry for every column; empty cells are null.
- Cells keep their type: text is a String, numbers are Numbers, booleans are Booleans. A number formatted as a date becomes a Date, a LocalDateTime or a LocalTime; an elapsed-time format such as `[h]:mm` gives a Period. Formula cells give their last computed value.

Lina checks the archive before reading it: workbooks whose parts inflate suspiciously, or that hold more than 10 million cells, are refused.

A `.xlsx` input file is read as a workbook without further setup. This script lists the sheets of a workbook and how many rows each holds:

```lina title="sheets.lina"
output application/json
---
keysOf(payload) map (sheet) -> { sheet: sheet, rows: sizeOf(payload[sheet]) }
```

```sh
lina run -f sheets.lina -i payload=stock.xlsx
```

### Reader properties

| Property | Values | Default | Meaning |
| --- | --- | --- | --- |
| `header` | Boolean | `true` | Whether the first row of a table names its columns. |
| `tableOffset` | cell reference | | The top-left cell of the table on every sheet, such as `"B3"`. Rows above and columns to the left are ignored. |
| `ignoreEmptyLine` | Boolean | `true` | Skip rows without any value. With `false`, such rows inside the table read as rows of nulls. |
| `zipBombCheck` | Boolean | `true` | Refuse archive entries that inflate more than 100 times. |

## Writing workbooks

Write an object of sheets (sheet name to an array of rows) or a plain array of rows, which becomes the sheet `Sheet1`. A sheet's columns are the keys of its rows in the order they first appear. Strings, numbers and booleans become typed cells; dates, local date-times and local times become date cells formatted `yyyy-mm-dd`, `yyyy-mm-dd hh:mm:ss` or `hh:mm:ss`; null leaves the cell empty. Nested arrays and objects cannot be written into a cell.

The writer never changes a value to make it fit. A row with the same key twice is an error. A cell holds a floating-point number with about 15 significant digits and no time zone, so a number with more digits (such as an ID like `9007199254740993`) and a DateTime or Time with a zone are errors: write such a number `as String`, and convert a zoned value to a local one first. Text with control characters is written with the spreadsheet's `_xHHHH_` escapes and reads back unchanged.

Sheet names must have 1 to 31 characters, no control characters, none of `[ ] : * ? / \`, and be unique. The same value always produces the same bytes, which keeps generated workbooks reproducible.

```lina title="stock-report.lina"
output application/xlsx
---
{
  Stock: payload map (item) -> { sku: item.sku, qty: item.qty, counted: item.counted as Date },
  Notes: [{ text: "Counted by the night shift" }]
}
```

The output is binary, so send it to a file: `lina run -f stock-report.lina -i payload=stock.json -o stock.xlsx`.

To see what a workbook holds, read the bytes back with `read`. This round trip writes a sheet and reads it again:

```lina title="round-trip.lina" test="roundtrip"
output application/json
var book = {
  Stock: [
    { sku: "A-001", qty: 7, counted: "2024-05-02" as Date },
    { sku: "B-114", qty: 12, note: "back room" }
  ]
}
---
read(write(book, "application/xlsx"), "application/xlsx")
```

```json title="Output" test="roundtrip" output
{
  "Stock": [
    {
      "sku": "A-001",
      "qty": 7,
      "counted": "2024-05-02",
      "note": null
    },
    {
      "sku": "B-114",
      "qty": 12,
      "counted": null,
      "note": "back room"
    }
  ]
}
```

The second row has no `counted` value and the first no `note`, so those cells are empty and read back as null.

### Writer properties

| Property | Values | Default | Meaning |
| --- | --- | --- | --- |
| `header` | Boolean | `true` | Write the column names as the first row. |
| `tableOffset` | cell reference | | Where the table starts, such as `"B3"`. |

`header` and `tableOffset` work together on both sides:

```lina title="offset.lina" test="offset"
output application/json
var bytes = write([{ sku: "A-001", qty: 7 }, { sku: "B-114", qty: 12 }], "application/xlsx", { tableOffset: "B3" })
---
{
  withHeader: read(bytes, "application/xlsx").Sheet1,
  byLetter: read(bytes, "application/xlsx", { header: false }).Sheet1
}
```

```json title="Output" test="offset" output
{
  "withHeader": [
    {
      "sku": "A-001",
      "qty": 7
    },
    {
      "sku": "B-114",
      "qty": 12
    }
  ],
  "byLetter": [
    {
      "B": "sku",
      "C": "qty"
    },
    {
      "B": "A-001",
      "C": 7
    },
    {
      "B": "B-114",
      "C": 12
    }
  ]
}
```

## Next steps

- [CSV](/lina/formats/csv/): plain-text tables.
- [Numbers, dates and periods](/lina/guide/numbers-dates-periods/): working with the dates a workbook holds.
- [Data formats overview](/lina/formats/)
