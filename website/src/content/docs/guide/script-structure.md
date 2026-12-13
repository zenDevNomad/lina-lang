---
title: Script structure
description: The header, the separator and the body of a Lina script, and the directives the header can hold.
sidebar:
  order: 1
---

Every script has two parts: a **header** of declarations and a **body**, separated by a line with three dashes.

```lina title="invoice-summary.lina" test="shape"
// The header: one declaration per line.
output application/json
var taxRate = 0.2
---
// The body: one expression. Its value is the output.
{
  invoice: payload.number,
  net: payload.amount,
  gross: payload.amount * (1 + taxRate)
}
```

```json title="invoice.json" test="shape" input
{ "number": "INV-2041", "amount": 150 }
```

```json title="Output" test="shape" output
{
  "invoice": "INV-2041",
  "net": 150,
  "gross": 180
}
```

A script has a body; the header and the `---` line are optional. (A [module](/lina/guide/modules/) that only declares names for other scripts may leave the body out.) A script that needs no declarations can be just an expression:

```lina test="body-only"
[1, 2, 3] map (n) -> n * 10
```

```json title="Output" test="body-only" output
[
  10,
  20,
  30
]
```

Without an `output` directive the result is written as JSON.

## Header directives

Each directive starts on its own line. Where it may go on over further lines:

- A `var` value continues until a line starts another directive or `---`; each further line must continue the expression (`var total = 1 +` and then `2`).
- A type, in `type`, `schema`, `input` and the annotation of a `var`, may start on the line after `=` or `:`, and continues on the next line inside brackets (`{ … }`, `< … >`, `( … )`) or after a `|` or `&` that ends a line. A line cannot start with `|` or `&`.
- `@Annotation(…)` arguments and `import { … }` names may span lines inside their brackets.
- Everything else ends at the line break: `%lina`, `ns` with its URI, `output` with its format and properties, and the `format` of an `input` or `schema` with its properties, which go on the line where the type ends.

A line that continues none of these must start a directive or be `---`.

| Directive | Purpose | Example |
| --- | --- | --- |
| `%lina 0.1` | The language level the script was written for | `%lina 0.1` |
| `output` | The output format and its writer properties | `output text/csv separator=";"` |
| `input` | The type or the format of an input, or both | `input payload: { id: Number } format application/json`, `input payload application/csv` |
| `var` | A named value or function | `var double = (n) -> n * 2` |
| `type` | A named type | `type Order = { id: String, total: Number }` |
| `schema` | A type tied to a data format | `schema Customer from "./customer.schema.json" format application/json` |
| `import` | A module, under a name, or some of its names | `import pricing from "./pricing.lina"`, `import camelize from lina::core::Strings` |
| `ns` | An XML namespace prefix | `ns inv http://example.com/invoice` |
| `export` | Placed before `var`, `type` or `schema` in a module: visible to importers | `export var rate = 0.2` |

### The language level

A script may begin with `%lina 0.1` to state the language level it was written for. It is optional; without it the current level is used. A level this version of Lina does not know is rejected, so a script never runs with rules other than the ones it asked for. See [Versioning and stability](/lina/reference/stability/).

### Output and writer properties

`output` takes a media type and, after it, writer properties for that format. Properties are written as `name=value`, separated by spaces or commas:

```lina title="report.lina" test="output-props"
output application/csv separator=";", header=true
---
payload.items map (item) -> { sku: item.sku, qty: item.qty }
```

```json title="order.json" test="output-props" input
{ "items": [{ "sku": "PEN-01", "qty": 12 }, { "sku": "INK-07", "qty": 3 }] }
```

```csv title="Output" test="output-props" output
sku;qty
PEN-01;12
INK-07;3
```

Quoted values may contain spaces and escapes such as `"\t"`. Each format page under [Data formats](/lina/formats/) lists the properties its writer understands.

### Inputs

Inputs are available in the body by name. The main input is called `payload`; others get the name you give them on the command line (`-i rates=rates.csv`) or from the host. The format of an input usually comes from the file extension. An `input` directive gives it a type, which the checker uses, and can also fix its format:

