---
title: Work with XML namespaces and attributes
description: Read namespaced XML elements and attributes into JSON, and write XML with namespace prefixes and attributes.
sidebar:
  order: 10
---

## Problem

An invoice arrives as namespaced XML, with key data in attributes. You need it as JSON, and you also need to send orders out in a namespaced XML format of your own.

## Solution: read namespaced XML

```xml title="invoice.xml" test="read" input
<?xml version="1.0" encoding="UTF-8"?>
<inv:invoice xmlns:inv="urn:example:invoice" number="2025-0042" currency="EUR">
  <inv:line sku="BOLT-M8" qty="200">0.12</inv:line>
  <inv:line sku="NUT-M8" qty="200">0.05</inv:line>
</inv:invoice>
```

```lina title="invoice.lina" test="read"
ns inv urn:example:invoice
output application/json
---
{
  number: payload.inv#invoice.@number,
  currency: payload.inv#invoice.@currency,
  lines: payload.inv#invoice.*inv#line map (line) -> {
    sku: line.@sku,
    qty: line.@qty as Number,
    unitPrice: line as Number
  }
}
```

```json title="Output" test="read" output
{
  "number": "2025-0042",
  "currency": "EUR",
  "lines": [
    {
      "sku": "BOLT-M8",
      "qty": 200,
      "unitPrice": 0.12
    },
    {
      "sku": "NUT-M8",
      "qty": 200,
      "unitPrice": 0.05
    }
  ]
}
```

## Solution: write namespaced XML

```json title="lines.json" test="write" input
[{ "sku": "BOLT-M8", "qty": 200 }, { "sku": "NUT-M8", "qty": 150 }]
```

```lina title="order.lina" test="write"
ns ord urn:example:orders
output application/xml
---
{
  ord#order @(id: "SO-1001", status: "open"): {
    ord#customer: "Nordlicht GmbH",
    (payload map (line) -> {
      ord#line @(sku: line.sku): line.qty
    })
  }
}
```

```xml title="Output" test="write" output
<?xml version='1.0' encoding='UTF-8'?>
<ord:order xmlns:ord="urn:example:orders" id="SO-1001" status="open">
  <ord:customer>Nordlicht GmbH</ord:customer>
  <ord:line sku="BOLT-M8">200</ord:line>
  <ord:line sku="NUT-M8">150</ord:line>
</ord:order>
```

## How it works

- `ns inv urn:example:invoice` declares a prefix in the header. The prefix in the script does not have to match the one in the document; the namespace URI is what counts.
- `inv#invoice` selects an element in that namespace, `.@number` selects an attribute and `.*inv#line` selects *all* `line` children, not just the first.
- XML attributes and text are strings. Use `as Number` where you need numbers.
- When writing, `key @(name: value): content` gives an element attributes, and `ord#order` writes the element with the prefix and declares the namespace on the root.
- Repeated elements come from a spread: `(payload map …)` adds one `ord:line` element per item.

## Variations

### Select by local name

A plain name matches an element whatever its namespace, which is convenient for quick scripts:

```xml title="invoice.xml" test="local" input
<inv:invoice xmlns:inv="urn:example:invoice" number="2025-0042">
  <inv:line sku="BOLT-M8">0.12</inv:line>
</inv:invoice>
```

```lina title="local.lina" test="local"
output application/json
---
{ number: payload.invoice.@number, skus: payload.invoice.*line map (line) -> line.@sku }
```

```json title="Output" test="local" output
{
  "number": "2025-0042",
  "skus": [
    "BOLT-M8"
  ]
}
```

Declare the namespace when documents mix elements of the same name from different namespaces.

### All attributes at once

`.@` without a name gives every attribute of an element as an object:

```xml title="invoice.xml" test="attrs" input
<invoice number="2025-0042" currency="EUR" status="paid"/>
```

```lina title="attrs.lina" test="attrs"
output application/json
---
payload.invoice.@
```

```json title="Output" test="attrs" output
{
  "number": "2025-0042",
  "currency": "EUR",
  "status": "paid"
}
```

### Export nested orders

A warehouse expects one XML document with a separate `so:order` for each active order. The order export contains the customer ID. The names and country codes come from a CSV file.

```json title="orders.json" test="xml" input
{
  "exportedAt": "2026-03-02T08:15:00Z",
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

```csv title="customers.csv" test="xml" input="customers"
id,name,country,tier
C-3,Linnea Berg,SE,gold
C-7,Tomás Ortega,ES,standard
C-9,Aiko Tanaka,JP,standard
```

```lina title="orders-xml.lina" test="xml"
output application/xml
ns so https://example.com/schemas/sales-orders
var byId = customers indexBy (customer) -> customer.id
---
{
  so#orders @(exported: payload.exportedAt): {
    (payload.orders
      filter ((order) -> order.status != "cancelled")
      map ((order) -> {
        so#order @(id: order.id, status: order.status): {
          so#customer @(country: byId[order.customerId].country): byId[order.customerId].name,
          (order.lines map ((line) -> {
            so#line @(sku: line.sku, qty: line.qty): line.qty * line.unitPrice
          }))
        }
      }))
  }
}
```

```xml title="Output" test="xml" output
<?xml version='1.0' encoding='UTF-8'?>
<so:orders xmlns:so="https://example.com/schemas/sales-orders" exported="2026-03-02T08:15:00Z">
  <so:order id="SO-1001" status="shipped">
    <so:customer country="ES">Tomás Ortega</so:customer>
    <so:line sku="TEA-GRN-250" qty="2">15</so:line>
    <so:line sku="MUG-STN" qty="1">14</so:line>
  </so:order>
  <so:order id="SO-1002" status="open">
    <so:customer country="SE">Linnea Berg</so:customer>
    <so:line sku="TEA-BLK-500" qty="3">33.75</so:line>
  </so:order>
</so:orders>
```

The single key `so#orders` gives the document one root. The expression in parentheses spreads the keys from each mapped object into its parent. Those objects all have the key `so#order`, so they become sibling elements. The inner map does the same for `so#line`. One mug and two bags of tea share an order, which is why the first `so:order` contains two lines.

Use `@(…)` for attributes such as `sku` and `qty`. The number after the colon becomes the element’s text. Try adding a second mug and look at both `qty` and the line total.

## Related

- [XML format](/lina/formats/xml/) for reader and writer options
- [Selectors](/lina/guide/selectors/)
- [Script structure](/lina/guide/script-structure/) for the `ns` directive
