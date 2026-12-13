---
module: lina::core::Arrays
---

The module counts, searches, splits and joins arrays. Most functions take a
callback that receives one item and returns a Boolean; only `firstWith`
also passes the index. A callback with another number of parameters is
rejected. Where a signature has a `Null` overload, a `null` array gives
`null`, or a fixed Boolean for `every` and `some`.

# Functions

## `countBy`

Returns how many items of `array` the callback returns `true` for. An empty
array gives `0` and a `null` array gives `null`.

`countBy` takes an array and a callback with exactly one parameter, the
item. It does not accept an object, and it does not pass the index: a
callback such as `(item, index) -> …` fails with "`countBy` cannot take …". To count
the entries of an object, count the values of `valueSet(object)` or
`entrySet(object)` instead.

### Parameters

| Name | Description |
| --- | --- |
| `array` | The array to count in, or `null`. |
| `matchingFunction` | Called with each item; the item counts when it returns `true`. |

### Examples

Count the order lines with a price above 10.

```lina
countBy([5, 12, 30, 8], (price) -> price > 10)
```

```json output
2
```

Count the open invoices of a customer.

```json input
{
  "invoices": [
    { "id": "INV-1", "status": "open" },
    { "id": "INV-2", "status": "paid" },
    { "id": "INV-3", "status": "open" }
  ]
}
```

```lina
output application/json
---
{ open: payload.invoices countBy (invoice) -> invoice.status == "open" }
```

```json output
{
  "open": 2
}
```

To count the entries of an object, count its entries.

```lina
countBy(entrySet({ net: 10, tax: 0, shipping: 5 }), (entry) -> entry.value > 0)
```

```json output
2
```

## `divideBy`

Splits `items` into consecutive arrays of `amount` items each and returns
them in order. The last array holds the remaining items and may be shorter.
The `amount` must be a whole number of at least 1; a fractional amount or
one below 1 is an error. An empty array gives `[]` and a `null` array gives
`null`.

### Parameters

| Name | Description |
| --- | --- |
| `items` | The array to split, or `null`. |
| `amount` | How many items each part holds. |

### Examples

Split SKUs into batches of two.

```lina
import Arrays from "lina::core::Arrays"
---
Arrays.divideBy(["A1", "B2", "C3", "D4", "E5"], 2)
```

```json output
[
  [
    "A1",
    "B2"
  ],
  [
    "C3",
    "D4"
  ],
  [
    "E5"
  ]
]
```

The last part holds what is left.

```lina
import Arrays from "lina::core::Arrays"
---
Arrays.divideBy([1, 2, 3, 4, 5], 3)
```

```json output
[
  [
    1,
    2,
    3
  ],
  [
    4,
    5
  ]
]
```

## `drop`

Returns the items of `array` after the first `n`. A fractional `n` is an
error. An `n` of zero or less returns all items, and an `n` larger
than the array returns `[]`. A `null` array gives `null`.

### Parameters

| Name | Description |
| --- | --- |
| `array` | The array, or `null`. |
| `n` | How many leading items to remove. |

### Examples

Skip the header row of a parsed table.

```lina
drop(["sku", "A1", "B2", "C3"], 1)
```

```json output
[
  "A1",
  "B2",
  "C3"
]
```

Dropping more items than there are gives an empty array.

```lina
drop(["A1", "B2"], 5)
```

```json output
[]
```

## `dropWhile`

Removes items from the start of `array` as long as the condition returns
`true`, and returns the rest, starting with the first item that fails.
Later items that pass are kept. A `null` array gives `null`.

### Parameters

| Name | Description |
| --- | --- |
| `array` | The array, or `null`. |
| `condition` | Called with each leading item; removal stops at the first `false`. |

### Examples

Skip the leading small quantities.

```lina
dropWhile([1, 2, 7, 3], (n) -> n < 5)
```

```json output
[
  7,
  3
]
```

Skip the cancelled orders at the start of a sorted list.

```json input
[
  { "id": "o-1", "status": "cancelled" },
  { "id": "o-2", "status": "paid" },
  { "id": "o-3", "status": "cancelled" }
]
```

```lina
payload dropWhile (order) -> order.status == "cancelled"
```

```json output
[
  {
    "id": "o-2",
    "status": "paid"
  },
  {
    "id": "o-3",
    "status": "cancelled"
  }
]
```

## `every`

Returns `true` when the condition returns `true` for every item of `list`.
It stops at the first item that fails. An empty array and `null` both give
`true`.

### Parameters

| Name | Description |
| --- | --- |
| `list` | The array to test, or `null`. |
| `condition` | Called with each item. |

### Examples

Check that every line has a quantity above 10.

```lina
every([12, 30, 18], (qty) -> qty > 10)
```

```json output
true
```

