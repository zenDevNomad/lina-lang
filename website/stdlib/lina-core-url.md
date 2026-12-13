---
module: lina::core::URL
---

The module percent-encodes and decodes text for URLs and splits a URI into
its parts. Percent-encoding writes each character that is not kept as the
`%XX` escapes of its UTF-8 bytes.

# Functions

## `compose`

Builds a URL from text parts and values: it returns the first part, then
each value percent-encoded as `encodeURIComponent` does, followed by the
next part. `parts` has one more item than `interpolation`, so a URL that
ends with a value ends with an empty part. The values must be text: write
numbers and other scalars as text first (`["$(id)"]`). More values than
parts allow fails.

The parts and the values are passed as two arrays, as in the examples
below; there is no template syntax for it.

### Parameters

| Name | Description |
| --- | --- |
| `parts` | The literal text around the values; it is not encoded. |
| `interpolation` | The values to encode and insert between the parts. |

### Examples

A search term with a space.

```lina
import URL from "lina::core::URL"
---
URL.compose(["https://shop.example/search?q=", ""], ["blue mug"])
```

```json output
"https://shop.example/search?q=blue%20mug"
```

A customer name in the middle of a path; `&` and non-ASCII letters are
encoded.

```lina
import URL from "lina::core::URL"
---
URL.compose(["https://shop.example/customers/", "/orders"], ["Müller & Söhne"])
```

```json output
"https://shop.example/customers/M%C3%BCller%20%26%20S%C3%B6hne/orders"
```

A number is written as text first.

```lina
import URL from "lina::core::URL"
---
URL.compose(["/orders/", "/lines"], ["$(1001)"])
```

```json output
"/orders/1001/lines"
```

## `decodeURI`

Returns the text with every percent escape decoded and every `+` replaced
by a space. Escapes of reserved characters such as `%26` and `%2F` are
decoded too, so it gives the same result as `decodeURIComponent`. Escapes
are read as UTF-8; bytes that are not valid UTF-8 fail, as does a `%`
that is not followed by two hexadecimal digits, and `null`.

### Parameters

| Name | Description |
| --- | --- |
| `text` | The encoded URI. |

### Examples

An escaped space in a path.

```lina
import URL from "lina::core::URL"
---
URL.decodeURI("https://shop.example/blue%20mug")
```

```json output
"https://shop.example/blue mug"
```

`+` becomes a space and `%26` becomes `&`, even inside a query.

```lina
import URL from "lina::core::URL"
---
URL.decodeURI("https://shop.example/search?q=blue+mug%26cup")
```

```json output
"https://shop.example/search?q=blue mug&cup"
```

## `decodeURIComponent`

Returns the text with every percent escape decoded and every `+` replaced
by a space. Escapes are read as UTF-8; bytes that are not valid UTF-8
fail, as does a `%` that is not followed by two hexadecimal digits, and
`null`.

### Parameters

| Name | Description |
| --- | --- |
| `text` | The encoded text. |

### Examples

An escaped `&` and space.

```lina
import URL from "lina::core::URL"
---
URL.decodeURIComponent("blue%20mug%26cup")
```

```json output
"blue mug&cup"
```

UTF-8 escapes and `+` from a form field.

```lina
import URL from "lina::core::URL"
---
URL.decodeURIComponent("M%C3%BCller+%26+S%C3%B6hne")
```

```json output
"Müller & Söhne"
```

A lone `%` fails.

```lina
import URL from "lina::core::URL"
---
URL.decodeURIComponent("100%")
```

```text error
error[LR002]: `100%` is not valid URL encoding: a `%` must be followed by two hexadecimal digits of UTF-8 text
```

## `encodeURI`

Percent-encodes a whole URI. It keeps letters, digits, `-_.!~*'()` and the
characters that structure a URI, `;,/?:@&=$#`, and encodes everything
else, including spaces, non-ASCII characters and `+`. Because `&`, `=` and
`/` are kept, use `encodeURIComponent` for a value inside a query or a
path segment. A `null` argument fails.

### Parameters

| Name | Description |
| --- | --- |
| `text` | The URI to encode. |

### Examples

The space is encoded; the query structure is kept.

```lina
import URL from "lina::core::URL"
---
URL.encodeURI("https://shop.example/search?q=blue mug")
```

