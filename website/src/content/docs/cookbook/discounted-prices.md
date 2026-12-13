---
title: Apply a discount to each order line
description: Join orders with customer tiers, calculate exact prices in a shared module, write a CSV report and test the rounding rules.
sidebar:
  order: 19
---

## Problem

A tea shop gives gold customers 10% off. Finance wants one spreadsheet row per item, with two decimal places. Three bags of tea at 11.25 each cost 33.75 before the discount. Should the spreadsheet show 30.37 or 30.38?

## Solution

Keep the price as an exact decimal until the last step. The pricing module returns 30.375 from `netTotal`. Only `money` rounds it for display.

```lina title="lib/pricing.lina" test="report unit" file="lib/pricing.lina"
export var discountRate = (tier) -> if (tier == "gold") 0.1 else 0
export var lineTotal = (line) -> line.qty * line.unitPrice
export var netTotal = (line, tier) -> lineTotal(line) * (1 - discountRate(tier))
export var money = (amount) -> amount as String { format: "0.00" }
```

The shop exports orders as JSON and customer tiers as CSV. In the playground, select the input named `customers` to change someone’s tier. The shared pricing module is in the script panel.

```json title="orders.json" test="report" input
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

```csv title="customers.csv" test="report" input="customers"
id,name,country,tier
C-3,Linnea Berg,SE,gold
C-7,Tomás Ortega,ES,standard
C-9,Aiko Tanaka,JP,standard
```

```lina title="report.lina" test="report"
import pricing from "./lib/pricing.lina"
output application/csv separator=";"
var byId = customers indexBy (customer) -> customer.id
---
payload.orders
  filter ((order) -> order.status != "cancelled")
  flatMap ((order) -> order.lines map ((line) -> {
    order: order.id,
    customer: byId[order.customerId].name,
    sku: line.sku,
    net: pricing.money(pricing.netTotal(line, byId[order.customerId].tier))
  }))
```

```csv title="Output" test="report" output
order;customer;sku;net
SO-1001;Tomás Ortega;TEA-GRN-250;15.00
SO-1001;Tomás Ortega;MUG-STN;14.00
SO-1002;Linnea Berg;TEA-BLK-500;30.38
```

## How it works

The report drops cancelled orders and looks up customers by ID. The inner `map` returns an array of rows for one order. `flatMap` combines those arrays, so an order with two products occupies two rows. The CSV writer uses a semicolon between columns.

To save the spreadsheet locally, put `lib/pricing.lina` alongside the report in its `lib` directory and bind both inputs.

```sh
lina run -f report.lina -i payload=orders.json -i customers=customers.csv -o report.csv
```

## Check the rounding rule

The CLI can exercise the pricing functions directly. Save this test next to `report.lina`. It imports the same module as the report, so the last assertion checks exactly what goes in the spreadsheet.

```lina title="pricing.test.lina" test="unit" cmd="unit"
import t from "lina::Test"
import pricing from "./lib/pricing.lina"
---
[
  t.test("a line total is quantity times unit price", () ->
    t.assertEquals(pricing.lineTotal({ qty: 3, unitPrice: 11.25 }), 33.75)),
  t.test("gold customers get ten percent off", () ->
    t.assertEquals(pricing.netTotal({ qty: 2, unitPrice: 10 }, "gold"), 18)),
  t.test("other tiers pay the full price", () ->
    t.assertEquals(pricing.netTotal({ qty: 2, unitPrice: 10 }, "standard"), 20)),
  t.test("money keeps two decimals", () ->
    t.assertEquals(pricing.money(30.375), "30.38"))
]
```

```sh
lina unit --coverage pricing.test.lina
```

Change the expected amount in the last assertion to `"30.37"` and run the test again. The failure shows the expected and actual strings, including the final digit.

## Related

- [Format numbers and dates](/lina/cookbook/format-numbers-and-dates/)
- [Write tests for a mapping](/lina/cookbook/write-tests-for-a-mapping/)
- [Modules](/lina/guide/modules/)
