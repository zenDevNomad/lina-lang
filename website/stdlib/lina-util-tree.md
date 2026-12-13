---
module: lina::util::Tree
---

The module walks over nested objects and arrays and passes each node to a
callback together with its path from the root. Callbacks take two
parameters, `(value, path)`; a callback with one parameter fails. A path is
an array of path elements, described under [Types](#types).
`asExpressionString` writes a path as a selector, such as
`.order.lines[0].sku`.

Attributes, such as those of XML elements, count as nodes. The path of an
attribute is the path of the entry whose key holds it, followed by an
`Attribute` element. The module also exports the kind names as the
constants `OBJECT_TYPE`, `ARRAY_TYPE` and `ATTRIBUTE_TYPE`.

# Functions

## `asExpressionString`

Returns the selector expression for `path`. An `Object` element is written
`.name`, an `Attribute` element `.@name` and an `Array` element `[index]`.
Namespaces are left out. A name that is an identifier is written as it
is; any other, such as one with a space or a dash, is quoted, as in
`."unit price"`, so the result reads back as a selector. An empty path gives `""`. `null` and
anything that is not a path fail.

### Parameters

| Name | Description |
| --- | --- |
| `path` | The path to write. |

### Examples

Write a path built with `lina::util::Values`.

```lina
import Tree from "lina::util::Tree"
import Values from "lina::util::Values"
---
Tree.asExpressionString([Values.field("order"), Values.field("lines"), Values.index(0), Values.attr("sku")])
```

```json output
".order.lines[0].@sku"
```

Show where each leaf of an order sits.

```lina
import Tree from "lina::util::Tree"
---
Tree.mapLeafValues({ order: { id: "o-1", lines: [{ sku: "A1", qty: 2 }] } }, (value, path) -> Tree.asExpressionString(path))
```

```json output
{
  "order": {
    "id": ".order.id",
    "lines": [
      {
        "sku": ".order.lines[0].sku",
        "qty": ".order.lines[0].qty"
      }
    ]
  }
}
```

## `filterArrayLeafs`

Returns `value` without the array items that are leaves and fail the
criteria. Only array items that are not objects or arrays are tested.
Nested arrays and objects are kept, also when they become empty, and their
contents are filtered too. Object entries and attributes are never removed.
A value that is not an object or an array is returned unchanged.

### Parameters

| Name | Description |
| --- | --- |
| `value` | The value to filter. |
| `criteria` | Called with each leaf array item and its path; the item stays when it returns `true`. |

### Examples

Remove the zero prices. The zero quantity in an object entry stays.

```lina
import Tree from "lina::util::Tree"
---
Tree.filterArrayLeafs({ prices: [5, 0, 12], line: { qty: 0 } }, (value, path) -> value != 0)
```

```json output
{
  "prices": [
    5,
    12
  ],
  "line": {
    "qty": 0
  }
}
```

Remove empty tags from every product.

```json input
[
  { "sku": "A1", "tags": ["new", ""] },
  { "sku": "B2", "tags": ["", "sale"] }
]
```

```lina
import Tree from "lina::util::Tree"
output application/json
---
Tree.filterArrayLeafs(payload, (value, path) -> value != "")
```

```json output
[
  {
    "sku": "A1",
    "tags": [
      "new"
    ]
  },
  {
    "sku": "B2",
    "tags": [
      "sale"
    ]
  }
]
```

## `filterObjectLeafs`

Returns `value` without the object entries whose value is a leaf and fails
the criteria, and without the attributes that fail it. Entries that hold
objects or arrays are kept, also when they become empty, and their
contents are filtered too. Array items are never removed. A value that is
not an object or an array is returned unchanged.

### Parameters

| Name | Description |
| --- | --- |
| `value` | The value to filter. |
| `criteria` | Called with each leaf entry value or attribute value and its path; it stays when the criteria returns `true`. |

### Examples

Remove the empty fields of a customer record. The empty string in the
array stays.

```lina
import Tree from "lina::util::Tree"
---
Tree.filterObjectLeafs(
  { id: "c-7", note: "", address: { city: "Lyon", line2: "" }, tags: ["", "vip"] },
  (value, path) -> value != ""
)
```

```json output
{
  "id": "c-7",
  "address": {
    "city": "Lyon"
  },
  "tags": [
    "",
    "vip"
  ]
}
```

Remove the `null` fields of the lines of an order.

```json input
{ "id": "o-1", "lines": [ { "sku": "A1", "gift": null }, { "sku": "B2", "gift": true } ] }
```

```lina
import Tree from "lina::util::Tree"
output application/json
---
Tree.filterObjectLeafs(payload, (value, path) -> value != null)
```

```json output
{
  "id": "o-1",
  "lines": [
    {
      "sku": "A1"
    },
    {
      "sku": "B2",
      "gift": true
    }
  ]
}
```

## `filterTree`

Returns `value` without every node for which the criteria returns `false`.
Every node below the root is tested, containers and leaves alike: when an
object entry or an array item fails, it is removed with everything inside
it. Attributes are tested too. The root itself is never tested, so a value
that is not an object or an array is returned unchanged.

### Parameters

| Name | Description |
| --- | --- |
| `value` | The value to filter. |
| `criteria` | Called with each node and its path; the node stays when it returns `true`. |

### Examples

Remove every `null` field at any depth.

```lina
import Tree from "lina::util::Tree"
---
Tree.filterTree(
  { id: "o-1", note: null, customer: { name: "Ana", phone: null }, lines: [{ sku: "A1", gift: null }] },
  (value, path) -> value != null
)
```

```json output
{
  "id": "o-1",
  "customer": {
    "name": "Ana"
  },
  "lines": [
    {
      "sku": "A1"
    }
  ]
}
```

Remove every `internal` object, wherever it is, with its contents.

```json input
{
  "id": "o-1",
  "internal": { "cost": 4 },
  "lines": [ { "sku": "A1", "internal": { "cost": 2 } } ]
}
```

```lina
import Tree from "lina::util::Tree"
output application/json
---
Tree.filterTree(payload, (value, path) -> !(Tree.isObjectType(path) && path[-1].selector == "internal"))
```

```json output
{
  "id": "o-1",
  "lines": [
    {
      "sku": "A1"
    }
  ]
}
```

Remove an attribute by its value.

```lina
import Tree from "lina::util::Tree"
output application/xml
---
Tree.filterTree({ price @(currency: "EUR", note: ""): 10 }, (value, path) -> value != "")
```

```xml output
<?xml version='1.0' encoding='UTF-8'?>
<price currency="EUR">10</price>
```

## `isArrayType`

Returns `true` when the last element of `path` selects an array item, that
is, its `kind` is `"Array"`. An empty path, or a last element that is not a
valid path element, gives `false`. `null` fails.

### Parameters

| Name | Description |
| --- | --- |
| `path` | The path to test. |

### Examples

Test a path that ends at an array item.

```lina
import Tree from "lina::util::Tree"
import Values from "lina::util::Values"
---
Tree.isArrayType([Values.field("lines"), Values.index(0)])
```

```json output
true
```

Upper-case only the strings that are array items.

```lina
import Tree from "lina::util::Tree"
---
Tree.mapLeafValues({ sku: "a1", tags: ["new", "sale"] }, (value, path) -> if (Tree.isArrayType(path)) upper(value) else value)
```

```json output
{
  "sku": "a1",
  "tags": [
    "NEW",
    "SALE"
  ]
}
```

## `isAttributeType`

Returns `true` when the last element of `path` selects an attribute, that
is, its `kind` is `"Attribute"`. An empty path, or a last element that is
not a valid path element, gives `false`. `null` fails.

### Parameters

| Name | Description |
| --- | --- |
| `path` | The path to test. |

### Examples

Test a path that ends at an attribute.

```lina
import Tree from "lina::util::Tree"
import Values from "lina::util::Values"
---
Tree.isAttributeType([Values.field("price"), Values.attr("currency")])
```

```json output
true
```

Upper-case the attribute values of an XML document and leave the text
alone.

```xml input
<order><price currency="eur">ten</price></order>
```

```lina
import Tree from "lina::util::Tree"
output application/xml
---
Tree.mapLeafValues(payload, (value, path) -> if (Tree.isAttributeType(path)) upper(value) else value)
```

```xml output
<?xml version='1.0' encoding='UTF-8'?>
<order>
  <price currency="EUR">ten</price>
</order>
```

## `isObjectType`

Returns `true` when the last element of `path` selects an object entry,
that is, its `kind` is `"Object"`. An empty path, or a last element that
is not a valid path element, gives `false`. `null` fails.

### Parameters

| Name | Description |
| --- | --- |
| `path` | The path to test. |

### Examples

Test a path that ends at an object entry.

```lina
import Tree from "lina::util::Tree"
import Values from "lina::util::Values"
---
Tree.isObjectType([Values.field("order"), Values.field("sku")])
```

```json output
true
```

The empty path of the root has no last element.

```lina
import Tree from "lina::util::Tree"
---
Tree.isObjectType([])
```

```json output
false
```

## `mapLeafValues`

Returns `value` with every leaf replaced by what the callback returns, and
keeps the structure: keys, attributes, array positions and empty
containers stay as they are. A leaf is any value that is not an object or
an array, including `null`. Attribute values count as leaves and are
passed with their attribute path. When `value` itself is a leaf, the
callback is called once with an empty path.

### Parameters

| Name | Description |
| --- | --- |
| `value` | The value to map. |
| `callback` | Called with each leaf and its path; returns the new leaf. |

### Examples

Trim every string, at any depth, and leave other values alone.

```lina
import Tree from "lina::util::Tree"
---
Tree.mapLeafValues({ sku: " a1 ", tags: [" new ", "sale"], qty: 2 }, (value, path) -> if (typeOf(value) == String) trim(value) else value)
```

```json output
{
  "sku": "a1",
  "tags": [
    "new",
    "sale"
  ],
  "qty": 2
}
```

Round every price in an order, wherever it is.

```json input
{ "lines": [ { "sku": "A1", "price": 19.987 }, { "sku": "B2", "price": 5.5 } ], "shipping": { "price": 4.499 } }
```

```lina
import Tree from "lina::util::Tree"
output application/json
---
Tree.mapLeafValues(payload, (value, path) -> if (path[-1].selector == "price") round(value * 100) / 100 else value)
```

```json output
{
  "lines": [
    {
      "sku": "A1",
      "price": 19.99
    },
    {
      "sku": "B2",
      "price": 5.5
    }
  ],
  "shipping": {
    "price": 4.5
  }
}
```

## `nodeExists`

Returns `true` when the criteria returns `true` for some node below the
root of `value`, containers and leaves alike. It stops at the first match.
The root itself is not tested, so an empty object or array gives `false`.
When `value` is a leaf, such as a string or `null`, the criteria is called
once for it with an empty path.

The attributes of a key are tested after its value and the nodes below
it. Only the first attribute gets an `Attribute` path
element; the others get `Object` elements, as if they were the entries of
an object, so a test on the path kind finds only the first.

### Parameters

| Name | Description |
| --- | --- |
| `value` | The value to search. |
| `criteria` | Called with each node and its path. |

### Examples

Check whether an order has a line with a quantity of zero.

```lina
import Tree from "lina::util::Tree"
---
Tree.nodeExists({ order: { lines: [{ sku: "A1", qty: 2 }, { sku: "B2", qty: 0 }] } }, (value, path) -> path[-1].selector == "qty" && value == 0)
```

```json output
true
```

Check whether a document holds a refund anywhere.

```json input
{ "order": { "status": "paid", "events": [ { "type": "created" }, { "type": "paid" } ] } }
```

```lina
import Tree from "lina::util::Tree"
---
Tree.nodeExists(payload, (value, path) -> value == "refunded")
```

```json output
false
```

A leaf root is tested itself.

```lina
import Tree from "lina::util::Tree"
---
Tree.nodeExists("paid", (value, path) -> value == "paid")
```

```json output
true
```

# Types

## `PathElement`

```text
type PathElement = { kind: String, selector: Any, namespace?: Namespace | Null }
```

One step of a path. `kind` is `"Object"` for an object entry, `"Array"`
for an array item or `"Attribute"` for an attribute; the constants
`OBJECT_TYPE`, `ARRAY_TYPE` and `ATTRIBUTE_TYPE` hold these names.
`selector` is the key or attribute name as a string, or the zero-based
position as a number. `namespace` is the namespace of the key or
attribute, or `null` when it has none.

The paths this module passes to callbacks always have all three fields.
The functions `field`, `index` and `attr` of
[`lina::util::Values`](/lina/reference/stdlib/lina-util-values/) build path
elements; a literal such as `{ kind: "Object", selector: "sku" }` works too.

## `Path`

```text
type Path = Array<PathElement>
```

The path from the root of a value to one of its nodes, one element per
step. The root has the empty path `[]`. For the `sku` of the first line of
an order, the path is the elements for `order`, `lines`, `0` and `sku`.
`path[-1]` is the element of the node itself.
