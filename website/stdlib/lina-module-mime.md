---
module: lina::module::Mime
---

The module reads, writes and matches media types such as
`text/csv; charset=UTF-8`, the values of `Content-Type` headers. A parsed
media type is a `MimeType` object with its type, subtype and parameters.

# Functions

## `fromString`

Parses a media type and returns a result object. On success it is
`{ success: true, result }`, where `result` is a `MimeType`; otherwise it
is `{ success: false, error }`, where `error.message` says what is wrong.
Text without a `/`, or with an empty type or subtype (`"/"`, `"text/"`),
fails; parsing never ends the script.

The type, the subtype and the parameter names are trimmed and written in
lowercase, as media types are case-insensitive. Parameters follow after
`;` as `name=value`: a value is trimmed, and a quoted value loses its
quotes, with `\"` and `\\` read as `"` and `\`, so `toString` and
`fromString` round-trip. A `;` inside quotes does not end the value. A parameter that appears twice keeps its
last value, and a segment without `=` is skipped.

### Parameters

| Name | Description |
| --- | --- |
| `mimeType` | The media type, such as `"text/csv; charset=UTF-8"`. |

### Examples

A media type with a charset.

```lina
import Mime from "lina::module::Mime"
---
Mime.fromString("text/csv; charset=UTF-8")
```

```json output
{
  "success": true,
  "result": {
    "type": "text",
    "subtype": "csv",
    "parameters": {
      "charset": "UTF-8"
    }
  }
}
```

Quotes are removed from values, and a `;` inside them is part of the
value. The repeated `charset` keeps its last value.

```lina
import Mime from "lina::module::Mime"
---
Mime.fromString("Multipart/Form-Data; boundary=\"b;1\"; charset=utf-8; charset=latin1").result
```

```json output
{
  "type": "multipart",
  "subtype": "form-data",
  "parameters": {
    "boundary": "b;1",
    "charset": "latin1"
  }
}
```

Text without a subtype gives an error object.

```lina
import Mime from "lina::module::Mime"
---
Mime.fromString("jsondata")
```

```json output
{
  "success": false,
  "error": {
    "message": "`jsondata` is not a MIME type: it has no subtype"
  }
}
```

## `isHandledBy`

Returns `true` when a handler for `handledMimeType` accepts `mimeType`. The
types must match and the subtypes must match. A `*` as type or subtype of
the handler accepts any value there, and a subtype such as `*+json` accepts
every subtype that ends in `+json`. Parameters are ignored.

Names compare ignoring ASCII case, as media types are case-insensitive
(RFC 2045), and only the handler's side can hold wildcards: a handler for
`application/json` does not accept `application/*`. Both media types need a `type` and a `subtype`; an object without
them, or a `null` argument, is an error.

### Parameters

| Name | Description |
| --- | --- |
| `handledMimeType` | The media type the handler accepts, possibly with `*`. |
| `mimeType` | The media type to check. |

### Examples

A handler for `text/*` accepts CSV.

```lina
import Mime from "lina::module::Mime"
---
Mime.isHandledBy(
  { type: "text", subtype: "*", parameters: {} },
  { type: "text", subtype: "csv", parameters: {} }
)
```

```json output
true
```

A suffix wildcard accepts vendor JSON types.

```lina
import Mime from "lina::module::Mime"
---
Mime.isHandledBy(
  { type: "application", subtype: "*+json", parameters: {} },
  Mime.fromString("application/vnd.api+json").result
)
```

```json output
true
```

Filtering uploads by their content type; parameters such as `charset` are
ignored.

```json input
["text/csv", "application/json", "text/plain; charset=UTF-8"]
```

```lina
import Mime from "lina::module::Mime"
var textual = Mime.fromString("text/*").result
---
payload filter (t) -> Mime.isHandledBy(textual, Mime.fromString(t).result)
```

```json output
[
  "text/csv",
  "text/plain; charset=UTF-8"
]
```

## `toString`

Writes a `MimeType` as text: `type/subtype`, followed by `;name=value` for
each parameter, without spaces. A parameter value that is no token (RFC
2045): one that is empty or contains spaces, control characters, characters
outside ASCII or any of `( ) < > @ , ; : \ " / [ ] ? =`, is put in
double quotes, with `"` and `\` escaped by a backslash. Values must be
text: a number fails. A `null` argument, and a
`MimeType` whose type or subtype is missing or empty, are errors.

### Parameters

| Name | Description |
| --- | --- |
| `mimeType` | The media type to write. |

### Examples

A media type with a charset.

```lina
import Mime from "lina::module::Mime"
---
Mime.toString({ type: "application", subtype: "json", parameters: { charset: "UTF-8" } })
```

```json output
"application/json;charset=UTF-8"
```

A value with a space or a `;` is quoted.

```lina
import Mime from "lina::module::Mime"
---
Mime.toString({ type: "multipart", subtype: "form-data", parameters: { boundary: "a b;c" } })
```

```json output
"multipart/form-data;boundary=\"a b;c\""
```

Parsing and writing again gives a normalised form.

```lina
import Mime from "lina::module::Mime"
---
Mime.toString(Mime.fromString("Text/CSV; header=present").result)
```

```json output
"text/csv;header=present"
```

# Types

## `MimeType`

```text
type MimeType = { type: String, subtype: String, parameters: { _?: String } }
```

A parsed media type: what `fromString` returns in `result`, and what
`toString` and `isHandledBy` take. `parameters` maps each parameter name
to its value; it is `{}` when there are none. A script can name the type
through the import, as in `var t: Mime.MimeType = …`.

## `MimeTypeError`

If `fromString` returns `success: false`, read `error.message` for a text
description of the parse failure.
