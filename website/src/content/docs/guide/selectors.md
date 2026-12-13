---
title: Selectors
description: Reach into nested data with field, index, range, descendant, attribute and filter selectors.
sidebar:
  order: 3
---

Selectors pick values out of objects, arrays and strings. They follow a value and chain from left to right: `payload.customer.address.city`.

All examples on this page read this order:

```json title="order.json"
{
  "id": "SO-3311",
  "customer": { "name": "Lin Okafor", "email": null },
  "lines": [
    { "sku": "PEN-01", "qty": 12, "price": 1.5 },
    { "sku": "INK-07", "qty": 3, "price": 4.25 },
    { "sku": "PAD-20", "qty": 1, "price": 6 }
  ],
  "status": "open"
}
```

## Fields

`.name` selects the value of a field. Any word may follow the dot, including words that are keywords elsewhere, such as `.type` or `.map`. Quote names that contain spaces or punctuation: `payload."ship-to"`. A quoted name is taken literally, so `payload."a#b"` and `payload."@id"` select the fields with those names, not a namespace or an attribute.

```lina test="fields"
output application/json
---
{
  id: payload.id,
  customer: payload.customer.name,
  missing: payload.discount
}
```

```json title="order.json" test="fields" input
{ "id": "SO-3311", "customer": { "name": "Lin Okafor", "email": null }, "lines": [{ "sku": "PEN-01", "qty": 12, "price": 1.5 }, { "sku": "INK-07", "qty": 3, "price": 4.25 }, { "sku": "PAD-20", "qty": 1, "price": 6 }], "status": "open" }
```

```json title="Output" test="fields" output
{
  "id": "SO-3311",
  "customer": "Lin Okafor",
  "missing": null
}
```

A field that does not exist gives `null`, and so does any selector applied to `null`. That makes long paths safe to write; [Null handling](/lina/guide/null-handling/) shows how to supply defaults.

## Fields of every item

A field selector on an array selects that field from every item. `.*name` selects every field called `name` in an object, which is how you collect repeated keys, such as repeated XML elements. `.*` alone gives all the values of an object.

```lina test="projection"
output application/json
---
{
  skus: payload.lines.sku,
  customerValues: payload.customer.*
}
```

```json title="order.json" test="projection" input
{ "id": "SO-3311", "customer": { "name": "Lin Okafor", "email": null }, "lines": [{ "sku": "PEN-01", "qty": 12, "price": 1.5 }, { "sku": "INK-07", "qty": 3, "price": 4.25 }, { "sku": "PAD-20", "qty": 1, "price": 6 }], "status": "open" }
```

```json title="Output" test="projection" output
{
  "skus": [
    "PEN-01",
    "INK-07",
    "PAD-20"
  ],
  "customerValues": [
    "Lin Okafor",
    null
  ]
}
```

## Indexes and ranges

`[n]` selects an item of an array, or a character of a string, counting from 0. Negative indexes count from the end. `[from to to]` selects a range, both ends included.

```lina test="index"
output application/json
---
{
  first: payload.lines[0].sku,
  last: payload.lines[-1].sku,
  firstTwo: payload.lines[0 to 1].sku,
  prefix: payload.id[0 to 1]
}
```

```json title="order.json" test="index" input
{ "id": "SO-3311", "customer": { "name": "Lin Okafor", "email": null }, "lines": [{ "sku": "PEN-01", "qty": 12, "price": 1.5 }, { "sku": "INK-07", "qty": 3, "price": 4.25 }, { "sku": "PAD-20", "qty": 1, "price": 6 }], "status": "open" }
```

```json title="Output" test="index" output
{
  "first": "PEN-01",
  "last": "PAD-20",
  "firstTwo": [
    "PEN-01",
    "INK-07"
  ],
  "prefix": "SO"
}
```

## Computed names

`[expression]` with a string selects the field of that name, which lets a script choose the field at run time. `[(expression)]` does the same for any expression:

```lina test="dynamic"
output application/json
var field = "status"
---
{
  byVariable: payload[field],
  byExpression: payload[("customer")].name
}
```

```json title="order.json" test="dynamic" input
{ "id": "SO-3311", "customer": { "name": "Lin Okafor", "email": null }, "lines": [], "status": "open" }
```

```json title="Output" test="dynamic" output
{
  "byVariable": "open",
  "byExpression": "Lin Okafor"
}
```

## Filters

`[? predicate]` keeps the items for which a function returns `true`:

```lina test="filter"
output application/json
---
payload.lines[? (line) -> line.qty > 2].sku
```

```json title="order.json" test="filter" input
{ "id": "SO-3311", "customer": { "name": "Lin Okafor", "email": null }, "lines": [{ "sku": "PEN-01", "qty": 12, "price": 1.5 }, { "sku": "INK-07", "qty": 3, "price": 4.25 }, { "sku": "PAD-20", "qty": 1, "price": 6 }], "status": "open" }
```

```json title="Output" test="filter" output
[
  "PEN-01",
  "INK-07"
]
```

The condition can also be written with `$`, the item, and `$$`, its index (its key, for an object):

```lina test="filter-dollar"
output application/json
---
{
  bulk: payload.lines[?($.qty > 2)].sku,
  firstTwo: payload.lines[?($$ < 2)].sku
}
```

```json title="order.json" test="filter-dollar" input
{ "id": "SO-3311", "lines": [{ "sku": "PEN-01", "qty": 12, "price": 1.5 }, { "sku": "INK-07", "qty": 3, "price": 4.25 }, { "sku": "PAD-20", "qty": 1, "price": 6 }] }
```

