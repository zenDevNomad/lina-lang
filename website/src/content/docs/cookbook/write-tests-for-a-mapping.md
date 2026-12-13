---
title: Write tests for a mapping
description: Move mapping rules into a module and test them with lina::Test and lina unit, including coverage for CI.
sidebar:
  order: 13
---

## Problem

A shipping-cost mapping has a few business rules that keep changing. You want tests that pin each rule down and run in CI, without preparing whole input files for every case.

## Solution

Put the rules in a module, use the module from the mapping, and test the module's functions directly.

The module, `shipping.lina`:

```lina title="shipping.lina" test="map" file="shipping.lina"
export var freeFrom = 50
export var shippingCost = (order) ->
  if (order.total >= freeFrom) 0
  else if (order.country == "DE") 4.9
  else 12.5
export var toShipment = (order) -> {
  id: order.id,
  cost: shippingCost(order),
  express: order.express ?? false
}
---
{}
```

The mapping imports it:

```json title="orders.json" test="map" input
[
  { "id": "S-1", "total": 80, "country": "DE" },
  { "id": "S-2", "total": 20, "country": "AT", "express": true }
]
```

```lina title="shipments.lina" test="map"
import shipping from "./shipping.lina"
output application/json
---
payload map (order) -> shipping.toShipment(order)
```

```json title="Output" test="map" output
[
  {
    "id": "S-1",
    "cost": 0,
    "express": false
  },
  {
    "id": "S-2",
    "cost": 12.5,
    "express": true
  }
]
```

The tests, `shipping.test.lina`, call the same functions with small hand-made values:

```lina title="shipping.lina" test="unit" file="shipping.lina"
export var freeFrom = 50
export var shippingCost = (order) ->
  if (order.total >= freeFrom) 0
  else if (order.country == "DE") 4.9
  else 12.5
export var toShipment = (order) -> {
  id: order.id,
  cost: shippingCost(order),
  express: order.express ?? false
}
---
{}
```

```lina title="shipping.test.lina" test="unit" cmd="unit"
import t from "lina::Test"
import shipping from "./shipping.lina"
---
[
  t.test("orders from 50 ship free", () ->
    t.assertEquals(shipping.shippingCost({ total: 50, country: "FR" }), 0)),
  t.test("small domestic orders pay 4.90", () ->
    t.assertEquals(shipping.shippingCost({ total: 20, country: "DE" }), 4.9)),
  t.test("small foreign orders pay 12.50", () ->
    t.assertEquals(shipping.shippingCost({ total: 20, country: "AT" }), 12.5)),
  t.test("express defaults to false", () ->
    t.assertEquals(shipping.toShipment({ id: "S-1", total: 80, country: "DE" }).express, false))
]
```

Run them with `lina unit`, naming test files or directories:

```text
$ lina unit --coverage shipping.test.lina
4 tests in 1 file: 4 passed, 0 failed (0.00s)
coverage: 100.0% of 5 lines
  ./shipping.lina  5/5
```

## How it works

- A module is a script whose header variables other scripts use. `import shipping from "./shipping.lina"` makes them available as `shipping.name`. The module's body is not used when it is imported, so `{}` is enough.
- `lina::Test` provides `test`, which runs a check and records whether it passed, and assertions such as `assertEquals`, `assertNotEquals`, `assert` and `assertFails`.
- A test script's result is a test record, an array of them, or an object grouping them. `lina unit` finds every `*.test.lina` file under the directories you name.
- `--coverage` reports which lines of the imported modules ran; `--lcov FILE` and `--junit FILE` write reports for CI tools.

## When a test fails

Suppose someone changes the second test to expect a domestic rate of 3.90. The failing assertion names the test and shows both values, and `lina unit` exits with code 1:

```text
$ lina unit shipping.test.lina
FAIL shipping.test.lina > small domestic orders pay 3.90: assertion failed: expected 3.9 but got 4.9
4 tests in 1 file: 3 passed, 1 failed (0.00s)
```

## Variations

### Test that bad input fails

`assertFails` passes when the function fails, optionally with a message containing some text. `fail` from `lina::Runtime` raises such an error:

```lina title="checks.test.lina" test="fails" cmd="unit"
import t from "lina::Test"
import Runtime from "lina::Runtime"
var parseQty = (text) -> if (isNumeric(text)) text as Number else Runtime.fail(`not a quantity: ${text}`)
---
[
  t.test("numbers parse", () -> t.assertEquals(parseQty("12"), 12)),
  t.test("words are rejected", () -> t.assertFails(() -> parseQty("many"), "not a quantity"))
]
```

## Related

- [Testing](/lina/tools/testing/)
- [Modules](/lina/guide/modules/)
- [`lina::Test`](/lina/reference/stdlib/lina-test/)
- [Errors and debugging](/lina/guide/errors-and-debugging/)
