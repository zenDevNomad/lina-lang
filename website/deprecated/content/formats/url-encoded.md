---
title: URL-encoded forms
description: Read and write application/x-www-form-urlencoded data, as sent by HTML forms and in query strings.
sidebar:
  order: 12
---

| | |
| --- | --- |
| Media type | `application/x-www-form-urlencoded` |
| Short name | `urlencoded` |
| File extension | `.urlencoded` |

## Reading forms

The input is split at `&` into `key=value` pairs. Keys and values are decoded: `+` is a space, and `%XX` escapes are bytes in the `encoding`. The result is an object of strings. A key without `=` has the value null, `key=` has the empty string, and a repeated key stays repeated, so select all of its values with `.*key`. A declared input type reads the values as its types, as for CSV; see [Typed text inputs](/lina/guide/script-structure/#typed-text-inputs).

```text title="search.urlencoded" test="read" input
q=desk+lamp&max=40&color=black&color=white&debug
```

```lina title="search.lina" test="read"
output application/json
---
{
  query: payload.q,
  maxPrice: payload.max as Number,
  colors: payload.*color,
  debug: payload.debug == null
}
```

```json title="Output" test="read" output
{
  "query": "desk lamp",
  "maxPrice": 40,
  "colors": [
    "black",
    "white"
  ],
  "debug": true
}
```

Empty pairs, as in `a=1&&b=2`, are skipped. A malformed escape such as `%G1`, or escaped bytes that are not valid in the encoding, such as `%e9` in UTF-8, are errors that give their offset.

### Reader properties

| Property | Values | Default | Meaning |
| --- | --- | --- | --- |
| `encoding` | charset name | `UTF-8` | The charset of the bytes behind `%XX` escapes. |

## Writing forms

The value must be an object. Each entry becomes `key=value`; a null value writes the key alone, and an array writes one pair per item. Nested objects cannot be written. Letters, digits and `.-*_` stay as they are, a space becomes `+`, and every other character becomes `%XX` escapes.

```lina title="query.lina" test="write"
output application/x-www-form-urlencoded
---
{ q: "lamp & shade", page: 2, tag: ["new", "sale"], debug: null }
```

```text title="Output" test="write" output
q=lamp+%26+shade&page=2&tag=new&tag=sale&debug
```

To build a query string inside a larger output, use `write` on just that part:

```lina title="link.lina" test="inline"
output application/json
---
{
  href: "https://shop.example.com/search?" ++ write({ q: "oak shelf", sort: "price" }, "application/x-www-form-urlencoded")
}
```

```json title="Output" test="inline" output
{
  "href": "https://shop.example.com/search?q=oak+shelf&sort=price"
}
```

### Writer properties

| Property | Values | Default | Meaning |
| --- | --- | --- | --- |
| `encoding` | charset name | `UTF-8` | The charset of the bytes behind `%XX` escapes. A character it cannot represent is an error. |

## Next steps

- [Multipart](/lina/formats/multipart/): form uploads with files.
- [`lina::core::URL`](/lina/reference/stdlib/lina-core-url/): encoding single URL components.
- [Data formats overview](/lina/formats/): how input and output formats are chosen.