Check that every order line has a SKU.

```json input
{ "lines": [ { "sku": "A1" }, { "sku": null } ] }
```

```lina
payload.lines every (line) -> line.sku != null
```

```json output
false
```

An empty array passes any condition.

```lina
every([], (qty) -> qty > 10)
```

```json output
true
```

## `firstWith`

Returns the first item of `array` for which the condition returns `true`,
or `null` when there is none. The condition receives the item and its
zero-based index; a callback with only the item also works. It stops at
the first match. A `null` array gives `null`.

### Parameters

| Name | Description |
| --- | --- |
| `array` | The array to search, or `null`. |
| `condition` | Called with each item and its index. |

### Examples

Find the first paid order.

```lina
firstWith([{ id: 1, paid: false }, { id: 2, paid: true }, { id: 3, paid: true }], (order, index) -> order.paid)
```

```json output
{
  "id": 2,
  "paid": true
}
```

Without a match the result is `null`.

```lina
firstWith(["A1", "B2"], (sku) -> sku == "Z9")
```

```json output
null
```

## `indexOf`

Returns the zero-based index of the first item of `array` that equals
`toFind`, or `-1` when no item does. Items are compared with `==`, so
objects and arrays match by content, and values of different types never
match: the number `2` is not found in `["2"]`. `array` must be an array;
`null` fails.

### Parameters

| Name | Description |
| --- | --- |
| `array` | The array to search. |
| `toFind` | The value to look for. |

### Examples

Find the position of a SKU.

```lina
import Arrays from "lina::core::Arrays"
---
Arrays.indexOf(["A1", "B2", "C3", "B2"], "B2")
```

```json output
1
```

Objects match when their fields are equal.

```lina
import Arrays from "lina::core::Arrays"
---
Arrays.indexOf([{ sku: "A1" }, { sku: "B2" }], { sku: "B2" })
```

```json output
1
```

A string does not equal a number with the same digits.

```lina
import Arrays from "lina::core::Arrays"
---
Arrays.indexOf([1, 2, 3], "2")
```

```json output
-1
```

## `indexWhere`

Returns the zero-based index of the first item for which the condition
returns `true`, or `-1` when there is none. An empty array gives `-1` and a
`null` array gives `null`.

### Parameters

| Name | Description |
| --- | --- |
| `array` | The array to search, or `null`. |
| `condition` | Called with each item. |

### Examples

Find the first quantity above 5.

```lina
indexWhere([4, 9, 16], (n) -> n > 5)
```

```json output
1
```

Find the first line that is out of stock; none is.

```lina
indexWhere([{ sku: "A1", stock: 3 }, { sku: "B2", stock: 8 }], (line) -> line.stock == 0)
```

```json output
-1
```

## `join`

Pairs the items of `left` and `right` whose criteria give equal values,
like an inner join. Each match becomes `{ l: leftItem, r: rightItem }`.
The result follows the order of `left`; a left item with several matches
gives one pair per match, in the order of `right`. Items without a match
are left out.

The criteria results are compared as `==` compares them: they must have
the same type, so the number `1` and the string `"1"` do not match. Convert
one side when the keys come with different types (`(o) -> o.customerId as
Number`). A key can be a String, a Number, a Boolean or a date; a criteria
result that is `null`, an array or an object fails. Both arrays are required; `null` fails.

### Parameters

| Name | Description |
| --- | --- |
| `left` | The first array of objects. |
| `right` | The second array of objects. |
| `leftCriteria` | Returns the join key of a left item. |
| `rightCriteria` | Returns the join key of a right item. |

### Examples

Pair customers with their orders. Ben has no order and is left out; Ana has
two. The order file writes customer ids as text, so its criteria converts
them.

```json input
{
  "customers": [ { "id": 1, "name": "Ana" }, { "id": 2, "name": "Ben" } ],
  "orders": [
    { "customerId": "1", "total": 9 },
    { "customerId": "1", "total": 4 },
    { "customerId": "3", "total": 7 }
  ]
}
```

```lina
output application/json
---
join(payload.customers, payload.orders, (c) -> c.id, (o) -> o.customerId as Number)
  map (pair) -> { name: pair.l.name, total: pair.r.total }
```

```json output
[
  {
    "name": "Ana",
    "total": 9
  },
  {
    "name": "Ana",
    "total": 4
  }
]
```

## `leftJoin`

Works like `join`, but keeps every item of `left`. A left item without a
match appears once as `{ l: leftItem }`, without an `r` field, in its place
in the order of `left`. Right items without a match are left out. Both
arrays are required; `null` fails.

### Parameters

| Name | Description |
| --- | --- |
| `left` | The array whose items are all kept. |
| `right` | The array to match against. |
| `leftCriteria` | Returns the join key of a left item. |
| `rightCriteria` | Returns the join key of a right item. |

