---
module: lina::module::Multipart
---

The module builds multipart values, such as the body of an HTML form upload
with text fields and files. `field` and `file` make the parts, and `form`
collects them into a value that `output multipart/form-data` writes.

# Functions

## `field`

Returns a form-data part, a `MultipartPart`, whose content is `value`. Its
`Content-Disposition` header holds the field name and, when `fileName` is
not empty, a `filename`. When `mime` is not empty, the part also gets a
`Content-Type` header. The value is kept as it is: a number, an object or
`null` stays one, and the writer of the multipart output formats it.

The function also takes a single object with the fields `name`, `value`,
`mime` and `fileName`; `name` and `value` are required there. A `null`
name is an error.

### Parameters

| Name | Description |
| --- | --- |
| `name` | The name of the form field. |
| `value` | The content of the part. |
| `mime` | The media type of the content, for the `Content-Type` header. Defaults to `""`, which leaves the header out. |
| `fileName` | The file name for the `Content-Disposition` header. Defaults to `""`, which leaves it out. |
| `opts` | The same arguments as one object: `{ name, value, mime?, fileName? }`. |

### Examples

A plain text field has only a `Content-Disposition` header.

```lina
import Multipart from "lina::module::Multipart"
---
Multipart.field("sku", "A1")
```

```json output
{
  "headers": {
    "Content-Disposition": {
      "name": "sku"
    }
  },
  "content": "A1"
}
```

A media type and a file name add their headers.

```lina
import Multipart from "lina::module::Multipart"
---
Multipart.field("order", { sku: "A1", qty: 2 }, "application/json", "order.json")
```

```json output
{
  "headers": {
    "Content-Type": "application/json",
    "Content-Disposition": {
      "name": "order",
      "filename": "order.json"
    }
  },
  "content": {
    "sku": "A1",
    "qty": 2
  }
}
```

The same with one object of named arguments.

```lina
import Multipart from "lina::module::Multipart"
---
Multipart.field({ name: "note", value: "fragile", mime: "text/plain" })
```

```json output
{
  "headers": {
    "Content-Type": "text/plain",
    "Content-Disposition": {
      "name": "note"
    }
  },
  "content": "fragile"
}
```

## `file`

Returns a form-data part, a `MultipartPart`, whose content is read from
`path`. The path names a resource on the module path: with the `lina`
command, a file under a directory given with `--path`, such as
`invoice.csv` or `/invoice.csv`. A `classpath://` prefix, as `readUrl`
takes it, may be written but changes nothing; a `file:` URL is not looked
up, and a path that cannot be read is an error.

The part's `Content-Type` is `mime`, `application/octet-stream` unless
given. The content is the resource's bytes, a `Binary`, whatever the media
type says. Its `Content-Disposition` holds the field name and a
`filename`: `fileName` when given, and otherwise the last segment of
`path` (`docs/invoice.csv` gives `invoice.csv`). An empty `fileName` leaves
the `filename` out.

The function also takes a single object with the fields `name`, `path`,
`mime` and `fileName`; `name` and `path` are required there.

### Parameters

| Name | Description |
| --- | --- |
| `fieldName` | The name of the form field. |
| `path` | The resource to read, relative to the module path, such as `"invoice.csv"`. |
| `mime` | The media type of the content. Defaults to `"application/octet-stream"`. |
| `fileName` | The file name for the `Content-Disposition` header. Defaults to the last segment of `path`; `""` leaves it out. |
| `opts` | The same arguments as one object: `{ name, path, mime?, fileName? }`. |

### Examples

A CSV file next to the script, read with `--path .`. Without a `fileName`,
the file name is the one in the path, and the content is the file's bytes.

```csv input="invoice"
sku,qty
A1,2
```

```lina args="--path ."
import Multipart from "lina::module::Multipart"
var part = Multipart.file("invoice", "invoice.csv", "text/csv")
---
{ headers: part.headers, content: typeOf(part.content), bytes: sizeOf(part.content) }
```

```json output
{
  "headers": {
    "Content-Type": "text/csv",
    "Content-Disposition": {
      "name": "invoice",
      "filename": "invoice.csv"
    }
  },
  "content": "Binary",
  "bytes": 13
}
```

