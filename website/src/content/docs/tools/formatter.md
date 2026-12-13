---
title: Formatter
description: Give every Lina script the same layout with lina fmt, locally and in CI.
sidebar:
  order: 4
---

`lina fmt` rewrites a script in one consistent layout, so reviews are about what a script does rather than where its spaces go. It parses the script and prints it again from its syntax tree; comments are kept where you wrote them.

```text
lina fmt FILE [--check]
```

Without options it formats the file in place. With `--check` it changes nothing and exits with 1 when the file is not formatted, which is what you want in CI. A script that does not parse is left alone: `lina fmt` prints its first syntax error, with the file, line and column, and exits with 4, the code of compile errors, so CI can tell a broken file from an unformatted one. In the rare case where the parentheses the formatter adds would take a deeply nested script past the [nesting limit](/lina/reference/spec/syntax/#syntax.lina.limits), the script is left as written and `lina fmt` says so in a warning.

## Before and after

A script written in a hurry:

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

Formatting never changes what a script computes: the formatted script compiles to the same program as the original.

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

`--check` prints `FILE is not formatted` for each offending file. Run `lina fmt FILE` to fix it.

## Next steps

- [Editor support](/lina/tools/editors/): format on save.
- [Script structure](/lina/guide/script-structure/): the parts of a script the formatter lays out.