### Examples

List every customer with their orders; Ben has none.

```json input
{
  "customers": [ { "id": "1", "name": "Ana" }, { "id": "2", "name": "Ben" } ],
  "orders": [ { "customerId": "1", "total": 9 } ]
}
```

```lina
output application/json
---
leftJoin(payload.customers, payload.orders, (c) -> c.id, (o) -> o.customerId)
  map (pair) -> { name: pair.l.name, total: pair.r.total default 0 }
```

```json output
[
  {
    "name": "Ana",
    "total": 9
  },
  {
    "name": "Ben",
    "total": 0
  }
]
```

The unmatched item has no `r` field.

```lina
leftJoin([{ id: "1" }, { id: "2" }], [{ uid: "1", total: 9 }], (u) -> u.id, (o) -> o.uid)
```

```json output
[
  {
    "l": {
      "id": "1"
    },
    "r": {
      "uid": "1",
      "total": 9
    }
  },
  {
    "l": {
      "id": "2"
    }
  }
]
```

## `outerJoin`

Works like `leftJoin`, and then adds every item of `right` that matched no
left item as `{ r: rightItem }`, in the order of `right`. Every item of
both arrays thus appears at least once. Both arrays are required; `null`
fails.

### Parameters

| Name | Description |
| --- | --- |
| `left` | The first array of objects. |
| `right` | The second array of objects. |
| `leftCriteria` | Returns the join key of a left item. |
| `rightCriteria` | Returns the join key of a right item. |

### Examples

Compare the SKUs of a catalog with the SKUs in stock. `B2` is not in stock,
and `C3` is not in the catalog.

```lina
outerJoin(
  [{ sku: "A1" }, { sku: "B2" }],
  [{ sku: "A1", qty: 4 }, { sku: "C3", qty: 1 }],
  (item) -> item.sku,
  (stock) -> stock.sku
)
```

```json output
[
  {
    "l": {
      "sku": "A1"
    },
    "r": {
      "sku": "A1",
      "qty": 4
    }
  },
  {
    "l": {
      "sku": "B2"
    }
  },
  {
    "r": {
      "sku": "C3",
      "qty": 1
    }
  }
]
```

## `partition`

Splits `array` into two arrays and returns them as
`{ success, failure }`: `success` holds the items for which the condition
returns `true` and `failure` the others. Both keep the original order. An
empty array gives two empty arrays and a `null` array gives `null`.

### Parameters

| Name | Description |
| --- | --- |
| `array` | The array to split, or `null`. |
| `condition` | Called with each item. |

### Examples

Separate even from odd quantities.

```lina
partition([3, 8, 1, 10], (n) -> isEven(n))
```

```json output
{
  "success": [
    8,
    10
  ],
  "failure": [
    3,
    1
  ]
}
```

Separate valid from invalid order lines.

```json input
[
  { "sku": "A1", "qty": 2 },
  { "sku": "B2", "qty": 0 },
  { "sku": "C3", "qty": 5 }
]
```

```lina
output application/json
---
payload partition (line) -> line.qty > 0
```

```json output
{
  "success": [
    {
      "sku": "A1",
      "qty": 2
    },
    {
      "sku": "C3",
      "qty": 5
    }
  ],
  "failure": [
    {
      "sku": "B2",
      "qty": 0
    }
  ]
}
```

## `slice`

Returns the items from index `from` up to, but not including, index
`until`. A `from` below zero counts as zero and an `until` past the end
counts as the size of the array. When `from` is not smaller than `until`,
the result is `[]`. The bounds must be whole numbers; a fractional bound
is an error. A `null` array gives `null`.

### Parameters

| Name | Description |
| --- | --- |
| `array` | The array, or `null`. |
| `from` | The index of the first item to include. |
| `until` | The index of the first item to leave out. |

### Examples

Take the second and third SKU.

```lina
slice(["A1", "B2", "C3", "D4"], 1, 3)
```

```json output
[
  "B2",
  "C3"
]
```

Bounds outside the array are limited to it.

```lina
slice(["A1", "B2", "C3", "D4"], -2, 10)
```

```json output
[
  "A1",
  "B2",
  "C3",
  "D4"
]
```

## `some`

Returns `true` when the condition returns `true` for at least one item of
`list`. It stops at the first match. An empty array and `null` both give
`false`.

### Parameters

| Name | Description |
| --- | --- |
| `list` | The array to test, or `null`. |
| `condition` | Called with each item. |

### Examples

Check whether any quantity is odd.

```lina
some([2, 4, 7], (n) -> isOdd(n))
```

```json output
true
```

Check whether an order contains a gift.

```json input
{ "lines": [ { "sku": "A1", "gift": false }, { "sku": "B2", "gift": true } ] }
```

