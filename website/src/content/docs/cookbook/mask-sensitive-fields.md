---
title: Mask sensitive fields
description: Hide passwords, card numbers and account numbers anywhere in a document before it is logged or shared.
sidebar:
  order: 14
---

## Problem

Customer records are copied to a test system and written to logs. Passwords, card numbers and IBANs must never leave production in clear text, wherever they occur in the document.

## Solution

Walk the whole document with a recursive function and replace the value of every field whose name is on a deny list:

```json title="customer.json" test="redact" input
{
  "customer": { "name": "Mira Koch", "email": "mira@example.com", "password": "hunter2" },
  "payment": { "method": "card", "cardNumber": "4111111111111111" },
  "accounts": [{ "iban": "DE89370400440532013000", "bank": "Commerzbank" }]
}
```

```lina title="redact.lina" test="redact"
output application/json
var secret = ["password", "iban", "cardNumber"]
var redact = (value) -> match (value) {
  fields: Object -> fields mapObject (v, k) -> {
    (k): if (secret contains (k as String)) "***" else redact(v)
  },
  items: Array<Any> -> items map (item) -> redact(item),
  _ -> value
}
---
redact(payload)
```

```json title="Output" test="redact" output
{
  "customer": {
    "name": "Mira Koch",
    "email": "mira@example.com",
    "password": "***"
  },
  "payment": {
    "method": "card",
    "cardNumber": "***"
  },
  "accounts": [
    {
      "iban": "***",
      "bank": "Commerzbank"
    }
  ]
}
```

## How it works

- `redact` is a lambda stored in a header variable. It may call itself, which lets it descend into any depth of nesting.
- `match` picks a branch by the type of the value: objects are rebuilt field by field, arrays item by item, and anything else is returned unchanged.
- `secret contains (k as String)` checks the field name against the deny list. Keys are converted to strings first because object keys are their own kind of value.

## Variations

### Keep part of a value

To keep the last four digits of one known field, update just that path with `update`:

```json title="payment.json" test="last4" input
{ "method": "card", "cardNumber": "4111111111111111", "holder": "Mira Koch" }
```

```lina title="last4.lina" test="last4"
output application/json
---
payload update {
  .cardNumber -> "**** " ++ payload.cardNumber[-4 to -1]
}
```

```json title="Output" test="last4" output
{
  "method": "card",
  "cardNumber": "**** 1111",
  "holder": "Mira Koch"
}
```

A negative range index counts from the end of the string, so `[-4 to -1]` is the last four characters.

### Drop the field instead

`omit` removes fields by name, and `--` removes a single key:

```json title="customer.json" test="omit" input
{ "name": "Mira Koch", "email": "mira@example.com", "password": "hunter2", "pin": "0815" }
```

```lina title="omit.lina" test="omit"
output application/json
---
omit(payload, ["password", "pin"])
```

```json title="Output" test="omit" output
{
  "name": "Mira Koch",
  "email": "mira@example.com"
}
```

## Related

- [Conditionals and pattern matching](/lina/guide/conditionals-and-matching/)
- [Variables and functions](/lina/guide/variables-and-functions/)
- [Objects and arrays](/lina/guide/objects-and-arrays/)
- [Merge objects deeply](/lina/cookbook/merge-objects-deeply/)
