---
title: Multipart
description: Read and write multipart/form-data and other multipart bodies with Lina.
sidebar:
  order: 13
---

Multipart bodies carry several parts, each with its own headers and content: file uploads from HTML forms, or a JSON document sent together with an attachment.

| | |
| --- | --- |
| Media type | `multipart/form-data` (also `multipart/mixed`, `multipart/related`, `multipart/alternative` and any other `multipart/*`) |
| Short name | `multipart` |
| File extension | `.multipart` |

## The value of a multipart body

Reader and writer use the same shape:

```text
{
  preamble: "text before the first part (optional)",
  parts: {
    <name>: { headers: { <header>: <value>, … }, content: <value> },
    …
  }
}
```

A part's name comes from the `name` parameter of its `Content-Disposition` header, or is `part<index>` when there is none.

## Reading multipart

Boundary lines follow RFC 2046: `--` and the boundary at the start of the body or after a CRLF, ended by CRLF; the closing one adds `--`. A line that only looks like a boundary, such as one after a bare LF, is content. The boundary is the `boundary` property's, or else the one on the first line that starts with `--`. A body without a closing boundary is an error, so a cut-off upload does not lose its last part silently. Each part's content is read with the reader for its `Content-Type`: JSON, XML, CSV, YAML, text, URL-encoded, properties and nested multipart become values; any other type gives a Binary. A part without a `Content-Type` is read as `defaultContentType`.

```text title="upload.multipart" test="read" input crlf
--lina-boundary
Content-Type: application/json
Content-Disposition: form-data; name="order"

{ "id": "A-17", "items": 2 }
--lina-boundary
Content-Type: text/plain
Content-Disposition: form-data; name="note"

Leave at the door
--lina-boundary--
```

```lina title="upload.lina" test="read"
output application/json
---
{
  orderId: payload.parts.order.content.id,
  note: payload.parts.note.content,
  noteType: payload.parts.note.headers."Content-Type"
}
```

```json title="Output" test="read" output
{
  "orderId": "A-17",
  "note": "Leave at the door",
  "noteType": "text/plain"
}
```

The `Content-Disposition` header itself is read as an object of its parameters, so `payload.parts.order.headers."Content-Disposition".name` is `"order"`. Each part's content also carries metadata: `raw` (its bytes), `mediaType` and `mimeType`.

### Reader properties

| Property | Values | Default | Meaning |
| --- | --- | --- | --- |
| `defaultContentType` | media type | `application/octet-stream` | How to read parts without a `Content-Type` header. |
| `boundary` | String | | The boundary that separates the parts. Without it, the boundary of the first line that starts with `--`. |

## Writing multipart

Each entry of `parts` is written as a part: the boundary line, its headers, an empty line and its content, with CRLF line breaks. For `multipart/form-data` a `Content-Disposition: form-data; name="…"` header is added when the part has none. The part's `Content-Type` chooses the writer for its content; without one, the content is written as bytes. Parts without `content` are skipped.

```lina title="send.lina" test="write"
output multipart/form-data boundary="lina-boundary"
---
{
  parts: {
    order: { headers: { "Content-Type": "application/json" }, content: { id: "A-17", items: 2 } },
    note: { headers: { "Content-Type": "text/plain" }, content: "Leave at the door" }
  }
}
```

```text title="Output" test="write" output
--lina-boundary
Content-Type: application/json
Content-Disposition: form-data; name="order"

{
  "id": "A-17",
  "items": 2
}
--lina-boundary
Content-Type: text/plain
Content-Disposition: form-data; name="note"

Leave at the door
--lina-boundary--
```

The real output ends every line with CRLF, as multipart requires.

### Writer properties

| Property | Values | Default | Meaning |
| --- | --- | --- | --- |
| `boundary` | String | random | The boundary between parts: 1 to 70 letters, digits, spaces or `'()+_,-./:=?`. When a part's content holds a line that starts with `--` and the boundary, writing fails, since the body would not read back. Without it a boundary is generated that occurs in no part, different on every run. |

The standard library module [`lina::module::Multipart`](/lina/reference/stdlib/lina-module-multipart/) has helpers for building parts, and [`lina::module::Mime`](/lina/reference/stdlib/lina-module-mime/) parses media types.

## Next steps

- [URL-encoded forms](/lina/formats/url-encoded/): simple forms without files.
- [Binary](/lina/formats/binary/): content that is not text.
- [Data formats overview](/lina/formats/)
