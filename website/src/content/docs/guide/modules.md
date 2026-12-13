---
title: Modules
description: Split scripts into modules, share functions and types, use the standard library, and depend on packages.
sidebar:
  order: 11
---

A module is a `.lina` file whose declarations other scripts can use. Modules keep shared logic (a tax rule, a date convention, a type for your order records) in one place, so every mapping that needs it imports the same definition.

## Writing and importing a module

A module is a file of declarations. Mark the declarations that make up its public interface with `export`; the others are private to the module, and an importer that names one gets error `LC014`. A module needs no body: a file that ends after its declarations is a library module. A module may have a body, after `---`, which runs only when the file itself is run as a script; a module without one gives `null` then.

```lina test="local" file="lib/pricing.lina"
export type Line = { price: Number, qty: Number }
export var taxRate = 0.2
export var lineTotal = (line: Line): Number -> line.price * line.qty
export var withTax = (amount: Number, rate = taxRate) -> amount * (1 + rate)
```

`import name from "path"` binds the module to a name of your choice. The path is relative to the importing file and includes the extension. Members are reached with a dot, types too:

```json title="invoice.json" test="local" input
{ "lines": [{ "sku": "P1", "price": 10, "qty": 2 }, { "sku": "P2", "price": 2.5, "qty": 4 }] }
```

```lina title="invoice.lina" test="local"
import pricing from "./lib/pricing.lina"
output application/json
var net = sum(payload.lines map (line: pricing.Line) -> pricing.lineTotal(line))
---
{
  net: net,
  gross: pricing.withTax(net),
  rate: pricing.taxRate
}
```

```json title="Output" test="local" output
{
  "net": 30,
  "gross": 36,
  "rate": 0.2
}
```

`export` works on `var`, `type` and `schema` declarations. Each module is compiled once per run, however many files import it, and a module may not import itself, directly or through others (error `LC010`).

### Importing every name

`import * from "path"` makes every member of a module a plain name, without an alias:

```lina test="star" file="lib/labels.lina"
export var label = (name) -> "Item " ++ upper(name)
export var separator = " / "
```

```lina test="star" file="lib/short.lina"
export var label = (name) -> name
```

```lina title="labels.lina" test="star"
import * from "./lib/labels.lina"
import * from "./lib/short.lina"
output application/json
---
["a", "b"] map (name) -> label(name) ++ separator
```

```json title="Output" test="star" output
[
  "Item A / ",
  "Item B / "
]
```

When two imports bring the same name, the first one wins: `label` above comes from `labels.lina`. An import inside a `do` block wins over the header's imports. The script's own declarations win over every import.

### Importing some names

`import { a, b as c } from "path"` makes only the members you list plain names, each under its own name or under the name after `as`. It works for file modules and standard library modules alike, and for types as well as values:

```lina test="named" file="lib/pricing.lina"
export type Money = { amount: Number, currency: String }
export var vat = 0.2
export var gross = (net) -> net * (1 + vat)
```

```lina title="named.lina" test="named"
import { gross, Money, vat as rate } from "./lib/pricing.lina"
import { capitalize } from "lina::core::Strings"
output application/json
---
{
  label: capitalize("net price"),
  rate: rate,
  total: { amount: gross(100), currency: "EUR" } as Money
}
```

```json title="Output" test="named" output
{
  "label": "Net Price",
  "rate": 0.2,
  "total": {
    "amount": 120,
    "currency": "EUR"
  }
}
```

A name the module does not have is error `LC014`.

### What a module sees

A module sees its own declarations, its own imports and the standard library. It does not see the importing script's declarations, and it does not read the script's inputs: a module that uses `payload` fails to compile with `LC003`, as any name that resolves to nothing does. Pass what a module needs as arguments.

An error in a module, whether it is found when the module compiles or when its code runs, is reported at the module's own line and column.

## Module paths and module roots

Instead of a relative file path, an import can name a module by its path under a **module root**: `"acme::units"` is the file `acme/units.lina` in one of the roots. The directory of the main script is a root; add more with `--path`, repeatable, or with the `LINA_PATH` environment variable (directories separated like `PATH`):

```lina test="roots" file="modules/acme/units.lina"
export var kilograms = (grams) -> grams / 1000
```

```lina title="shipping.lina" test="roots" args="--path modules"
import units from "acme::units"
output application/json
---
{ weight: units.kilograms(2500) }
```

```json title="Output" test="roots" output
{
  "weight": 2.5
}
```

```sh
lina run --path modules -f shipping.lina
LINA_PATH=/opt/lina/modules lina run -f shipping.lina
```

A module path that matches no file is error `LC013`.

## The standard library

Standard library modules are named `lina::…` and need no files. A large part of the library is visible in every script without an import:

