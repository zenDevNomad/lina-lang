---
title: Quickstart
description: Install the lina command, then see the syntax, typed inputs, output formats, checks and tests on one page.
---

Install the command on macOS or Linux with Homebrew:

```sh
brew install zendevnomad/tap/lina
```

For Windows, [download the archive](/lina/download/#archive). To try Lina without installing it, open [Studio](/lina/playground/).

## Run an expression

A Lina script is one expression. Its value is the output, as JSON unless you choose another format. The input is called `payload`:

```sh
echo '{"items": [{"sku": "A1", "qty": 2}, {"sku": "B2", "qty": 0}]}' |
  lina run '(payload.items filter $.qty > 0).sku' -i payload=-
```

```json
[
  "A1"
]
```

## Write a script

A script file can start with a header, which ends with `---`. The header chooses the output format and defines variables, functions, types and imports. The next examples all read this file:

```json title="order.json" test="shape edit csv xml" input
{
  "id": "SO-7",
  "note": null,
  "lines": [
    { "sku": "A1", "qty": 2, "price": 12.5 },
    { "sku": "B2", "qty": 0, "price": 4 },
    { "sku": "C3", "qty": 1, "price": 9 }
  ]
}
```

```lina title="summary.lina" test="shape"
output application/json
var ordered = payload.lines filter (line) -> line.qty > 0
var total = (line) -> line.qty * line.price
---
{
  id: payload.id,
  note: payload.note ?? "none",
  skus: ordered.sku,
  total: sum(ordered map total($))
}
```

```sh
lina run -f summary.lina -i payload=order.json
```

```json title="Output" test="shape" output
{
  "id": "SO-7",
  "note": "none",
  "skus": [
    "A1",
    "C3"
  ],
  "total": 34
}
```

- **Select:** `.id` reads a field, and `.sku` on an array reads it from every item. `[0]`, `[-1]` and `[0 to 1]` select by position. `..sku` finds a field at any depth.
- **Handle missing values:** a missing field is `null`. `??` gives it a default.
- **Pass functions:** write `(line) -> line.qty`, or use `$` for the item and `$$` for its index.
- **Calculate:** numbers are exact decimals, so `0.1 + 0.2` is `0.3`.

To change an object and keep the rest of it, remove fields with `--` and set them with `with`:

```lina title="edit.lina" test="edit"
output application/json
---
(payload -- ["note"]) with { status: "open", lines: sizeOf(payload.lines) }
```

```json title="Output" test="edit" output
{
  "id": "SO-7",
  "lines": 3,
  "status": "open"
}
```

## Change the format

Lina takes the input format from the file extension. The `output` line sets the format of the result. For CSV, return an array of objects:

```lina title="csv.lina" test="csv"
output application/csv separator=";"
---
payload.lines map (line) -> { order: payload.id, sku: line.sku, qty: line.qty }
```

```csv title="Output" test="csv" output
order;sku;qty
SO-7;A1;2
SO-7;B2;0
SO-7;C3;1
```

For XML, return an object with one root element. `@(…)` writes attributes, and parentheses around an array repeat an element:

```lina title="xml.lina" test="xml"
output application/xml writeDeclaration=false
---
{
  order @(id: payload.id): {
    (payload.lines map (line) -> { line @(sku: line.sku): line.qty })
  }
}
```

```xml title="Output" test="xml" output
<order id="SO-7">
  <line sku="A1">2</line>
  <line sku="B2">0</line>
  <line sku="C3">1</line>
</order>
```

## Declare the input type

Every value in a CSV or XML file is text. If you declare a type, Lina converts the text and reports values that do not fit. The type also lets `lina check` find mistakes before you have any data.

```csv title="parcels.csv" test="first" input
id,grams
007,750
```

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

The ID is a `String`, so it keeps its zeros. With `750g` in the CSV file, the run stops with error `LI006` and names the field, `payload[0].grams`. With `p.id / 1000` in the script, `lina check` reports `LC017`, because only numbers can be divided.

## Test a script

A test case names the script, its input and the expected result:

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

The command exits with code 1 if the result differs. To test single functions, write assertions with [`lina::Test`](/lina/reference/stdlib/lina-test/) and run them with `lina unit`.

## Next steps

- Look up a [function](/lina/reference/) or a [command-line option](/lina/tools/cli/).
- Practice in the [tutorial](/lina/tutorial/). It checks your answers in the browser.
- Use Lina in [MuleSoft](/lina/embedding/mulesoft/), [Apache Camel](/lina/embedding/camel/), [Spring Boot](/lina/embedding/spring-boot/), [n8n](/lina/embedding/n8n/) or [Quarkus](/lina/embedding/quarkus/).
