---
module: lina::core::Types
---

The module answers questions about type values: what kind of type a value
is, and what its parts are. A type value is a built-in type name such as
`String` or `Date`, a name declared with `type` or `schema` in the header,
or the result of `typeOf(value)`. Types with arguments, such as
`Array<Number>`, are not values on their own: declare them with a name
(`type Nums = Array<Number>`) to pass them to these functions.

When a type value is written to the output, it appears as its name: a
declared type as its own name, a built-in type as `String`, `Array` or
`Object`, and a literal type as the type of its value.

# Functions

## `isAnyType`

Returns `true` when `t` is `Any`, after following aliases, and `false` for
every other type. Only `Any` itself matches: `String` is not `Any`, though
every value fits `Any`. A `null` argument fails, as does any value that is
not a type.

### Parameters

| Name | Description |
| --- | --- |
| `t` | The type to test. |

### Examples

`Any` is the type of anything.

```lina
import Types from "lina::core::Types"
---
Types.isAnyType(Any)
```

```json output
true
```

A more specific type is not `Any`.

```lina
import Types from "lina::core::Types"
---
Types.isAnyType(String)
```

```json output
false
```

## `isArrayType`

Returns `true` when `t` is an array type, after following aliases, and
`false` otherwise. A declared `type Skus = Array<String>` matches, and so
does `typeOf` of any array. `Range` is a type of its own and does not
match. A `null` argument fails.

### Parameters

| Name | Description |
| --- | --- |
| `t` | The type to test. |

### Examples

A declared array type matches.

```lina
import Types from "lina::core::Types"
type Skus = Array<String>
---
Types.isArrayType(Skus)
```

```json output
true
```

The type of an array value matches too.

```lina
import Types from "lina::core::Types"
---
Types.isArrayType(typeOf(["A1", "B7"]))
```

```json output
true
```

`Range` is not an array type.

```lina
import Types from "lina::core::Types"
---
Types.isArrayType(Range)
```

```json output
false
```

## `isBinaryType`

Returns `true` when `t` is `Binary`, after following aliases, and `false`
otherwise. A `null` argument fails.

### Parameters

| Name | Description |
| --- | --- |
| `t` | The type to test. |

### Examples

`Binary` itself matches.

```lina
import Types from "lina::core::Types"
---
Types.isBinaryType(Binary)
```

```json output
true
```

A string converted with `as Binary` has the type `Binary`.

```lina
import Types from "lina::core::Types"
---
Types.isBinaryType(typeOf("INV-1001" as Binary))
```

```json output
true
```

## `isBooleanType`

Returns `true` when `t` is `Boolean`, after following aliases, and `false`
otherwise. A `null` argument fails.

### Parameters

| Name | Description |
| --- | --- |
| `t` | The type to test. |

### Examples

The type of `true` is `Boolean`.

```lina
import Types from "lina::core::Types"
---
Types.isBooleanType(typeOf(true))
```

```json output
true
```

The string `"true"` is a `String`, not a `Boolean`.

```lina
import Types from "lina::core::Types"
---
Types.isBooleanType(typeOf("true"))
```

```json output
false
```

## `isDateTimeType`

Returns `true` when `t` is `DateTime`, a date and time with an offset or
zone, after following aliases, and `false` otherwise. `LocalDateTime` and
`Date` do not match. A `null` argument fails.

### Parameters

| Name | Description |
| --- | --- |
| `t` | The type to test. |

### Examples

A time stamp with an offset is a `DateTime`.

```lina
import Types from "lina::core::Types"
---
Types.isDateTimeType(typeOf("2024-05-03T10:00:00Z" as DateTime))
```

```json output
true
```

`LocalDateTime` is a different type.

```lina
import Types from "lina::core::Types"
---
Types.isDateTimeType(LocalDateTime)
```

```json output
false
```

## `isDateType`

Returns `true` when `t` is `Date`, a calendar day, after following aliases,
and `false` otherwise. `DateTime` does not match. A `null` argument fails.

