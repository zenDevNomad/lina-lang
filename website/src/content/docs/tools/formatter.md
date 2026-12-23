---
title: Formatter
description: Give every Lina script the same layout with lina fmt, locally and in CI.
sidebar:
  order: 4
---

`lina fmt` rewrites a script in one consistent layout and keeps its comments. The formatted script compiles to the same program as the original.

```text
lina fmt FILE [--check]
```

Without options it formats the file in place. With `--check` it changes nothing and exits with 1 when the file is not formatted. A script that does not parse is left alone: `lina fmt` prints its first syntax error and exits with 4.

## Before and after

Before:

```lina title="gross.lina (before)"
output application/json
var rate=0.2 // VAT
---
payload.orders map (order)->{id:order.id,
    // gross amount
  gross:order.net*(1+rate),   tags:["a","b"]}
```

After `lina fmt gross.lina`:

```lina title="gross.lina (after)"
output application/json
var rate = 0.2 // VAT
---
payload.orders
  map ((order) -> {
    id: order.id,
    // gross amount
    gross: order.net * (1 + rate),
    tags: ["a", "b"]
  })
```

The formatter:

- puts spaces around operators, after commas and colons, and around `=` and `->`;
- puts each stage of a pipeline (`map`, `filter`, …) on its own line, and lays out an object or array that spans several lines one entry per line, indented by two spaces; a short object such as `{ a: 1, b: 2 }` stays on one line;
- wraps lambdas that are arguments of an operator such as `map` in parentheses, so where a lambda ends is visible at a glance;
- keeps every line comment and block comment. Comments on their own lines stay on their own lines, and a comment at the end of a line stays at the end of that line. A comment inside a construct the formatter prints on one line (`var x /* rate */ = 1`) moves to the end of the line (`var x = 1 /* rate */`); a line comment never ends up in front of code.

## In editors

The language server formats documents with the same code, so "Format Document" in VS Code, or format-on-save, gives the same result as `lina fmt`. See [Editor support](/lina/tools/editors/).

## In CI

Fail the build when a script is not formatted:

```yaml title=".github/workflows/lint.yml"
- name: Check formatting
  run: |
    for file in $(git ls-files '*.lina'); do
      lina fmt "$file" --check
    done
```

The step stops at the first unformatted file and prints its name. Run `lina fmt FILE` to fix it.

## Next steps

- [Editor support](/lina/tools/editors/): format on save.
- [Script structure](/lina/guide/script-structure/): the parts of a script the formatter lays out.
