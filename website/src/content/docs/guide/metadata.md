---
title: Metadata
description: Attach metadata to values with <~, read it with .^, and inspect the media type, encoding and raw bytes of inputs.
sidebar:
  order: 13
---

Every value can carry metadata: a small object of extra facts that travels with the value without being part of it. Inputs use it to tell you how they were read, and you can attach your own, for example to remember which system a value came from.

## Attaching and reading metadata

`value <~ { … }` attaches metadata. `.^` selects all of it as an object, and `.^name` one entry; quote names that are not plain words. A value without metadata gives `{}`, and a missing entry gives `null`.

```lina test="attach"
output application/json
var price = 19.99 <~ { currency: "EUR", "source-system": "erp" }
---
{
  value: price,
  all: price.^,
  currency: price.^currency,
  system: price.^"source-system",
  missing: price.^tax,
  plainIsEmpty: isEmpty("text".^)
}
```

```json title="Output" test="attach" output
{
  "value": 19.99,
  "all": {
    "currency": "EUR",
    "source-system": "erp"
  },
  "currency": "EUR",
  "system": "erp",
  "missing": null,
  "plainIsEmpty": true
}
```

The value itself is unchanged: `price` still prints as `19.99`, compares equal to `19.99` and is written to the output without its metadata.

## How long metadata lasts

Metadata belongs to one value. It stays with the value when you store it in a variable, an array or an object and select it again, but a computation produces a new value without it, and a second `<~` replaces the metadata rather than adding to it:

```lina test="lifetime"
output application/json
var price = 19.99 <~ { currency: "EUR" }
---
{
  selectedAgain: [price][0].^currency,
  afterMath: (price * 2).^currency,
  replaced: (price <~ { checked: true }).^
}
```

```json title="Output" test="lifetime" output
{
  "selectedAgain": "EUR",
  "afterMath": null,
  "replaced": {
    "checked": true
  }
}
```

To combine entries, build the new object yourself: `price <~ (price.^ ++ { checked: true })`.

`<~` sits at the same level as `map` and `filter`, so `a ++ b <~ meta` attaches the metadata to the joined value. Write the name directly after `^`; in `x.^ map f` the space makes `map` the operator.

## Input metadata

Every input is read with metadata that describes it:

| Entry | Meaning |
| --- | --- |
| `mediaType` | The media type it was read as, such as `application/json` or `application/csv` |
| `encoding` | The character encoding, such as `UTF-8` |
| `raw` | The original bytes, as a `Binary` |

```json title="order.json" test="input" input
{ "id": "A-7", "amount": 12.5 }
```

```lina test="input"
output application/json
---
{
  mediaType: payload.^mediaType,
  encoding: payload.^encoding,
  rawType: typeOf(payload.^raw)
}
```

```json title="Output" test="input" output
{
  "mediaType": "application/json",
  "encoding": "UTF-8",
  "rawType": "Binary"
}
```

`raw` is useful when a script must pass the input on unchanged, compute a checksum over the exact bytes, or read it again in another format with `read`.

## Next steps

- [Errors and debugging](/lina/guide/errors-and-debugging/): find out why a script does not do what you expect.
- [Data formats](/lina/formats/): how each format sets the media type and encoding.
- [Specification: dynamic semantics](/lina/reference/spec/dynamic/): the precise rules for metadata.
