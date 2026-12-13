---
module: lina::util::Values
---

The module changes values deep inside a structure without rebuilding it by
hand. `update` replaces what one path selects, and `mask` replaces every
leaf with a given name at any depth. Both return a function that takes the
new value. `with` is a word with a meaning of its own in Lina, so complete
the call with `Core.with` from `lina::Core`:
`Core.with(Values.update(order, "qty"), 3)`. The new value is either a
plain value or a function of the old value.

`field`, `index` and `attr` build the path elements that `update` and
`mask` accept. The path element shape is described under
[`lina::util::Tree`](/lina/reference/stdlib/lina-util-tree/#types).

# Functions

## `attr`

Returns a path element that selects an attribute, such as the `currency`
of `<price currency="EUR">`. The element is
`{ kind: "Attribute", namespace, selector }`. With one argument the
namespace is `null`, which matches the attribute in any namespace. With two
arguments the first is a namespace declared with `ns`, or `null`. The name
must be text; a number or `null` as the name fails.

### Parameters

| Name | Description |
| --- | --- |
| `name` | The attribute name. |
| `namespace` | The namespace of the attribute, or `null` for any namespace. |

### Examples

Build an attribute path element.

```lina
import Values from "lina::util::Values"
---
Values.attr("currency")
```

```json output
{
  "kind": "Attribute",
  "namespace": null,
  "selector": "currency"
}
```

Replace the currency attribute of a price.

```xml input
<order><price currency="EUR" vat="19">10.50</price></order>
```

```lina
import Values from "lina::util::Values"
import Core from "lina::Core"
output application/xml
---
Core.with(Values.update(payload, ["order", "price", Values.attr("currency")]), "USD")
```

```xml output
<?xml version='1.0' encoding='UTF-8'?>
<order>
  <price currency="USD" vat="19">10.50</price>
</order>
```

## `field`

Returns a path element that selects an object entry by key, as
`{ kind: "Object", namespace, selector }`. With one argument the namespace
is `null`, which matches the key in any namespace. With two arguments the
first is a namespace declared with `ns`, or `null`; the element then
matches only keys in that namespace. A number as the name is turned into
text, so `field(12)` selects the key `"12"`; `null` as the name fails.

A plain string in a path does the same as `field` with one argument, so
`field` is needed mainly for namespaces.

### Parameters

| Name | Description |
| --- | --- |
| `name` | The key name. |
| `namespace` | The namespace of the key, or `null` for any namespace. |

### Examples

Build a field path element.

```lina
import Values from "lina::util::Values"
---
Values.field("price")
```

```json output
{
  "kind": "Object",
  "namespace": null,
  "selector": "price"
}
```

Update only the price in the shop namespace. A plain `"price"` would also
change the price in the tax namespace.

```xml input
<order xmlns:s="http://example.com/shop" xmlns:t="http://example.com/tax">
  <s:price>10</s:price>
  <t:price>2</t:price>
</order>
```

```lina
import Values from "lina::util::Values"
import Core from "lina::Core"
ns s http://example.com/shop
output application/xml
---
Core.with(Values.update(payload, ["order", Values.field(s, "price")]), "12")
```

```xml output
<?xml version='1.0' encoding='UTF-8'?>
<order>
  <s:price xmlns:s="http://example.com/shop">12</s:price>
  <t:price xmlns:t="http://example.com/tax">2</t:price>
</order>
```

## `index`

Returns a path element that selects an array item by its zero-based
position, as `{ kind: "Array", namespace: null, selector }`. The position must
be a whole number: a fraction fails, and so do text (write `"2" as Number`)
and `null`. A negative position counts from the end in `update`, so `-1`
is the last item. A plain number in a path does the same as `index`.

### Parameters

| Name | Description |
| --- | --- |
| `index` | The position of the item, from 0. |

### Examples

Build an index path element.

```lina
import Values from "lina::util::Values"
---
Values.index(2)
```

```json output
{
  "kind": "Array",
  "namespace": null,
  "selector": 2
}
```

Change the quantity of the second order line.

```lina
import Values from "lina::util::Values"
import Core from "lina::Core"
---
Core.with(
  Values.update([{ sku: "A1", qty: 1 }, { sku: "B2", qty: 4 }], [Values.index(1), "qty"]),
  10
)
```

```json output
[
  {
    "sku": "A1",
    "qty": 1
  },
  {
    "sku": "B2",
    "qty": 10
  }
]
```

## `mask`

Returns a function that replaces every leaf of `value` whose last path
element matches `selector`, at any depth, and keeps everything else. Pass
the new value with `Core.with`. It may be a plain value or a function
`(oldValue, path) -> newValue`, which receives the old leaf and its full
path.

The selector is a key name (a string), an array position (a number), or a
path element from `field`, `index` or `attr`. A string matches keys in any
namespace. Only leaves are replaced: when the selected key holds an object
or an array, `mask` goes inside it and the key itself stays. An array as
the selector fails; a selector of another type matches nothing. A `null`
value gives `null`.

### Parameters

| Name | Description |
| --- | --- |
| `value` | The value to mask. |
| `selector` | A key name, an array position or a path element. |

### Examples

Hide every card number, at any depth.

```json input
{
  "customer": { "name": "Ana", "card": "4111 1111 1111 1111" },
  "payments": [ { "card": "5500 0000 0000 0004", "amount": 20 } ]
}
```

```lina
import Values from "lina::util::Values"
import Core from "lina::Core"
output application/json
---
Core.with(Values.mask(payload, "card"), "****")
```

```json output
{
  "customer": {
    "name": "Ana",
    "card": "****"
  },
  "payments": [
    {
      "card": "****",
      "amount": 20
    }
  ]
}
```

A function receives the old value and can keep part of it.

```lina
import Values from "lina::util::Values"
import Core from "lina::Core"
---
Core.with(
  Values.mask({ customer: { card: "4111111111111111" } }, "card"),
  (old, path) -> "****" ++ old[-4 to -1]
)
```

```json output
{
  "customer": {
    "card": "****1111"
  }
}
```

A key that holds an object is not replaced; only leaves are.

```lina
import Values from "lina::util::Values"
import Core from "lina::Core"
---
Core.with(Values.mask({ card: { number: "4111", cvc: "123" } }, "card"), "****")
```

```json output
{
  "card": {
    "number": "4111",
    "cvc": "123"
  }
}
```

## `update`

Returns a function that replaces the value at `path` in `value`. Pass the
new value with `Core.with`. It may be a plain value or a function
`(oldValue, index) -> newValue`, where `index` is the position of the
replaced entry in its object or array.

The path is a single step or an array of steps. A step is a key name (a
string), an array position (a number, negative counting from the end, as
`[-1]` does in the `update` operator), or a path element from `field`,
`index` or `attr`. A key step matches every entry with that key, so
repeated keys all change. A key step applied to an array applies to each of
its items. A path that selects nothing, such as a missing key or a position
past the end, returns `value` unchanged; `update` does not add entries. A
`null` value gives `null`, and a value that is not an object, an array or
`null` fails.

### Parameters

| Name | Description |
| --- | --- |
| `value` | The object or array to change, or `null`. |
| `path` | A step, or an array of steps from the root. |

### Examples

Set the quantity of an order line.

```lina
import Values from "lina::util::Values"
import Core from "lina::Core"
---
Core.with(Values.update({ sku: "A1", qty: 1 }, "qty"), 3)
```

```json output
{
  "sku": "A1",
  "qty": 3
}
```

Double the quantity of the second line of an order with a function.

```json input
{ "order": { "lines": [ { "sku": "A1", "qty": 1 }, { "sku": "B2", "qty": 4 } ] } }
```

```lina
import Values from "lina::util::Values"
import Core from "lina::Core"
output application/json
---
Core.with(Values.update(payload, ["order", "lines", 1, "qty"]), (old, index) -> old * 2)
```

```json output
{
  "order": {
    "lines": [
      {
        "sku": "A1",
        "qty": 1
      },
      {
        "sku": "B2",
        "qty": 8
      }
    ]
  }
}
```

A key step on an array changes every item.

```lina
import Values from "lina::util::Values"
import Core from "lina::Core"
---
Core.with(Values.update([{ sku: "A1", price: 10 }, { sku: "B2", price: 4 }], "price"), (old, index) -> old * 1.1)
```

```json output
[
  {
    "sku": "A1",
    "price": 11
  },
  {
    "sku": "B2",
    "price": 4.4
  }
]
```

A missing key leaves the value as it is.

```lina
import Values from "lina::util::Values"
import Core from "lina::Core"
---
Core.with(Values.update({ sku: "A1" }, "qty"), 3)
```

```json output
{
  "sku": "A1"
}
```
