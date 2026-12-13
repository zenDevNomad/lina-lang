---
module: lina::core::Binaries
---

The module converts between bytes and text: base64 and hexadecimal text,
and lines of text in a character set. Where a function takes a `Binary`, a
string is accepted too and stands for its UTF-8 bytes.

When a script writes a binary to JSON, the bytes appear as UTF-8 text, and
bytes that are not valid UTF-8 appear as `�`. To show the bytes
themselves, convert them with `toBase64` or `Binaries.toHex`. The prelude's
`fromHex` and `toHex` are the number functions of `lina::core::Numbers`;
call the binary versions through the module, as in `Binaries.fromHex(…)`.

# Functions

## `concatWith`

Returns the bytes of `source` followed by the bytes of `with`. When one of
the two is `null`, the result is the other binary unchanged; when both are
`null`, the call fails. Strings are accepted and stand for their UTF-8
bytes.

### Parameters

| Name | Description |
| --- | --- |
| `source` | The bytes that come first, or `null`. |
| `with` | The bytes that follow, or `null`. |

### Examples

Two binaries joined, shown as hexadecimal text.

```lina
import Binaries from "lina::core::Binaries"
---
Binaries.toHex(concatWith(Binaries.fromHex("CAFE"), Binaries.fromHex("F00D")))
```

```json output
"CAFEF00D"
```

A `null` on either side gives the other binary.

```lina
import Binaries from "lina::core::Binaries"
---
Binaries.toHex(concatWith(null, Binaries.fromHex("F00D")))
```

```json output
"F00D"
```

A string stands for its UTF-8 bytes; `as String` reads the result as text.

```lina
concatWith("INV-", "1001" as Binary) as String
```

```json output
"INV-1001"
```

## `fromBase64`

Returns the bytes that base64 text encodes. Spaces, tabs and line breaks
in the text are skipped, and the `=` padding at the end is optional. The
empty string gives no bytes. Text with a character outside the base64
alphabet, including the URL-safe `-` and `_`, fails, and so does `null`.

### Parameters

| Name | Description |
| --- | --- |
| `base64String` | The base64 text. |

### Examples

The bytes of an invoice number, read as text.

```lina
fromBase64("SU5WLTEwMDE=") as String
```

```json output
"INV-1001"
```

Line breaks are skipped and the padding may be left out.

```lina
fromBase64("SU5WLTEw\nMDE") as String
```

```json output
"INV-1001"
```

A character outside the alphabet fails.

```lina
fromBase64("SU5W#")
```