A form upload with a text field and a file. With an object of named
arguments, `fileName` sets the name the receiver sees.

```csv input="invoice"
sku,qty
A1,2
```

```lina args="--path ."
output multipart/form-data boundary="b1"
import Multipart from "lina::module::Multipart"
---
Multipart.form([
  Multipart.field("customer", "C-1042"),
  Multipart.file({ name: "invoice", path: "invoice.csv", fileName: "INV-2024-031.csv" })
])
```

```text output
--b1
Content-Disposition: form-data; name="customer"

C-1042
--b1
Content-Type: application/octet-stream
Content-Disposition: form-data; name="invoice"; filename="INV-2024-031.csv"

sku,qty
A1,2

--b1--
```

A `file:` URL is not read, even with `--file-root`.

```csv input="invoice"
sku,qty
A1,2
```

```lina args="--path . --file-root ."
import Multipart from "lina::module::Multipart"
---
Multipart.file("invoice", "file:./invoice.csv")
```

```text error
error[LR008]: cannot find the resource `file:./invoice.csv`
```

## `form`

Returns a multipart value, `{ parts }`, that holds the parts under the name
in their `Content-Disposition` header, in the given order. Two parts with
the same name are both kept, as a repeated key. A part without
`headers."Content-Disposition".name` is an error.

Written with `output multipart/form-data`, the value gives the body of a
form upload. The `boundary` writer property sets the boundary; without it,
a random one is used.

### Parameters

| Name | Description |
| --- | --- |
| `parts` | The parts, as `field` and `file` return them. |

### Examples

Two fields, keyed by name.

```lina
import Multipart from "lina::module::Multipart"
---
Multipart.form([Multipart.field("sku", "A1"), Multipart.field("qty", "2")])
```

```json output
{
  "parts": {
    "sku": {
      "headers": {
        "Content-Disposition": {
          "name": "sku"
        }
      },
      "content": "A1"
    },
    "qty": {
      "headers": {
        "Content-Disposition": {
          "name": "qty"
        }
      },
      "content": "2"
    }
  }
}
```

The same kind of form written as a multipart body with a fixed boundary.

```lina
output multipart/form-data boundary="b1"
import Multipart from "lina::module::Multipart"
---
Multipart.form([
  Multipart.field("sku", "A1"),
  Multipart.field("note", "fragile", "text/plain")
])
```

```text output
--b1
Content-Disposition: form-data; name="sku"

A1
--b1
Content-Type: text/plain
Content-Disposition: form-data; name="note"

fragile
--b1--
```

A part without a name is an error.

```lina
import Multipart from "lina::module::Multipart"
---
Multipart.form([{ content: "A1" }])
```

```text error
error[LR001]: a multipart part must have the field `headers.Content-Disposition.name`
```

## `generateBoundary`

Returns a random boundary of `len` characters for a multipart body. The
characters are ASCII letters, digits, `_` and `-`. `len` must be a whole
number from 1 to 70, the lengths RFC 2046 allows; anything else is an
error. Each call gives a
different text.

### Parameters

| Name | Description |
| --- | --- |
| `len` | The number of characters. Defaults to `70`. |

### Examples

The text is random, so this example shows only its length.

```lina
import Multipart from "lina::module::Multipart"
---
sizeOf(Multipart.generateBoundary(24))
```

```json output
24
```

Without an argument the boundary has 70 characters.

```lina
import Multipart from "lina::module::Multipart"
---
sizeOf(Multipart.generateBoundary())
```

```json output
70
```

A boundary looks like this; the text differs on every run.

```lina norun
import Multipart from "lina::module::Multipart"
---
Multipart.generateBoundary(16)
```

It gives a text such as `"Tq3_vZ8-kLm0aXc1"`.

# Types

## `MultipartPart`

```text
type MultipartPart = { headers?: Any, content: Any }
```

One part of a multipart value: what `field` and `file` return and what
`form` takes. `headers` holds the part's headers by name; `field` and
`file` set `Content-Disposition` to an object with `name` and an optional
`filename`, and add `Content-Type` when there is a media type. `content`
is the body of the part.

## `Multipart`

```text
type Multipart = { parts: { _?: MultipartPart } }
```

What `form` returns: the parts under their field names. It is the value
that `output multipart/form-data` writes.
