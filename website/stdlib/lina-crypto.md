---
module: lina::Crypto
---

The module computes message digests (hashes) and HMACs of bytes. The
results are deterministic: the same bytes always give the same digest.
Arguments are Binary; a string passed instead is hashed as its UTF-8 bytes,
so `"order-1042"` and `"order-1042" as Binary` give the same result. Other
values, numbers included, are an error (`LR001`): a number has no single
byte form, so convert it to the text or bytes you mean first, such as
`"42" as Binary`. An unknown algorithm and an empty HMAC secret are errors
of the kind `InvalidArgument` (`LR001`).

Algorithm names are case-insensitive. The digests are `MD2`, `MD5`, `SHA-1`
(also `SHA1` or `SHA`), `SHA-224`, `SHA-256`, `SHA-384`, `SHA-512`,
`SHA-512/224`, `SHA-512/256` (each also without the hyphen), `SHA3-224`,
`SHA3-256`, `SHA3-384` and `SHA3-512`. HMAC names are `Hmac` followed by a
digest name, such as `HmacSHA256`; HMAC with MD2 is not available.

# Functions

## `HMACBinary`

Returns the HMAC of `content` with the key `secret`, as Binary. It computes
the same bytes as `HMACWith`, which gives them as hexadecimal text; use
`toBase64` for the Base64 form that many web APIs expect. An empty secret
fails ("the HMAC secret is empty"), and an unknown algorithm fails ("`…` is not a known HMAC algorithm").

### Parameters

| Name | Description |
| --- | --- |
| `secret` | The key. It must not be empty. |
| `content` | The bytes to authenticate. |
| `algorithm` | The HMAC algorithm, such as `"HmacSHA256"`. Defaults to `"HmacSHA1"`. |

### Examples

The HMAC-SHA256 of an order ID, in Base64.

```lina
import Crypto from "lina::Crypto"
---
toBase64(Crypto.HMACBinary("s3cret" as Binary, "order-42" as Binary, "HmacSHA256"))
```

```json output
"fYfhew/bbuq0gR32htCcTus6ebYIwaJx3k1HmLKLEG8="
```

Without an algorithm, the HMAC uses SHA-1 and has 20 bytes.

```lina
import Crypto from "lina::Crypto"
---
sizeOf(Crypto.HMACBinary("s3cret" as Binary, "order-42" as Binary))
```

```json output
20
```

An empty secret is refused.

```lina
import Crypto from "lina::Crypto"
---
Crypto.HMACBinary("" as Binary, "order-42" as Binary)
```

```text error
error[LR001]: the HMAC secret is empty
```

## `HMACWith`

Returns the HMAC of `content` with the key `secret`, as lower-case
hexadecimal text: two characters for each byte. An empty secret and an
unknown algorithm fail as in `HMACBinary`. The algorithm needs the `Hmac`
prefix: `"SHA256"` alone is not an HMAC algorithm.

### Parameters

| Name | Description |
| --- | --- |
| `secret` | The key. It must not be empty. |
| `content` | The bytes to authenticate. |
| `algorithm` | The HMAC algorithm, such as `"HmacSHA256"`. Defaults to `"HmacSHA1"`. |

### Examples

The default HMAC-SHA1 of an order ID.

```lina
import Crypto from "lina::Crypto"
---
Crypto.HMACWith("s3cret" as Binary, "order-42" as Binary)
```

```json output
"679f1f81a4ded67d1f643efdb42eccfcbb8645e3"
```

A webhook signature over the JSON text of an order, with HMAC-SHA256.

```lina
import Crypto from "lina::Crypto"
var body = write({ id: 1042, total: 24.99 }, "application/json")
---
{ signature: "sha256=" ++ Crypto.HMACWith("s3cret" as Binary, body as Binary, "HmacSHA256") }
```

```json output
{
  "signature": "sha256=3ed331d4fee0b27299e6354d81c05090a341aecd3590d89fafef49cfccd56c10"
}
```

A digest name without the `Hmac` prefix is not an HMAC algorithm.

```lina
import Crypto from "lina::Crypto"
---
Crypto.HMACWith("s3cret" as Binary, "order-42" as Binary, "SHA256")
```