| Module | Contents |
| --- | --- |
| [`lina::Core`](/lina/reference/stdlib/lina-core/) | `map`, `filter`, `sum`, `upper`, `splitBy`, `now`, … |
| [`lina::Prelude`](/lina/reference/stdlib/lina-prelude/) | `formatNumber`, `pick`, `omit`, `addDays`, `deepMerge`, … |
| [`lina::core::Arrays`](/lina/reference/stdlib/lina-core-arrays/) | `join`, `partition`, `sumBy`, `take`, … |
| [`lina::core::Strings`](/lina/reference/stdlib/lina-core-strings/) | `capitalize`, `leftPad`, `substringBefore`, … |
| [`lina::core::Objects`](/lina/reference/stdlib/lina-core-objects/) | `mergeWith`, `keySet`, `everyEntry`, … |
| [`lina::core::Numbers`](/lina/reference/stdlib/lina-core-numbers/) | `toHex`, `fromRadixNumber`, … |
| [`lina::core::Dates`](/lina/reference/stdlib/lina-core-dates/) | `today`, `atBeginningOfMonth`, `date`, … |
| [`lina::core::Binaries`](/lina/reference/stdlib/lina-core-binaries/) | Base64 and hex encoding |
| [`lina::util::Coercions`](/lina/reference/stdlib/lina-util-coercions/) | Conversions between types |

When two of these define the same name, the one listed first wins. Every other module is imported like a file module, with its `lina::` name as the path:

```lina test="stdlib"
import Periods from "lina::core::Periods"
import Tree from "lina::util::Tree"
output application/json
---
{
  renewal: ("2024-01-15" as Date) + Periods.months(6),
  hasPaid: Tree.nodeExists({ order: { status: "paid" } }, (value, path) -> value == "paid")
}
```

```json title="Output" test="stdlib" output
{
  "renewal": "2024-07-15",
  "hasPaid": true
}
```

An import of a prelude module works too, which is how you reach a function whose name is a keyword as a value: `import Core from "lina::Core"` and then `Core.with`. Called infix, `with`, `match` and `find` need no import: `text replace /-/ with "+"` (see [Regular expressions](/lina/guide/strings/#regular-expressions)). The [standard library reference](/lina/reference/stdlib/) lists every module.

## Unquoted module paths

A standard library module or a module under a root can also be named without quotes, with `::` between the parts. The unquoted path reads differently after `import`: a bare name imports that **name** from the module, while `import lina::core::Strings` binds the module itself, under its last part or the name after `as`:

| Import | Binds |
| --- | --- |
| `import Strings from "lina::core::Strings"` | the module, as `Strings` (quoted path) |
| `import lina::core::Strings` | the module, as `Strings` |
| `import lina::core::Strings as S` | the module, as `S` |
| `import camelize from lina::core::Strings` | the function `camelize` |
| `import camelize, capitalize as cap from lina::core::Strings` | `camelize`, and `capitalize` as `cap` |
| `import { camelize } from lina::core::Strings` | `camelize`; braces work with both kinds of path |
| `import * from lina::core::Strings` | every name of the module |

So `import camelize from "lina::core::Strings"`, with quotes, binds the module under the name `camelize`, and `import camelize from lina::core::Strings`, without, imports the function. With a quoted path a list of names needs braces. Files are always quoted: `import pricing from "./lib/pricing.lina"`.

A member of a module is written `Module::name`, or `Module.name` when the module has an alias. A full path works without any import:

```lina test="unquoted"
import camelize, capitalize as cap from lina::core::Strings
import lina::core::Periods
import lina::core::Arrays as A
import Strings from "lina::core::Strings"
output application/json
---
{
  camel: camelize("net_price"),
  title: cap("net price"),
  renewal: |2024-01-15| + Periods::months(6),
  total: A::sumBy([{ n: 2 }, { n: 3 }], (item) -> item.n),
  dashed: Strings.dasherize("Net Price"),
  qualified: lina::core::Strings::underscore("Net Price"),
  aliasColons: Strings::pluralize("address")
}
```

```json title="Output" test="unquoted" output
{
  "camel": "netPrice",
  "title": "Net Price",
  "renewal": "2024-07-15",
  "total": 5,
  "dashed": "net-price",
  "qualified": "net_price",
  "aliasColons": "addresses"
}
```

Types of a module are written the same way: `Strings::SomeType`, or `lina::core::Strings::SomeType`. The same forms work for your own modules under a module root: `import acme::units` binds `units`, and `import kilograms from acme::units` imports `kilograms`.

## Packages

A project can depend on libraries of modules kept elsewhere: a directory, a git repository or a jar in a Maven repository. Name them in a `lina.toml` manifest next to your scripts:

```toml title="lina.toml"
[package]
name = "orders"
version = "1.0.0"

[dependencies]
common = { path = "../common" }
money = { git = "https://github.com/acme/lina-money.git", version = "^1.2" }
```

`lina fetch` downloads the dependencies, and theirs, into `.lina/deps/` and records the exact versions in `lina.lock`. Scripts inside the project then import the dependencies' modules by module path, as if they were under a module root. `lina fetch --locked` fails instead of changing `lina.lock`, which is what you want in CI; `lina fetch --update` picks newer versions within the requirements.

## Next steps

- [Types and schemas](/lina/guide/types-and-schemas/): share record types and data contracts between modules.
- [Testing](/lina/tools/testing/): write tests for the functions in your modules.
- [Command line](/lina/tools/cli/): `--path`, `LINA_PATH` and `lina fetch` in detail.
