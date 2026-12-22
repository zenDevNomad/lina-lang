# 3 Static semantics <a id="static"></a>

This chapter covers what is decided about a script before it runs: which language level it uses, how imports and names are resolved, the type language, what the static type checker infers and reports, and which of its findings stop a script from running. Language levels live in `crates/lina-runtime/src/levels.rs`; module loading in `crates/lina/src/loader.rs` and `crates/lina-runtime/src/compile.rs`; type descriptors in `crates/lina-value/src/types.rs`; type syntax in `crates/lina-lower`; the checker in `crates/lina-runtime/src/check/`. Diagnostic codes are listed in the [error catalogue](errors.md#errors.catalogue).

Every module is lowered to one tree, and everything in this chapter applies to that tree.

## 3.1 Language levels <a id="static.levels"></a>

A module MAY declare the level of the language it was written for with `%lina <level>`, where `<level>` is `major.minor` written as two integers (no leading zero in the minor part). The only level defined by this specification is `0.1`, which is also the current level.

- A module without `%lina` MUST be compiled at the current level.
- A level the implementation does not know MUST be rejected with `LC021`, whether it is newer than the current level (`%lina 0.2`, `%lina 1.0`), an unknown older level (`%lina 0.0`) or not a level at all (`%lina latest`). A script MUST NOT silently run with semantics other than those it declares.
- A quoted level (`%lina "0.1"`) is accepted with a deprecation warning `LC022` that suggests the unquoted form.

```lina
%lina 0.2
---
1
```

is rejected: `` error[LC021]: language level `0.2` is newer than this Lina release supports (newest: 0.1) ``.

### 3.1.1 Deprecations <a id="static.levels.deprecation"></a>

A construct that is deprecated at a level still compiles and produces a warning (`LC022`) that names the replacement. It keeps working for at least one minor release.

A level written as a string, `%lina "0.1"`, is accepted:

<!-- test -->
```lina cmd="check"
%lina "0.1"
---
1
```

```text
ok: script.lina
```

## 3.2 Modules and name resolution <a id="static.modules"></a>

### 3.2.1 Import forms <a id="static.modules.forms"></a>

There are four import forms with an unquoted module path. `M` is a module path of `::`-separated identifiers.

| Form | Brings into scope |
| --- | --- |
| `import M` | the module under its last segment: `import lina::core::Strings` makes `Strings::capitalize` available |
| `import M as A` | the module under the alias `A`: `A::name` |
| `import * from M` | every function, variable, type and namespace the module defines, unqualified; the module is also reachable under its last segment |
| `import a, b as c from M` | the listed names; `as` renames one. A name the module does not define is an error (`LC014`) |

A qualified reference `M::name` MAY also be used without any import (`lina::core::Strings::capitalize("abc")` is `"Abc"`); the module is then loaded on first use. A qualified reference whose module resolves, by its path or an alias, but has no such member or does not export it is `LC014`, as `import name from M` is: `acme::U::hidden`, `U::hidden` and `U.hidden` give the same error. A qualified reference whose prefix names no module is `LC003` (`` `acme::Nope::f` is not defined ``), since it cannot tell which part was meant as the module.

There are also forms with a quoted path, which is how a file is named: `import util from "path"` binds the module under an alias, `import * from "path"` binds every function, variable, type and namespace the module defines, unqualified, and `import { a, b as c } from "path"` binds the names listed. A bare name before `from` thus means the module with a quoted path and a member with an unquoted one: `import camelize from "lina::core::Strings"` binds the module to `camelize`, while `import camelize from lina::core::Strings` imports the function ([2.1](syntax.md#syntax.header)):

```lina
%lina 0.1
import util from "./Util.lina"
output application/json
---
[util.twice(3), util.label]
```

`util.twice` and `util::twice` refer to the module member `twice` (the qualified reference `util::twice`). Standard library functions are also reached through its prelude ([3.2.3](#static.modules.stdlib)).

When two imports bring the same name, the first one wins (`import * from lina::core::Dates` before `import * from lina::util::Timer` makes `time` the Dates function); an import in a `do` block wins over the imports outside it.

A module needs no body: declarations that the end of the file follows, without `---`, make a library module. Running such a file as a script fails with `LR005` ("the script has no body: write `---` and the expression it evaluates to"); checking it succeeds.

With a module `util.lina` next to the script `main.lina`:

<!-- test -->
```lina file="util.lina"
export var twice = (n) -> n * 2
export var label = "doubled"
```

```lina title="main.lina"
import util from "./util.lina"
---
[util.twice(3), util.label]
```

```json
[6, "doubled"]
```

### 3.2.2 Module resolution <a id="static.modules.paths"></a>

A module path `a::b::C` names the file `a/b/C.lina` under a module root. The roots are tried in the order they were given; the first file that exists is the module.

- The module roots are the directories given with `--path DIR[:DIR...]` (repeatable) on `lina run` and `lina check`, or configured by the host. When no root is configured, the directory of the main script is the only root. The directories in the `LINA_PATH` environment variable, in the same form, follow those given with `--path`.
- A quoted path (`import x from "./file.lina"`) is a file path relative to the directory of the file that writes the import, the main script or a module, with its extension written out.
- Every module file MUST lie inside a module root or the main script's directory, by the rules for the files a script reads ([5.1.10](formats.md#formats.common.resources)): `..` is resolved by the path's text, and a symbolic link is followed only when its target is relative and stays inside the directory it is in. A path that leaves them is an error (`LC011`, "resolves outside the allowed module directories") whether or not a file is there, so a script cannot read arbitrary files or learn which exist. A file that exists but cannot be read is also `LC011`; a FIFO, a device or a directory is no module (`LC013`).
- A module path that names no standard library module and no file is `LC013` ("there is no module `Nope`").

### 3.2.3 The standard library <a id="static.modules.stdlib"></a>

Standard library modules are named `lina::…` (`lina::Core`, `lina::core::Strings`, `lina::core::Arrays`, `lina::util::Tree`, ...) and need no file. Most are native; a few are written in Lina and bundled with the implementation (`lina::util::Tree`); a native module MAY also have bundled Lina parts, and an import sees both.

- The functions of `lina::Core` are in scope in every module without an import.
- A module additionally sees, without an import and after `lina::Core`, the Lina prelude: the module `lina::Prelude` and then `lina::core::Arrays`, `lina::core::Strings`, `lina::core::Objects`, `lina::core::Numbers`, `lina::core::Dates`, `lina::util::Coercions` and `lina::core::Binaries`, looked up in that order. `lina::Prelude` holds helpers that the other modules do not have.

<!-- test -->
```lina
import Runtime from "lina::Runtime"
---
{ prelude: camelize("order_line"), qualified: Runtime.try(() -> 1).result }
```

```json
{ "prelude": "orderLine", "qualified": 1 }
```

### 3.2.4 Module errors and cycles <a id="static.modules.errors"></a>

- A module that imports itself, directly or through other modules, is an error (`LC010`, "the module `M` imports itself"), reported as itself at the script's import (`language/import-cyclic`):

  ```lina
  %lina 0.1
  import * from acme::Cyc1   // Cyc1 imports Cyc2, which imports Cyc1
  ---
  a
  ```

  `` error[LC010]: the module `acme::Cyc1` imports itself ``

- Any other error of an imported module makes the import fail. It is reported with its own code, at its line and column in the module; a syntax error of a module is `LC011` there. Analysis (`lina analyze`, the language server) reports an error of an imported module at the analyzed script's import that leads to it, as `LC012`, with the module's error as the help.

- `import name from M` where `M` has no `name` is `LC014`.

Each module is compiled once per program, however often it is imported.

### 3.2.5 Name resolution <a id="static.modules.names"></a>

An unqualified name in an expression resolves to the first of:

1. a local binding: a lambda or function parameter, a `do`-block declaration, a pattern binding, `$`/`$$`/`$$$` in shorthand lambdas, innermost scope first;
2. a top-level `var` of the module (declarations are visible in the whole module, before and after their position);
3. an imported name;
4. a function of `lina::Core`, then the Lina prelude;
5. a type name (the name is then a `Type` value) or a declared namespace prefix;
6. an input, in the main script only.

`$`, `$$` and `$$$` outside an implicit lambda match nothing and are `LC003`, in the main script too.

A top-level `var` declared twice is `LC001`, and so is a `do`-block `var` declared twice, unless every declaration is a lambda without a declared type: several such `var`s of one name are overloads, chosen by the number of arguments (and their types, [3.4.4](#static.check.calls)), in the header and in a `do` block. A local binding shadows outer ones.

An imported module reads no inputs: a name in a module that matches nothing in steps 1 to 5 is `LC003`, reported in the module.

By default, a name in the main script that matches nothing in steps 1 to 5 is taken to be an input and looked up at run time; a script that uses an input it is not given fails when it runs (`LR004`). An input that an `input` directive declares is different: a run that does not give it fails before the script runs (`LI007`, [5.1.3](formats.md#formats.common.inputs)). A host MAY restrict the inputs to a declared list; then any other unresolved name is a compile error (`LC003`). A type name that does not resolve is always `LC003`. A namespace prefix used without an `ns` declaration (`{ x#a: 1 }`) is `LC007`.

The runtime meaning of scopes, closures and evaluation order is in [4.1](dynamic.md#dyn.eval).

<!-- test -->
```lina
output application/json
var capitalize = (s) -> "mine:" ++ s
---
capitalize("a")
```

```json
"mine:a"
```

## 3.3 Types <a id="static.types"></a>

Types are values: `typeOf(x)` returns one, `x is T` and type patterns in `match` test against one, and declared parameter, `var`, result and input types are checked with the same descriptors. The same type language serves the static checker, which may answer "maybe" where the runtime test answers yes or no ([3.3.10](#static.types.assignability)).

### 3.3.1 Basic types <a id="static.types.builtin"></a>

| Type | Values |
| --- | --- |
| `Any` | every value; statically also "not known" |
| `Nothing` | no value; the type of an expression that never produces one |
| `Null` | `null` |
| `String`, `Number`, `Boolean` | strings, numbers, `true`/`false` |
| `Date`, `Time`, `LocalTime`, `DateTime`, `LocalDateTime`, `TimeZone`, `Period` | the temporal values of [4](dynamic.md#dyn) |
| `Binary` | byte sequences |
| `Regex` | regular expressions |
| `Range` | ranges such as `1 to 3` |
| `Key` | object keys; a String fits where a `Key` is expected ([3.3.10](#static.types.assignability)), but is no Key: `"a" is Key` is `false` |
| `Namespace` | XML namespaces |
| `Uri` | URIs |
| `Object` | every object |
| `Array`, `Array<T>` | arrays |
| `Type`, `Type<T>` | type values |
| `Dictionary<T>` | objects whose values are all `T`, `{ _?: T }` |
| `SimpleType` | `String \| Boolean \| Number \| DateTime \| LocalDateTime \| Date \| LocalTime \| Time \| TimeZone \| Period` |
| `CData` | an alias of `String`, kept by name for XML output |
| `Function` | every function, whatever its parameters; `(A) -> B` also gives them ([3.3.5](#static.types.functions)) |

### 3.3.2 Arrays and type values <a id="static.types.compound"></a>

`Array<T>` is the arrays whose items are `T`; `Array` alone is `Array<Any>`. At run time every item is tested: `[1, "a"] is Array<Number>` is `false`, `[1, 2] is Array<Number>` is `true`, and a declared parameter of type `Array<String>` rejects `[1, 2]`. A `Range` is not an `Array` for `is`, but a Range fits wherever the checker expects an `Array<Number>`.

`Type<T>` is the type values describing `T`: `String is Type<String>` is `true`. `Dictionary<T>` is `{ _?: T }`, the objects whose values are all `T`.

Only type names are values: a builtin type, a declared `type` (`type Nums = Array<Number>`, then `isArrayType(Nums)`) or a type of a module. A type with arguments or an object type is not an expression; declare it with a name to pass it to a function.

<!-- test -->
```lina
---
[[1, 2], [1, "a"], "x"] map (v) -> match (v) { Array<Number> -> "numbers", _ -> "other" }
```

```json
["numbers", "other", "other"]
```

### 3.3.3 Object types <a id="static.types.objects"></a>

Object types are written as:

| Syntax | Meaning |
| --- | --- |
| `{ a: T, b?: U }` | open: at least these fields; `b` may be absent; other fields allowed |
| `{\| a: T \|}` | closed: no fields besides the declared ones |
| `{- a: T, b: U -}` | ordered: the fields in this order |
| `{-\| ... \|-}` | closed and ordered |
| `{ a*: T }` | the key `a` may repeat; every value is `T` |
| `{ _: T }` | any key; every value is `T` |
| `{ ns#a: T }` | a key in namespace `ns` |
| `{ a @(id: String, lang?: String): T }` | a key with declared attributes |

At run time an object conforms when every declared non-optional field is present, a field that is not `*` appears once, every value of a declared field conforms to its type, and (closed types) no other key is present. Field order is not tested at run time:

<!-- test -->
```lina
%lina 0.1
output application/json
type T = {| a: Number |}
---
[{ a: 1 } is T, { a: 1, b: 2 } is T, { a: 1, a: 2 } is { a: Number }, { a: 1, a: 2 } is { a*: Number }, {} is { a?: Number }]
```

```json
[true, false, false, true, true]
```

A type selector `T.a` is the type of field `a` of object type `T`: `type City = User.address.city`. On a union it is the union of the members' field types, on an intersection the field type of the first member that has the field. A selector naming a field `T` does not have is `LC003` ("the type `User.address` has no field `zip`"), and so is a selector on a type that is not an object type.

### 3.3.4 Unions, intersections and literal types <a id="static.types.unions"></a>

- `A | B` is the values of `A` or of `B`. Unions are flattened and deduplicated; `Nothing` disappears from a union and `Any` absorbs it.
- `A & B` is the values of both. For object types this requires the fields of both: `{ a: 1, b: "x" } is { a: Number } & { b: String }` is `true`, `{ a: 1 }` is not.
- A literal type is a String, Number or Boolean constant used as a type: `type Code = "A" | "B"`, then `"A" is Code` is `true` and `"C" is Code` is `false`. A literal type that is not a constant, such as a string that interpolates (`type Code = "$(prefix)-1"`), is `LC009`; a number literal too large to represent is `LC004` there as in an expression. `typeOf("A")` is `String`: a literal type prints as the type of its value.

<!-- test -->
```lina
type Code = "A" | "B"
---
["A", "C"] map (v) -> match (v) { Code -> "code", _ -> "other" }
```

```json
["code", "other"]
```

### 3.3.5 Function types <a id="static.types.functions"></a>

`(A, b?: B) -> R` is the functions taking an `A` and optionally a `B` and returning `R`; parameter names are optional. At run time `is` with a function type tests only the arity: a function fits when the type's parameter count lies between the function's required parameters (those without defaults) and all its parameters. Parameter and result types are not compared: `((s: String) -> s) is (Number) -> String` is `true`, `((a, b) -> a) is (Number) -> String` is `false` (`language/is-function-type-arity`).

### 3.3.6 Generics <a id="static.types.generics"></a>

Type declarations and functions MAY take type parameters: `type Box<T> = { value: T }`, `var first = <T>(xs: Array<T>): T | Null -> xs[0]`. Builtin signatures also use bounded variables (`T <: Object`). Statically, type variables of a call, of a builtin or of a user function, are bound from the arguments and substituted into the result type (`var n: String = first([1, 2])` is `LC017`, "expected `String` for the variable, got `1 | 2 | Null`"); an unbound variable becomes `Any`. An unbounded type variable fits everything and everything fits it.

Type arguments of a generic alias are applied where the alias is used: `{ value: "a" } is Box<Number>` is `false` and `x: Box<String>` checks the field (`language/is-generic-alias-args`). Inside another `type` declaration the same rule applies. For `type Text = Box<String>`, `objectFields(Text)` reports `String` for the field, and `{ value: 1 } is Text` is `false`.

A generic alias requires exactly its declared number of arguments. A bound such as `T <: Number` requires each argument for `T` to fit `Number`. A recursive reference passes its parameters in declaration order. The checker reports `LC017` for an incompatible argument, a wrong argument count, or an alias that expands to more than 10,000 parts.

### 3.3.7 Type aliases and metadata <a id="static.types.aliases"></a>

`type Name = T` declares an alias. Type declarations are compiled in the order of their dependencies, so a type selector may name a type declared later (`type City = Address.city` before `type Address = …`). The alias keeps its name for `nameOf` and messages, and may be recursive (`type Category = { name: String, children: Array<Category> }`); references to an alias are resolved lazily. A cycle of aliases with nothing in between, where the names refer to each other only through unions, intersections, metadata and other aliases and not through an object, array, function or `Type<…>` type (`type A = B` and `type B = A`, or `type C = C | Number`), is not an error: each reference that closes the cycle stands for `Any`, so `C` accepts every value and `type D = D & { a: Number }` is `{ a: Number }`.

A type MAY carry metadata, `T { key: value, ... }`. The metadata are the options of `as` with that type and are visible through `.^` (and `metadataOf`). Metadata of nested aliases combine, the outermost keys first.

<!-- test -->
```lina
%lina 0.1
import * from lina::core::Types
output application/json
type Money = String { format: "#.00" }
---
{ money: 3 as Money, meta: (3 as Money).^, name: nameOf(Money) }
```

```json
{ "money": "3.00", "meta": { "format": "#.00" }, "name": "Money" }
```

Types of a module are exported with it and can be named qualified (`Module::Type`) or imported.

### 3.3.8 Imported and input types <a id="static.types.lina"></a>

The syntax of types is in [2.6](syntax.md#syntax.types). Types of an imported module are named `util.Customer`; any other dotted name is a type selector, and a dotted name whose first part is neither an import alias nor a type is `LC003`. `input name: T` declares an input's type, which a host checks the input against before running (`LI006`) and which the checker uses as a declared type. The checker can trust it: an input in a format that has only text, such as CSV or XML, is read as the declared type before the script runs ([5.1.11](formats.md#formats.common.declared)), so a CSV column declared `qty: Number` holds Numbers.

### 3.3.9 Static types of expressions <a id="static.types.static"></a>

The checker describes values with the same descriptors, with these conventions:

- A String, Number or Boolean literal has its literal type: `"a"` is `"a"`, not `String`. A `var` without a declared type has the type of its value, so `var s = "a"` makes `s` have the type `"a"`. A string with interpolation is `String`; a date or time literal has its temporal type (a period literal keeps its literal type).
- An array literal is `Array<U>` where `U` is the union of its items' types: `[1, 2]` is `Array<1 | 2>`. An object literal with static keys is a closed object type of its fields; dynamic keys, spreads and namespaced keys make it an open `Object`.
- Literal widening: the result of an operator keeps a literal type only when both operands are literals (`1 + 2` is `3`); otherwise a literal result is widened to its value's type (`n + 1`, with `n: Number`, is `Number`).
- `x as T` has the type `T`; `x is T` is `Boolean`; `a default b` (and `a ?? b`) is the non-null part of `a` united with `b`; `if`/`else` and `match` give the union of their branches.

### 3.3.10 Assignability <a id="static.types.assignability"></a>

Whether a value of static type `S` can be used where `E` is expected is one of yes, maybe and no. Only "no" is ever reported; "maybe" (it depends on the value) is accepted. There are two modes: arguments of calls are checked in argument mode, where a value whose type the checker cannot pin down passes as "maybe" and text stands for a Regex; declared `var`, result and object field types are checked exactly.

1. Everything fits `Any` and a type variable; `Nothing` fits everything. `Any` or a type variable fits anything as "maybe".
2. A union fits when every member fits; something fits a union when it fits some member. Something fits an intersection when it fits every member.
3. A literal type fits when its value conforms to `E`; in argument mode a String literal also fits `Key` and `Regex`. Nothing is converted: `"12"` does not fit `Number`, `1` does not fit `String` or `Date`.
4. `Null` fits only types that accept `null` (`Null`, a union with `Null`, `Any`, a type variable). A type with a `Null` member therefore does not fit a parameter that does not take `Null`, even when its other members do.
5. Scalars: the same type fits; `String` fits `Key`, and in argument mode text fits `Regex`. No other scalar type fits `String`, `Key`, `Number`, `Boolean`, a date or time, `TimeZone`, `Period` or `Binary` ("no": `upper(3)`, `abs("3")` and `isLeapYear(1)` are reported as `LC017`). Other pairs of different scalar types are "maybe" in argument mode and "no" in exact mode. A literal expected type is met by its own value only.
6. A `Range` fits a declared `Array<T>` when `T` accepts every Number, including in an object field or another array. For builtin arguments any `Array` fits any `Array` (items are not compared), except against a bounded type variable, where items that cannot fit the bound make it "no". For arguments of user functions the item types are compared exactly: `Array<1 | 2>` does not fit `Array<String>`. A function with a known signature must accept the arguments allowed by the expected function type and return a value that fits its result type. Type values fit `Type`.
7. Objects: every declared field of `E` must fit (exactly). A field missing from `S` makes it "no" only when `S` is exactly known (an object literal, a closed type); declared object types are open, so it is "maybe". A closed `E` rejects fields of `S` it does not declare.
8. Strings never become arrays or objects; arrays, objects, ranges and functions never change kind. These combinations are "no".

## 3.4 The type checker <a id="static.check"></a>

### 3.4.1 Principles <a id="static.check.principles"></a>

The compiler MUST run the checker on every module it compiles. The checker infers a static type for every expression from literals, declared types, builtin signatures, lambdas and user functions. Whatever it cannot follow is `Any`, which fits everywhere: the checker MUST NOT reject a script because it does not understand it. What it reports depends on whether the types involved come from declarations ([3.5](#static.gating)).

Builtin signatures come from the registry's signature texts (`upper(text: String): String`, one overload per line); a type name in a signature that the parser does not know becomes `Any`.

### 3.4.2 Inference <a id="static.check.inference"></a>

- Inputs without a declared type, values of other modules' functions and anything read from them are `Any`. Values with a declared type (`input payload: T`, typed parameters, `var x: T`, `as T`) have that type.
- A top-level function with a declared result type has that type. Without one, its result type is inferred from its body. Recursion that reaches a function whose result is being inferred gives `Any`.
- Lambda parameters passed to builtins get the types the builtin's signature gives them after binding the other arguments (`xs map (x) -> ...` gives `x` the item type of `xs`).
- The type of an object or array literal, and the result of a generic function, has at most 10,000 parts; a larger one is widened to `Object`, `Array` or `Any`, and the checker stops following it. Without the bound, a type that doubles with each declaration (`var b = { l: a, r: a }`) would grow exponentially with the script.
- Selecting `.name` from an object type gives the field's type (`T | Null` for an optional field, `Array<T>` for `.*name` or a repeated field); from an array it selects from the items; from `null` it is `Null`.

### 3.4.3 Narrowing <a id="static.check.narrowing"></a>

Conditions narrow the types of names and field paths (`payload.a.b`) in the branches they guard:

- `x != null` removes `Null` from `x` in the then branch; `x == null` makes it `Null` there and non-null in the else branch.
- `x is T` splits `x` into the members that are `T` and the rest.
- `&&`, `||` and `!` combine these as expected; `match` cases narrow the scrutinee for later cases and bind typed names.

```lina
%lina 0.1
output application/json
var f = (n: Number) -> n + 1
var m = max([1, 2])
---
if (m != null) f(m) else 0
```

is accepted, while `f(max([1, 2]))` is rejected ([3.4.4](#static.check.calls)).

### 3.4.4 Calls <a id="static.check.calls"></a>

- A call with a number of arguments that no definition of the function takes is `LC018` ("`upper` takes 1 argument, but was called with 2"). This holds for builtins, for functions declared with `var f = (…) -> …` (parameters with defaults may be left out: "`g` takes 1 to 2 arguments, but was called with 0"), for local functions, for imported ones, and for a parameter or variable of a declared function type. A function whose parameters are not known, such as a builtin with overloads of different arities stored in a `var`, is not checked.
- Each argument is checked against the parameter types in coercing mode. An argument that fits no overload is `LC017`, with the message "expected `E`, got `S`" naming the members that do not fit, or "`f` cannot take `S`" when several overloads are involved. A union argument is accepted when each member fits some overload.
- The common case is a nullable result passed to a parameter that does not take `Null`: `max`/`min` results, `functionReturnType(...)`, `fromString(...).result`:

  ```lina
  %lina 0.1
  output application/json
  var link = (off: Number): String -> "/" ++ (off as String)
  ---
  link(max([1, 2]))
  ```

  `` error[LC017]: expected `Number`, got `Null` ``

- A literal argument is checked by value: `var f = (x: "a" | "b") -> …` rejects `f("c")`; `var f = (x: Object) -> …` rejects `f("a")`, and `upper(1)` is rejected because nothing but text fits `String`; `upper(null)` is accepted.
- A constant where a transform operator expects a function is a compile error before the check (`[1, 2] map 5`, `LC024`); a name of an unknown type passed where a function is expected is accepted, and fails when it runs if it holds no function.

### 3.4.5 Operators <a id="static.check.operators"></a>

`+`, `-`, `*` and `/` are checked by running the runtime's operator on representative values of each pair of operand members, so the checker accepts exactly what the runtime accepts. A pair that fails with a type or coercion error is `LC017`. For a union, the message identifies the member pair that fails. Division expects two numbers and identifies which operand has the wrong type. Unary `-` on text or a Boolean is `LC017` too (`-"3"`).

Nullable operands are reported too (`payload.a + 1` with `payload.a: Number | Null`).

`<`, `<=`, `>` and `>=` are checked the same way with the runtime's comparison, leaving out pairs with `Null`: operand types that never compare are `LC017` ("`>` cannot compare `String` with `9`: they have different types", for `s > 9` with `s: String`: the literal keeps its literal type).

An `if` condition, an operand of `!`, `&&` or `||` whose type is known and has no Boolean member is `LC017` ("the condition must be a Boolean, got `"true"`").

### 3.4.6 Declared types <a id="static.check.declared"></a>

A `var` with a declared type and a function with a declared result type are checked in exact mode: a value that cannot have the declared type is `LC017` ("expected `String` for the variable, got `1`"). Parts whose type is not known (inputs, results of functions with untyped parameters) never fail.

Arguments of a user function (also one imported from another module) are checked against its declared parameter types in coerce mode, but the items and fields inside an argument are not coerced: `f([1, 2])` for `var f = (x: Array<String>) -> …` is `LC017` ("expected `Array<String>`, got `Array<1 | 2>`"), and with an argument whose items are only known at run time the call fails there (`LR001`). An operator applied to a nullable operand whose type is known, such as `min([n, 2]) - 1` for a declared `n: Number`, is `LC017` ("`-` cannot be applied to `Number | Null` and `1`: it fails for `Null` and `1`"). A union absorbs literals of its member kinds: `Number | 2` is `Number`.

A declared input type that the input's format can never give is the warning `LC025`: a CSV input is an array of rows whose fields are text, so `input payload: Array<{ address: { city: String } }> format application/csv` warns that the field `address` is declared as Object; a CSV input declared as anything but an array, an XML input declared as anything but an object, a Java properties or URL-encoded input whose fields are declared as objects, and a plain-text input declared as an object or array warn too. Text can be read as any scalar type, a literal type, or a union with one ([5.1.11](formats.md#formats.common.declared)). `LC025` is never an error, also with `--strict`: the run reports the input itself (`LI006`).

### 3.4.7 Selectors <a id="static.check.selectors"></a>

The checker also checks selectors against declared types (`LC019`):

- `.name` or `.*name` on a scalar type: "the selector `.name` needs an Object or an Array, got `String`";
- a range index (`x[0 to 1]`) on a type that is not an array, a string or a Binary: "a range selector needs an Array, a String or a Binary, got `Number`";
- a field that a declared object type does not declare: "the field `name` is not declared on `{ id: Number }`", or "… is not declared on every member of `…`" for a union of object types that declare it only in part. Because declared object types are open, this one is always a warning.

### 3.4.8 Compile-time checks outside the checker <a id="static.check.compile"></a>

The compiler also rejects:

- Selections that cannot apply to a literal: `null..x`, `1..x`, `null[?(...)]`, and an index that is literally `null`, `xs[null]` (`LC015`). A value that turns out `null` at run time is selected null-safely.
- A function annotated `@TailRec()` that calls itself outside a tail position is `LC016` ("`f` is marked `@TailRec` but calls itself outside a tail position"); one that never calls itself is `LC016` ("`f` is marked `@TailRec` but never calls itself").
- Invalid literals: numbers (`LC004`), dates and times (`LC005`), regular expressions (`LC006`); an `input` or `output` directive whose format is unknown (a host's native outputs `application/java` and `application/vnd.lina.value` are left to the host), a bare `output`, text on such a line that is no `name=value` pair (`output application/csv header false`), a property its format does not have, or a property value of the wrong kind (`LC002`, with the message reading or writing would give, such as "unknown writer property `foo` for JSON; known properties are …"); `..` inside an `update` path (`LC008`).

## 3.5 Gating <a id="static.gating"></a>

Gating decides whether a diagnostic of the checker ([3.4](#static.check)) is an error, which stops compilation, or a warning, which a host can read (`Program::warnings`) while the script runs. The other compile-time checks of this chapter ([3.1](#static.levels), [3.2](#static.modules), [3.4.8](#static.check.compile)) are always errors, except the deprecation warning `LC022`.

### 3.5.1 Typed code <a id="static.gating.typed"></a>

A diagnostic is "typed" when the types it is about come from declarations: a declared input, parameter, `var` or result type, an `as T`, or a value computed from one of these. Literal values, untyped inputs and inferred types are untyped. A few diagnostics are typed by construction: arity errors (`LC018`), arguments that do not fit a user function's declared parameters, and mismatches with a declared `var` or result type.

### 3.5.2 Errors and warnings <a id="static.gating.lina"></a>

A checker diagnostic MUST be an error when it is typed or when the script is compiled in strict mode, and MUST otherwise be a warning. The exception is `LC023`, which is always a warning: a `match` on a value of a known type whose cases leave some of its values without a case (no `_` or bare binding; literal cases cover their value, so `"open"` and `"closed"` cover `"open" | "closed"` and `true` and `false` cover Boolean; guards and regex cases cover nothing). Such a value fails the run with "no case of the `match` matches …". A value whose type is not known gets no such warning. An untyped script with a doubtful operation therefore compiles, warns, and fails only if the operation fails when it runs:

```lina
%lina 0.1
---
"a" * 2
```

`lina check` prints `` warning[LC017]: `*` cannot be applied to `"a"` and `2` ... `` and succeeds; `lina run` fails at run time with `LR001`. With a declared type the same kind of problem blocks:

```lina
%lina 0.1
input payload: { a?: Number }
---
payload.a + 1
```

`` error[LC017]: `+` cannot be applied to `Number | Null` and `1`: it fails for `Null` and `1` `` Checking first (`if (payload.a != null) payload.a + 1 else 0`) or a `match` with a `null` arm is accepted.

The warning for a field not declared on an open object type ([3.4.7](#static.check.selectors)) stays a warning in typed code; strict mode makes it an error.

With this `payload.json` as `payload`:

<!-- test -->
```json
{ "a": 2 }
```

```lina
input payload: { a?: Number }
output application/json
---
match (payload.a) { null -> 0, n -> n + 1 }
```

```json
3
```

### 3.5.3 Strict mode and tools <a id="static.gating.strict"></a>

Strict mode turns every checker warning except `LC023` into an error. It is set with `lina analyze <file> --strict` or by a host (`Engine::with_strict_types`).

- `lina check` compiles without running, prints errors and warnings, and exits with 4 when there is an error, 0 otherwise.
- `lina run` compiles the same way; warnings do not stop it and are not printed.
- `lina analyze` reports the warnings of the analysed script only; a module that has errors is reported at the import (`LC012`).

### 3.5.4 Implicit coercions <a id="static.gating.coercion"></a>

The runtime converts nothing implicitly ([4.7.1](dynamic.md#dyn.coercion.implicit)): `"1" + 1`, `"10" > 9`, `if ("true")`, `abs("3")` and `isLeapYear(1)` fail with `LR001`, and the help names the explicit form (`"1" as Number`). Where the checker knows the types, it reports `LC017` before the script runs, as an error in typed code and a warning otherwise ([3.5](#static.gating)).
