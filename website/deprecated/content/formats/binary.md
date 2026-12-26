---
title: Binary
description: Handle raw bytes in Lina with the binary format, and encode them as base64 or hex.
sidebar:
  order: 7
---

The binary format passes bytes through without interpreting them. Use it for files that are not text (images, archives, signatures) or when a script only needs to encode, hash or forward the bytes.

| | |
| --- | --- |
| Media type | `application/octet-stream` (also `application/x-binary`) |
| Short name | `binary` |
| File extension | `.bin` |

## Reading bytes

The reader returns the whole input as one Binary value, unchanged. Functions of [`lina::core::Binaries`](/lina/reference/stdlib/lina-core-binaries/) turn bytes into text encodings:

```text title="token.bin" test="read" input
lina
```

```lina title="encode.lina" test="read"
output application/json
---
{
  type: typeOf(payload),
  base64: toBase64(payload),
  hex: toHex(payload)
}
```

```json title="Output" test="read" output
{
  "type": "Binary",
  "base64": "bGluYQo=",
  "hex": "6C696E610A"
}
```

The example input file ends with a line break, which is the fifth byte. The binary reader has no properties.

## Writing bytes

The writer writes a Binary as its bytes and a String as its UTF-8 bytes. Other values, numbers included, are an error ("cannot convert Number `300` to Binary"): a number has no single byte form, so convert it in the script first.

```lina title="decode.lina" test="write"
output application/octet-stream
---
fromBase64("aGVsbG8sIGJ5dGVz")
```

```text title="Output" test="write" output
hello, bytes
```

The binary writer has no properties.

## Next steps

- [`lina::core::Binaries`](/lina/reference/stdlib/lina-core-binaries/): base64, hex and byte conversions.
- [Multipart](/lina/formats/multipart/): bodies that mix text and binary parts.
- [Data formats overview](/lina/formats/): how input and output formats are chosen.