### Parameters

| Name | Description |
| --- | --- |
| `t` | The type to test. |

### Examples

An alias of `Date` matches.

```lina
import Types from "lina::core::Types"
type DueDate = Date
---
Types.isDateType(DueDate)
```

```json output
true
```

A date and time is not a `Date`.

```lina
import Types from "lina::core::Types"
---
Types.isDateType(typeOf("2024-05-03T10:00:00Z" as DateTime))
```

```json output
false
```

## `isFunctionType`

Returns `true` when `t` is a function type, after following aliases, and
`false` otherwise. Declared function types such as `(Number) -> Number`
match, and so does `typeOf` of a lambda or of a standard library function.
A `null` argument fails.

### Parameters

| Name | Description |
| --- | --- |
| `t` | The type to test. |

### Examples

A declared function type matches.

```lina
import Types from "lina::core::Types"
type Fee = (Number) -> Number
---
Types.isFunctionType(Fee)
```

```json output
true
```

The type of a standard library function matches too.

```lina
import Types from "lina::core::Types"
---
Types.isFunctionType(typeOf(upper))
```

```json output
true
```

## `isIntersectionType`

Returns `true` when `t` is an intersection type, after following aliases,
and `false` otherwise. Intersections are written `A & B`, and they also
come from schemas. An `allOf` of open objects without a wildcard merges
their fields. Other `allOf` compositions become intersections, so each
closed object keeps its own set of permitted fields. A `null` argument fails.

### Parameters

| Name | Description |
| --- | --- |
| `t` | The type to test. |

### Examples

An `allOf` of a string and an enum becomes an intersection.

```json file="tier.schema.json"
{ "allOf": [{ "type": "string" }, { "enum": ["gold", "silver"] }] }
```

```lina
import Types from "lina::core::Types"
schema Tier from "./tier.schema.json" format application/json
---
Types.isIntersectionType(Tier)
```

```json output
true
```

A declared intersection of two object types.

```lina
import Types from "lina::core::Types"
type Product = { name: String } & { price: Number }
---
Types.isIntersectionType(Product)
```

```json output
true
```

A union is not an intersection.

```lina
import Types from "lina::core::Types"
type OrderId = String | Number
---
Types.isIntersectionType(OrderId)
```

```json output
false
```

## `isKeyType`

Returns `true` when `t` is `Key`, the type of an object key, after
following aliases, and `false` otherwise. The keys `keysOf` returns are of
type `Key`, not `String`. A `null` argument fails.

### Parameters

| Name | Description |
| --- | --- |
| `t` | The type to test. |

### Examples

`Key` itself matches.

```lina
import Types from "lina::core::Types"
---
Types.isKeyType(Key)
```

```json output
true
```

The keys of an object are keys.

```lina
import Types from "lina::core::Types"
---
Types.isKeyType(typeOf(keysOf({ sku: "A1" })[0]))
```

```json output
true
```

## `isLiteralType`

Returns `true` when `t` is a literal type, a single string, number or
boolean used as a type, after following aliases, and `false` otherwise. A
union of literals such as `"open" | "paid"` is a union type, not a literal
type. `typeOf("paid")` is `String`, not a literal type. A `null` argument
fails.

### Parameters

| Name | Description |
| --- | --- |
| `t` | The type to test. |

### Examples

A declared literal type matches.

```lina
import Types from "lina::core::Types"
type Paid = "paid"
---
Types.isLiteralType(Paid)
```

```json output
true
```

The members of a union of literals are literal types, the union is not.

```lina
import Types from "lina::core::Types"
type Status = "open" | "paid" | "void"
---
{
  union: Types.isLiteralType(Status),
  member: Types.isLiteralType(Types.unionItems(Status)[0])
}
```

```json output
{
  "union": false,
  "member": true
}
```

## `isLocalDateTimeType`

Returns `true` when `t` is `LocalDateTime`, a date and time without an
offset, after following aliases, and `false` otherwise. A `null` argument
fails.

