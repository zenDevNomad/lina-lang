---
title: Join two inputs
description: Combine records from two inputs by a shared key, with an index lookup or the join functions of the standard library.
sidebar:
  order: 8
---

## Problem

Invoices arrive in one file and customer master data in another. Each invoice should carry the customer's name and country.

## Solution

Bind both files as inputs: the invoices as `payload`, the customers under the name `customers`. Index the customers by id once, then look each invoice's customer up in that index.

```json title="invoices.json" test="lookup" input
[
  { "invoice": "INV-301", "customerId": "C-7", "total": 480 },
  { "invoice": "INV-302", "customerId": "C-2", "total": 125.4 },
  { "invoice": "INV-303", "customerId": "C-9", "total": 60 }
]
```

```json title="customers.json" test="lookup" input="customers"
[
  { "id": "C-2", "name": "Nordlicht GmbH", "country": "DE" },
  { "id": "C-7", "name": "Ferreira & Filhos", "country": "PT" }
]
```

```lina title="enrich.lina" test="lookup"
output application/json
var byId = indexBy(customers, (customer) -> customer.id)
---
payload map (invoice) -> {
  invoice: invoice.invoice,
  total: invoice.total,
  customer: byId[invoice.customerId].name ?? "unknown",
  country: byId[invoice.customerId].country
}
```

```json title="Output" test="lookup" output
[
  {
    "invoice": "INV-301",
    "total": 480,
    "customer": "Ferreira & Filhos",
    "country": "PT"
  },
  {
    "invoice": "INV-302",
    "total": 125.4,
    "customer": "Nordlicht GmbH",
    "country": "DE"
  },
  {
    "invoice": "INV-303",
    "total": 60,
    "customer": "unknown",
    "country": null
  }
]
```

Run it with one `-i` per input:

```sh
lina run -f enrich.lina -i payload=invoices.json -i customers=customers.json
```

## How it works

- Every `-i name=file` binds a file to a name the script can use, just like `payload`.
- `indexBy` builds an object keyed by the value the lambda returns, so each lookup is a single selector instead of a search through the array.
- Selecting a key that is not there gives `null`, and so does selecting a field of `null`. `?? "unknown"` replaces the missing name.

## Variations

### Join with the standard library

`leftJoin` pairs each left item with its matching right items and keeps left items without a match. Each result has the left item under `l` and the right item, when there is one, under `r`:

```json title="invoices.json" test="leftjoin" input
[
  { "invoice": "INV-301", "customerId": "C-7" },
  { "invoice": "INV-303", "customerId": "C-9" }
]
```

```json title="customers.json" test="leftjoin" input="customers"
[{ "id": "C-7", "name": "Ferreira & Filhos" }]
```

```lina title="leftjoin.lina" test="leftjoin"
output application/json
---
leftJoin(payload, customers, (invoice) -> invoice.customerId, (customer) -> customer.id)
  map (pair) -> { invoice: pair.l.invoice, customer: pair.r.name }
```

```json title="Output" test="leftjoin" output
[
  {
    "invoice": "INV-301",
    "customer": "Ferreira & Filhos"
  },
  {
    "invoice": "INV-303",
    "customer": null
  }
]
```

Use `join` to keep only matched pairs and `outerJoin` to also keep right items without a match.

## Related

- [Selectors](/lina/guide/selectors/) and [null handling](/lina/guide/null-handling/)
- [`leftJoin`](/lina/reference/stdlib/lina-core-arrays/#leftjoin) and [`join`](/lina/reference/stdlib/lina-core-arrays/#join)
- [Command line](/lina/tools/cli/) for binding several inputs
