---
title: Quickstart
description: Run your first Lina transformation in five minutes, change its output format and read XML and CSV.
sidebar:
  order: 2
---

This page takes about five minutes. You need the `lina` command from [Installation](/lina/getting-started/installation/), or you can follow along in the [playground](/lina/playground/).

## Your first script

A Lina script has two parts separated by `---`: a **header** with directives such as `output`, and a **body**, one expression whose value becomes the output. The data you feed in is the **input**; the main input is called `payload`.

Save this order export as `orders.json`:

```json title="orders.json" test="first" input
{
  "orders": [
    { "id": "SO-1001", "customer": "mara ortega", "lines": [{ "qty": 2, "unitPrice": 7.5 }, { "qty": 1, "unitPrice": 14 }] },
    { "id": "SO-1002", "customer": "linnea berg", "lines": [{ "qty": 3, "unitPrice": 11.25 }] }
  ]
}
```

and this script as `totals.lina`:

```lina title="totals.lina" test="first"
output application/json
---
payload.orders map (order) -> {
  id: order.id,
  customer: capitalize(order.customer),
  total: sum(order.lines map (line) -> line.qty * line.unitPrice)
}
```

Run it, binding the file to the input `payload`:

```sh
lina run -f totals.lina -i payload=orders.json
```

```json title="Output" test="first" output
[
  {
    "id": "SO-1001",
    "customer": "Mara Ortega",
    "total": 29
  },
  {
    "id": "SO-1002",
    "customer": "Linnea Berg",
    "total": 33.75
  }
]
```

What happened:

- `payload.orders` is a **selector**: it picks the `orders` field of the input.
- `map` applies a **lambda**, `(order) -> { … }`, to every order and collects the results in an array.
- The object literal `{ id: …, customer: …, total: … }` describes the shape of each result.
- `capitalize` and `sum` come from the [standard library](/lina/reference/stdlib/), which every script can use without an import.

Lina reads the input format from the file extension (`.json` here) and writes the format named by `output`.

## Read from standard input

`-i payload=-` reads the input from standard input, so `lina` fits into shell pipelines. With `greet.lina`:

```lina title="greet.lina" test="stdin"
output application/json
---
{ greeting: `Hello, ${payload.name}!`, languages: sizeOf(payload.languages) }
```

```json test="stdin" input
{ "name": "Ada", "languages": ["Rust", "OCaml"] }
```

```sh
echo '{"name": "Ada", "languages": ["Rust", "OCaml"]}' | lina run -f greet.lina -i payload=-
```

```json title="Output" test="stdin" output
{
  "greeting": "Hello, Ada!",
  "languages": 2
}
```

`$(…)` in a string inserts the value of an expression, as `${…}` does in a backtick string; write `\$` for a literal dollar sign.

## Change the output format

The body describes data, not text, so switching the output to CSV is a one-line change. Each object in the array becomes a row, and its keys become the header:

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

## Read XML

Inputs in other formats become the same kind of values. In XML, `.@name` selects an attribute and `.*name` selects every child element with that name:

```xml title="invoice.xml" test="xml" input
<invoice number="2041">
  <item price="3.5">Notebook</item>
  <item price="1.2">Pencil</item>
</invoice>
```

```lina title="invoice.lina" test="xml"
output application/json
---
{
  number: payload.invoice.@number as Number,
  items: payload.invoice.*item map (item) -> {
    name: item,
    price: item.@price as Number
  }
}
```

```json title="Output" test="xml" output
{
  "number": 2041,
  "items": [
    {
      "name": "Notebook",
      "price": 3.5
    },
    {
      "name": "Pencil",
      "price": 1.2
    }
  ]
}
```

XML attributes and text are strings; `as Number` converts them.

## Read CSV

A CSV file becomes an array of objects, one per row, keyed by the header. Every cell is a string:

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

## When something goes wrong

Errors name a stable code, the file, the line and the column. A script that does not parse is rejected before it runs, with exit code 4:

```lina title="broken.lina" test="parse"
output application/json
---
{
  id: payload.id,
  total: payload.qty *
}
```

```text title="Output" test="parse" error
error[LP001]: expected expression, found `}`
 --> broken.lina:6:1
```

Problems that only show up with real data stop the run with exit code 1 and point at the expression that failed:

```json title="bad.json" test="runtime" input
{ "lines": [{ "qty": "2" }, { "qty": "two" }] }
```

```lina title="quantities.lina" test="runtime"
output application/json
---
payload.lines map (line) -> line.qty as Number
```

```text title="Output" test="runtime" error
error[LR002]: cannot convert String `"two"` to Number
 --> quantities.lina:3:29
```

`lina check totals.lina` compiles a script without running it, and `--diagnostics=json` prints errors as JSON for editors and CI. The [error code reference](/lina/reference/error-codes/) explains every code.

## Next steps

- [Practice with the interactive tutorial](/lina/tutorial/). Each exercise runs in your browser and checks your answer.
- [Language guide](/lina/guide/): how scripts, values, selectors and functions work.
- [Command line](/lina/tools/cli/): every `lina` command and flag.
