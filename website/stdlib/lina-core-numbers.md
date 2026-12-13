---
module: lina::core::Numbers
---

The module reads and writes integers in binary, hexadecimal and any other
radix from 2 to 36. The integers can be of any size. The text forms have
no prefix such as `0x` or `0b`. A leading `-` marks a negative number.

# Functions

## `fromBinary`

Returns the integer that `binaryText` writes in binary. The text may start
with `-` or `+`. A prefix such as `0b`, an empty text and any digit other
than `0` and `1` are errors. The argument must be text: `fromBinary("101")`
gives `5`, and a Number fails. `null` gives `null`.

### Parameters

| Name | Description |
| --- | --- |
| `binaryText` | The binary digits, or `null`. |

### Examples

Read a binary flag field.

```lina
fromBinary("1011")
```

```json output
11
```

A leading minus sign gives a negative number.

```lina
fromBinary("-1011")
```

```json output
-11
```

Digits computed as a number are written as text first.

```lina
fromBinary(101 as String)
```

```json output
5
```

## `fromHex`

Returns the integer that `hexText` writes in hexadecimal. Letters may be
upper or lower case, and the text may start with `-` or `+`. A `0x` prefix,
an empty text and any character that is not a hexadecimal digit are
errors. `null` gives `null`.

### Parameters

| Name | Description |
| --- | --- |
| `hexText` | The hexadecimal digits, or `null`. |

### Examples

Read a hexadecimal value in either case.

```lina
[fromHex("FF"), fromHex("ff")]
```

```json output
[
  255,
  255
]
```

Read the colour channels of an RGB code.

```lina
output application/json
var code = "1E90FF"
---
{
  red: fromHex(code[0 to 1]),
  green: fromHex(code[2 to 3]),
  blue: fromHex(code[4 to 5])
}
```

```json output
{
  "red": 30,
  "green": 144,
  "blue": 255
}
```

## `fromRadixNumber`

Returns the integer that `numberText` writes in the given `radix`, from 2
to 36. Digits above 9 are the letters `a` to `z`, in either case. The text
may start with `-` or `+`. A radix that is not a whole number from 2 to
36, a digit that is not valid in the radix and an empty text are errors. `null` fails.

### Parameters

| Name | Description |
| --- | --- |
| `numberText` | The digits of the number. |
| `radix` | The base, from 2 to 36. |

### Examples

Read a base-36 code.

```lina
fromRadixNumber("zz", 36)
```

```json output
1295
```

Read an octal file mode.

```lina
fromRadixNumber("755", 8)
```

```json output
493
```

## `toBinary`

Returns `number` written in binary, without a prefix. A negative number
gets a leading `-`. The number must be an integer: `2.0` works, but `2.5`
fails. Text is not a number: write `"5" as Number`. `null` gives `null`.

`lina::util::Coercions` has a `toBinary` of its own, which encodes a
string; called without a module, `toBinary` uses this one for a number.
Call it as `Numbers.toBinary` to be explicit.

### Parameters

| Name | Description |
| --- | --- |
| `number` | The integer to write, or `null`. |

### Examples

Write a number in binary.

```lina
import Numbers from "lina::core::Numbers"
---
Numbers.toBinary(10)
```

```json output
"1010"
```

A negative number keeps its sign.

```lina
import Numbers from "lina::core::Numbers"
---
Numbers.toBinary(-10)
```

```json output
"-1010"
```

## `toHex`

Returns `number` written in lowercase hexadecimal, without a prefix and
without leading zeros. A negative number gets a leading `-`. The number
must be an integer; a fraction such as `1.5` fails. Text is not a
number: write `"255" as Number`. `null` gives `null`.

`lina::core::Binaries` has a `toHex` of its own, which writes bytes in
upper case; called without a module, `toHex` uses this one for a number.
Call it as `Numbers.toHex` to be explicit.

### Parameters

| Name | Description |
| --- | --- |
| `number` | The integer to write, or `null`. |

### Examples

Write a number in hexadecimal.

```lina
import Numbers from "lina::core::Numbers"
---
Numbers.toHex(255)
```

```json output
"ff"
```

Pad the result to a fixed width yourself, here to an RGB code.

```lina
import Numbers from "lina::core::Numbers"
---
"#" ++ upper(leftPad(Numbers.toHex(4095), 6, "0"))
```

```json output
"#000FFF"
```

## `toRadixNumber`

Returns `number` written in the given `radix`, with the letters `a` to `z`
for digits above 9. A negative number gets a leading `-`. As for
`fromRadixNumber`, the radix must be a whole number from 2 to 36; any other
radix is an error. The number must be an integer; a fraction fails. `null`
fails.

### Parameters

| Name | Description |
| --- | --- |
| `number` | The integer to write. |
| `radix` | The base, from 2 to 36. |

### Examples

Write a number in octal.

```lina
toRadixNumber(255, 8)
```

```json output
"377"
```

Turn an order number into a short base-36 code.

```lina
upper(toRadixNumber(1048575, 36))
```

```json output
"MH33"
```

A radix outside 2 to 36 is an error.

```lina
toRadixNumber(255, 40)
```

```text error
the radix 40 is out of range
```