### Parameters

| Name | Description |
| --- | --- |
| `t` | The type to test. |

### Examples

A time stamp without an offset is a `LocalDateTime`.

```lina
import Types from "lina::core::Types"
---
Types.isLocalDateTimeType(typeOf("2024-05-03T10:00:00" as LocalDateTime))
```

```json output
true
```

`DateTime` is a different type.

```lina
import Types from "lina::core::Types"
---
Types.isLocalDateTimeType(DateTime)
```

```json output
false
```

## `isLocalTimeType`

Returns `true` when `t` is `LocalTime`, a time of day without an offset,
after following aliases, and `false` otherwise. `Time`, which has an
offset, does not match. A `null` argument fails.

### Parameters

| Name | Description |
| --- | --- |
| `t` | The type to test. |

### Examples

A time without an offset is a `LocalTime`.

```lina
import Types from "lina::core::Types"
---
Types.isLocalTimeType(typeOf("10:00:00" as LocalTime))
```

```json output
true
```

A time with an offset is not.

```lina
import Types from "lina::core::Types"
---
Types.isLocalTimeType(typeOf("10:00:00Z" as Time))
```

```json output
false
```

## `isNamespaceType`

Returns `true` when `t` is `Namespace`, the type of an XML namespace
declared with `ns`, after following aliases, and `false` otherwise. A
`null` argument fails.

### Parameters

| Name | Description |
| --- | --- |
| `t` | The type to test. |

### Examples

`Namespace` itself matches.

```lina
import Types from "lina::core::Types"
---
Types.isNamespaceType(Namespace)
```

```json output
true
```

A prefix declared with `ns` is a namespace.

```lina
import Types from "lina::core::Types"
ns inv http://shop.example/invoice
---
Types.isNamespaceType(typeOf(inv))
```

```json output
true
```

## `isNothingType`

Returns `true` when `t` is `Nothing`, the type no value has, after
following aliases, and `false` otherwise. `Null` is not `Nothing`. A `null`
argument fails.

### Parameters

| Name | Description |
| --- | --- |
| `t` | The type to test. |

### Examples

`Nothing` itself matches.

```lina
import Types from "lina::core::Types"
---
Types.isNothingType(Nothing)
```

```json output
true
```

The type of `null` is `Null`, not `Nothing`.

```lina
import Types from "lina::core::Types"
---
Types.isNothingType(typeOf(null))
```

```json output
false
```

## `isNullType`

Returns `true` when `t` is `Null`, after following aliases, and `false`
otherwise. A union that includes `Null`, such as `String | Null`, does not
match. The argument itself must not be `null`: that fails.

### Parameters

| Name | Description |
| --- | --- |
| `t` | The type to test. |

### Examples

The type of `null` is `Null`.

```lina
import Types from "lina::core::Types"
---
Types.isNullType(typeOf(null))
```

```json output
true
```

A type that allows `null` is a union, not `Null`.

```lina
import Types from "lina::core::Types"
type Note = String | Null
---
Types.isNullType(Note)
```

```json output
false
```

## `isNumberType`

Returns `true` when `t` is `Number`, after following aliases, and `false`
otherwise. `Number | Null` is a union and does not match. The type of a
string of digits is `String`. A `null` argument fails.

### Parameters

| Name | Description |
| --- | --- |
| `t` | The type to test. |

### Examples

An alias of `Number` matches.

```lina
import Types from "lina::core::Types"
type Price = Number
---
Types.isNumberType(Price)
```

```json output
true
```

A string of digits is not a number.

```lina
import Types from "lina::core::Types"
---
Types.isNumberType(typeOf("42"))
```

```json output
false
```

A number that may be `null` is a union, not a number.

```lina
import Types from "lina::core::Types"
type Quantity = Number | Null
---
Types.isNumberType(Quantity)
```

```json output
false
```

## `isObjectType`

