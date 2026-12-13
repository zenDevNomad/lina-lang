---
title: Join two inputs
description: Combine records from two inputs by a shared key, with an index lookup or the join functions of the standard library.
sidebar:
  order: 4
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

`leftJoin` from `lina::core::Arrays` pairs each left item with its matching right items and keeps left items without a match. Each result has the left item under `l` and the right item, when there is one, under `r`:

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

### Join an order once and keep its line items together

A tea shop sends receipts with customer names, item subtotals and an order total. Two purchases by the same person should still produce two receipts. Start from the orders, look up each customer by ID and leave the lines nested.

```json title="orders.json" test="enriched" input
{
  "orders": [
    {
      "id": "SO-1001", "customerId": "C-7", "status": "shipped",
      "lines": [
        { "sku": "TEA-GRN-250", "qty": 2, "unitPrice": 7.5 },
        { "sku": "MUG-STN", "qty": 1, "unitPrice": 14 }
      ]
    },
    {
      "id": "SO-1002", "customerId": "C-3", "status": "open",
      "lines": [{ "sku": "TEA-BLK-500", "qty": 3, "unitPrice": 11.25 }]
    },
    {
      "id": "SO-1003", "customerId": "C-9", "status": "cancelled",
      "lines": [{ "sku": "KTL-GLS", "qty": 1, "unitPrice": 39.9 }]
    }
  ]
}
```

```csv title="customers.csv" test="enriched" input="customers"
id,name,country,tier
C-3,Linnea Berg,SE,gold
C-7,Tomás Ortega,ES,standard
C-9,Aiko Tanaka,JP,standard
```

```lina title="enriched.lina" test="enriched"
output application/json
var byId = customers indexBy (customer) -> customer.id
var lineTotal = (line) -> line.qty * line.unitPrice
---
payload.orders
  filter ((order) -> order.status != "cancelled")
  map ((order) -> {
    id: order.id,
    customer: byId[order.customerId].name,
    country: byId[order.customerId].country,
    lines: order.lines map ((line) -> {
      sku: line.sku,
      total: lineTotal(line)
    }),
    total: sum(order.lines map lineTotal)
  })
```

```json title="Output" test="enriched" output
[
  {
    "id": "SO-1001",
    "customer": "Tomás Ortega",
    "country": "ES",
    "lines": [
      {
        "sku": "TEA-GRN-250",
        "total": 15
      },
      {
        "sku": "MUG-STN",
        "total": 14
      }
    ],
    "total": 29
  },
  {
    "id": "SO-1002",
    "customer": "Linnea Berg",
    "country": "SE",
    "lines": [
      {
        "sku": "TEA-BLK-500",
        "total": 33.75
      }
    ],
    "total": 33.75
  }
]
```

The outer `map` makes one receipt per active order. The inner `map` names the items. Passing `lineTotal` directly to `map` gives `sum` the two amounts 15 and 14 for the first order. Its total is 29, even though the customer appears only once.

Run this example locally by binding both files to the names the script uses.

```sh
lina run -f enriched.lina -i payload=orders.json -i customers=customers.csv
```

## Related

- [Selectors](/lina/guide/selectors/) and [null handling](/lina/guide/null-handling/)
- [`leftJoin`](/lina/reference/stdlib/lina-core-arrays/#leftjoin) and [`join`](/lina/reference/stdlib/lina-core-arrays/#join)
- [Command line](/lina/tools/cli/) for binding several inputs
