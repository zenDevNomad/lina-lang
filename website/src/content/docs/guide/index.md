---
title: Language guide
description: How a Lina script works, and a map of the guide.
sidebar:
  label: Overview
  order: 0
---

A Lina script describes the data you want, not the steps to build it. It reads one or more **inputs**, evaluates a single **body** expression, and writes the value of that expression as the **output**, in the format the script asks for.

```lina title="greeting.lina" test="overview"
output application/json
var greeting = "Hello"
---
{
  message: `${greeting}, ${payload.name}!`,
  languages: sizeOf(payload.languages)
}
```

```json title="person.json" test="overview" input
{ "name": "Ada", "languages": ["Rust", "OCaml", "Lina"] }
```

```json title="Output" test="overview" output
{
  "message": "Hello, Ada!",
  "languages": 3
}
```

Three ideas carry the whole language:

- **Everything is an expression.** There are no statements and no assignments. A script is a header of declarations followed by one expression; `if`, `match` and lambdas are expressions too.
- **One value model for every format.** JSON, XML, CSV, YAML and the other formats are read into the same values: objects, arrays, strings, numbers, booleans, dates and `null`. A script that reads XML can write CSV without caring how either is spelled.
- **Values never change.** Functions such as `map` and operators such as `++` return new values. This makes scripts easy to reason about and safe to run in parallel.

## Pages in this guide

| Page | What it covers |
| --- | --- |
| [Script structure](/lina/guide/script-structure/) | The header, `---`, the body, comments |
| [Values and types](/lina/guide/values-and-types/) | Strings, numbers, objects, arrays, dates and the other values |
| [Selectors](/lina/guide/selectors/) | Reaching into data with `.name`, `..name`, `[index]` and friends |
| [Operators](/lina/guide/operators/) | Arithmetic, comparison, logic, concatenation and precedence |
| [Variables and functions](/lina/guide/variables-and-functions/) | `var`, lambdas, `map`, `filter`, `reduce` and infix calls |
| [Conditionals and pattern matching](/lina/guide/conditionals-and-matching/) | `if`/`else` and `match` |
| [Null handling](/lina/guide/null-handling/) | Missing data, `??`, `!` and conditional fields |
| [Numbers, dates and periods](/lina/guide/numbers-dates-periods/) | Exact decimals, temporal values and arithmetic |
| [Strings](/lina/guide/strings/) | Templates, escapes and string functions |
| [Objects and arrays](/lina/guide/objects-and-arrays/) | Building, merging, updating and reshaping collections |
| [Modules](/lina/guide/modules/) | Splitting scripts into files and using the standard library |
| [Types and schemas](/lina/guide/types-and-schemas/) | Type annotations and contracts from JSON Schema, OpenAPI and XSD |
| [Metadata](/lina/guide/metadata/) | Attaching and reading metadata on values |
| [Errors and debugging](/lina/guide/errors-and-debugging/) | Error codes, catching failures, logging |
| [Streaming](/lina/guide/streaming/) | Processing large inputs in constant memory |

## Next steps

- New to Lina? Start with the [Quickstart](/lina/getting-started/quickstart/) or the [Tutorial](/lina/tutorial/).
- Want the precise rules? See the [specification](/lina/reference/spec/).