Returns `true` when `t` is an object type, after following aliases, and
`false` otherwise. Declared object types such as `{ sku: String }` match,
and so does `typeOf` of any object. A `null` argument fails.

### Parameters

| Name | Description |
| --- | --- |
| `t` | The type to test. |

### Examples

The type of an object value matches.

```lina
import Types from "lina::core::Types"
---
Types.isObjectType(typeOf({ sku: "A1" }))
```

```json output
true
```

A declared object type matches, an array type does not.

```lina
import Types from "lina::core::Types"
type Line = { sku: String, qty: Number }
type Lines = Array<Line>
---
{ line: Types.isObjectType(Line), lines: Types.isObjectType(Lines) }
```

```json output
{
  "line": true,
  "lines": false
}
```

## `isPeriodType`

Returns `true` when `t` is `Period`, a duration such as `P30D`, after
following aliases, and `false` otherwise. A `null` argument fails.

### Parameters

| Name | Description |
| --- | --- |
| `t` | The type to test. |

### Examples

A payment term of 30 days is a `Period`.

```lina
import Types from "lina::core::Types"
---
Types.isPeriodType(typeOf("P30D" as Period))
```

```json output
true
```

The text of a period is still a `String`.

```lina
import Types from "lina::core::Types"
---
Types.isPeriodType(typeOf("P30D"))
```

```json output
false
```

## `isRangeType`

Returns `true` when `t` is `Range`, after following aliases, and `false`
otherwise. A range behaves like an array in collection functions, but its
type is `Range` and not an array type. A `null` argument fails.

### Parameters

| Name | Description |
| --- | --- |
| `t` | The type to test. |

### Examples

`Range` itself matches.

```lina
import Types from "lina::core::Types"
---
Types.isRangeType(Range)
```

```json output
true
```

An array type is not a range.

```lina
import Types from "lina::core::Types"
---
Types.isRangeType(typeOf([1, 2, 3]))
```

```json output
false
```

## `isReferenceType`

Returns `true` when `t` refers to another declared type by name, and
`false` otherwise. A declared name used inside another type is a
reference: in `type Lines = Array<Line>`, the item type of `Lines` refers
to `Line`. The declared name itself is not a reference. Unlike the other
predicates, this one does not follow aliases. A `null` argument fails.

### Parameters

| Name | Description |
| --- | --- |
| `t` | The type to test. |

### Examples

The item type of `Lines` refers to the declared type `Line`.

```lina
import Types from "lina::core::Types"
type Line = { sku: String, qty: Number }
type Lines = Array<Line>
---
Types.isReferenceType(Types.arrayItem(Lines))
```

```json output
true
```

The declared type itself is not a reference.

```lina
import Types from "lina::core::Types"
type Line = { sku: String, qty: Number }
---
Types.isReferenceType(Line)
```

```json output
false
```

## `isRegexType`

Returns `true` when `t` is `Regex`, after following aliases, and `false`
otherwise. A `null` argument fails.

### Parameters

| Name | Description |
| --- | --- |
| `t` | The type to test. |

### Examples

`toRegex` returns a `Regex`.

```lina
import Types from "lina::core::Types"
---
Types.isRegexType(typeOf(toRegex("INV-[0-9]+")))
```

```json output
true
```

The pattern as text is a `String`.

```lina
import Types from "lina::core::Types"
---
Types.isRegexType(typeOf("INV-[0-9]+"))
```

```json output
false
```

## `isStringType`

Returns `true` when `t` is `String`, after following aliases, and `false`
otherwise. Aliases of aliases are followed to the end, so
`type PartNumber = Sku` with `type Sku = String` matches. `Key` is a type
of its own and does not match. A `null` argument fails.

### Parameters

| Name | Description |
| --- | --- |
| `t` | The type to test. |

### Examples

An alias of an alias of `String` matches.

```lina
import Types from "lina::core::Types"
type Sku = String
type PartNumber = Sku
---
Types.isStringType(PartNumber)
```

```json output
true
```

