---
module: lina::core::Objects
---

The module lists, tests, splits and merges the entries of objects. Entry
callbacks receive the value first and the key second, and must declare
both parameters. The key is a `Key`, not a `String`, but it equals a
string of its name: `key == "tax"` compares a key with a name.

Unlike most functions, `divideBy`, `entrySet`, `keySet`, `nameSet`,
`takeWhile` and `valueSet` fail for `null`.

# Functions

## `divideBy`

Splits `items` into consecutive objects of `amount` entries each and
returns them in an array. The last object holds the remaining entries and
may be smaller. The `amount` must be a whole number of at least 1, as for
`Arrays::divideBy`; a fractional amount or one below 1 is an error.
An empty object gives `[]`. Repeated keys are kept.

### Parameters

| Name | Description |
| --- | --- |
| `items` | The object to split. |
| `amount` | How many entries each part holds. |

### Examples

Split the fields of a record into pairs.

```lina
import Objects from "lina::core::Objects"
---
Objects.divideBy({ sku: "A1", qty: 2, price: 9.5 }, 2)
```

```json output
[
  {
    "sku": "A1",
    "qty": 2
  },
  {
    "price": 9.5
  }
]
```

A larger amount keeps every entry in one object.

```lina
import Objects from "lina::core::Objects"
---
Objects.divideBy({ sku: "A1", qty: 2, price: 9.5 }, 5)
```

```json output
[
  {
    "sku": "A1",
    "qty": 2,
    "price": 9.5
  }
]
```

## `entrySet`

Returns the entries of `obj` as an array of `{ key, value, attributes }`
objects, in the order of the object. `key` is the entry's key, `value` its
value and `attributes` an object of the key's attributes, which is empty
for keys without attributes, as in JSON. Repeated keys give one entry
each. An empty object gives `[]`.

### Parameters

| Name | Description |
| --- | --- |
| `obj` | The object whose entries to list. |

### Examples

List the fields of an order line.

```lina
entrySet({ sku: "A1", qty: 2 })
```

```json output
[
  {
    "key": "sku",
    "value": "A1",
    "attributes": {}
  },
  {
    "key": "qty",
    "value": 2,
    "attributes": {}
  }
]
```

Attributes, as on XML elements, appear in `attributes`.

```xml input
<price currency="EUR">10.50</price>
```

```lina
output application/json
---
entrySet(payload)
```

```json output
[
  {
    "key": "price",
    "value": "10.50",
    "attributes": {
      "currency": "EUR"
    }
  }
]
```

## `everyEntry`

Returns `true` when the condition returns `true` for every entry of
`object`. It stops at the first entry that fails. An empty object and
`null` both give `true`.

### Parameters

| Name | Description |
| --- | --- |
| `object` | The object to test, or `null`. |
| `condition` | Called with the value and the key of each entry. |

### Examples

Check that every amount of an invoice is positive.

```lina
everyEntry({ net: 10, tax: 2, shipping: 4 }, (value, key) -> value > 0)
```

```json output
true
```

Use the key to skip a field. The key must be converted to a string before
it is compared.

```lina
everyEntry({ id: "INV-1", net: 10, tax: 0 }, (value, key) -> (key as String) == "id" || value > 0)
```

```json output
false
```

## `keySet`

Returns the keys of `obj` as an array of `Key` values, in order. A key
keeps its namespace and its attributes, so `.@name` selects an attribute of
a key. In JSON output a key is written as its name. Repeated keys appear
once each time they occur. Use `nameSet` for plain strings.

### Parameters

| Name | Description |
| --- | --- |
| `obj` | The object whose keys to list. |

### Examples

List the field names of an order line.

```lina
keySet({ sku: "A1", qty: 2 })
```

```json output
[
  "sku",
  "qty"
]
```

A key keeps its attributes.

```lina
keySet({ price @(currency: "EUR"): 10.5 })[0].@currency
```

```json output
"EUR"
```

## `mergeWith`

Returns the entries of `source` whose keys `with` does not have, followed
by all entries of `with`. A field present in both thus takes the value of
`with` and moves to the position it has there. The merge is shallow: a
nested object in `with` replaces the nested object in `source` as a whole.
Every `source` entry with a replaced key is dropped, including repeated
ones.

When either argument is `null`, the result is the other object; two `null`
arguments fail. A key of `with` without a namespace replaces `source` keys
of that name in any namespace; a key with a namespace replaces only keys in
the same namespace.

