---
title: Fill in missing values
description: Give missing or null fields a default, treat blank strings as missing, leave out fields that have no value, and read deeply nested optional data safely.
sidebar:
  order: 17
---

## Problem

Product data from several suppliers is patchy: some records lack a name or a currency, some have `null` prices, and nested attributes may not exist at all. The shop needs complete records with sensible defaults.

## Solution

```json title="products.json" test="defaults" input
[
  { "sku": "MUG-01", "name": "Stoneware mug", "price": 14.0, "currency": "CHF", "attributes": { "color": "sand" } },
  { "sku": "MUG-02", "price": null },
  { "sku": "MUG-03", "name": "   ", "price": 9.5 }
]
```

```lina title="defaults.lina" test="defaults"
output application/json
var orDefault = (text, fallback) -> if (isBlank(text)) fallback else text
---
payload map (product) -> {
  sku: product.sku,
  name: orDefault(product.name, "(unnamed)"),
  price: product.price ?? 0,
  currency: product.currency ?? "EUR",
  color: product.attributes.color ?? "natural"
}
```

```json title="Output" test="defaults" output
[
  {
    "sku": "MUG-01",
    "name": "Stoneware mug",
    "price": 14.0,
    "currency": "CHF",
    "color": "sand"
  },
  {
    "sku": "MUG-02",
    "name": "(unnamed)",
    "price": 0,
    "currency": "EUR",
    "color": "natural"
  },
  {
    "sku": "MUG-03",
    "name": "(unnamed)",
    "price": 9.5,
    "currency": "EUR",
    "color": "natural"
  }
]
```

## How it works

- `a ?? b` gives `b` when `a` is `null`. A field that does not exist selects as `null`, so `??` covers both missing and explicit `null` values.
- Selecting through a missing object is safe: `product.attributes.color` is `null` when there is no `attributes` field, rather than an error.
- An empty or whitespace-only string is not `null`. `isBlank` is true for those and for `null`, so the small `orDefault` helper treats them all as missing.
- Numbers are exact decimals. A number that reaches the output unchanged keeps the text it had in the input, which is why `14.0` stays `14.0`; a computed number prints without needless digits.

## Variations

### Leave out fields without a value

Sometimes no value is better than a made-up one. A conditional field `(key: value) if condition` is only written when the condition holds:

```json title="products.json" test="conditional" input
[
  { "sku": "MUG-01", "discount": 0.1 },
  { "sku": "MUG-02" }
]
```

```lina title="conditional.lina" test="conditional"
output application/json
---
payload map (product) -> {
  sku: product.sku,
  (discount: product.discount) if product.discount != null
}
```

```json title="Output" test="conditional" output
[
  {
    "sku": "MUG-01",
    "discount": 0.1
  },
  {
    "sku": "MUG-02"
  }
]
```

### Drop every null field when writing

The JSON writer can skip `null` values for you with `skipNullOn`:

```json title="contact.json" test="skipnull" input
{ "name": "Mira Koch", "phone": null, "address": { "city": "Graz", "zip": null } }
```

```lina title="skipnull.lina" test="skipnull"
output application/json skipNullOn="everywhere"
---
payload
```

```json title="Output" test="skipnull" output
{
  "name": "Mira Koch",
  "address": {
    "city": "Graz"
  }
}
```

## Related

- [Null handling](/lina/guide/null-handling/)
- [Objects and arrays](/lina/guide/objects-and-arrays/)
- [JSON format](/lina/formats/json/) for writer options
- [Validate input against a schema](/lina/cookbook/validate-against-a-schema/) to reject incomplete data instead
