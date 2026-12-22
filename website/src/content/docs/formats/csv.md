---
title: CSV
description: Read and write CSV with Lina, including separators, quoting, headers and protection against spreadsheet formulas.
sidebar:
  order: 3
---

| | |
| --- | --- |
| Media type | `application/csv` (also `text/csv` and any `*/csv`) |
| Short name | `csv` |
| File extension | `.csv` |

## Reading CSV

A CSV document becomes an array with one object per row. By default the first row is the header and names the keys. Every value is a String exactly as written: Lina does not guess types, so leading zeros and surrounding spaces survive. Convert values where you need them, for example with `as Number`, or declare the columns' types and let Lina convert them as it reads the file (see [Typed columns](#typed-columns)).

- A row without a value for every header column gets the missing ones as empty strings, so every row has every column and the file writes back unchanged. CSV cannot tell a missing field from an empty one.
- A field beyond the header is named `column_<index>`, counting from 0.
- With `header=false` every field is named `column_0`, `column_1`, and so on.
- Rows that hold a single empty field (blank lines) are skipped unless `ignoreEmptyLine=false`.
- The file is read as UTF-8 unless `encoding` names another charset (`encoding="ISO-8859-1"`). A UTF-8 or UTF-16 byte order mark is removed and chooses the encoding, so a UTF-16 file needs no property. Bytes that are not valid in the encoding are an error that gives their offset.

Set reader properties with an `input` directive. Here the file uses semicolons:

```csv title="stock.csv" test="read" input
sku;name;qty
A-001;Desk lamp;007
B-114; Shelf ;12
```

```lina title="stock.lina" test="read"
input payload: Any format application/csv separator=";"
output application/json
---
payload map (row) -> {
  sku: row.sku,
  name: trim(row.name),
  qty: row.qty as Number
}
```

```json title="Output" test="read" output
[
  {
    "sku": "A-001",
    "name": "Desk lamp",
    "qty": 7
  },
  {
    "sku": "B-114",
    "name": "Shelf",
    "qty": 12
  }
]
```

### Filter rows by quantity

Filter on the numeric quantity while keeping the original text in the output.

```csv title="stock.csv" test="csvin" input
sku,warehouse,qty
TEA-GRN-250,north,40
MUG-STN,north,0
TEA-GRN-250,south,12
```

```lina title="stock.lina" test="csvin"
output application/json
---
payload filter (row) -> (row.qty as Number) > 0
```

```json title="Output" test="csvin" output
[
  {
    "sku": "TEA-GRN-250",
    "warehouse": "north",
    "qty": "40"
  },
  {
    "sku": "TEA-GRN-250",
    "warehouse": "south",
    "qty": "12"
  }
]
```

### Typed columns

When the `input` directive declares the rows' type, each field is read as the type of its column: Numbers, Booleans, dates, times and periods are read as `as` reads them, with the `format` of a type alias where it has one. A column declared `String` keeps its text, and an empty field becomes `null` where the type allows it:

```csv title="payments.csv" test="typed" input
id;paid;booked;amount;fee
0042;true;24.12.2024;"1,250.50";
0043;false;02.01.2025;80.00;1.5
```

```lina title="payments.lina" test="typed"
type DeDate = Date { format: "dd.MM.yyyy" }
type Amount = Number { format: "#,##0.00" }
type Payment = { id: String, paid: Boolean, booked: DeDate, amount: Amount, fee: Number | Null }
input payload: Array<Payment> format application/csv separator=";"
output application/json
---
payload map (row) -> {
  id: row.id,
  open: !row.paid,
  year: row.booked.year,
  net: row.amount - (row.fee default 0)
}
```

```json title="Output" test="typed" output
[
  {
    "id": "0042",
    "open": false,
    "year": 2024,
    "net": 1250.5
  },
  {
    "id": "0043",
    "open": true,
    "year": 2025,
    "net": 78.5
  }
]
```

A field that does not read as its column's type stops the run before the script runs, with `LI006` and the row and column of the field (`[1].amount`). See [Typed text inputs](/lina/guide/script-structure/#typed-text-inputs).

### Quoting and escaping

A field in quotes can contain the separator and line breaks. A quote inside a quoted field is doubled (`""`), as RFC 4180 and spreadsheet programs write it, and a backslash is an ordinary character:

```csv title="notes.csv" test="quotes" input
id,note
1,"Fragile, handle with care"
2,"Labelled ""express"""
3,"C:\exports\"
```

```lina title="notes.lina" test="quotes"
output application/json
---
payload map (row) -> row.note
```

```json title="Output" test="quotes" output
[
  "Fragile, handle with care",
  "Labelled \"express\"",
  "C:\\exports\\"
]
```

Some systems write backslash escapes instead (`\"`, `\,`). Set `escape="\\"` to read those files: the escape character then makes the next separator, quote, escape character or line break literal.

Text after a closing quote is kept (`"a"b` reads as `ab`). A quoted field that is still open at the end of the input is an error, so a file cut short does not lose its last rows silently.

### Reader properties

