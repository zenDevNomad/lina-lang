---
module: lina::Test
---

The module provides the assertions and the `test` function that unit tests
are written with. A test script imports it, calls `test` once per test and
returns the records; `lina unit` runs such scripts and reports the results.
[Testing](/lina/tools/testing/) shows the whole workflow.

Every assertion returns `true` when it holds and fails otherwise, with an
error whose message starts with `assertion failed`. Inside `test`, the
failure marks that one test as failed; outside, it ends the script.

# Functions

## `assert`

Returns `true` when `condition` is `true`, and fails otherwise. The failure
message is `assertion failed`, followed by `message` when one is given.

`condition` must be a Boolean: `null` or any other value is an error of
its own, not a failed assertion.

### Parameters

| Name | Description |
| --- | --- |
| `condition` | The condition that must hold. |
| `message` | Text added to the failure message. Defaults to `""`. |

### Examples

A condition that holds returns `true`.

```lina
import Test from "lina::Test"
---
Test.assert(sizeOf(["A1", "B2"]) == 2)
```

```json output
true
```

A condition that fails ends the script, with the message after
`assertion failed`.

```lina
import Test from "lina::Test"
var total = -5
---
Test.assert(total > 0, "total must be positive")
```

```text error
assertion failed: total must be positive
```

## `assertEquals`

Returns `true` when `actual` equals `expected` as `==` compares them, and
fails otherwise. The failure message shows both values, the expected one
first, and starts with `message` when one is given. `message` must be a
String also when the values are equal: `assertEquals(1, 1, 2)` fails.

Numbers compare by value, so `1` equals `1.0`. Values of different types
are never equal: the number `1` does not equal the string `"1"`. Objects
are equal only with the same keys in the same order.

### Parameters

| Name | Description |
| --- | --- |
| `actual` | The value the code produced. |
| `expected` | The value it should equal. |
| `message` | Text added to the failure message. Defaults to `""`. |

### Examples

Equal values return `true`.

```lina
import Test from "lina::Test"
---
Test.assertEquals(upper("ok"), "OK")
```

```json output
true
```

A difference shows the expected and the actual value.

```lina
import Test from "lina::Test"
---
Test.assertEquals({ sku: "A1", qty: 2 }, { sku: "A1", qty: 3 })
```

```text error
assertion failed: expected {sku: "A1", qty: 3} but got {sku: "A1", qty: 2}
```

The same fields in another order do not count as equal.

```lina
import Test from "lina::Test"
---
Test.test("key order", () -> Test.assertEquals({ a: 1, b: 2 }, { b: 2, a: 1 }))
```

```json output
{
  "name": "key order",
  "passed": false,
  "message": "assertion failed: expected {b: 2, a: 1} but got {a: 1, b: 2}"
}
```

## `assertFails`

Calls `delegate` without arguments and expects it to fail. When it fails
with a message that contains `contains`, `assertFails` returns that
message, so a test can check it further. When `contains` is empty, any
failure passes.

The assertion fails when the call returns a value, or when the message does
not contain `contains`. Exceeded limits and timeouts are not caught: they
still end the run, and so does a `delegate` that needs arguments, which
fails with `TypeMismatch` instead of being called.

### Parameters

| Name | Description |
| --- | --- |
| `delegate` | The function to call, without parameters. |
| `contains` | Text the failure message must contain. Defaults to `""`, which accepts any failure. |

### Examples

The returned value is the message of the failure.

```lina
import Test from "lina::Test"
---
Test.assertFails(() -> 1 / 0, "zero")
```

```json output
"division by zero"
```

Without `contains`, any failure passes.

```lina
import Test from "lina::Test"
---
Test.assertFails(() -> "abc" as Number)
```

```json output
"cannot convert String `\"abc\"` to Number"
```

A call that succeeds fails the assertion.

```lina
import Test from "lina::Test"
---
Test.assertFails(() -> 10 / 4)
```

```text error
assertion failed: expected a failure but got 2.5
```

## `assertNotEquals`

Returns `true` when `actual` differs from `unexpected` as `==` compares
them, and fails otherwise. The failure message shows the unexpected value
and starts with `message` when one is given, which must be a String also
when the assertion holds. Values of different types always differ.

### Parameters

| Name | Description |
| --- | --- |
| `actual` | The value the code produced. |
| `unexpected` | The value it must not equal. |
| `message` | Text added to the failure message. Defaults to `""`. |

### Examples

Different values return `true`.

```lina
import Test from "lina::Test"
---
Test.assertNotEquals("A1", "B2")
```

```json output
true
```

A number never equals a string.

```lina
import Test from "lina::Test"
---
Test.assertNotEquals(1, "1")
```

```json output
true
```

Equal values fail, with the message first.

```lina
import Test from "lina::Test"
---
Test.assertNotEquals("A1", "A1", "SKU must change")
```

```text error
assertion failed: SKU must change: expected a value other than "A1"
```

## `test`

Runs `body` without arguments and returns a record of the result:
`{ name, passed, message }`. When the body returns, `passed` is `true` and
`message` is `null`; the returned value itself does not matter, so a body
that returns `false` still passes. When the body fails, `passed` is `false`
and `message` holds the error message.

A failure inside the body does not end the script, so one script can hold
many tests. Exceeded limits and timeouts are not caught: they still end the
run, and so does a `body` that needs arguments, which fails with
`TypeMismatch` instead of being reported as a failed test.

### Parameters

| Name | Description |
| --- | --- |
| `name` | The name of the test, shown in reports. |
| `body` | The function that runs the test, without parameters. |

### Examples

A passing test.

```lina
import Test from "lina::Test"
---
Test.test("adds", () -> Test.assertEquals(1 + 1, 2))
```

```json output
{
  "name": "adds",
  "passed": true,
  "message": null
}
```

A failing assertion is reported in the record.

```lina
import Test from "lina::Test"
---
Test.test("line total", () -> Test.assertEquals(19.99 * 2, 39.99))
```

```json output
{
  "name": "line total",
  "passed": false,
  "message": "assertion failed: expected 39.99 but got 39.98"
}
```

Any error counts as a failure, not only assertions. A body that returns
`false` passes, since only failures count.

```lina
import Test from "lina::Test"
---
[
  Test.test("parses quantity", () -> "two" as Number),
  Test.test("returns false", () -> false)
]
```

```json output
[
  {
    "name": "parses quantity",
    "passed": false,
    "message": "cannot convert String `\"two\"` to Number"
  },
  {
    "name": "returns false",
    "passed": true,
    "message": null
  }
]
```
