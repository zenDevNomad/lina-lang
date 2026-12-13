---
title: Rename and reshape keys
description: Turn records with one key layout into another, renaming fields, nesting flat fields and flattening nested ones.
sidebar:
  order: 1
---

## Problem

An upstream system sends contacts with terse, flat field names. The consumer wants readable names and the address grouped into its own object.

## Solution

```json title="contacts.json" test="reshape" input
[
  { "cust_no": 4711, "fname": "Ines", "lname": "Haller", "street": "Lindenweg 4", "zip": "8004", "city": "Zürich" },
  { "cust_no": 4712, "fname": "Tomás", "lname": "Ortega", "street": "Calle Mayor 12", "zip": "28013", "city": "Madrid" }
]
```

```lina title="reshape.lina" test="reshape"
output application/json
---
payload map (contact) -> {
  customerId: contact.cust_no,
  name: `${contact.fname} ${contact.lname}`,
  address: {
    street: contact.street,
    postalCode: contact.zip,
    city: contact.city
  }
}
```

```json title="Output" test="reshape" output
[
  {
    "customerId": 4711,
    "name": "Ines Haller",
    "address": {
      "street": "Lindenweg 4",
      "postalCode": "8004",
      "city": "Zürich"
    }
  },
  {
    "customerId": 4712,
    "name": "Tomás Ortega",
    "address": {
      "street": "Calle Mayor 12",
      "postalCode": "28013",
      "city": "Madrid"
    }
  }
]
```

## How it works

- `map` runs the lambda once per record and collects the results into a new array.
- The object literal in the lambda body *is* the new layout: each field names an output key and computes its value from the input.
- A backtick string is a template; `${…}` inserts the value of an expression.
- Nesting is just a nested object literal.

## Variations

### Rename keys by a lookup table

When the mapping is data rather than code, keep it in a variable and rename every key with `mapObject`. Keys without an entry keep their name.

```json title="row.json" test="lookup" input
{ "cust_no": 4711, "fname": "Ines", "lname": "Haller", "tier": "gold" }
```

```lina title="rename.lina" test="lookup"
output application/json
var names = { cust_no: "customerId", fname: "firstName", lname: "lastName" }
---
payload mapObject (value, key) -> {
  (names[key as String] ?? key): value
}
```

```json title="Output" test="lookup" output
{
  "customerId": 4711,
  "firstName": "Ines",
  "lastName": "Haller",
  "tier": "gold"
}
```

`(expr): value` is a dynamic key: the expression in parentheses computes the key's name.

### Convert key style

The standard library has helpers that change the case style of a string, such as `camelize`, `underscore` and `dasherize`. Combined with `mapObject` they convert every key at once:

```json title="settings.json" test="case" input
{ "max_retries": 3, "retry_delay_ms": 250, "dead_letter_queue": "orders-dlq" }
```

```lina title="camel.lina" test="case"
output application/json
---
payload mapObject (value, key) -> { (camelize(key as String)): value }
```

```json title="Output" test="case" output
{
  "maxRetries": 3,
  "retryDelayMs": 250,
  "deadLetterQueue": "orders-dlq"
}
```

## Related

- [Objects and arrays](/lina/guide/objects-and-arrays/)
- [Strings](/lina/guide/strings/)
- [`mapObject`](/lina/reference/stdlib/lina-core/#mapobject) in the standard library reference
- [Merge objects deeply](/lina/cookbook/merge-objects-deeply/)