An object key is a `Key`, not a `String`.

```lina
import Types from "lina::core::Types"
---
Types.isStringType(typeOf(keysOf({ sku: "A1" })[0]))
```

```json output
false
```

## `isTimeType`

Returns `true` when `t` is `Time`, a time of day with an offset, after
following aliases, and `false` otherwise. `LocalTime` does not match. A
`null` argument fails.

### Parameters

| Name | Description |
| --- | --- |
| `t` | The type to test. |

### Examples

A time with an offset is a `Time`.

```lina
import Types from "lina::core::Types"
---
Types.isTimeType(typeOf("10:00:00Z" as Time))
```

```json output
true
```

`LocalTime` is a different type.

```lina
import Types from "lina::core::Types"
---
Types.isTimeType(LocalTime)
```

```json output
false
```

## `isTimeZoneType`

Returns `true` when `t` is `TimeZone`, after following aliases, and
`false` otherwise. A `null` argument fails.

### Parameters

| Name | Description |
| --- | --- |
| `t` | The type to test. |

### Examples

An offset converted with `as TimeZone` is a `TimeZone`.

```lina
import Types from "lina::core::Types"
---
Types.isTimeZoneType(typeOf("+01:00" as TimeZone))
```

```json output
true
```

A `DateTime` carries a zone but is not a `TimeZone`.

```lina
import Types from "lina::core::Types"
---
Types.isTimeZoneType(DateTime)
```

```json output
false
```

## `isTypeType`

Returns `true` when `t` is `Type`, the type of type values, after
following aliases, and `false` otherwise. A type name such as `String`
stands for that type, so `isTypeType(String)` is `false`; the type of the
value `String` is `Type`, so `isTypeType(typeOf(String))` is `true`. A
`null` argument fails.

### Parameters

| Name | Description |
| --- | --- |
| `t` | The type to test. |

### Examples

`Type` itself matches.

```lina
import Types from "lina::core::Types"
---
Types.isTypeType(Type)
```

```json output
true
```

A type name stands for its type; `typeOf` of it is `Type`.

```lina
import Types from "lina::core::Types"
---
{ name: Types.isTypeType(String), value: Types.isTypeType(typeOf(String)) }
```

```json output
{
  "name": false,
  "value": true
}
```

## `isUnionType`

Returns `true` when `t` is a union type, after following aliases, and
`false` otherwise. A union of literals such as `"open" | "paid"` and a
type that allows `null`, such as `Number | Null`, both match. A `null`
argument fails.

### Parameters

| Name | Description |
| --- | --- |
| `t` | The type to test. |

### Examples

An order ID that is either text or a number is a union.

```lina
import Types from "lina::core::Types"
type OrderId = String | Number
---
Types.isUnionType(OrderId)
```

```json output
true
```

A union of literals is a union too.

```lina
import Types from "lina::core::Types"
type Status = "open" | "paid" | "void"
---
Types.isUnionType(Status)
```

```json output
true
```

A single type is not.

```lina
import Types from "lina::core::Types"
---
Types.isUnionType(String)
```

```json output
false
```

## `isUriType`

Returns `true` when `t` is `Uri`, after following aliases, and `false`
otherwise. A `null` argument fails.

### Parameters

| Name | Description |
| --- | --- |
| `t` | The type to test. |

### Examples

`Uri` itself matches.

```lina
import Types from "lina::core::Types"
---
Types.isUriType(Uri)
```

```json output
true
```

A URL written as text is a `String`.

```lina
import Types from "lina::core::Types"
---
Types.isUriType(typeOf("https://shop.example/orders"))
```

```json output
false
```

## `arrayItem`

Returns the item type of an array type, after following aliases. A
declared name used as the item type is returned as a reference to it, so
its name is kept. `typeOf` of an array value has the item type `Any`,
because a value's type does not record its items. A type that is not an
array fails, and so does a `null` argument.

### Parameters

| Name | Description |
| --- | --- |
| `t` | The array type. |

