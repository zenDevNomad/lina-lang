---
title: Types and schemas
description: Annotate inputs and functions with types, catch mistakes before a script runs, and use JSON Schema, OpenAPI and XSD documents as contracts.
sidebar:
  order: 12
---

Types are optional in Lina. An untyped script runs as written, and the checker only warns about operations it can tell are doubtful. Once you declare what an input looks like, Lina checks the script against that shape before it runs and checks the input against it when it arrives. Schemas go one step further: they take the shape from a JSON Schema, OpenAPI or XSD document you already have.

## Writing types

| Type | Meaning |
| --- | --- |
| `String`, `Number`, `Boolean`, `Null`, `Any` | Basic values |
| `Date`, `Time`, `DateTime`, … | [Temporal values](/lina/guide/numbers-dates-periods/) |
| `Array<Order>` | An array whose items are `Order`s |
| `{ id: String, note?: String }` | An object with these fields; `?` marks an optional field. Other fields are allowed. |
| `String \| Null` | Either type (a union) |
| `"open" \| "shipped"` | Literal types: exactly these values |
| `(Order) -> String`, `(Order, verbose?: Boolean) -> String` | A function type; parameters may be named and optional |
| `Named & Priced` | Values of both types (an intersection) |
| `{\| x: Number \|}`, `{ _: Number }`, `{ entry*: String }` | A closed object, any field name, a repeated field |
| `Page<Order>`, `Dictionary<Number>` | A generic type with its argument |
| `Customer.billing` | The type of a field of another type |
| `Date { format: "dd.MM.yyyy" }` | A type with metadata, such as a format for `as` |

`type Name = …` gives a type a name, and annotations use `:` on inputs, `var`s, lambda parameters and lambda results:

```json title="orders.json" test="typed" input
[
  { "id": "A-1", "total": 20, "status": "open" },
  { "id": "A-2", "total": 5.5, "status": "shipped", "note": "leave at door" }
]
```

```lina test="typed"
type Status = "open" | "shipped" | "cancelled"
type Order = { id: String, total: Number, status: Status, note?: String }
input payload: Array<Order>
output application/json
var label: (Order) -> String = (order) -> `${order.id} (${order.status})`
---
payload map (order) -> { label: label(order), note: order.note ?? "-" }
```

```json title="Output" test="typed" output
[
  {
    "label": "A-1 (open)",
    "note": "-"
  },
  {
    "label": "A-2 (shipped)",
    "note": "leave at door"
  }
]
```

## What the checker catches

In typed code, a mistake is an error and the script does not run. Here `note` is optional, so `upper(payload.note)` may be `null`, and `++` cannot join `null` with a number:

```lina title="bad.lina" test="lc017" cmd="check"
type Order = { id: String, total: Number, note?: String }
input payload: Order
---
upper(payload.note) ++ payload.total
```

```text test="lc017" error
error[LC017]: `++` cannot take `String | Null` and `Number`
```

Check the value first (`if (payload.note != null) …`), give it a fallback with `??`, or handle `null` in a `match`, and the error goes away: the checker narrows the type inside each branch.

Code without types gets warnings instead of errors, and so do a few doubtful but legal patterns, such as reading a field the type does not declare:

```text
$ lina check discount.lina
discount.lina:4:17: warning[LC019]: the field `discount` is not declared on `Order`
ok: discount.lina
```

`lina analyze FILE --strict` turns every warning into an error, which is a good setting for CI. The language server shows the same diagnostics in your editor while you type; see [Editor support](/lina/tools/editors/).

## Inputs are checked when they arrive

A declared input type is also a contract at run time. When the data does not match, the run stops before the body is evaluated, with exit code 3 and the path of the offending value. JSON has typed values, so the text `"twenty"` where a Number is declared is an error:

```json title="orders.json" test="validate" input
[{ "id": "A-1", "total": "twenty", "status": "open" }]
```

```lina test="validate"
type Order = { id: String, total: Number, status: String }
input payload: Array<Order>
---
sum(payload map (order) -> order.total)
```

```text test="validate" error
error[LI006]: the input `payload` failed input validation: at `[0].total`: expected Number, got "twenty"
```