```json title="Output" test="filter-dollar" output
{
  "bulk": [
    "PEN-01",
    "INK-07"
  ],
  "firstTwo": [
    "PEN-01",
    "INK-07"
  ]
}
```

## Descendants

`..name` searches the whole tree below a value and collects every field called `name`, at any depth:

```lina test="descendants"
output application/json
---
payload..sku
```

```json title="catalog.json" test="descendants" input
{ "catalog": { "pens": [{ "sku": "PEN-01" }, { "sku": "PEN-02" }], "paper": { "pads": [{ "sku": "PAD-20" }] } } }
```

```json title="Output" test="descendants" output
[
  "PEN-01",
  "PEN-02",
  "PAD-20"
]
```

`..*name` collects every field called `name`, also when one object has several of them, as XML elements often do; `..name` takes the first such field of each object. `..@id`, `..&name`, `..^name` and `..#` apply the attribute, key-value, metadata and namespace selectors to every descendant: `payload..@id` lists the `id` attribute of every element that has one.

```lina test="descendants-xml"
output application/json
---
{
  firstNames: payload..name,
  allNames: payload..*name,
  ids: payload..@id
}
```

```xml title="order.xml" test="descendants-xml" input
<order id="7"><line id="1"><name>Pen</name><name>Blue pen</name></line><line id="2"><name>Pad</name></line></order>
```

```json title="Output" test="descendants-xml" output
{
  "firstNames": [
    "Pen",
    "Pad"
  ],
  "allNames": [
    "Pen",
    "Blue pen",
    "Pad"
  ],
  "ids": [
    "7",
    "1",
    "2"
  ]
}
```

## Key-value pairs

`.&name` keeps the field together with its key, as an object. It is handy for copying a field into a new object unchanged:

```lina test="pairs"
output application/json
---
payload.customer.&name ++ { orders: 4 }
```

```json title="order.json" test="pairs" input
{ "customer": { "name": "Lin Okafor", "email": null } }
```

```json title="Output" test="pairs" output
{
  "name": "Lin Okafor",
  "orders": 4
}
```

## Optional and required values

Three postfix forms say what you expect of a value:

| Form | Meaning |
| --- | --- |
| `x?.name` | Select `name` when `x` is present; `null` otherwise |
| `x.name?` | `true` when the selection exists, `false` otherwise |
| `x.name!` | Fail with an error when the value is missing or `null` |

```lina test="presence"
output application/json
---
{
  hasEmailField: payload.customer.email?,
  hasPhoneField: payload.customer.phone?,
  shipping: payload.shipping?.method
}
```

```json title="order.json" test="presence" input
{ "customer": { "name": "Lin Okafor", "email": null } }
```

```json title="Output" test="presence" output
{
  "hasEmailField": true,
  "hasPhoneField": false,
  "shipping": null
}
```

Parentheses around a selection end the forgiving behaviour when an index, a range or `..` follows them: `payload.discount[0 to 1]` is `null`, but in `(payload.discount)[0 to 1]` the range is applied to the value `null`, which fails.

`!` turns a silent `null` into an error at the place where the data was missing:

```lina test="required"
---
payload.customer.phone!
```

```json title="order.json" test="required" input
{ "customer": { "name": "Lin Okafor" } }
```

```text title="Error" test="required" error
error[LR005]: the required selection is missing
```

## XML attributes and namespaces

XML elements become object fields, and their attributes are selected with `.@name`; `.@` alone gives all attributes as an object, and `.*@name` the attribute of every element of a repeated name. Namespaced names are written `prefix#name`, with the prefix declared by an `ns` directive, and `.#` gives the namespace of an element:

```lina test="xml"
output application/json
ns inv http://example.com/invoice
---
{
  number: payload.inv#invoice.@number,
  currency: payload.inv#invoice.inv#total.@currency,
  total: payload.inv#invoice.inv#total as Number,
  items: payload.inv#invoice.*inv#item,
  namespace: payload.inv#invoice.#
}
```

```xml title="invoice.xml" test="xml" input
<inv:invoice xmlns:inv="http://example.com/invoice" number="17">
  <inv:item>Pen</inv:item>
  <inv:item>Notebook</inv:item>
  <inv:total currency="EUR">15.50</inv:total>
</inv:invoice>
```

```json title="Output" test="xml" output
{
  "number": "17",
  "currency": "EUR",
  "total": 15.5,
  "items": [
    "Pen",
    "Notebook"
  ],
  "namespace": "http://example.com/invoice"
}
```

Each item of a multi-value selection keeps the namespace of its element, and so does each value that `mapObject`, `filterObject` or `pluck` passes on. `.#` of the selection itself is null, since its items may be in different namespaces:

```lina test="xml-namespace-items"
output application/json
ns inv http://example.com/invoice
---
{
  items: payload.inv#invoice.*inv#item map (item) -> item.#,
  all: payload.inv#invoice.*inv#item.#
}
```

```xml title="invoice.xml" test="xml-namespace-items" input
<inv:invoice xmlns:inv="http://example.com/invoice">
  <inv:item>Pen</inv:item>
  <inv:item>Notebook</inv:item>
</inv:invoice>
```

```json title="Output" test="xml-namespace-items" output
{
  "items": [
    "http://example.com/invoice",
    "http://example.com/invoice"
  ],
  "all": null
}
```

The [XML format page](/lina/formats/xml/) explains how elements, attributes and text map to values.

## Next steps

- [Operators](/lina/guide/operators/): compute with the values you selected.
- [Null handling](/lina/guide/null-handling/): defaults for missing data.
