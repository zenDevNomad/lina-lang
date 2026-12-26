---
title: Variables and functions
description: Name values with var, write lambdas, and transform collections with map, filter, reduce and the other operators.
sidebar:
  order: 5
---

## Variables

`var name = expression` in the header gives a value a name. A variable is visible in the whole script, in the body and in every other `var`, whatever the order in which they are written. It cannot be reassigned, and declaring a name twice is error `LC001`, except for [functions with several definitions](#several-definitions-of-one-function).

```lina test="vars"
output application/json
var vatRate = 0.2
var net = payload.lines map (line) -> line.qty * line.price
var gross = sum(net) * (1 + vatRate)
---
{ net: sum(net), gross: gross }
```

```json title="cart.json" test="vars" input
{ "lines": [{ "qty": 2, "price": 10 }, { "qty": 1, "price": 5 }] }
```

```json title="Output" test="vars" output
{
  "net": 25,
  "gross": 30
}
```

An optional type after the name documents the value and lets the checker verify it: `var limit: Number = 100`. See [Types and schemas](/lina/guide/types-and-schemas/).

## Lambdas

A lambda is a function written inline: parameters in parentheses, `->`, and the body. A lambda with one parameter can drop the parentheses, as in `n -> n * 2`. Store a lambda in a `var` to get a named function:

```lina test="lambdas"
output application/json
var gross = (net: Number): Number -> net * 1.2
var code = (text, width = 6) -> leftPad(text, width, "0")
var factorial = (n) -> if (n <= 1) 1 else n * factorial(n - 1)
---
{
  gross: gross(100),
  code: code("42"),
  shortCode: code("42", 3),
  factorial: factorial(5)
}
```

```json title="Output" test="lambdas" output
{
  "gross": 120,
  "code": "000042",
  "shortCode": "042",
  "factorial": 120
}
```

- Parameters and the result may carry types: `(net: Number): Number -> …`.
- A parameter may have a default value, used when the caller leaves it out: `(text, width = 6) -> …`.
- A function can call itself, as `factorial` does.

A function type is written `(Number) -> Number`, or `(String, Number) -> String` for two parameters: `var apply: (Number) -> Number = (n) -> n + 1`.

## Transforming collections

Most of a typical script is a chain of collection operators. Each takes a collection on its left and a lambda on its right and returns a new collection.

| Operator | Lambda receives | Result |
| --- | --- | --- |
| `map` | item, index | An array of the lambda's results |
| `filter` | item, index | The items for which the lambda is `true` |
| `flatMap` | item, index | The lambda's arrays, joined into one |
| `reduce` | item, accumulator | One value, built item by item |
| `groupBy` | item, index | An object from each key to the items with that key |
| `orderBy` | item, index | The items sorted by the lambda's result |
| `distinctBy` | item, index | The items with duplicates (by the lambda's result) removed |
| `some`, `every` | item | `true` when the lambda holds for any or all items |
| `find` | item | The first item for which the lambda is `true`, or `null` |
| `mapObject` | value, key | A new object from the lambda's objects |
| `filterObject` | value, key | The fields for which the lambda is `true` |

```lina test="collections"
output application/json
---
{
  labels: payload map (item, index) -> `${index + 1}. ${item.name}`,
  inStock: payload filter (item) -> item.stock > 0,
  cheapestFirst: (payload orderBy (item) -> item.price).name,
  stockTotal: payload reduce ((item, total = 0) -> total + item.stock),
  anyOut: payload some (item) -> item.stock == 0
}
```

```json title="products.json" test="collections" input
[
  { "name": "Desk lamp", "price": 39, "stock": 4 },
  { "name": "Cable", "price": 7.5, "stock": 0 },
  { "name": "Stand", "price": 24, "stock": 11 }
]
```

```json title="Output" test="collections" output
{
  "labels": [
    "1. Desk lamp",
    "2. Cable",
    "3. Stand"
  ],
  "inStock": [
    {
      "name": "Desk lamp",
      "price": 39,
      "stock": 4
    },
    {
      "name": "Stand",
      "price": 24,
      "stock": 11
    }
  ],
  "cheapestFirst": [
    "Cable",
    "Stand",
    "Desk lamp"
  ],
  "stockTotal": 15,
  "anyOut": true
}
```

The accumulator of `reduce` takes its start value from its default: `(item, total = 0) -> …`. Without a default, the first item is the start value.

`groupBy`, `orderBy` and the operators for objects are shown in [Objects and arrays](/lina/guide/objects-and-arrays/).

When you chain several operators, wrap each lambda in parentheses so that its body ends where you expect; see [Lambdas reach to the right](/lina/guide/operators/#lambdas-reach-to-the-right).

### Shorthand lambdas with `$`

A lambda that only reads its parameters can be written without naming them. On the right of a collection operator, `$` is the item, `$$` the index (the accumulator for `reduce`, the key for `mapObject`, `filterObject` and `pluck`) and `$$$` the third parameter (the index for `mapObject`, `filterObject` and `pluck`). Lina turns the operand into a lambda with as many parameters as the operator's function takes:

```lina test="dollar-collections"
output application/json
---
{
  names: payload map $.name,
  labels: payload map "$($$ + 1). $($.name)",
  inStock: (payload filter $.stock > 0).name,
  cheapestFirst: (payload orderBy $.price).name,
  stockTotal: payload map $.stock reduce ($$ + $),
  rows: payload map { name: upper($.name), row: $$ },
  zeros: [1, 2, 3] map (n) -> 0
}
```

```json title="products.json" test="dollar-collections" input
[
  { "name": "Desk lamp", "price": 39, "stock": 4 },
  { "name": "Cable", "price": 7.5, "stock": 0 },
  { "name": "Stand", "price": 24, "stock": 11 }
]
```

```json title="Output" test="dollar-collections" output
{
  "names": [
    "Desk lamp",
    "Cable",
    "Stand"
  ],
  "labels": [
    "1. Desk lamp",
    "2. Cable",
    "3. Stand"
  ],
  "inStock": [
    "Desk lamp",
    "Stand"
  ],
  "cheapestFirst": [
    "Cable",
    "Stand",
    "Desk lamp"
  ],
  "stockTotal": 15,
  "rows": [
    {
      "name": "DESK LAMP",
      "row": 0
    },
    {
      "name": "CABLE",
      "row": 1
    },
    {
      "name": "STAND",
      "row": 2
    }
  ],
  "zeros": [
    0,
    0,
    0
  ]
}
```

The rules:

- The operand becomes a lambda when it uses `$`, `$$` or `$$$` anywhere, inside calls, objects and string interpolations too.
- An operand that can never be a function and does not use `$`, such as a literal, an array, an object or the result of an operator, is an error (`LC024`): `[1, 2, 3] map 0` does not compile. To get the same value for every item, write the function: `[1, 2, 3] map (n) -> 0`. The one exception is the replacement of `replace … with`, which is text or a function: `text replace "-" with "+"`.
- A name is passed as it is: `xs map double` calls the function `double` for each item. An explicit lambda also stays as written.
- This applies to the transform operators and to infix calls of functions that take a function, such as `pluck`, `then`, `sumBy` or `maxBy`. A prefix call such as `map(xs, (x) -> x + 1)` always needs a lambda, and so does `find`.
- Your own function takes shorthand too when its second parameter has a function type; the type tells Lina how many parameters to give the lambda.
- Without braces, a single `key: value` field is an object operand: `payload mapObject (upper($$)): $` builds each field with a computed key.

```lina test="dollar-functions"
output application/json
var applyTwice = (value, fn: (Number) -> Number) -> fn(fn(value))
---
{
  twice: 3 applyTwice $ * 10,
  next: 1 then $ + 1,
  upperKeys: { pens: 40, pads: 0 } mapObject (upper($$)): $,
  keys: { pens: 40, pads: 0 } pluck $$
}
```

```json title="Output" test="dollar-functions" output
{
  "twice": 300,
  "next": 2,
  "upperKeys": {
    "PENS": 40,
    "PADS": 0
  },
  "keys": [
    "pens",
    "pads"
  ]
}
```

Prefer `$` for short, one-step lambdas. Name the parameters when the body is long, when lambdas nest (an inner `$` hides the outer one), or when a name makes the intent clearer.

## Calling functions infix

Any function of two arguments can be written between them: `a f b` means `f(a, b)`. `map` and `filter` are functions called this way too:

```lina test="infix"
output application/json
---
{
  joined: ["red", "green", "blue"] joinBy ", ",
  parts: "2024-03-01" splitBy "-",
  called: joinBy(["a", "b"], "+")
}
```

```json title="Output" test="infix" output
{
  "joined": "red, green, blue",
  "parts": [
    "2024",
    "03",
    "01"
  ],
  "called": "a+b"
}
```

A few names are also operators. `with` and `match` call the functions of those names when no `{` follows them (`x with { … }` is an [update](/lina/guide/objects-and-arrays/), `match (x) { … }` a [match](/lina/guide/conditionals-and-matching/)), and `find` is the collection operator when a function follows it and the standard library function otherwise:

```lina test="infix-words"
output application/json
---
{
  replaced: "2024-03-01" replace /-/ with "/",
  groups: "AB-12" match /([A-Z]+)-(\d+)/,
  firstLong: ["fig", "pear", "banana"] find (word) -> sizeOf(word) > 4,
  indexes: "banana" find "an"
}
```

```json title="Output" test="infix-words" output
{
  "replaced": "2024/03/01",
  "groups": [
    "AB-12",
    "AB",
    "12"
  ],
  "firstLong": "banana",
  "indexes": [
    1,
    3
  ]
}
```

When the right operand of `find` is a name or a call, whether it is a function is decided when the script runs.

The standard library is listed in the [reference](/lina/reference/stdlib/). Its most common functions, such as `upper`, `sum`, `sizeOf` and `joinBy`, are available in every script without an import.

## Local names with `do`

A `do` block declares names that exist only inside it. It holds `var`, `type`, `import` and `ns` declarations as the header does, then `---` and the body. Here each order line gets a name for its amount, computed once and used twice:

```json title="lines.json" test="scope-local" input
[{ "sku": "PEN-01", "qty": 3, "price": 2 }, { "sku": "INK-07", "qty": 1, "price": 9 }]
```

```lina test="scope-local"
output application/json indent=false
---
payload map (line) -> do {
  var amount = line.qty * line.price
  ---
  { sku: line.sku, amount: amount, large: amount > 5 }
}
```

```json title="Output" test="scope-local" output
[{"sku":"PEN-01","amount":6,"large":true},{"sku":"INK-07","amount":9,"large":true}]
```

The block's names shadow outer names with the same spelling, and the outer names are unchanged after the block. A `var` bound to a lambda is a local function: it can call itself and the other functions of the block, so a recursive helper can stay next to the only place it is used:

```lina test="scope-do-functions"
output application/json indent=false
var rate = 10
---
{
  inside: do {
    var rate = 2
    var factorial = (n) -> if (n <= 1) 1 else n * factorial(n - 1)
    var isEven = (n) -> if (n == 0) true else isOdd(n - 1)
    var isOdd = (n) -> if (n == 0) false else isEven(n - 1)
    ---
    [factorial(4) * rate, isEven(10)]
  },
  outside: rate
}
```

```json title="Output" test="scope-do-functions" output
{"inside":[48,true],"outside":10}
```

`do` starts a block only when `{` follows, so a variable named `do` still works. `input` and `output` belong in the header and are an error inside a block.

## Scope and name resolution

When the body uses a plain name such as `total` or `upper`, Lina looks for it in this order and takes the first match:

1. A lambda parameter, a name bound by a `match` pattern, or a declaration of an enclosing `do` block. The innermost one wins.
2. A top-level `var` of the script.
3. An imported name.
4. A standard library function that needs no import.
5. A declared `type`, or a namespace prefix declared with `ns`.
6. An input, in the script being run.

A `var` named like a library function, such as `joinBy`, therefore replaces that function in the whole script. An imported module has its own names and does not see those of the script that imports it; see [What a module sees](/lina/guide/modules/#what-a-module-sees).

The full rules are in [Name resolution](/lina/reference/spec/static/#static.modules.names) in the specification.

### Local names shadow outer ones

Lambda parameters and pattern bindings exist only inside their lambda or [`match`](/lina/guide/conditionals-and-matching/#match) case, and the declarations of a `do` block only inside the block. A local name hides a top-level `var` or a standard library function with the same name, and the outer name is unchanged outside:

```lina test="scope-shadow"
output application/json indent=false
var rate = 0.2
var item = "outer"
---
{
  fromParameter: [100, 200] map (rate) -> rate * 2,
  fromPattern: match ({ item: "inner" }) { { item } -> item },
  sumAsParameter: [1, 2] map (sum) -> sum + 1,
  outside: [rate, item]
}
```

```json title="Output" test="scope-shadow" output
{"fromParameter":[200,400],"fromPattern":"inner","sumAsParameter":[2,3],"outside":[0.2,"outer"]}
```

### Unresolved names are inputs

A name that matches nothing else is taken to be an input. In an imported module it is an error. `lina run` binds inputs by name, so a script can read `order` and `region` without declaring them:

```json title="order.json" test="scope-inputs" input="order"
{ "id": 7 }
```

```json title="region.json" test="scope-inputs" input="region"
"north"
```

```lina test="scope-inputs"
output application/json indent=false
---
{ id: order.id, region: region }
```

```json title="Output" test="scope-inputs" output
{"id":7,"region":"north"}
```

If the run does not supply the input, the script fails when it runs:

```lina test="scope-missing"
output application/json
---
{ id: order.id }
```

```text test="scope-missing" error
error[LR004]: `order` is not defined
```

A misspelled variable name therefore shows up as a missing input. To find such typos before a run, declare every input other than `payload` with `input` and use `lina analyze`. Unlike `lina check`, it reports a name that is neither declared nor `payload`:

```text
$ lina analyze report.lina
error[LC003]: `order` is not defined
```

## Several definitions of one function

Declare the same name more than once, each time with a lambda, and the declarations form one function with several definitions. A call runs the first definition that takes its arguments: their number, then the declared parameter types. Arguments are not converted to fit a definition, and the call fails when no definition takes them.

```lina test="overloads"
output application/json
var describe = (value: String) -> "text: " ++ value
var describe = (value: Number, unit) -> `${value} ${unit}`
var describe = (value) -> "something else"
---
{
  text: describe("box"),
  measure: describe(12, "cm"),
  other: describe(true)
}
```

```json title="Output" test="overloads" output
{
  "text": "text: box",
  "measure": "12 cm",
  "other": "something else"
}
```

This works in the header and in a `do` block. Each declaration must bind the name directly to a lambda, without a type after the name. Types on the lambda's parameters and result are fine. Any other second declaration of a name is error `LC001`.

## Annotations

An annotation stands before a `var` and says something about the declaration, as `@Name` or `@Name(argument = value)`.

`@TailRec` asks the compiler to check that a function calls itself only as the last step of each branch. Such a function can recurse deeply without using more stack space. If it does anything else with the result of calling itself, or never calls itself, the compiler reports `LC016`.

```lina test="tailrec"
output application/json
@TailRec
var sumTo = (n, total = 0) -> if (n == 0) total else sumTo(n - 1, total + n)
---
sumTo(100000)
```

```json title="Output" test="tailrec" output
5000050000
```

```lina test="tailrec-error"
@TailRec
var factorial = (n) -> if (n <= 1) 1 else n * factorial(n - 1)
---
factorial(5)
```

```text test="tailrec-error" error
error[LC016]: `factorial` is marked `@TailRec` but calls itself outside a tail position
```

The other annotations document a declaration and change nothing when it runs:

- `@Since(version = "1.2")`: the version that added it.
- `@Deprecated(since = "2.0", replacement = "total")`: the version that deprecated it and, optionally, what to use instead.
- `@Experimental`: it may still change.

An unknown annotation or a wrong argument is an error. You can declare annotations of your own with `annotation`; see [Header declarations](/lina/reference/spec/syntax/#syntax.header) in the specification.

## Next steps

- [Conditionals and pattern matching](/lina/guide/conditionals-and-matching/).
- [Objects and arrays](/lina/guide/objects-and-arrays/): more ways to reshape collections.
- [Modules](/lina/guide/modules/): share functions between scripts.