```lina
payload.lines some (line) -> line.gift
```

```json output
true
```

A `null` array gives `false`.

```lina
some(null, (n) -> isOdd(n))
```

```json output
false
```

## `splitAt`

Splits `array` at index `n` and returns `{ l, r }`: `l` holds the items
before the index and `r` the rest. An `n` of zero or less puts every item
in `r`; an `n` past the end puts every item in `l`. A fractional `n` is an
error, so no item lands in both halves. A `null` array gives `null`.

### Parameters

| Name | Description |
| --- | --- |
| `array` | The array, or `null`. |
| `n` | The index of the first item of `r`. |

### Examples

Separate the first SKU from the rest.

```lina
splitAt(["A1", "B2", "C3"], 1)
```

```json output
{
  "l": [
    "A1"
  ],
  "r": [
    "B2",
    "C3"
  ]
}
```

An index past the end leaves `r` empty.

```lina
splitAt(["A1", "B2"], 5)
```

```json output
{
  "l": [
    "A1",
    "B2"
  ],
  "r": []
}
```

## `splitWhere`

Splits `array` before the first item for which the condition returns
`true` and returns `{ l, r }`: `l` holds the items before that item and `r`
holds that item and everything after it. When no item matches, there is
nothing to split before: `l` holds every item and `r` is empty, as with
`splitAt` past the end. A `null` array gives `null`.

### Parameters

| Name | Description |
| --- | --- |
| `array` | The array, or `null`. |
| `condition` | Called with each item until it returns `true`. |

### Examples

Split before the first quantity above 5.

```lina
splitWhere([1, 2, 9, 3], (n) -> n > 5)
```

```json output
{
  "l": [
    1,
    2
  ],
  "r": [
    9,
    3
  ]
}
```

When nothing matches, every item is in `l`.

```lina
splitWhere([1, 2, 3], (n) -> n > 5)
```

```json output
{
  "l": [
    1,
    2,
    3
  ],
  "r": []
}
```

## `sumBy`

Returns the sum of the numbers that `numberSelector` returns for the items.
The sum is exact decimal arithmetic, so `0.1 + 0.2` gives `0.3`. The
selector must return a Number: text such as `"19.99"` from a CSV file
fails, so convert it in the selector (`(line) -> line.price as Number`).
`null` or any other value fails too. An empty array gives
`0` and a `null` array gives `null`.

### Parameters

| Name | Description |
| --- | --- |
| `array` | The array, or `null`. |
| `numberSelector` | Returns the number to add for an item. |

### Examples

Add up the line prices.

```lina
sumBy([{ price: 19.99 }, { price: 5.01 }], (line) -> line.price)
```

```json output
25
```

Add up the line totals of a CSV file, whose cells are strings, converted with `as Number`.

```csv input
sku,price,qty
A1,19.99,2
B2,5.50,1
```

```lina
payload sumBy (line) -> (line.price as Number) * (line.qty as Number)
```

```json output
45.48
```

An empty array sums to zero.

```lina
sumBy([], (line) -> line.price)
```

```json output
0
```

## `take`

Returns the first `n` items of `array`. A fractional `n` is an error. An
`n` of zero or less gives `[]`, and an `n` larger than the array returns
all items. A `null` array gives `null`.

### Parameters

| Name | Description |
| --- | --- |
| `array` | The array, or `null`. |
| `n` | How many leading items to keep. |

### Examples

Keep the first two SKUs.

```lina
take(["A1", "B2", "C3"], 2)
```

```json output
[
  "A1",
  "B2"
]
```

Keep the three most expensive products.

```lina
take([12, 40, 7, 25] orderBy (price) -> -price, 3)
```

```json output
[
  40,
  25,
  12
]
```

## `takeWhile`

Returns the items from the start of `array` as long as the condition
returns `true`, and stops at the first item that fails. Later items that
pass are not included. An empty array gives `[]`, and `Arrays.takeWhile`
with a `null` array gives `null`.

### Parameters

| Name | Description |
| --- | --- |
| `array` | The array, or `null`. |
| `condition` | Called with each leading item; the result ends at the first `false`. |

### Examples

Keep the leading small quantities.

```lina
import Arrays from "lina::core::Arrays"
---
Arrays.takeWhile([1, 2, 7, 3], (n) -> n < 5)
```

```json output
[
  1,
  2
]
```

Keep the orders up to the first one that is not paid.

```lina
import Arrays from "lina::core::Arrays"
---
Arrays.takeWhile(
  [{ id: "o-1", paid: true }, { id: "o-2", paid: false }, { id: "o-3", paid: true }],
  (order) -> order.paid
)
```

```json output
[
  {
    "id": "o-1",
    "paid": true
  }
]
```
