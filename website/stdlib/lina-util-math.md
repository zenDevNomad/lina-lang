---
module: lina::util::Math
---

The module has trigonometric functions, logarithms and conversions between
degrees and radians. Angles are in radians.

The trigonometric functions and logarithms compute in binary floating
point, so results such as `cos(toRadians(60))` can be off in the last digit
(`0.4999999999999999`), and very small or large results are written with an
exponent (`6.123233995736766E-17`). An argument outside the range of a
double (above about `1.8E+308` or below about `2.2E-308` in magnitude, other
than 0) fails with numeric overflow, `LR003`. Where the mathematical result
is not a number or is infinite, because the argument is outside the
function's domain, they return `null`; the signatures call this `NaN`.
The angle conversions compute in decimal arithmetic instead, with π to 50
digits, and round to 34 significant digits as `/` does, so every digit they
print is right. The module also has the constants `Math.PI`
(`3.141592653589793238462643383279503`) and `Math.E`
(`2.718281828459045235360287471352662`), both to 34 significant digits, so
`toRadians(180)` is exactly `PI` and `toDegrees(PI)` is exactly 180 (printed
`1.8E+2`, the canonical form of a quotient).

# Functions

## `acos`

Returns the arc cosine of `angle`, in radians, between 0 and π. The
argument is a cosine, so it must lie between -1 and 1; outside that range
the result is `null`.

### Parameters

| Name | Description |
| --- | --- |
| `angle` | The cosine, from -1 to 1. |

### Examples

The arc cosine of 0 is π/2.

```lina
import Math from "lina::util::Math"
---
Math.acos(0)
```

```json output
1.5707963267948966
```

Converted to degrees with `toDegrees`. The binary result of `acos` carries
a small error into the decimal conversion.

```lina
import Math from "lina::util::Math"
---
Math.toDegrees(Math.acos(0.5))
```

```json output
60.00000000000000881471420725415447
```

A value outside -1 to 1 gives `null`.

```lina
import Math from "lina::util::Math"
---
Math.acos(2)
```

```json output
null
```

## `asin`

Returns the arc sine of `angle`, in radians, between -π/2 and π/2. The
argument must lie between -1 and 1; outside that range the result is
`null`.

### Parameters

| Name | Description |
| --- | --- |
| `angle` | The sine, from -1 to 1. |

### Examples

The arc sine of 0.5 is π/6.

```lina
import Math from "lina::util::Math"
---
Math.asin(0.5)
```

```json output
0.5235987755982989
```

The distance in kilometres between two warehouses, from their latitude and
longitude, with the haversine formula.

```lina
import Math from "lina::util::Math"
var frankfurt = { lat: 50.11, lon: 8.68 }
var berlin = { lat: 52.52, lon: 13.40 }
var rad = (deg) -> Math.toRadians(deg)
var h = pow(Math.sin(rad(berlin.lat - frankfurt.lat) / 2), 2)
  + Math.cos(rad(frankfurt.lat)) * Math.cos(rad(berlin.lat)) * pow(Math.sin(rad(berlin.lon - frankfurt.lon) / 2), 2)
---
{ km: round(2 * 6371 * Math.asin(sqrt(h))) }
```

```json output
{
  "km": 423
}
```

A value outside -1 to 1 gives `null`.

```lina
import Math from "lina::util::Math"
---
Math.asin(-1.5)
```

```json output
null
```

## `atan`

Returns the arc tangent of `angle`, in radians, between -π/2 and π/2. Every
number has an arc tangent, so the result is never `null`.

### Parameters

| Name | Description |
| --- | --- |
| `angle` | The tangent. |

### Examples

The arc tangent of 1 is π/4.

```lina
import Math from "lina::util::Math"
---
Math.atan(1)
```

```json output
0.7853981633974483
```

A negative tangent gives a negative angle.

```lina
import Math from "lina::util::Math"
---
Math.atan(-1)
```

```json output
-0.7853981633974483
```

## `cos`

Returns the cosine of `angle`, which is in radians. Convert degrees with
`toRadians` first. Because the computation is in binary floating point, a
cosine that should be 0 is a tiny number instead.

### Parameters

| Name | Description |
| --- | --- |
| `angle` | The angle in radians. |

### Examples

The cosine of 0 is 1.

```lina
import Math from "lina::util::Math"
---
Math.cos(0)
```

```json output
1
```

The cosine of 60 degrees, one digit short of 0.5.

```lina
import Math from "lina::util::Math"
---
Math.cos(Math.toRadians(60))
```

```json output
0.4999999999999999
```

The cosine of 90 degrees is not exactly 0.

```lina
import Math from "lina::util::Math"
---
Math.cos(Math.toRadians(90))
```

```json output
6.123233995736766E-17
```

## `log10`

Returns the base-10 logarithm of `a`. For 0 and negative numbers the result
is `null`, so check for it before you compute with the result.

### Parameters

| Name | Description |
| --- | --- |
| `a` | The number, greater than 0. |

### Examples

Powers of ten give whole numbers.

