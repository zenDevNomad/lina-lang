---
title: Null handling
description: How missing data flows through a script, and the tools for defaults, required values and optional fields.
sidebar:
  order: 7
---

A missing field and an explicit `null` give the same value in Lina: `null`. This page shows how `null` moves through a script and how to replace it, require a value or leave a field out.

An empty CSV cell is different. It is the empty text `""`, unless the input declares a type that allows `null`; see [Typed text inputs](/lina/guide/script-structure/#typed-text-inputs).

## Missing data becomes `null`

Selecting a field that does not exist gives `null`, and every selector applied to `null` gives `null` again. Many standard library functions also pass `null` through: `upper(null)` is `null`. A long path therefore never fails just because a step in the middle is missing:

```lina test="propagate"
output application/json
---
{
  city: payload.customer.address.city,
  nickname: upper(payload.customer.nickname),
  tags: payload.tags map (tag) -> tag
}
```

```json title="order.json" test="propagate" input
{ "customer": { "name": "Ana Ruiz", "email": null } }
```

```json title="Output" test="propagate" output
{
  "city": null,
  "nickname": null,
  "tags": null
}
```

Operations that cannot make sense of `null` fail instead, with an error that names the operation. Arithmetic is one of them:

```lina test="arith"
---
payload.qty + 1
```

```json title="order.json" test="arith" input
{ "customer": { "name": "Ana Ruiz" } }
```

```text title="Error" test="arith" error
error[LR001]: `+` cannot take null and Number `1`
```

## Defaults with `??`

`a ?? b` gives `b` when `a` is `null`, and also when `a` fails because of a bad conversion (`"x" as Number ?? 0`) or a `null` operand (`(payload.qty + 1) ?? 0`). `default` does the same but binds more loosely (see [Precedence](/lina/guide/operators/#precedence)).

```lina test="defaults"
output application/json
---
{
  phone: payload.customer.phone ?? "unknown",
  discount: payload.discount default 0,
  qty: (payload.qty ?? 1) + 1
}
```

```json title="order.json" test="defaults" input
{ "customer": { "name": "Ana Ruiz", "email": null } }
```

```json title="Output" test="defaults" output
{
  "phone": "unknown",
  "discount": 0,
  "qty": 2
}
```

Note the parentheses in the last field: `??` binds more loosely than `+`, so `payload.qty ?? 1 + 1` would mean `payload.qty ?? (1 + 1)`.

## Testing for presence

A postfix `?` asks whether a selection exists and gives a boolean. A field that is present with the value `null` still exists:

```lina test="exists"
output application/json
---
{
  hasEmail: payload.customer.email?,
  hasPhone: payload.customer.phone?
}
```

```json title="order.json" test="exists" input
{ "customer": { "name": "Ana Ruiz", "email": null } }
```

```json title="Output" test="exists" output
{
  "hasEmail": true,
  "hasPhone": false
}
```

`x?.name` is the optional member selector: it selects `name` when `x` is there and gives `null` otherwise. A selector on `null` gives `null` anyway, so the result is the same as for `x.name`. The difference is for the reader and the checker: `?.` says that `x` may be missing.

## Requiring a value

A postfix `!` says that a value must be there. When the selection is missing, or is a field present with the value `null`, the script stops with error `LR005`, so no `null` reaches the output. Like `?`, it follows a selector such as `.name` or `[0]`:

```lina test="required"
output application/json
---
{ invoice: payload.invoiceNumber!, customer: payload.customer.name }
```

```json title="order.json" test="required" input
{ "customer": { "name": "Ana Ruiz" } }
```

```text title="Error" test="required" error
error[LR005]: the required selection is missing
```

## Conditional fields

To leave a field out of an object, rather than writing it as `null`, put the field in parentheses and add `if condition`:

```lina test="conditional"
output application/json
---
{
  customer: payload.customer.name,
  (express: true) if payload.priority == "high",
  (giftNote: payload.note) if payload.note != null
}
```

```json title="order.json" test="conditional" input
{ "customer": { "name": "Ana Ruiz" }, "priority": "high", "note": null }
```

```json title="Output" test="conditional" output
{
  "customer": "Ana Ruiz",
  "express": true
}
```

To drop `null` items from an array, filter them: `items filter (item) -> item != null`.

## Leaving nulls out of the output

Writers can skip null values for you. With the JSON, XML and YAML writers, `skipNullOn` drops nulls from objects (`"objects"`), arrays (`"arrays"`) or both (`"everywhere"`):

```lina test="skipnull"
output application/json skipNullOn="everywhere"
---
{ id: 7, note: null, lines: [1, null, 3], meta: { source: "web", campaign: null } }
```

```json title="Output" test="skipnull" output
{
  "id": 7,
  "lines": [
    1,
    3
  ],
  "meta": {
    "source": "web"
  }
}
```

See the [JSON format page](/lina/formats/json/) for the other writer properties.

## Next steps

- [Types and schemas](/lina/guide/types-and-schemas/): declare which fields may be missing, and let the checker catch unhandled nulls.
- [Errors and debugging](/lina/guide/errors-and-debugging/): what to do when a run fails.