```lina title="names.lina" test="input-directive"
input payload: Array<{ name: String }> format application/csv separator="|"
output application/json
---
payload map (row) -> upper(row.name)
```

```text title="people.txt" test="input-directive" input
name|city
ada|London
grace|New York
```

```json title="Output" test="input-directive" output
[
  "ADA",
  "GRACE"
]
```

Here the file ends in `.txt`, but the directive says to read it as CSV with `|` between fields.

When you only want to fix the format, name it right after the input, without a type. The values then stay as the reader gives them:

```lina title="cities.lina" test="input-format"
input payload application/csv separator="|"
output application/json
---
payload map $.city
```

```text title="people.txt" test="input-format" input
name|city
ada|London
grace|New York
```

```json title="Output" test="input-format" output
[
  "London",
  "New York"
]
```

### Typed text inputs

CSV, XML, Java properties and URL-encoded forms have no numbers, booleans or dates: every value in them is text. When the `input` directive declares a type, Lina reads that text as the declared types while it reads the input, so the script works with real numbers, booleans and dates:

```lina title="stock.lina" test="typed-csv"
type Row = { sku: String, qty: Number, price: Number, active: Boolean, restocked: Date, discount: Number | Null }
input payload: Array<Row> format application/csv
output application/json
---
payload
  filter ((row) -> row.active)
  map ((row) -> {
    sku: row.sku,
    value: row.qty * row.price,
    restockedIn: row.restocked.month,
    discount: row.discount,
    types: [typeOf(row.qty), typeOf(row.active), typeOf(row.restocked)]
  })
```

```csv title="stock.csv" test="typed-csv" input
sku,qty,price,active,restocked,discount
007,3,2.50,true,2024-05-01,0.1
B-2,10,1.25,false,2024-04-12,
C-9,4,10,true,2024-06-30,
```

```json title="Output" test="typed-csv" output
[
  {
    "sku": "007",
    "value": 7.5,
    "restockedIn": 5,
    "discount": 0.1,
    "types": [
      "Number",
      "Boolean",
      "Date"
    ]
  },
  {
    "sku": "C-9",
    "value": 40,
    "restockedIn": 6,
    "discount": null,
    "types": [
      "Number",
      "Boolean",
      "Date"
    ]
  }
]
```

The rules:

- Text is read as `as` reads it: numbers in Lina's syntax (`12`, `-3.5`, `1e3`), `true` and `false`, dates and times in ISO 8601. A type's `format` is honoured, so `type DeDate = Date {format: "dd.MM.yyyy"}` reads `24.12.2024`.
- A field declared `String` keeps its text: `sku` above stays `"007"`.
- An empty field becomes `null` when the type allows it (`Number | Null`, or an optional field such as `discount?: Number`); otherwise the run stops.
- Text that does not read as the declared type stops the run before the body runs, with the row and column of the value:

```lina title="stock.lina" test="typed-csv-error"
input payload: Array<{ sku: String, qty: Number }> format application/csv
---
sum(payload map (row) -> row.qty)
```

```csv title="stock.csv" test="typed-csv-error" input
sku,qty
A,1
B,two
```

```text test="typed-csv-error" error
error[LI006]: the input `payload` failed input validation: at `[1].qty`: cannot convert String `"two"` to Number
```

- Undeclared inputs, and fields the type does not name, stay text. JSON, YAML and the other formats that have their own numbers and booleans are never converted: there, `"3"` where a Number is declared is an error, because the data itself is typed wrongly.

## Comments

`//` starts a comment that runs to the end of the line. `/* … */` encloses a block comment, which may span lines but does not nest. The formatter keeps comments where you wrote them.

```lina test="comments"
output application/json
/* Prices are stored in cents
   and printed in euros. */
var cents = 1999
---
cents / 100 // two decimal places
```

```json title="Output" test="comments" output
19.99
```

## Next steps

- [Values and types](/lina/guide/values-and-types/): what an expression can produce.
- [Modules](/lina/guide/modules/): `import` and `export` in detail.
- [Types and schemas](/lina/guide/types-and-schemas/): `type`, `schema` and typed inputs.