### Parameters

| Name | Description |
| --- | --- |
| `source` | The object to start from, or `null`. |
| `with` | The object whose entries win, or `null`. |

### Examples

Apply an update to an order line.

```lina
mergeWith({ sku: "A1", qty: 1, note: "rush" }, { qty: 3, gift: true })
```

```json output
{
  "sku": "A1",
  "note": "rush",
  "qty": 3,
  "gift": true
}
```

Nested objects are replaced, not merged.

```lina
mergeWith({ customer: { name: "Ana", tier: "gold" } }, { customer: { name: "Ana Diaz" } })
```

```json output
{
  "customer": {
    "name": "Ana Diaz"
  }
}
```

A `null` side is ignored.

```lina
mergeWith(null, { qty: 3 })
```

```json output
{
  "qty": 3
}
```

## `nameSet`

Returns the names of the keys of `obj` as an array of strings, in order.
Namespaces and attributes are dropped, and repeated keys appear once each
time they occur. Unlike the keys from `keySet`, the names compare equal to
strings.

### Parameters

| Name | Description |
| --- | --- |
| `obj` | The object whose key names to list. |

### Examples

List the field names of an order line.

```lina
nameSet({ sku: "A1", qty: 2 })
```

```json output
[
  "sku",
  "qty"
]
```

Repeated XML elements give repeated names, without their namespace.

```xml input
<order xmlns:s="http://example.com/shop">
  <s:line>A1</s:line>
  <s:line>B2</s:line>
  <total>12</total>
</order>
```

```lina
output application/json
---
nameSet(payload.order)
```

```json output
[
  "line",
  "line",
  "total"
]
```

The names are strings, so they compare equal to a string.

```lina
nameSet({ sku: "A1", qty: 2 }) contains "qty"
```

```json output
true
```

## `someEntry`

Returns `true` when the condition returns `true` for at least one entry of
`obj`. It stops at the first match. An empty object and `null` both give
`false`.

### Parameters

| Name | Description |
| --- | --- |
| `obj` | The object to test, or `null`. |
| `condition` | Called with the value and the key of each entry. |

### Examples

Check whether any amount of an invoice is zero.

```lina
someEntry({ net: 10, tax: 0 }, (value, key) -> value == 0)
```

```json output
true
```

Check whether a customer record has a field named `email`.

```lina
someEntry({ id: "c-7", email: "ana@example.com" }, (value, key) -> (key as String) == "email")
```

```json output
true
```

A `null` object gives `false`.

```lina
someEntry(null, (value, key) -> value == 0)
```

```json output
false
```

## `takeWhile`

Returns an object with the entries from the start of `obj` as long as the
condition returns `true`, and stops at the first entry that fails. Later
entries that pass are not included. An empty object gives `{}`; `null`
fails.

`takeWhile` is also a function of `lina::core::Arrays`. Called without a
module, the one that fits the first argument is used; call it as
`Objects.takeWhile` to be explicit.

### Parameters

| Name | Description |
| --- | --- |
| `obj` | The object. |
| `condition` | Called with the value and the key of each leading entry. |

### Examples

Keep the leading entries below 5.

```lina
import Objects from "lina::core::Objects"
---
Objects.takeWhile({ a: 1, b: 2, c: 9, d: 1 }, (value, key) -> value < 5)
```

```json output
{
  "a": 1,
  "b": 2
}
```

Keep the header fields of an order, up to the first array.

```lina
import Objects from "lina::core::Objects"
---
Objects.takeWhile(
  { id: "o-1", status: "paid", lines: [{ sku: "A1" }], total: 9 },
  (value, key) -> typeOf(value) != Array
)
```

```json output
{
  "id": "o-1",
  "status": "paid"
}
```

## `valueSet`

Returns the values of `obj` as an array, in order. Values of repeated keys
appear once each, and `null` values are kept. Keys and attributes are
dropped.

### Parameters

| Name | Description |
| --- | --- |
| `obj` | The object whose values to list. |

### Examples

List the values of an order line.

```lina
valueSet({ sku: "A1", qty: 2 })
```

```json output
[
  "A1",
  2
]
```

Add up the amounts of an invoice.

```lina
sum(valueSet({ net: 10, tax: 1.9, shipping: 4.5 }))
```

```json output
16.4
```