```json output
"https://shop.example/search?q=blue%20mug"
```

`+` is encoded, while `&` and `#` are kept.

```lina
import URL from "lina::core::URL"
---
URL.encodeURI("https://shop.example/search?q=blue mug&size=10+12#top")
```

```json output
"https://shop.example/search?q=blue%20mug&size=10%2B12#top"
```

A non-ASCII character becomes the escapes of its UTF-8 bytes.

```lina
import URL from "lina::core::URL"
---
URL.encodeURI("https://shop.example/café")
```

```json output
"https://shop.example/caf%C3%A9"
```

## `encodeURIComponent`

Percent-encodes a single part of a URI, such as a query value or a path
segment. It keeps only letters, digits and `-_.!~*'()`, and encodes
everything else, including `/`, `?`, `&`, `=`, `+` and spaces. The argument
must be text; a number or another scalar fails, as does `null`.

### Parameters

| Name | Description |
| --- | --- |
| `text` | The text to encode. |

### Examples

Spaces and `&` are encoded.

```lina
import URL from "lina::core::URL"
---
URL.encodeURIComponent("blue mug & cup")
```

```json output
"blue%20mug%20%26%20cup"
```

`/` is encoded too, so the value stays one path segment.

```lina
import URL from "lina::core::URL"
---
URL.encodeURIComponent("Müller & Söhne/GmbH")
```

```json output
"M%C3%BCller%20%26%20S%C3%B6hne%2FGmbH"
```

## `parseURI`

Splits a URI into its parts and returns them as a `URI` object. `isValid`
tells whether the text is a valid URI; when it is not, as with an
unescaped space, the object has only `isValid` and `raw`. A part that the
URI does not have is left out, and `port` is a number. `authority`,
`user`, `path`, `query` and `fragment` are decoded, so an escaped `/` in
the path reads as `/`; `raw` keeps the text as given. A URI with a scheme
but without `/` after it, such as `mailto:…`, is opaque and gives only its
scheme. A `null` argument fails.

### Parameters

| Name | Description |
| --- | --- |
| `uri` | The URI to split. |

### Examples

A URL with a port, query and fragment.

```lina
import URL from "lina::core::URL"
---
URL.parseURI("https://shop.example:8443/orders?id=42#lines")
```

```json output
{
  "isValid": true,
  "raw": "https://shop.example:8443/orders?id=42#lines",
  "host": "shop.example",
  "authority": "shop.example:8443",
  "fragment": "lines",
  "path": "/orders",
  "port": 8443,
  "query": "id=42",
  "scheme": "https",
  "isAbsolute": true,
  "isOpaque": false
}
```

A relative reference has only a path and a query.

```lina
import URL from "lina::core::URL"
---
URL.parseURI("/orders/42?expand=lines")
```

```json output
{
  "isValid": true,
  "raw": "/orders/42?expand=lines",
  "path": "/orders/42",
  "query": "expand=lines",
  "isAbsolute": false,
  "isOpaque": false
}
```

An unescaped space makes the URI invalid.

```lina
import URL from "lina::core::URL"
---
URL.parseURI("https://shop.example/blue mug")
```

```json output
{
  "isValid": false,
  "raw": "https://shop.example/blue mug"
}
```

A `mailto` address is opaque.

```lina
import URL from "lina::core::URL"
---
URL.parseURI("mailto:billing@shop.example")
```

```json output
{
  "isValid": true,
  "raw": "mailto:billing@shop.example",
  "scheme": "mailto",
  "isAbsolute": true,
  "isOpaque": true
}
```

# Types

## `URI`

Check `isValid` before using any parsed component. A failed parse returns
only that flag and `raw`, the original string.

For a valid URI, `isAbsolute` tells you whether a scheme is present.
`isOpaque` distinguishes an opaque URI such as `mailto:ops@example.org`
from a hierarchical one. A component that is absent has no field.

| Component | Fields |
| --- | --- |
| Protocol | `scheme` |
| Server | `host`, the numeric `port` and the full `authority` |
| Credentials | `user` contains everything before the `@`, including any password. |
| Resource | `path`, `query` and `fragment` |

Avoid logging `raw`, `authority` or `user` when a URI can carry credentials.