```lina
import Math from "lina::util::Math"
---
[Math.log10(1000), Math.log10(0.001)]
```

```json output
[
  3,
  -3
]
```

The number of digits of an order number.

```lina
import Math from "lina::util::Math"
---
floor(Math.log10(1042)) + 1
```

```json output
4
```

Zero and negative numbers give `null`.

```lina
import Math from "lina::util::Math"
---
[Math.log10(0), Math.log10(-5)]
```

```json output
[
  null,
  null
]
```

## `logn`

For positive `a`, computes the exponent that gives `a` when applied to
Euler's number, e. Zero and negative inputs give `null`.

### Parameters

| Name | Description |
| --- | --- |
| `a` | The number, greater than 0. |

### Examples

The natural logarithm of 10.

```lina
import Math from "lina::util::Math"
---
Math.logn(10)
```

```json output
2.302585092994046
```

The logarithm of `Math.E` is 1, and of 1 is 0.

```lina
import Math from "lina::util::Math"
---
[Math.logn(Math.E), Math.logn(1)]
```

```json output
[
  1,
  0
]
```

Zero gives `null`.

```lina
import Math from "lina::util::Math"
---
Math.logn(0)
```

```json output
null
```

## `sin`

Returns the sine of `angle`, which is in radians. Convert degrees with
`toRadians` first.

### Parameters

| Name | Description |
| --- | --- |
| `angle` | The angle in radians. |

### Examples

The sine of 1 radian.

```lina
import Math from "lina::util::Math"
---
Math.sin(1)
```

```json output
0.8414709848078965
```

Angles in degrees, converted first.

```lina
import Math from "lina::util::Math"
---
[0, 30, 90] map (degrees) -> Math.sin(Math.toRadians(degrees))
```

```json output
[
  0,
  0.5,
  1
]
```

## `tan`

Returns the tangent of `angle`, which is in radians. Near 90 degrees the
tangent grows without bound; at exactly `toRadians(90)` the result is a very
large number rather than `null`, because the angle is not exactly π/2 in
binary floating point.

### Parameters

| Name | Description |
| --- | --- |
| `angle` | The angle in radians. |

### Examples

The tangent of 45 degrees, one digit short of 1.

```lina
import Math from "lina::util::Math"
---
Math.tan(Math.toRadians(45))
```

```json output
0.9999999999999999
```

At 90 degrees the result is huge, not `null`.

```lina
import Math from "lina::util::Math"
---
Math.tan(Math.toRadians(90))
```

```json output
1.633123935319537E+16
```

## `toDegrees`

Converts `angrad` from radians to degrees, as `angrad * 180 / π` in
decimal arithmetic, rounded to 34 significant digits as `/` rounds. Every
digit of the result is right; round it with `round` or `Numbers` functions
when you show it. `Math.PI` has only 20 fractional digits, so
`toDegrees(Math.PI)` is a little under 180.

### Parameters

| Name | Description |
| --- | --- |
| `angrad` | The angle in radians. |

### Examples

One radian in degrees.

```lina
import Math from "lina::util::Math"
---
Math.toDegrees(1)
```

```json output
57.29577951308232087679815481410517
```

`Math.PI` has 34 significant digits, the precision of `/`, so it converts to
exactly 180 degrees. The result is a quotient, which prints in its canonical
form, `1.8E+2`; `round` gives the integer `180`.

```lina
import Math from "lina::util::Math"
---
[Math.toDegrees(Math.PI), round(Math.toDegrees(Math.PI))]
```

```json output
[
  1.8E+2,
  180
]
```

The result of a binary function such as `atan` is not exact in degrees.

```lina
import Math from "lina::util::Math"
---
Math.toDegrees(Math.atan(1))
```

```json output
44.99999999999999944906321630532574
```

## `toRadians`

Converts `angdeg` from degrees to radians, as `angdeg * π / 180` in
decimal arithmetic, rounded to 34 significant digits as `/` rounds. Every
digit of the result is right, so `toRadians(180)` is π to 34 digits, more
than the 20 fractional digits of `Math.PI`.

### Parameters

| Name | Description |
| --- | --- |
| `angdeg` | The angle in degrees. |

### Examples

180 degrees are π radians.

```lina
import Math from "lina::util::Math"
---
Math.toRadians(180)
```

```json output
3.141592653589793238462643383279503
```

90 and 45 degrees.

```lina
import Math from "lina::util::Math"
---
[Math.toRadians(90), Math.toRadians(45)]
```

```json output
[
  1.570796326794896619231321691639751,
  0.7853981633974483096156608458198757
]
```

Converting there and back gives the angle again.

```lina
import Math from "lina::util::Math"
---
Math.toDegrees(Math.toRadians(45))
```

```json output
45
```

# Types

## `NaN`

```text
type NaN = Null
```

What `acos`, `asin`, `log10` and `logn` return when the result is not a
number or is infinite: for an argument outside -1 to 1 (`acos`, `asin`), or
zero or a negative number (`log10`, `logn`). It is `null` at run time, so handle the `null`, for
example with `default`, before computing with the result.