```text error
error[LR001]: `SHA256` is not a known HMAC algorithm
```

## `MD5`

Returns the MD5 digest of `content` as lower-case hexadecimal text of 32
characters. MD5 is fine for checksums and deduplication keys, but not for
security. Empty content has a digest too.

### Parameters

| Name | Description |
| --- | --- |
| `content` | The bytes to hash. |

### Examples

The digest of an order number.

```lina
import Crypto from "lina::Crypto"
---
Crypto.MD5("order-1042" as Binary)
```

```json output
"6c59b9f593912b12a43c39bbaadbb2ed"
```

The digest depends on the bytes, so the encoding of a text matters: `Ä` is
two bytes in UTF-8 and one in ISO-8859-1.

```lina
import Crypto from "lina::Crypto"
---
{
  utf8: Crypto.MD5("Ä" as Binary),
  latin1: Crypto.MD5("Ä" as Binary { encoding: "ISO-8859-1" })
}
```

```json output
{
  "utf8": "b66491b03046f0846fe4206bc6a0f3c0",
  "latin1": "ffd0ce5d00f597aa4f0d2bb60d17b6bc"
}
```

Empty content gives the digest of zero bytes.

```lina
import Crypto from "lina::Crypto"
---
Crypto.MD5("" as Binary)
```

```json output
"d41d8cd98f00b204e9800998ecf8427e"
```

## `SHA1`

Returns the SHA-1 digest of `content` as lower-case hexadecimal text of 40
characters. It is the same digest as `hashWith(content, "SHA-1")`, which
gives the bytes instead of text.

### Parameters

| Name | Description |
| --- | --- |
| `content` | The bytes to hash. |

### Examples

The digest of an order number.

```lina
import Crypto from "lina::Crypto"
---
Crypto.SHA1("order-1042" as Binary)
```

```json output
"b183f8908ff16b3fbfd5d3c367d43d280071d6b8"
```

A deduplication key for each customer, from the normalized email address.

```json input
[{ "email": "Ada@Example.com" }, { "email": " ada@example.com" }]
```

```lina
import Crypto from "lina::Crypto"
---
payload map (customer) -> Crypto.SHA1(lower(trim(customer.email)) as Binary)
```

```json output
[
  "3ca93ad87e0bb737e653b66ad67731e86bbc050f",
  "3ca93ad87e0bb737e653b66ad67731e86bbc050f"
]
```

## `hashWith`

Returns the digest of `content` computed with `algorithm`, as Binary. Use
`toBase64` or `toHex` from `lina::core::Binaries` to turn it into text;
`toHex` writes upper-case digits. An unknown algorithm fails ("`…` is not a known hash algorithm").

### Parameters

| Name | Description |
| --- | --- |
| `content` | The bytes to hash. |
| `algorithm` | The digest algorithm, such as `"SHA-256"` or `"SHA3-512"`. Defaults to `"SHA-1"`. |

### Examples

The SHA-256 digest of an invoice number, in Base64.

```lina
import Crypto from "lina::Crypto"
---
toBase64(Crypto.hashWith("invoice-7" as Binary, "SHA-256"))
```

```json output
"Yb8DbtjGpqon873rhQrRbP3lesee5pQzVmAeu1zS6ok="
```

The default algorithm and SHA3-256, in hexadecimal.

```lina
import Crypto from "lina::Crypto"
import Binaries from "lina::core::Binaries"
---
{
  sha1: Binaries.toHex(Crypto.hashWith("invoice-7" as Binary)),
  sha3: Binaries.toHex(Crypto.hashWith("invoice-7" as Binary, "SHA3-256"))
}
```

```json output
{
  "sha1": "F8606A298AFCFF9C73DC9A49A3FD7F2142111D8F",
  "sha3": "EA83585A908E2F931E57BF1B897B908EFB564E59C34816526AB9B61EB7171653"
}
```

An algorithm the module does not know fails.

```lina
import Crypto from "lina::Crypto"
---
Crypto.hashWith("invoice-7" as Binary, "SHA-999")
```

```text error
error[LR001]: `SHA-999` is not a known hash algorithm
```