### Examples

The item type of a declared array type.

```lina
import Types from "lina::core::Types"
type Skus = Array<String>
---
Types.arrayItem(Skus)
```

```json output
"String"
```

A declared item type keeps its name.

```lina
import Types from "lina::core::Types"
type Line = { sku: String, qty: Number }
type Lines = Array<Line>
---
{
  item: Types.arrayItem(Lines),
  isObject: Types.isObjectType(Types.arrayItem(Lines))
}
```

```json output
{
  "item": "Line",
  "isObject": true
}
```

The type of an array value has items of type `Any`.

```lina
import Types from "lina::core::Types"
---
Types.arrayItem(typeOf(["A1", "B7"]))
```

```json output
"Any"
```

## `baseTypeOf`

Returns the type an alias stands for, without its name and metadata.
Aliases of aliases are followed to the end. A type that is not an alias is
returned as it is. A `null` argument fails.

### Parameters

| Name | Description |
| --- | --- |
| `t` | The type to resolve. |

### Examples

An alias of an alias resolves to the built-in type.

```lina
import Types from "lina::core::Types"
type Sku = String
type PartNumber = Sku
---
{ name: Types.nameOf(PartNumber), base: Types.baseTypeOf(PartNumber) }
```

```json output
{
  "name": "PartNumber",
  "base": "String"
}
```

A declared object type resolves to `Object`, the name of every object
type.

```lina
import Types from "lina::core::Types"
type Line = { sku: String, qty: Number }
---
Types.baseTypeOf(Line)
```

```json output
"Object"
```

## `functionParamTypes`

Returns the parameters of a function type, after following aliases, as an
array of objects with `paramType`, `name` and `optional`. Function types
declared with `type` have no parameter names, so they are reported as
`param_0`, `param_1` and so on, and none is optional. The type of a script
function, from `typeOf`, has the real names; a parameter with a default
value is optional, and a parameter without a declared type has the type
`Any`. Standard library functions report no parameters. A type that is
not a function fails, and so does a `null` argument.

### Parameters

| Name | Description |
| --- | --- |
| `t` | The function type. |

### Examples

The type of a lambda reports its names, types and defaults.

```lina
import Types from "lina::core::Types"
var fee = (amount: Number, rate: Number = 0.2): Number -> amount * rate
---
Types.functionParamTypes(typeOf(fee))
```

```json output
[
  {
    "paramType": "Number",
    "name": "amount",
    "optional": false
  },
  {
    "paramType": "Number",
    "name": "rate",
    "optional": true
  }
]
```

A declared function type has positional names.

```lina
import Types from "lina::core::Types"
type Converter = (Number, String) -> Number
---
Types.functionParamTypes(Converter)
```

```json output
[
  {
    "paramType": "Number",
    "name": "param_0",
    "optional": false
  },
  {
    "paramType": "String",
    "name": "param_1",
    "optional": false
  }
]
```

An untyped parameter has the type `Any`.

```lina
import Types from "lina::core::Types"
var label = (order) -> order.id
---
Types.functionParamTypes(typeOf(label))
```

```json output
[
  {
    "paramType": "Any",
    "name": "order",
    "optional": false
  }
]
```

## `functionReturnType`

Returns the return type of a function type, after following aliases, or
`null` when none is declared. A declared function type always has one.
The type of a lambda has one only when the lambda declares it, as in
`(amount: Number): Number -> …`. A type that is not a function fails, and
so does a `null` argument.

### Parameters

| Name | Description |
| --- | --- |
| `t` | The function type. |

### Examples

The return type of a declared function type.

```lina
import Types from "lina::core::Types"
type Formatter = (Number) -> String
---
Types.functionReturnType(Formatter)
```

```json output
"String"
```

A lambda without a declared return type gives `null`.

```lina
import Types from "lina::core::Types"
var withType = (amount: Number): Number -> amount * 1.2
var withoutType = (amount: Number) -> amount * 1.2
---
{
  withType: Types.functionReturnType(typeOf(withType)),
  withoutType: Types.functionReturnType(typeOf(withoutType))
}
```

