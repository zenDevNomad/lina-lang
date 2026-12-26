---
title: Convert CSV to JSON and back
description: Read CSV into JSON with real numbers and booleans, write JSON records as CSV, and set separators, headers and quoting.
sidebar:
  order: 12
---

## Problem

A supplier sends a semicolon-separated stock list. Your shop API wants JSON with real numbers and booleans, and the purchasing team wants the reorder list back as CSV.

## Solution: CSV to JSON

```csv title="stock.csv" test="tojson" input
sku;name;price;stock;discontinued
LAMP-01;Desk lamp;39.90;12;false
LAMP-02;Floor lamp;54.00;0;false
SHADE-07;Linen shade;18.50;3;true
```

```lina title="stock.lina" test="tojson"
input payload: Any format application/csv separator=";"
output application/json
---
payload map (row) -> {
  sku: row.sku,
  name: row.name,
  price: row.price as Number,
  stock: row.stock as Number,
  discontinued: row.discontinued == "true"
}
```

```json title="Output" test="tojson" output
[
  {
    "sku": "LAMP-01",
    "name": "Desk lamp",
    "price": 39.9,
    "stock": 12,
    "discontinued": false
  },
  {
    "sku": "LAMP-02",
    "name": "Floor lamp",
    "price": 54,
    "stock": 0,
    "discontinued": false
  },
  {
    "sku": "SHADE-07",
    "name": "Linen shade",
    "price": 18.5,
    "stock": 3,
    "discontinued": true
  }
]
```

## Solution: JSON to CSV

```json title="stock.json" test="tocsv" input
[
  { "sku": "LAMP-01", "name": "Desk lamp", "stock": 12, "minimum": 5 },
  { "sku": "LAMP-02", "name": "Floor lamp", "stock": 0, "minimum": 4 },
  { "sku": "SHADE-07", "name": "Linen shade, natural", "stock": 3, "minimum": 6 }
]
```

```lina title="reorder.lina" test="tocsv"
output application/csv
---
payload
  filter ((item) -> item.stock < item.minimum)
  map ((item) -> {
    sku: item.sku,
    name: item.name,
    order: item.minimum * 2 - item.stock
  })
```

```csv title="Output" test="tocsv" output
sku,name,order
LAMP-02,Floor lamp,8
SHADE-07,"Linen shade, natural",9
```

## How it works

- A CSV file reads as an array of objects, one per row, keyed by the header line.
- Every cell is a string. Convert columns with `as Number`, or compare them to get a boolean. You can also declare the types in the header; see [Typed columns](/lina/formats/csv/#typed-columns).
- The `input` directive declares the format and its options, here `separator=";"`. Without it, the format comes from the file extension with default options.
- `output application/csv` writes an array of flat objects as rows; the keys of the first object become the header. A value that holds the separator, a quote or a line break is written in double quotes, as `"Linen shade, natural"` is here.

## Variations

### Choose the CSV layout

Writer options follow the media type in the `output` directive:

```json title="rows.json" test="options" input
[{ "id": 1, "city": "Zürich" }, { "id": 2, "city": "Lyon" }]
```

```lina title="options.lina" test="options"
output application/csv separator="|" header=false
---
payload
```

```csv title="Output" test="options" output
1|Zürich
2|Lyon
```

If the receiving system needs quotes around every value, set `quoteValues=true`:

```json title="items.json" test="quoted" input
[{ "sku": "SHADE-07", "name": "Linen shade, natural" }]
```

```lina title="quoted.lina" test="quoted"
output application/csv quoteValues=true
---
payload
```

```csv title="Output" test="quoted" output
sku,name
"SHADE-07","Linen shade, natural"
```

### Files without a header line

With `header=false` on the input, columns are named `column_0`, `column_1` and so on:

```csv title="raw.csv" test="noheader" input
4711,Ines
4712,Tomás
```

```lina title="noheader.lina" test="noheader"
input payload: Any format application/csv header=false
output application/json
---
payload map (row) -> { id: row.column_0 as Number, name: row.column_1 }
```

```json title="Output" test="noheader" output
[
  {
    "id": 4711,
    "name": "Ines"
  },
  {
    "id": 4712,
    "name": "Tomás"
  }
]
```

## Related

- [CSV format](/lina/formats/csv/) for every reader and writer option
- [JSON format](/lina/formats/json/)
- [Script structure](/lina/guide/script-structure/) for the `input` and `output` directives
- [Pivot rows and columns](/lina/cookbook/pivot/)