| Property | Values | Default | Meaning |
| --- | --- | --- | --- |
| `separator` | one character | `","` | The field separator. Only the first character counts. |
| `quote` | one character | `"\""` | The quote character. An empty string turns quoting off. |
| `escape` | one character | none | An escape character, for files that escape with a backslash (`"\\"`). None by default. |
| `header` | Boolean | `true` | Whether the first row names the columns. |
| `headerLineNumber` | Number | `0` | The line (counting from 1) that holds the header; lines before it are skipped. |
| `bodyStartLineNumber` | Number | `0` | The line where the rows start; lines between the header and it are skipped. |
| `ignoreEmptyLine` | Boolean | `true` | Skip blank lines. |
| `encoding` | charset name | `UTF-8` | The charset of the file. A byte order mark wins. |
| `rejectDuplicateHeaders` | Boolean | `false` | Fail when the header names a column twice, instead of producing objects with a repeated key. |
| `maxFilledFields` | Number | 1,000,000 or 4 per byte read | The most empty fields that short rows get in all. By default the limit grows with the file, so rows that lack their last field read at any length, while a wide header over many short rows cannot exhaust memory. `-1` for no limit. |
| `streaming` | Boolean | `false` | Read the payload row by row when the script can stream. See [Streaming](/lina/guide/streaming/). |

A header with a repeated name is usually a mistake in the file. `rejectDuplicateHeaders=true` turns it into an error that names the column:

```csv title="export.csv" test="dupes" input
id,name,id
1,Desk lamp,7
```

```lina title="strict.lina" test="dupes"
input payload: Any format application/csv rejectDuplicateHeaders=true
output application/json
---
payload
```

```text test="dupes" error
LR007
the header `id` appears in both column 1 and column 3
```

## Writing CSV

The writer takes an array of objects (or a single object, written as one row). The keys of the first object are the columns, and the header line names them. Every row puts its values in the columns by key, in any order: a key a row lacks gives an empty field, and a key that is not a column is an error, since its value would have nowhere to go. Give the first row every key, with null where it has no value. Null becomes an empty field; numbers, dates and other simple values are written as text, and a Binary as base64 text, as in JSON. Nested arrays and objects cannot be written.

A value that holds the separator, a quote or a line break is written in quotes, with its quotes doubled, as RFC 4180 describes; other values are written as they are. Header names follow the same rule. Set `quoteValues=true` to quote every value. Whatever the properties, the output reads back with the same `separator`, `quote` and `escape`.

```lina title="report.lina" test="write"
output application/csv separator=";", quoteValues=true
---
[
  { sku: "A-001", name: "Desk lamp", qty: 7 },
  { sku: "B-114", name: "Shelf; oak", qty: null }
]
```

```csv title="Output" test="write" output
sku;name;qty
"A-001";"Desk lamp";"7"
"B-114";"Shelf; oak";""
```

### Write order totals

For an order report, choose `output application/csv`. Each object in the array becomes a row. Its keys form the header.

```lina title="totals-csv.lina" test="csv"
output application/csv
---
payload.orders map (order) -> {
  id: order.id,
  customer: capitalize(order.customer),
  total: sum(order.lines map (line) -> line.qty * line.unitPrice)
}
```

```json title="orders.json" test="csv" input
{
  "orders": [
    { "id": "SO-1001", "customer": "mara ortega", "lines": [{ "qty": 2, "unitPrice": 7.5 }, { "qty": 1, "unitPrice": 14 }] },
    { "id": "SO-1002", "customer": "linnea berg", "lines": [{ "qty": 3, "unitPrice": 11.25 }] }
  ]
}
```

```csv title="Output" test="csv" output
id,customer,total
SO-1001,Mara Ortega,29
SO-1002,Linnea Berg,33.75
```

Writers take properties after the media type, such as `output application/csv separator=";"` or `output application/json indent=false`. Each format's properties are listed under [Data formats](/lina/formats/).

### Protecting spreadsheets

A cell that starts with `=`, `+`, `-` or `@` runs as a formula when a spreadsheet opens the file. When the data comes from users, set `neutralizeFormulas=true`: such text gets a leading `'` so that it shows as text. Numbers are not changed.

```lina title="safe.lina" test="formulas"
output application/csv neutralizeFormulas=true
---
[
  { customer: "=HYPERLINK(\"http://example.com\")", balance: -12.5 },
  { customer: "Ada", balance: 40 }
]
```

```csv title="Output" test="formulas" output
customer,balance
"'=HYPERLINK(""http://example.com"")",-12.5
Ada,40
```

### Writer properties

| Property | Values | Default | Meaning |
| --- | --- | --- | --- |
| `separator` | one character | `","` | The field separator. |
| `quote` | one character | `"\""` | The quote character. Without one (`quote=""`), a value that holds the separator or a line break needs an `escape` character, or it is an error. |
| `escape` | one character | none | Instead of quoting, write this character before every separator, quote, escape character and line break inside a value. |
| `header` | Boolean | `true` | Write a header line. |
| `quoteHeader` | Boolean | `false` | Quote every header name. |
| `quoteValues` | Boolean | `false` | Wrap every value, empty ones included, in the quote character. |
| `lineSeparator` | String | `"\n"` | Written after every line, the last one included. Use `"\r\n"` for Windows line ends. |
| `encoding` | charset name | `UTF-8` | The output encoding. A character it cannot represent is an error. |
| `neutralizeFormulas` | Boolean | `false` | Prefix text that starts with `=`, `+`, `-`, `@`, a tab or a carriage return with `'`. |
| `deferred` | Boolean | `false` | On the command line, write rows while the input is still being read, when the script streams. |

## Next steps

- [CSV and JSON in the cookbook](/lina/cookbook/): recipes for converting between the two.
- [Streaming](/lina/guide/streaming/): process CSV files larger than memory.
- [Excel](/lina/formats/excel/): spreadsheets with typed cells.