```text error
error[LR002]: `SU5W#` is not valid Base64: `#` is not a Base64 character
```

## `fromHex`

Returns the bytes that hexadecimal text encodes, two digits per byte.
Upper-case and lower-case digits are both accepted. Text with an odd
number of digits or with a character that is not a hexadecimal digit
fails, and so does `null`. Call it as `Binaries.fromHex`: the prelude's
`fromHex` converts hexadecimal text to a number.

### Parameters

| Name | Description |
| --- | --- |
| `hexString` | The hexadecimal text. |

### Examples

The bytes of `Lina`, read as text.

```lina
import Binaries from "lina::core::Binaries"
---
Binaries.fromHex("4c696e61") as String
```

```json output
"Lina"
```

The case of the digits does not matter; `toBase64` shows the bytes.

```lina
import Binaries from "lina::core::Binaries"
---
toBase64(Binaries.fromHex("cafeF00D"))
```

```json output
"yv7wDQ=="
```

An odd number of digits fails.

```lina
import Binaries from "lina::core::Binaries"
---
Binaries.fromHex("abc")
```

```text error
error[LR002]: `abc` is not valid hexadecimal: it has an odd number of digits
```

## `readLinesWith`

Decodes the bytes in the character set `charset` and returns the lines as
an array of strings. A line ends at `\n`, `\r\n` or `\r`; the line breaks
are not part of the strings. A final line break does not start another
line, so empty content gives an empty array, while empty lines in the
middle are kept as empty strings. The character set is named as in
`UTF-8`, `UTF-16` or `ISO-8859-1`; an unknown name fails, and so does a
`null` content. Bytes that are not valid in the character set are an
error naming the offset of the first bad byte; they are never replaced.

### Parameters

| Name | Description |
| --- | --- |
| `content` | The bytes to read. A string stands for its UTF-8 bytes. |
| `charset` | The name of the character set to decode with. |

### Examples

Lines of a CSV export with Windows line breaks and an empty line.

```lina
readLinesWith("sku,qty\r\nA1,2\r\n\r\nB7,1\r\n" as Binary, "UTF-8")
```

```json output
[
  "sku,qty",
  "A1,2",
  "",
  "B7,1"
]
```

Latin-1 bytes decode to the characters they stand for.

```lina
import Binaries from "lina::core::Binaries"
---
readLinesWith(Binaries.fromHex("4DFC6C6C65720A4B"), "ISO-8859-1")
```

```json output
[
  "Müller",
  "K"
]
```

An unknown character set fails.

```lina
readLinesWith("sku,qty" as Binary, "EBCDIC-X")
```

```text error
error[LR001]: `EBCDIC-X` is not a known charset
```

## `toBase64`

Returns base64 text for the bytes, with `=` padding to a multiple of four
characters. A string stands for its UTF-8 bytes, so non-ASCII characters
take more than one byte. No bytes give the empty string. A `null` argument
fails.

### Parameters

| Name | Description |
| --- | --- |
| `content` | The bytes to encode. |

### Examples

The base64 text of an invoice number.

```lina
toBase64("INV-1001" as Binary)
```

```json output
"SU5WLTEwMDE="
```

Each non-ASCII character is encoded as its UTF-8 bytes.

```lina
toBase64("Müller")
```

```json output
"TcO8bGxlcg=="
```

## `toHex`

Returns upper-case hexadecimal text for the bytes, two digits per byte. A
string stands for its UTF-8 bytes. No bytes give the empty string. A
`null` argument fails. Call it as `Binaries.toHex`: the prelude's `toHex`
converts a number to hexadecimal text.

### Parameters

| Name | Description |
| --- | --- |
| `content` | The bytes to encode. |

### Examples

The bytes of `Lina` as hexadecimal text.

```lina
import Binaries from "lina::core::Binaries"
---
Binaries.toHex("Lina" as Binary)
```

```json output
"4C696E61"
```

A non-ASCII character takes two bytes in UTF-8.

```lina
import Binaries from "lina::core::Binaries"
---
Binaries.toHex("é")
```

```json output
"C3A9"
```

## `writeLinesWith`

Encodes each string of `content` in the character set `charset`, each
followed by a line break `\n`, and returns the bytes. The last line ends
with a line break too, and an empty array gives no bytes. Every item must
be a string; anything else fails. With `UTF-16`, one byte order mark is
written at the start; use `UTF-16BE` or `UTF-16LE` to get none. A
character the character set cannot represent is an error, not replaced by
`?`.

### Parameters

| Name | Description |
| --- | --- |
| `content` | The lines to write. |
| `charset` | The name of the character set to encode with. |

### Examples

Lines of a CSV file, read back as text.

```lina
writeLinesWith(["sku,qty", "A1,2", "B7,1"], "UTF-8") as String
```

```json output
"sku,qty\nA1,2\nB7,1\n"
```

In Latin-1, `ü` is one byte.

```lina
import Binaries from "lina::core::Binaries"
---
Binaries.toHex(writeLinesWith(["Müller"], "ISO-8859-1"))
```

```json output
"4DFC6C6C65720A"
```

`UTF-16BE` writes two bytes per character and no byte order mark.

```lina
import Binaries from "lina::core::Binaries"
---
Binaries.toHex(writeLinesWith(["Ok"], "UTF-16BE"))
```

```json output
"004F006B000A"
```
