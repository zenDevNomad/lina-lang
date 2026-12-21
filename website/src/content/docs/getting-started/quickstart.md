---
title: Quickstart
description: Convert a scale reading from CSV to JSON, check the script, diagnose a bad row and test the result.
sidebar:
  order: 2
---

A warehouse scale sends parcel IDs and weights as CSV. The carrier needs JSON. The ID has to keep its leading zeros, and the weight has to be in kilograms.

[Open the example in the playground](/lina/playground/#example=parcel) or [install the CLI](/lina/getting-started/installation/). The download includes the files below. Open a terminal in the extracted folder to run the commands.

## Your first script

The scale sends one row per parcel. The first column holds the ID, and the second holds the weight in grams.

```csv title="parcels.csv" test="first" input
id,grams
007,750
```

Save the mapping as `parcel.lina`. The header above `---` describes the rows and chooses the output format. The expression below it maps each row to one JSON object.

```lina title="parcel.lina" test="first"
type Parcel = {
  id: String, grams: Number
}
input payload: Array<Parcel>
output application/json
---
payload map (p) -> {
  parcelId: p.id,
  weightKg: p.grams / 1000
}
```

The first command checks the script without reading any data. The second binds the CSV file to the input named `payload`. Lina recognizes CSV from the file extension.

```sh
lina check parcel.lina
lina run -f parcel.lina -i payload=parcels.csv
```

```json title="expected.json" test="first" output
[
  {
    "parcelId": "007",
    "weightKg": 0.75
  }
]
```

The declaration `id: String` preserves `007`. The declaration `grams: Number` lets the body divide the weight by 1,000.

## Check the data and the script

Change `750` to `750g` in the CSV file and run the script again. The input fails validation with `LI006` at `[0].grams`. The zero means the first data row. Restore `750`.

Now change `p.grams / 1000` to `p.id / 1000` in the script. Run `lina check parcel.lina`. The checker reports `LC017` because division requires a number. Undo the edit before continuing.

## Test the mapping

The archive includes this test. If you created the files yourself, save the JSON above as `expected.json` and the following file as `parcel.case.yaml`.

```yaml title="parcel.case.yaml"
command: eval
module: parcel.lina
payload:
  file: parcels.csv
expect:
  json: expected.json
covers: [transforms]
```

```sh
lina test parcel.case.yaml
```

The test compares the result with the saved JSON. Try changing the ID to `7` in the expected file and run the test again.

## Add a second input

The carrier also needs a daily manifest. [Open the XML example](/lina/playground/#example=manifest) to see how `routes[p.id]` looks up each destination in a second file. Remove a route to see what the `!` after the lookup requires.

The parcel mapping can process one row at a time with `--stream`. The XML example collects the parcels under one root element. Run `lina stream-plan parcel.lina` to [check which scripts can stream](/lina/guide/streaming/).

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

`lina check parcel.lina` compiles a script without running it, and `--diagnostics=json` prints errors as JSON for editors and CI. The [error code reference](/lina/reference/error-codes/) explains every code.

## Next steps

- [Practice with the interactive tutorial](/lina/tutorial/). Each exercise runs in your browser and checks your answer.
- [Language guide](/lina/guide/): how scripts, values, selectors and functions work.
- [Command line](/lina/tools/cli/): every `lina` command and flag.