```json output
{
  "withType": "Number",
  "withoutType": null
}
```

## `intersectionItems`

Returns the members of an intersection type, after following aliases, in
the order they were declared (parentheses only group, so a nested
intersection gives its own members, while an alias stays one member), as written with `&` or read from a schema:
a JSON Schema `allOf` whose parts are not all objects becomes an
intersection. A type that is not an intersection fails
with an error that names `Union` as the expected kind. A `null` argument
fails.

### Parameters

| Name | Description |
| --- | --- |
| `t` | The intersection type. |

### Examples

A tier is a string and one of two codes. The second member is the union
of the codes.

```json file="tier.schema.json"
{ "allOf": [{ "type": "string" }, { "enum": ["gold", "silver"] }] }
```

```lina
import Types from "lina::core::Types"
schema Tier from "./tier.schema.json" format application/json
var parts = Types.intersectionItems(Tier)
---
{
  count: sizeOf(parts),
  first: parts[0],
  codes: Types.unionItems(parts[1]) map (t) -> Types.literalValueOf(t)
}
```

```json output
{
  "count": 2,
  "first": "String",
  "codes": [
    "gold",
    "silver"
  ]
}
```

A type that is not an intersection fails.

```lina
import Types from "lina::core::Types"
---
Types.intersectionItems(String)
```

```text error
error[LR001]: expected an intersection type, got the type `String`
```

## `literalValueOf`

Returns the value of a literal type, after following aliases: a string,
number or boolean. Combined with `unionItems`, it lists the allowed values
of an enumeration. A type that is not a literal type fails, and so does a
`null` argument.

### Parameters

| Name | Description |
| --- | --- |
| `t` | The literal type. |

### Examples

The value of a literal type.

```lina
import Types from "lina::core::Types"
type Paid = "paid"
---
Types.literalValueOf(Paid)
```

```json output
"paid"
```

The allowed values of an order status.

```lina
import Types from "lina::core::Types"
type Status = "open" | "paid" | "void"
---
Types.unionItems(Status) map (t) -> Types.literalValueOf(t)
```

```json output
[
  "open",
  "paid",
  "void"
]
```

Number and boolean literals keep their type.

```lina
import Types from "lina::core::Types"
type MaxQty = 99
type Taxable = true
---
[Types.literalValueOf(MaxQty), Types.literalValueOf(Taxable)]
```

```json output
[
  99,
  true
]
```

## `metadataOf`

Returns the metadata attached to a type as an object. `typeOf` keeps the
metadata of its value, so `typeOf(value <~ { … })` carries it. Types
declared with `type` carry none in Lina, and give `{}`. A `null` argument
fails.

### Parameters

| Name | Description |
| --- | --- |
| `t` | The type to read. |

### Examples

The type of a value with metadata keeps it.

```lina
import Types from "lina::core::Types"
---
Types.metadataOf(typeOf("A1" <~ { label: "sku" }))
```

```json output
{
  "label": "sku"
}
```

A declared type has no metadata.

```lina
import Types from "lina::core::Types"
type Sku = String
---
Types.metadataOf(Sku) == {}
```

```json output
true
```

## `nameOf`

Returns the name of a type as a string. A declared type gives its own
name. Other types give how they are written, with some detail dropped: an
array type gives `Array` and an object type `Object`, without their items
or fields, and a literal type gives the type of its value, so
`"open" | "paid"` gives `String | String`. A `null` argument fails.

### Parameters

| Name | Description |
| --- | --- |
| `t` | The type to name. |

### Examples

A declared type gives its own name; its base type gives how it is
written.

```lina
import Types from "lina::core::Types"
type OrderId = String | Number
---
{ name: Types.nameOf(OrderId), base: Types.nameOf(Types.baseTypeOf(OrderId)) }
```

```json output
{
  "name": "OrderId",
  "base": "String | Number"
}
```