Formats that have only text work differently: CSV fields, XML text and attributes, Java properties and form fields are always text, so a declared type reads that text as its types (`"42"` as a Number, `"true"` as a Boolean, `"2024-03-01"` as a Date), and the script sees the converted values. Text that does not read as the declared type fails with the same error. See [Typed text inputs](/lina/guide/script-structure/#typed-text-inputs).

## Building types from other types

A declared type can be used wherever a type is expected: as the type of a field, as the item type of an `Array`, as a member of a union, and in function types. Declare each shape once and refer to it by name:

```json title="order.json" test="compose" input
{
  "customer": { "name": "Ada", "billing": { "street": "1 Main St", "city": "Graz" } },
  "lines": [
    { "sku": "PEN-01", "qty": 3, "price": 2.5 },
    { "sku": "INK-07", "qty": 1, "price": 9 }
  ]
}
```

```lina test="compose"
type Address = { street: String, city: String }
type Customer = { name: String, billing: Address, shipping?: Address }
type Line = { sku: String, qty: Number, price: Number }
type Order = { customer: Customer, lines: Array<Line> }
input payload: Order
output application/json
var lineTotal = (line: Line): Number -> line.qty * line.price
var shipTo = (customer: Customer): Address -> customer.shipping ?? customer.billing
---
{
  city: shipTo(payload.customer).city,
  total: sum(payload.lines map (line) -> lineTotal(line))
}
```

```json title="Output" test="compose" output
{
  "city": "Graz",
  "total": 16.5
}
```

The order of the `type` declarations does not matter, and a type may refer to itself, as in `type Category = { name: String, children: Array<Category> }`. Input validation follows the names all the way down. With the same types, an order whose billing address lacks a city fails before the body runs:

```json title="order.json" test="compose-invalid" input
{ "customer": { "name": "Ada", "billing": { "street": "1 Main St" } }, "lines": [] }
```

```lina test="compose-invalid"
type Address = { street: String, city: String }
type Customer = { name: String, billing: Address, shipping?: Address }
type Order = { customer: Customer, lines: Array<{ sku: String }> }
input payload: Order
---
payload
```

```text test="compose-invalid" error
error[LI006]: the input `payload` failed input validation: at `.customer.billing`: the required field `city` is missing
```

### Selecting a field's type

`Customer.billing` is the type of the `billing` field of `Customer`, and selectors chain. Use one to name a nested shape without declaring it twice:

```lina test="selector"
type Customer = { name: String, billing: { street: String, city: String } }
type Address = Customer.billing
type City = Customer.billing.city
output application/json indent=false
---
[{ street: "1 Main St", city: "Graz" } is Address, 1010 is City]
```

```json title="Output" test="selector" output
[true,false]
```

A dotted name is a type of a module when its first part is an import alias (`contracts.Customer`, below); any other dotted name selects a field. Naming a field the type does not have is an error before the script runs:

```lina test="selector-missing"
type Customer = { name: String, billing: { street: String, city: String } }
type Zip = Customer.billing.zip
---
"8010" is Zip
```

```text test="selector-missing" error
error[LC003]: the type `Customer.billing` has no field `zip`
```

### Combining object types

`A & B` is the values that are both an `A` and a `B`; for object types, the objects that have the fields of both:

```lina test="intersection"
type Named = { name: String }
type Priced = { price: Number }
type Product = Named & Priced
output application/json indent=false
---
[{ name: "Pen", price: 2.5 } is Product, { name: "Pen" } is Product]
```

```json title="Output" test="intersection" output
[true,false]
```

`&` binds tighter than `|`, so `Named & Priced | Null` is a product or `null`.

### Closed objects and other field forms

An object type allows fields it does not declare. Write it between `{|` and `|}` to rule them out. `_` stands for any field name, and `*` after a name lets the field repeat, as XML elements do:

```lina test="field-forms"
type Point = {| x: Number, y: Number |}
type Totals = { _: Number }
type Feed = { entry*: String }
output application/json indent=false
---
[
  { x: 1, y: 2 } is Point,
  { x: 1, y: 2, z: 3 } is Point,
  { apples: 3, pears: 5 } is Totals,
  { apples: "3" } is Totals,
  { entry: "a", entry: "b" } is Feed
]
```

```json title="Output" test="field-forms" output
[true,false,true,false,true]
```

The other forms come from XML: `{- -}` declares the field order (it is not checked when the script runs), `h#name: T` is a field in the namespace declared as `h`, and `item @(id: String): T` declares the attributes of an element. `(String): T` is the same as `_: T`. To name a field that is really called `_`, quote it: `{ "_": T }`.

### Generic types

A type declaration can take type parameters, and so can a lambda. `Dictionary<T>` is built in: objects whose values are all `T`.

```lina test="generics"
type Page<T> = { items: Array<T>, next?: String }
var firstOr = <T>(page: Page<T>, fallback: T): T -> page.items[0] ?? fallback
output application/json indent=false
---
[{ items: [1, 2] } is Page<Number>, firstOr({ items: [] }, "none"), { a: 1, b: 2 } is Dictionary<Number>]
```

```json title="Output" test="generics" output
[true,"none",true]
```

### Types with a format

Braces after a type give it metadata. A format in them makes the type a reusable coercion: `as` with the type uses it, as if the options were written after `as`.

```lina test="type-format"
type Euro = String { format: "#,##0.00" }
type Day = Date { format: "dd.MM.yyyy" }
output application/json indent=false
---
[1234.5 as Euro, "24.12.2026" as Day, ("24.12.2026" as Day) as String { format: "yyyy-MM-dd" }]
```

```json title="Output" test="type-format" output
["1,234.50","24.12.2026","2026-12-24"]
```

After `as`, braces are the options of that coercion. To put metadata on a type written inline there, wrap it in parentheses: `x as (Number { format: "0.0" })`.

### Unions of declared types

A union may combine declared types. Inside a `match`, a type pattern narrows the value to one member, so each case can use that member's fields:

```json title="payments.json" test="union-types" input
[
  { "kind": "card", "last4": "4242" },
  { "kind": "invoice", "due": "2026-11-01" }
]
```

```lina test="union-types"
type Card = { kind: "card", last4: String }
type Invoice = { kind: "invoice", due: String }
type Payment = Card | Invoice
input payload: Array<Payment>
output application/json
var describe = (payment: Payment): String -> match (payment) {
  card: Card -> "card ending " ++ card.last4,
  invoice: Invoice -> "invoice due " ++ invoice.due
}
---
payload map (payment) -> describe(payment)
```

```json title="Output" test="union-types" output
[
  "card ending 4242",
  "invoice due 2026-11-01"
]
```

### Aliases with `as`

`as` accepts a declared name as well as a basic type. It converts to the type the name stands for:

```lina test="alias-as"
type Quantity = Number
type Flag = Boolean | Null
output application/json indent=false
---
["12" as Quantity, "TRUE" as Flag]
```

```json title="Output" test="alias-as" output
[12,true]
```

The alias is a name for the type, not a new type: `typeOf("12" as Quantity)` is `Number`.

`as` with an object type does not convert anything. The object must already fit the type, field values included, and is returned as it is, extra fields and all:

```lina test="as-object"
type Address = { street: String, city: String }
output application/json indent=false
---
{ street: "1 Main St", city: "Graz", floor: 2 } as Address
```

```json title="Output" test="as-object" output
{"street":"1 Main St","city":"Graz","floor":2}
```

An object that does not fit fails, even when a field could be converted:

```lina test="as-object-fails"
type Address = { street: String, city: String }
---
{ street: "1 Main St", city: 8010 } as Address
```

```text test="as-object-fails" error
error[LR002]: cannot convert Object `{street: "1 Main St", city: 8010}` to {street: String, city: String}
```

`as Array<Number>` checks only that the value is an array; the items stay as they are.

### Types from a module

A module exports types with `export type`. The importing script writes the module's alias in front of the type name, and can use it like a local type:

```lina test="module-types" file="contracts.lina"
export type Address = { street: String, city: String }
export type Customer = { name: String, billing: Address }
---
{}
```

```json title="customer.json" test="module-types" input
{ "name": "Ada", "billing": { "street": "1 Main St", "city": "Graz" } }
```

```lina test="module-types"
import contracts from "./contracts.lina"
input payload: contracts.Customer
output application/json
var label = (address: contracts.Address): String -> `${address.street}, ${address.city}`
---
{ name: payload.name, address: label(payload.billing) }
```

```json title="Output" test="module-types" output
{
  "name": "Ada",
  "address": "1 Main St, Graz"
}
```

### Types as values

Only type names are values: `isArrayType(Nums)` works for `type Nums = Array<Number>`, but `Array<Number>` itself is not an expression. A type of an imported module is written with the module's alias, `contracts.Customer`. See [Type expressions](/lina/reference/spec/syntax/#syntax.types) in the specification.

## Schemas

A `schema` packages a type with the format the data comes in. Declare it inline with `=`, or load it from a file with `from`, then bind an input to it with `input name schema Name`.

### JSON Schema

```json test="jsonschema" file="customer.schema.json"
{
  "type": "object",
  "required": ["id", "name"],
  "properties": {
    "id": { "type": "integer" },
    "name": { "type": "string" },
    "tier": { "enum": ["gold", "silver"] },
    "email": { "type": "string" }
  }
}
```

```json title="customer.json" test="jsonschema" input
{ "id": 42, "name": "Ada", "tier": "gold" }
```

```lina test="jsonschema"
schema Customer from "./customer.schema.json" format application/json
input payload schema Customer
output application/json
---
{ customer: upper(payload.name), tier: payload.tier ?? "standard" }
```

```json title="Output" test="jsonschema" output
{
  "customer": "ADA",
  "tier": "gold"
}
```

Lina checks each name in `required`, even when `properties` leaves it out. Other fields are optional. A scalar `enum` or `const` becomes a literal type. Every `allOf` member must accept the input, including its rules for additional fields. A value must match exactly one `oneOf` member and at least one `anyOf` member.

A schema can also check array length and uniqueness, numeric bounds and multiples, string lengths and patterns, and the number and types of extra properties. See [declared input types](/lina/reference/spec/formats/#formats.common.declared) for the supported constraints.

### OpenAPI

Point at a schema inside an OpenAPI document (JSON or YAML) with a JSON Pointer after `#`. Discriminated unions (`oneOf` with a `discriminator`) become union types that narrow on the discriminator field.

```yaml test="openapi" file="api.yaml"
openapi: 3.0.3
info: { title: Orders, version: "1" }
paths: {}
components:
  schemas:
    Order:
      type: object
      required: [id, amount]
      properties:
        id: { type: string }
        amount: { type: number }
```

```json title="order.json" test="openapi" input
{ "id": "A-7", "amount": 12.5 }
```

```lina test="openapi"
schema Order from "./api.yaml#/components/schemas/Order" format application/json
input payload schema Order
output application/json
---
{ id: payload.id, doubled: payload.amount * 2 }
```

```json title="Output" test="openapi" output
{
  "id": "A-7",
  "doubled": 25
}
```

### XSD

For XML inputs, an XML Schema document works the same way. Common restriction facets (enumerations, string lengths, numeric bounds) carry over.

```xml test="xsd" file="shipment.xsd"
<?xml version="1.0" encoding="UTF-8"?>
<xs:schema xmlns:xs="http://www.w3.org/2001/XMLSchema">
  <xs:element name="shipment">
    <xs:complexType>
      <xs:sequence>
        <xs:element name="carrier" type="xs:string"/>
        <xs:element name="weight" type="xs:decimal"/>
      </xs:sequence>
      <xs:attribute name="id" type="xs:string" use="required"/>
    </xs:complexType>
  </xs:element>
</xs:schema>
```

```xml title="shipment.xml" test="xsd" input
<shipment id="S-9"><carrier>DHL</carrier><weight>2.75</weight></shipment>
```

```lina test="xsd"
schema Shipment from "./shipment.xsd" format application/xml
input payload schema Shipment
output application/json
---
{
  id: payload.shipment.@id,
  carrier: payload.shipment.carrier,
  weight: payload.shipment.weight
}
```

```json title="Output" test="xsd" output
{
  "id": "S-9",
  "carrier": "DHL",
  "weight": 2.75
}
```

XML text is read as the types the schema declares, so `weight`, an `xs:decimal`, is the Number `2.75` and needs no `as Number`.

### Sharing types and schemas

Put types and schemas in a module and `export` them; importers refer to them as `contracts.Customer`. See [Modules](/lina/guide/modules/).

```lina
export type Customer = { id: Number, name: String }
export schema CustomerXml = { customer: { name: String } } format application/xml
---
{}
```

## Next steps

- [Errors and debugging](/lina/guide/errors-and-debugging/): read diagnostics and their codes.
- [Validate against a schema](/lina/cookbook/) and other recipes.
- [Specification: static semantics](/lina/reference/spec/static/): the full typing rules.