The types of values give their built-in names.

```lina
import Types from "lina::core::Types"
---
[
  Types.nameOf(typeOf("INV-1001")),
  Types.nameOf(typeOf([1, 2])),
  Types.nameOf(typeOf("2024-05-03" as Date))
]
```

```json output
[
  "String",
  "Array",
  "Date"
]
```

## `objectFields`

Returns the declared fields of an object type, after following aliases,
as an array of `Field` objects in declaration order. Each has the `key`
(its name and namespace, and its XML attributes), `required`, which is
`false` for a field declared with `?`, `repeated` and the `value` type. A
field whose type is a declared name keeps that name. `typeOf` of an object
value gives an object type without fields, so the result is empty. A type
that is not an object fails, and so does a `null` argument.

### Parameters

| Name | Description |
| --- | --- |
| `t` | The object type. |

### Examples

The full description of two fields.

```lina
import Types from "lina::core::Types"
type Line = { sku: String, qty?: Number }
---
Types.objectFields(Line)
```

```json output
[
  {
    "key": {
      "name": {
        "localName": "sku",
        "namespace": null
      },
      "attributes": []
    },
    "required": true,
    "repeated": false,
    "value": "String"
  },
  {
    "key": {
      "name": {
        "localName": "qty",
        "namespace": null
      },
      "attributes": []
    },
    "required": false,
    "repeated": false,
    "value": "Number"
  }
]
```

A summary of the fields of an order line.

```lina
import Types from "lina::core::Types"
type Sku = String
type Line = { sku: Sku, qty: Number, tags?: Array<String> }
---
Types.objectFields(Line) map (f) -> {
  name: f.key.name.localName,
  required: f.required,
  type: Types.nameOf(f.value)
}
```

```json output
[
  {
    "name": "sku",
    "required": true,
    "type": "Sku"
  },
  {
    "name": "qty",
    "required": true,
    "type": "Number"
  },
  {
    "name": "tags",
    "required": false,
    "type": "Array"
  }
]
```

The type of an object value lists no fields.

```lina
import Types from "lina::core::Types"
---
sizeOf(Types.objectFields(typeOf({ sku: "A1" })))
```

```json output
0
```

## `unionItems`

Returns the members of a union type, after following aliases, in the
order they were declared. Parentheses only group, so `(String | Number) |
Boolean` has three members, while a member that is an alias of a union
stays one member. A literal member such as `"paid"` prints as the
type of its value; use `literalValueOf` to get the value. A type that is
not a union fails, and so does a `null` argument.

### Parameters

| Name | Description |
| --- | --- |
| `t` | The union type. |

### Examples

The members of an order ID type.

```lina
import Types from "lina::core::Types"
type OrderId = String | Number
---
Types.unionItems(OrderId)
```

```json output
[
  "String",
  "Number"
]
```

A type that allows `null` is a union with `Null`.

```lina
import Types from "lina::core::Types"
type Quantity = Number | Null
---
Types.unionItems(Quantity)
```

```json output
[
  "Number",
  "Null"
]
```

A single type is not a union.

```lina
import Types from "lina::core::Types"
---
Types.unionItems(Number)
```

```text error
error[LR001]: expected a union type, got the type `Number`
```

# Types

## `FunctionParam`

```text
type FunctionParam = { paramType: Type, name: String, optional: Boolean }
```

One parameter, as `functionParamTypes` returns it. `name` is `param_0`,
`param_1` and so on when the type does not name its parameters.

## `Field`

```text
type Field = {
  key: { name: QualifiedName, attributes: Array<Attribute> },
  required: Boolean,
  repeated: Boolean,
  value: Type
}
type QualifiedName = { localName: String, namespace: String | Null }
type Attribute = { name: QualifiedName, value: Type, required: Boolean }
```

One field of an object type, as `objectFields` returns it. Fields declared
in Lina have no namespace, no attributes and are never repeated; schemas
from XML can have them.
