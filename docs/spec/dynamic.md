# 4 Dynamic semantics <a id="dyn"></a>

This chapter defines what a compiled script computes: the order in which expressions are evaluated, the values they produce, how `null`, equality, ordering, numbers, coercions, strings and temporal values behave, the execution limits, and the runtime error model. Examples are Lina scripts; a one-line example such as `var x = 1 --- x` puts the header and the body on one line, as `lina run` accepts them.

The value model is implemented in `crates/lina-value` (`lib.rs`, `number.rs`, `object.rs`, `temporal/`, `types.rs`). The evaluator, coercions, operators and limits are in `crates/lina-runtime` (`eval.rs`, `ops.rs`, `coerce.rs`, `ctx.rs`, `error.rs`, `stdlib/`).

## 4.1 Evaluation <a id="dyn.eval"></a>

### 4.1.1 Evaluation order <a id="dyn.eval.order"></a>

Evaluation is strict, apart from the exceptions listed in [4.1.2](#dyn.eval.laziness). In particular:

- The operands of an operator are evaluated left to right, before the operator applies.
- The arguments of a function call are evaluated left to right, before the call. An argument the function never uses is still evaluated: `var k = (a, b) -> a --- k(1, 1 / 0)` fails with `LR003`.
- Array items and object members are evaluated in source order when the array or object is built. Selecting one field does not skip the others: `{a: 1, b: 1 / 0}.a` fails.
- Side effects of `log` happen in that order: `[log("a", 1), log("b", 2)]` logs `a - 1` before `b - 2`.

Constant subexpressions MAY be evaluated when the script is compiled. An operator on constants that would fail is left for the run, so `if (true) 1 else "x" * 2` gives `1`; the checker reports the doubtful operation ([3.4.5](static.md#static.check.operators)).

### 4.1.2 What is lazy <a id="dyn.eval.laziness"></a>

- **Inputs** (`payload`, `vars`, `attributes`, named `-i` inputs) given as bytes are parsed in their format when the script first uses their value, at most once per run. An input the script never uses is never parsed, so a malformed one does not fail the run (`language/input-malformed-unused`, `language/input-malformed-unused-branch`). A malformed input that is used fails at that point with `LR007` and the message it would have had when read up front ("cannot read the input `vars` as JSON: …"); on the command line this is still exit code 3. `try` catches it, with the kind `InputReadFailed` (`language/input-malformed-try`). An input given as a stream is read to its end before the script runs and then parsed in the same way; a `payload` that is streamed record by record is read as the script runs.
- The metadata of an input that does not depend on its content is available without parsing it: `input.^mediaType`, `input.^encoding` and `input.^raw` (`language/input-malformed-metadata-only`, `language/meta-mediatype-inputs`). `input.^` parses the input and, when it cannot be parsed, gives just those three entries (`language/input-malformed-metadata-all`). Any other metadata key, and every other use of the input, needs its value: passing it to a function, binding it to a variable, `is`, `typeOf` and selectors. An input is also read when a `var` or an argument merely holds it without using it (`var x = vars` in a `do` block, `f(vars)` for an `f` that ignores its argument).
- An input with a declared type (`input payload: Order`) is parsed when the run starts, so that it is checked against the type before the script runs (`LI006`, [3.4](static.md#static.check)). An input in a format that has only text (CSV, XML, Java properties, URL-encoded forms, plain text) is read as its declared type at that point: text where a Number, Boolean, date or other scalar is declared becomes that value, as `as` converts it, and the script sees the converted value ([5.1.11](formats.md#formats.common.declared)). Inputs without a declared type are lazy as above, and keep their text.
- **Header `var` declarations** are evaluated on first use, at most once per run (but see the end of this section for unused ones). Header variables may refer to variables declared later in the header (`var b = a + 1  var a = 1` is valid).
- **`&&` and `||`** evaluate their right operand only when the left one does not decide the result: `false && (1 / 0 == 1)` is `false`, `true || (1 / 0 == 1)` is `true`.
- **`default`** (and `??`) evaluates its right operand only when the left one is `null` or fails in a way `default` catches ([4.11.3](#dyn.errors.catching)).
- **`if`/`else`, `match` and its guards** evaluate only the taken branch.
- **Function and lambda bodies** run when they are called, every time they are called.

Variables declared in a `do` block are evaluated in order when the block is entered, whether or not the body uses them: `do { var x = 1 / payload.z --- "ok" }` fails with `LR003`.

Every header `var` of the main script is evaluated, so one that fails makes the script fail even when nothing uses it (`language/header-var-eager-failure`). Lina evaluates a variable when it is first read and the remaining ones after the body; the output is the same, and only the order of `log` lines can differ.

<!-- test -->
```lina
var later = early + 1
var early = 1
---
[later, false && (1 / 0 == 1), true || (1 / 0 == 1), if (true) 1 else 1 / 0]
```

```json
[2, false, true, 1]
```

### 4.1.3 Scoping <a id="dyn.eval.scoping"></a>

Names are resolved lexically when the script is compiled ([static semantics](static.md#static.modules.names)). At run time:

- Header declarations (`var`, `type`, `ns`) are visible in the whole module body and in each other.
- A `do { … --- body }` block opens a scope. Its declarations are visible in the rest of the block and its body, and not outside.
- Function and lambda parameters open a scope for the body.
- An inner declaration shadows an outer one with the same name. `var x = 1 --- do { var x = 2 --- x }` is `2`, and `x` outside the block is still `1`.
- A header `var` shadows an imported name and a `lina::Core` function of the same name. With `import capitalize from lina::core::Strings` and `var capitalize = (s) -> "mine:" ++ s`, `capitalize("a")` is `"mine:a"`.
- A parameter default sees the parameters before it: `var f = (a, b = a + 1) -> [a, b]` gives `[1, 2]` for `f(1)`. A later parameter is not in scope there; the name refers to whatever it names outside the function.
- Declaring the same top-level `var` twice is a compile error (`LC001`).

### 4.1.4 Functions and closures <a id="dyn.eval.functions"></a>

Lambdas (`(x) -> body`) are values of type `Function`; a function is a `var` bound to one. A lambda captures the values of the variables it refers to when it is created, so it can be returned and called later:

<!-- test -->
```lina
var adder = (n) -> (x) -> x + n
var add2 = adder(2)
---
[add2(1), [1, 2, 3] map adder(10)($)]
```

```json
[3, [11, 12, 13]]
```

A function passed to `Runtime.eval` or `Runtime.run` in `inputValues`, or returned in the `result.value` of `Runtime.eval`, retains the variables, types and inputs of the script that defined it. This includes callbacks into the calling script. All these calls share the original run's limits. A function created by a script cannot be called from an independent run. That call fails with `LR001`.

A function value cannot be written by an output format: writing `{f: (x) -> x}` as JSON fails with `LR007` ("cannot write a Function as JSON"). Functions declared in the same header (or in the same `do` block) can call each other, so mutual recursion works. A function of a `do` block sees the block's `var`s declared before it, as every declaration does, and a `var` after it may call it; a `var` whose value calls a function declared after that `var` fails with `LR004` ("a function of the `do` block is used before its declaration").

Parameters MAY have defaults (`var f = (a, b = 10) -> a + b`; `f(1)` is `11`). Calling a function with a number of arguments that none of its overloads takes is `LC018`; when the checker cannot see the function, the call fails with `LR001` when it runs (`fs[payload](1, 2)` with `var fs = { f: (a) -> a }` and the payload `"f"`: "the function takes 1 argument, but was called with 2 arguments"). Only a lambda that a builtin calls may declare fewer parameters than it is passed (`xs map (item) -> …` ignores the index). A declared return type is checked by the checker before the run ([3.4](static.md#static.check)). It is also checked when the function returns: `var f = (x): Number -> x --- f("a")` fails with `LR001`. Arguments of a call written in the script are checked against the declared parameter types, and are not converted; an argument of another type fails with `LR001` ("the argument `a` of `f` must be Number, got String `"3"`" for `f(payload)` with `var f = (a: Number) -> a` and the payload `"3"`, with the help ``a String is not a Number: write `"3" as Number` ``). A Range passes for an Array whose items may be any Number, such as `Array` or `Array<Number>`; for `Array<String>` it fails. A builtin checks callback parameters just as a direct call does. The checker reports `LC017` when it knows the argument has the wrong type. Otherwise the call fails with `LR001` when it receives such a value. For example, `[1] reduce ((item: String, acc = "") -> acc)` fails during checking.

<!-- test -->
```lina
output application/json
var double = (n: Number): Number -> n * 2
---
double("21" as Number)
```

```json
42
```

### 4.1.5 Overload resolution <a id="dyn.eval.overloads"></a>

A name may have several declarations (overloads), in the header or in a `do` block: several `var`s of one name, each bound to a lambda without a declared type (`var f = (x: Number) -> "num"`, `var f = (x: String) -> "str"`). A call is resolved at run time:

1. Overloads whose parameter count does not fit the arguments are skipped.
2. The first declared overload whose parameter types accept the arguments as they are wins. An untyped parameter or `Any` accepts everything, so an `Any` overload declared first hides later, more specific ones.
3. If none fits, the call fails with `LR001`. When the arguments are known statically, the checker reports `LC017` instead.

Arguments are never converted to fit an overload ([4.7.1](#dyn.coercion.implicit)): `f(true)` fails, as neither `Number` nor `String` takes a Boolean, and `g("21")` fails with the help ``a String is not a Number: write `"21" as Number` ``.

<!-- test -->
```lina
var f = (x: Number) -> "num"
var f = (x: String) -> "str:" ++ x
var g = (x: Number) -> x + 1
---
[f(1), f("12"), g("21" as Number)]
```

```json
["num", "str:12", 22]
```

Two declarations with the same parameter list are allowed; the first one is the one called. An overloaded function used as a value (`xs map f`) is called with as many arguments as its longest parameter list.

### 4.1.6 Implicit lambdas <a id="dyn.eval.implicit"></a>

In the right operand of an infix call (`xs map …`) whose function takes a function in that position, an operand that is not already a lambda becomes the body of an implicit lambda. Inside it, `$` is the first parameter, `$$` the second and `$$$` the third. The lambda's arity is that of the expected function type: two for `map`, `filter`, `orderBy`, `groupBy`, `distinctBy`, `flatMap`, `maxBy`, `minBy`, `reduce` (`$` is the item, `$$` the index or, for `reduce`, the accumulator); three for `mapObject`, `filterObject`, `pluck` (`$` value, `$$` key, `$$$` index); one for `every`, `some` and similar; none for `onNull`, `orElse` and `orElseTry`, whose function is the fallback, called without arguments (`xs map ($.nickname onNull $.name)`: the `$` of the fallback is that of the outer lambda). For functions declared in the script, the arity comes from the declared parameter's function type.

<!-- test -->
```lina
{ a: [10, 20] map ($ + $$), b: {a: 1, b: 2} mapObject ($$): $$$ }
```

```json
{ "a": [10, 21], "b": { "a": 0, "b": 1 } }
```

An operand that does not use `$`, `$$` or `$$$` and can never be a function (a literal, an array, an object, an operator's result) is a compile error, `LC024`, whose help shows the function to write instead: `xs map 5` fails, `xs map (x) -> 5` maps every item to `5`; `x onNull "n/a"` and `try(f) orElse 0` fail too, `x onNull () -> "n/a"` and `try(f) orElse () -> 0` do not (`x default "n/a"` gives a value for null without a function). A name stays the function it holds: `xs map upper` applies `upper` to every item; a name whose value is not a function fails when the call runs (`LR001`, with the same help). The replacement of `text replace matcher with replacement` is not a function operand: it is text or a function (`"a-b" replace "-" with "+"`). Prefix calls never create implicit lambdas: `maxBy([1, 2], $ * -1)` is `LC003` (`$` is not defined). Implicit lambdas nest; an inner `$` refers to the innermost one (`[[1, 2], [3]] map ($ map $ * 10)`).

### 4.1.7 Recursion and `@TailRec` <a id="dyn.eval.recursion"></a>

Functions may call themselves directly or through other functions. Each call adds one level of call depth, except a function's call to itself in tail position (the result of the body, also through `if`, `match` and `do`), which reuses the current level. Mutual recursion between functions always adds depth. Exceeding the depth limit (default 10,000, `--max-depth`) ends the run with `LR010` ([4.10](#dyn.limits)).

A lambda bound to a `var` is such a function: `var sum = (n, acc) -> if (n <= 0) acc else sum(n - 1, acc + n)` calls itself in tail position and runs `sum(100000, 0)` at constant depth.

A function annotated `@TailRec()` (`@TailRec var f = (…) -> …`) MUST call itself, and only in tail position; otherwise compilation fails with `LC016` ("`f` is marked `@TailRec` but calls itself outside a tail position", or "… but never calls itself"), also on a local function of a `do` block. The annotation asserts what the evaluator already does for self tail calls, so they run in constant depth:

<!-- test -->
```lina
@TailRec()
var loop = (n, acc) -> if (n == 0) acc else loop(n - 1, acc + 1)
---
loop(100000, 0)
```

```json
100000
```

## 4.2 Values <a id="dyn.values"></a>

Values are immutable. Strings, arrays, objects and binaries are reference counted, so passing them around never copies data. Every value has exactly one of the types below; `typeOf(v)` returns it as a Type value.

| Type | Values |
| --- | --- |
| `Null` | `null` |
| `Boolean` | `true`, `false` |
| `Number` | arbitrary-precision decimals ([4.6](#dyn.numbers)) |
| `String` | Unicode text ([4.8](#dyn.strings)) |
| `Array` | ordered sequences of values |
| `Object` | ordered sequences of key-value members ([4.2.1](#dyn.values.objects)) |
| `Range` | inclusive integer ranges ([4.2.4](#dyn.values.range)) |
| `Date`, `Time`, `LocalTime`, `DateTime`, `LocalDateTime`, `TimeZone`, `Period` | temporal values ([4.9](#dyn.temporal)) |
| `Binary` | byte sequences ([4.2.7](#dyn.values.binary)) |
| `Regex` | compiled regular expressions |
| `Key` | object keys as values: name, namespace, attributes |
| `Namespace` | an XML namespace prefix and URI |
| `Uri` | text of its own type (`"urn:x" as Uri`) |
| `Type` | types as values (`String`, `typeOf(x)`) |
| `Function` | functions and lambdas |

Any value MAY also carry metadata ([4.2.3](#dyn.values.metadata)). Metadata does not change a value's type.

### 4.2.1 Objects <a id="dyn.values.objects"></a>

An object is an ordered sequence of members. Keys MAY repeat; every member is kept, in order:

<!-- test -->
```lina
var o = {a: 1, b: 2, a: 3}
---
{ first: o.a, all: o.*a, size: sizeOf(o), keys: keysOf(o), idx: o[2], merged: {x: 1} ++ {x: 2} }
```

```json
{ "first": 1, "all": [1, 3], "size": 3, "keys": ["a", "b", "a"], "idx": 3, "merged": { "x": 1, "x": 2 } }
```

- `.key` selects the value of the first member with that key; `.*key` selects all of them.
- `o[n]` selects the value of the n-th member.
- `++` on objects appends members and keeps duplicates.
- A spread `(x)` in an object literal ([2.2.1](syntax.md#syntax.lina.grammar)) splices in the members of an Object, or of every Object item of an Array, in order. A null spreads nothing, and so does a null item of an Array, as a null is no value to select from ([4.3](#dyn.null)): `{(xs)}` with `xs` = `[{a: 1}, null, {b: 2}]` is `{a: 1, b: 2}`. Any other value, or an item that is neither an Object nor null, fails with `LR001`.
- Writers emit members in order; the JSON writer writes duplicate keys as they are.

### 4.2.2 Keys, namespaces and attributes <a id="dyn.values.keys"></a>

A key has a local name, an optional namespace and optional attributes. Attributes are themselves an ordered list of name-value pairs. `ns s http://example.com/s` declares a prefix, `s#item` is a qualified key, and `item @(id: "7")` gives a key attributes.

<!-- test -->
```lina
ns s http://example.com/s
var o = { s#item @(id: "7", kind: "x"): "v" }
---
{ v: o.s#item, id: o.s#item.@id, attrs: o.s#item.@, uri: (keysOf(o)[0]).#, name: keysOf(o)[0] as String }
```

```json
{ "v": "v", "id": "7", "attrs": { "id": "7", "kind": "x" }, "uri": "http://example.com/s", "name": "item" }
```

The namespace and the attributes of a key travel with its value in some places. An item of a multi-value selection (`o.*item`, `o..`, `o..item`) and a value that `mapObject`, `filterObject`, `pluck`, `groupBy`, `orderBy` or `distinctBy` passes to its function keep both: `o.*item map $.#` and `o mapObject (v, k) -> { (k): v.# }` give the namespace of each key. A single selected value keeps only the attributes: bound to a name or passed to a function, `o.s#item` gives `.#` null. `.#` of a selection of several values (`o.*item.#`, `o..#`) is null.

`keysOf`, `pluck`'s `$$` and `mapObject`'s `$$` give keys as `Key` values. A Key equals the String of its local name only when it has no namespace or attributes. The same rule applies to `contains` and `indexOf`. For a qualified key, `as String`, `~=` and interpolation still use its local name. `as Number` and `as Boolean` convert a Key like its name; it does not convert to Date, Period or Binary. An unqualified key has the empty namespace; equality treats no namespace and the empty namespace alike.

When a value is selected by a key that has attributes, the attributes travel with the value for `.@`: `{b: x.a}.b.@id` reads the `id` of `a`. A writer writes the attributes of the key a value is written under, so `{b: x.a}` written as XML gives `b` none; `b @((x.a.@)): x.a` copies them.

### 4.2.3 Metadata <a id="dyn.values.metadata"></a>

`v <~ {k: …}` attaches metadata to a value; `v.^` returns the metadata object and `v.^k` one entry. Their syntax is in [2.2.1](syntax.md#syntax.lina.grammar) and [2.4](syntax.md#syntax.selectors). A second `<~` replaces the metadata rather than merging it, so `<~ {}` removes it, whatever the value and however the empty Object is given: `(5 <~ {x: 1} <~ {}).^` is `{}` and `.^x` of it is `null`. A value without metadata has `.^` equal to `{}` and `.^k` equal to `null`.

- Metadata does not affect type tests or equality: `([1] <~ {k: 1}) == [1]` is `true`.
- Operations build new values without metadata: `map`, `++`, `upper` and similar drop it.
- A variable and a parameter hold the value with its metadata: with `var m = [1] <~ {x: 1}` and `var f = (v) -> v.^x`, `m.^x` and `f(m)` are both `1`.
- `as T {format: …, locale: …}` records its options as metadata on the result ([4.7.3](#dyn.coercion.explicit)); some writers use them ([formats](formats.md#formats)).
- Inputs carry `raw` (the input bytes as Binary), `encoding` and `mediaType`, in that order: `payload.^mediaType` is `"application/json"`. Fields inside an input carry no `raw`.

<!-- test -->
```lina
%lina 0.1
output application/lina
var tagged = [1, 2] <~ { batch: "B7" }
---
{ kept: tagged.^batch, replaced: (("v" <~ { a: 1 }) <~ { b: 2 }).^, dropped: (tagged map (x) -> x * 2).^, equal: tagged == [1, 2] }
```

```lina
{
  kept: "B7",
  replaced: {
    b: 2
  },
  dropped: {},
  equal: true
}
```

### 4.2.4 Ranges <a id="dyn.values.range"></a>

`a to b` is a Range: the integers from `a` to `b` inclusive, counting down when `b < a` (`4 to 1` is `[4, 3, 2, 1]`). A non-integral start keeps its fraction (`1.5 to 3` is `[1.5, 2.5]`). A Range behaves like an array for selectors and collection functions and is written as an array, but its type is `Range`: `(1 to 3) is Array` is `false` and `(1 to 3) == [1, 2, 3]` is `false`. Array patterns also accept ranges. The tail of `[head, ...tail]` is the remaining Range or `[]` after the last item. Updating a Range by index builds an Array, so `(1 to 3) update { [0] -> 9 }` gives `[9, 2, 3]`. In a selector (`xs[1 to 2]`, `s[0 to 1]`) a range selects a slice ([4.8](#dyn.strings)).

### 4.2.5 Regex, Type and Function values <a id="dyn.values.other"></a>

- `/re/` is a Regex value. It is written to JSON as its pattern and to `application/lina` as `/re/`. `"re" as Regex` builds one at run time; a pattern that does not compile fails there, and is `LC006` as a literal. A pattern runs on the linear-time `regex` engine when it can, and on a backtracking engine when it needs lookaround, backreferences, `\G`, atomic groups or possessive quantifiers ([1.7](lexical.md#lex.literals.regex)).
- `scan`, `find`, `replace`, `splitBy` and `countMatches` take successive matches from left to right: after an empty match the next search starts one character later, an empty match directly after a non-empty one counts (`"aaa" replace /a*/ with "X"` is `"XX"`), and `\G` matches where the previous match ended, also inside a lookbehind (`"ABCDEFG" splitBy /(?<=\G.{3})/` is `["ABC", "DEF", "G"]`, `core/regex-continue-splitby`). `matches`, `match` and a `matches re ->` arm need the whole text to match (`"ab" match /a|ab/` is `["ab"]`).
- One search of a backtracking pattern may take at most 1,000,000 backtracking steps. A search that needs more fails with `LR012` ("the regular expression /…/ needs more than 1000000 backtracking steps on this input"), which `try` and `orElse` catch and `default` does not. A search checks the deadline and cancellation (`LR011`) before it starts. The limit covers all candidate starting positions together, even with a deadline. Native builds with unwinding enabled also check for cancellation as the backtracking engine reads the input. A search delegated to the linear engine can still run to completion between checks. On WebAssembly and other builds without unwinding, a backtracking search can run to its step limit before the next check. When the automaton supports it, a search with a large counted repetition checks progress as it advances through the text. Patterns on the linear-time engine never fail this way.
- Type values (`String`, `typeOf(x)`, declared `type` names) compare equal to the builtin type they name and are written as their name: `typeOf(1) as String` is `"Number"`, and `"kind:$(typeOf(1))"` is `"kind:Number"`. A Type value is not text: `"kind:" ++ typeOf(1)` fails.
- Function values are equal only to themselves: `f == f` is `true`, and two lambdas written alike are not equal. Data formats cannot write them.

<!-- test -->
```lina
---
["kind:$(typeOf(1))", typeOf(1) == Number, typeOf([1]), typeOf(null)]
```

```json
["kind:Number", true, "Array", "Null"]
```

### 4.2.6 Temporal values <a id="dyn.values.temporal"></a>

Temporal values are typed: `Date`, `Time` (time with offset), `LocalTime`, `DateTime` (date-time with an offset or a named zone), `LocalDateTime`, `TimeZone` and `Period`. Their semantics are in [4.9](#dyn.temporal).

### 4.2.7 Binary <a id="dyn.values.binary"></a>

A Binary is a byte sequence. `"héllo" as Binary` encodes the string as UTF-8 (`sizeOf` is 6); `lina::core::Binaries` converts to and from base64 and hex. Writers decide how bytes appear: JSON writes them as Base64 text (hexadecimal with `base: "16"`), `application/lina` as `"…" as Binary {base: "64"}`.

Indexing a Binary (`b[0]`) gives a one-byte Binary, and a range selector (`b[0 to 1]`) gives a Binary (`binaries/index-and-range-binary`).

<!-- test -->
```lina
var b = "héllo" as Binary
---
[sizeOf(b), typeOf(b[0]), toBase64(b)]
```

```json
[6, "Binary", "aMOpbGxv"]
```

### 4.2.8 Array and object operators <a id="dyn.values.collections"></a>

Arrays, Ranges and Objects have these operators, all at the level of `+` ([2.3](syntax.md#syntax.prec)). Each builds a new value; the left operand is unchanged.

| Operator | Operands | Result |
| --- | --- | --- |
| `a ++ b` | two Arrays (or Ranges), two Objects | the items or members of `a`, then those of `b`; objects keep duplicate keys |
| `a -- b` | an Array and an Array | the items of `a` that equal no item of `b`, by `==` |
| `a -- b` | an Object and an Array of names (Strings or Keys) | the members of `a` whose key is in `b` removed; an item that is not a name fails with `LR001` (kind `TypeMismatch`): `{a: 1} -- [1]` and `{a: 1} -- [null]` fail |
| `a + x`, `a << x` | an Array (or Range) and any value | `a` with `x` appended as one item: `[1] + [2]` is `[1, [2]]` |
| `x >> a` | any value and an Array | `a` with `x` prepended as one item ([4.9.3](#dyn.temporal.shift) for `>>` on date-times) |
| `a - x` | an Array (or Range) and any value | the items of `a` that do not equal `x`, by `==`; every equal item goes |
| `o - k` | an Object and a String or Key | `o` without any member whose key is `k` |

<!-- test -->
```lina
---
[[1, 2] + 3, [1, 2] << [3], 0 >> [1], [1, 2, 1] - 1, (1 to 3) + 4, {a: 1, b: 2, a: 3} - "a"]
```

```json
[[1, 2, 3], [1, 2, [3]], [0, 1], [2], [1, 2, 3, 4], {"b": 2}]
```

### 4.2.9 `update` and `with` <a id="dyn.values.update"></a>

`x update { case, … }` gives a copy of `x` with parts replaced; `x` itself is unchanged. The grammar is in [2.2](syntax.md#syntax.lina.grammar).

- **Order.** The cases apply in order, each to the result of the cases before it. `{a: 1} update { .a -> 2, .a -> $ + 10 }` is `{a: 12}`; `[1, 2, 3] update { [*] -> $ * 2, [0] -> 100 }` is `[100, 4, 6]`; and in `{a: {b: 1}} update { .a.b -> 2, .a -> $ }` the second case sees `{b: 2}`.
- **Paths.** `.name` selects the first field of that name, `.*name` every field of that name, `.@name` an attribute, `[n]` an item of an array or the n-th member of an object, as `o[n]` selects it (negative counts from the end), and `["name"]` a field, `[*]` every item of an array or every value of an object, and `[?(condition)]` the items for which the condition holds, with `$` the item and `$$` its index. A step that does not apply (a field step on an array, an index out of range, a field that is not there) leaves the value unchanged: `{a: 1, b: 2} update { [-1] -> 0 }` is `{a: 1, b: 0}`, and `{a: 1} update { [3] -> 0 }` is `{a: 1}`.
- **Value.** The case's result replaces the value at its path. `$` is the current value there, unless the case binds it: `v at .a`, or `(v, i) at [*]` with its position too.
- **Condition.** `.a if $ > 5 -> 0` replaces only when the condition holds.
- **Creating.** A path ending in `!` creates what is missing on the way: `{} update { .a.b! -> 1 }` is `{a: {b: 1}}`, and `[n]!` past the end of an array appends. A `null` that is there is kept: `{a: null} update { .a.b! -> 1 }` is `{a: null}`. `[n]!` creates nothing where its place would be a guess, and fails with `LR001` (kind `InvalidArgument`, "`update` cannot create `[-3]!`: …"): before the start of an array (`[1, 2] update { [-3]! -> 9 }`, `language/update-index-create-before-start-error`), and out of an object's range, since a new member needs a key (`{a: 1} update { [1]! -> 9 }`; write `.name!`).

`x with { a.b: v, … }` sets each path in an Object, creating missing objects on the way, in the order written. Unlike `update`'s `!`, it replaces a `null` on its path with an object: `{a: null} with {a.b: 2}` is `{a: {b: 2}}`. Only Objects and null have fields to set: on an Array, wherever it is on the path, `with` fails with `LR001` (kind `TypeMismatch`, "`with` cannot set `a` on Array"), as on a Number or a String, since setting the path in every item would be a guess (`language/with-array-error`). Write `xs map ($ with { a: 1 })` to set it in every item.

<!-- test -->
```lina
---
[{a: 1} update { .a -> 2, .a -> $ + 10 }, [1, 2, 3] update { [*] -> $ * 2, [0] -> 100 }, {a: {b: 1}} update { .a.b -> 2, .a -> $ }, {} update { .a.b! -> 1 }, {a: 1} with { a: 2, b.c: 3 }]
```

```json
[{"a": 12}, [100, 4, 6], {"a": {"b": 2}}, {"a": {"b": 1}}, {"a": 2, "b": {"c": 3}}]
```

<!-- test -->
```lina
---
[{a: 1, b: 2} update { [-1] -> 0 }, [1, 2] update { [2]! -> 9 }, {a: null} with { a.b: 2 }, [{a: 1}, {a: 2}] map ($ with { b: 0 })]
```

```json
[{"a": 1, "b": 0}, [1, 2, 9], {"a": {"b": 2}}, [{"a": 1, "b": 0}, {"a": 2, "b": 0}]]
```

## 4.3 Null <a id="dyn.null"></a>

Selectors, indexing and the core collection and string transforms return `null` when applied to `null`. Strictness is expressed with types (`T | Null`), the `!` selector modifier and `default`.

### 4.3.1 Operations that give null <a id="dyn.null.propagate"></a>

With `n` a null value that a selection gives, whether it found a null (`payload.a` for `{"a": null}`) or nothing (`payload.missing`):

- `n.x`, `n.x.y`, `n[0]`, `n.*x`, `n..x`, `n[?(…)]`, `n[0 to 1]`, `n.@x`, `n.^x` are `null`.
- `map`, `filter`, `flatMap`, `mapObject`, `filterObject`, `pluck`, `groupBy`, `orderBy`, `distinctBy`, `reduce`, `splitBy`, `joinBy`, `sizeOf` on `null` give `null`.
- `upper`, `lower`, `trim` and most `lina::core::Strings` functions give `null` for a null string.
- Some functions define a non-null result: `isEmpty(null)` is `true`, `null contains "a"` is `false`, `null find "x"` is `[]`.

A descendant or filter selector applied to the literal `null` in the source is rejected statically (`LC015`, for example `null..x`).

A range or descendant selector on a null value held by a variable or a parameter (`var f = (n) -> n[0 to 1] --- f(null)`), or on the literal `null` (`null[0 to 1]`), fails, while a selector applied to the null result of another selection gives `null` without evaluating its index or key, whether the selection found a null or nothing: with `payload` = `{"a": null}`, `payload.a[0 to 1]`, `payload.missing[0 to 2]` and `payload.a[(1 / 0)]` are `null` (`language/null-variable-range-selector`, `language/null-safe-selection-skips-index`, `language/sel-present-null-skips-index`).

A parenthesized selection is a value of its own: `(payload.missing)[0 to 1]` and `(payload.missing)..x` fail as they do on a variable, while index and field selectors stay null-safe (`(payload.missing)[0]` is `null`; `language/sel-paren-null-*`).

### 4.3.2 Operations that fail on null <a id="dyn.null.fail"></a>

These fail with a runtime error when an operand is null:

- arithmetic and concatenation: `null + 1`, `null ++ "a"` (`LR001`);
- ordering comparisons: `null < 1` ("cannot compare null with Number `1`"), `null < null` (`LR001`); `==` and `!=` never fail;
- `if (null)` and other conditions (`LR001`);
- `as` with any target other than a type that admits `Null`: `null as String` (`LR002`);
- interpolation: `"a$(null)b"` (`LR002`, as for an Array or an Object: [4.8](#dyn.strings));
- `maxBy`, `minBy` on null (`LR001`).

### 4.3.3 `!` and `default` <a id="dyn.null.bang"></a>

A selector followed by `!` requires a value that is not null: `payload.missing!` fails with `LR005` (kind `MissingValue`, "the required selection is missing") instead of giving `null`, and so does a field that is present with the value `null` (`{a: null}.a!`, "the required selection is null"). `0`, `false` and `""` are values and pass. `?` and `!` follow a selector; on another expression (`x!` for a variable `x`) they are `LP001`. `x default y` gives `y` when `x` is `null`, and otherwise `x`; empty strings, arrays and objects are not null (`"" default 1` is `""`). `default` also replaces some failures of `x` ([4.11.3](#dyn.errors.catching)). `x ?? y` has the same meaning.

<!-- test -->
```lina
var record = { id: 1 }
var n = record.missing
---
{ a: n.x, b: upper(n), c: n default "x", d: (n + 1) default "caught" }
```

```json
{ "a": null, "b": null, "c": "x", "d": "caught" }
```

### 4.3.4 Selectors on Arrays and empty selections <a id="dyn.null.arrays"></a>

A selector on an Array selects from its items, and a selection that finds nothing is `null`:

- `.k`, `.*k`, `.&k`, `.*` and a dynamic name (`[("k")]`) select from the Object items of an Array and skip its other items, in the order of the items: `[{k: 1}, 5, {k: 2}].k` is `[1, 2]`, and `.*k` flattens the matches of every item into one Array. An item whose field holds `null` gives that `null`: `[{k: null}, {k: 1}].k` is `[null, 1]`.
- A field, key-value, descendant, index, range or filter selector on a Number, a Boolean or another scalar fails with `LR001`: `5.k` fails with "cannot select `.k` from Number `5`". A String takes an index and a range ([4.8](#dyn.strings)) and no other selector, and an Object takes no range: `"ab".k` and `{a: 1}[0 to 1]` fail with `LR001`.
- A range selector whose start or end lies outside the Array or String is `null`, as an index out of range is: `[1, 2][1 to 5]` and `"ab"[0 to 5]` are `null`.
- A selection that finds nothing gives `null`, never an empty Array: `[1, 2].k`, `{a: 1}.*b`, `{}.*`, `[]..k`, `{}..*` and `[1][?($ > 5)]` are `null`. `..*` lists the values below a value, so on `{}` or `[]` it finds nothing and is `null`, like `{}.*`.
- `..k` and `..*k` list an object's own matches before those of its children, and visit the values of an object's members and the items of an array in order: `{a: {k: 2}, k: 1}..k` is `[1, 2]`. `..*` lists every value below in pre-order: a member's value, then the values below it.

<!-- test -->
```lina
---
{ field: [{k: 1}, 5, {k: 2}].k, none: [1, 2].k, values: {}..*, desc: {a: {k: 2}, k: 1}..k, all: {a: {b: 1}}..* }
```

```json
{ "field": [1, 2], "none": null, "values": null, "desc": [1, 2], "all": [{"b": 1}, 1] }
```

## 4.4 Equality <a id="dyn.equality"></a>

`a == b` is `true` when the values are equal under the rules below; `a != b` is its negation. Neither ever fails. `a ~= b` ("similar") first applies `==` and, when that is false, coerces between String, Number, Boolean, Key and temporal values and compares again.

<!-- test -->
```lina
---
[
  1 == 1.0, 0.1 + 0.2 == 0.3, 1 == "1", [1] == [1.0],
  {a: 1, b: 2} == {b: 2, a: 1},
  ("2024-01-01T10:00:00+02:00" as DateTime) == ("2024-01-01T08:00:00Z" as DateTime),
  ("P1D" as Period) == ("PT24H" as Period)
]
```

```json
[true, true, false, true, false, true, false]
```

### 4.4.1 Rules for `==` <a id="dyn.equality.rules"></a>

- Values of different types are not equal, except as listed here: `1 == "1"` is `false`, `|2024-01-01| == "2024-01-01"` is `false`. A `Key` with no namespace or attributes equals a String of its local name (`keysOf({a: 1})[0] == "a"` is `true`).
- Numbers compare by numeric value, ignoring scale: `1 == 1.0`, `1.20 == 1.2` and `1e2 == 100` are true, and so is `0.1 + 0.2 == 0.3` (decimal arithmetic).
- Strings compare by their characters (no normalization).
- Arrays are equal when they have the same length and equal items in the same order; `[1] == [1.0]` is `true`, `[1, 2] == [2, 1]` is `false`. A Range never equals an Array.
- Objects are equal when they have the same members in the same order, comparing keys (name, namespace and attributes) and values. Key order matters (`{a: 1, b: 2} == {b: 2, a: 1}` is `false`), duplicates count (`{a: 1, a: 2} == {a: 1}` is `false`), and so do attributes (`{a @(x: 1): 1} == {a: 1}` is `false`) and namespaces.
- A `Date` never equals a `DateTime`, even at midnight UTC. DateTimes compare by instant: `|2024-01-01T10:00:00+02:00| == |2024-01-01T08:00:00Z|` is `true`.
- Times compare by their time of day in UTC, wrapping at midnight: `|01:00:00+02:00| == |23:00:00Z|` is `true`.
- Periods compare by their components: `|PT1H| == |PT60M|` is `true`, `|P1D| == |PT24H|` and `|P12M| == |P1Y|` are `false`.
- A Type equals the builtin type it names (`typeOf(1) == Number`).
- `null == null` is `true`; `null` equals nothing else.
- Metadata is ignored.

### 4.4.2 Rules for `~=` <a id="dyn.equality.similar"></a>

`~=` is true when `==` is, or when one side coerces to the other's type and the results are equal: `1 ~= "1"`, `1 ~= "1.0"`, `true ~= "true"`, `|2024-01-01| ~= "2024-01-01"`, `({x: 1} pluck $$)[0] ~= "x"` and `typeOf(1) ~= "Number"` are all `true`. Arrays are compared item by item with `~=` (`[1] ~= ["1"]` is `true`). `null ~= "null"` is `false`.

Objects are compared entry by entry in order: keys as `==` compares them (name, namespace and attributes), values with `~=`. `{a: 1, b: true} ~= {a: "1", b: "true"}` is `true`. Key order and repeated keys count as they do for `==`: `{a: 1, b: 2} ~= {b: "2", a: "1"}` and `{a: 1, a: 2} ~= {a: "1"}` are `false`. A key with another namespace or other attributes differs too: `{a @(x: 1): 1} ~= {a: "1"}` and `{a @(x: 1): 1} ~= {a @(x: "1"): 1}` are `false`.

A Regex equals only itself: `/a+/ == /a+/` is `false`, and a variable holding a Regex equals itself (`language/regex-equality-identity`).

## 4.5 Ordering <a id="dyn.ordering"></a>

`<`, `<=`, `>`, `>=`, `orderBy`, `max`, `min`, `maxBy` and `minBy` use one comparison:

- Numbers by value.
- Strings lexicographically by code point, with no locale collation: `"B" < "a"`, `"z" < "é"`, and `"￮" < "😀"` is `true`.
- Booleans: `false < true`.
- Dates, DateTimes, LocalDateTimes, Times and LocalTimes chronologically; DateTimes by instant. A Date and a DateTime can be ordered (a Date counts as its start of day in UTC: `|2024-01-01| <= |2024-01-01T00:00:00Z|` is `true` while `<` is `false`), although they are never equal.
- Times and LocalTimes by time of day in UTC, which wraps at midnight: `|01:00:00+02:00|` is 23:00 UTC, so it equals `|23:00:00Z|` and `|01:00:00+02:00| < |22:00:00Z|` is `false`. A LocalTime counts as UTC. TimeZones by offset. A Key compares as its local name, also with a String.
- Any other pair of types fails with `LR001` (kind `TypeMismatch`), as `==` is `false` for it: `"10" > 9` fails with "cannot compare String `"10"` with Number `9`: they have different types" and the help ``a String is not a Number: write `"10" as Number` ``. `null < 1`, `null < null`, Arrays, Objects and Periods fail too ("cannot compare Period `|P1D|` with Period `|P2D|`: Period values have no order"). The checker reports `LC017` for operand types that never compare.

`orderBy` is stable and sorts ascending by the criterion; objects are sorted by member (`{c: 3, a: 1} orderBy $$`). Items whose criteria cannot be compared fail: `[1, "a"] orderBy $` gives "cannot order by String `"a"` and Number `1`: they have different types", and `[3, null, 1] orderBy $` fails too. A Date and a DateTime order as `<` orders them: `[|2024-01-02|, |2024-01-01T10:00:00Z|] orderBy $` is `[|2024-01-01T10:00:00Z|, |2024-01-02|]`. `orderBy -$` sorts numbers descending.

**Every sort key is checked.** `orderBy`, `max`, `min`, `maxBy` and `minBy` fail on a key that has no order whatever the number of items, also when there is only one and nothing to compare it with: `[null] orderBy $` fails with "cannot order by null: null has no order", as `[null, null] orderBy $` does, and so do `[{a: 1}] orderBy $`, `{a: null} orderBy $`, `max([null])`, `min([[1]])` and `[{n: null}] maxBy $.n`. The function of `orderBy`, `maxBy` and `minBy` is called for a single item too. A script must not work on one record of test data and then fail in production on two.

**Canonical order for hosts.** Apart from the comparison above, which scripts use, an implementation MUST give hosts a total order over all values that agrees with its equality and with hashing (`Ord`, `Eq` and `Hash` for `lina::Value`), so values can key sorted maps and sets. Host equality treats a Key and a String as distinct, compares object keys by name and namespace alone, and compares regular expressions by pattern. Both host and script equality distinguish a Range from an Array. Scripts never see it: every function that compares values, such as `distinct`, `distinctBy`, `contains`, `indexOf`, `--` and the joins of `lina::core::Arrays`, compares with `==`. Types order first, in the sequence null, Boolean, Number, String, Key, Uri, Binary, Array, Range, Object, Date, Time, LocalTime, DateTime, LocalDateTime, TimeZone, Period, Regex, Namespace, Type, Function; within a type, Numbers by value, Strings by code point, Ranges by start and then end, Arrays and Objects item by item (Object members by key name, key namespace, then value) and then by length, Times by their time of day in UTC, DateTimes by instant, TimeZones and Types by their printed form, Functions by identity. Scripts cannot reach this order.

`max` and `min` return `null` for `[]`. They compare as `<` does, so the items must be of one ordered type (or Dates and date-times, or times of day): `max([3, "10", 7])` and `max(["a", 1])` fail with `LR001`, and so does an array with a `null` item, `max([null])` included. `orderBy` is as strict: its criteria values must all be of one ordered type.

<!-- test -->
```lina
---
{
  strings: "B" < "a",
  converted: ("10" as Number) > 9,
  dates: ("2024-01-01" as Date) <= ("2024-01-01T00:00:00Z" as DateTime),
  desc: [3, 1, 2] orderBy (x) -> -x,
  byKey: { c: 3, a: 1 } orderBy (value, key) -> key,
  mixed: [|2024-01-02|, |2024-01-01T10:00:00Z|] orderBy $,
  empty: max([])
}
```

```json
{
  "strings": true,
  "converted": true,
  "dates": true,
  "desc": [3, 2, 1],
  "byKey": { "a": 1, "c": 3 },
  "mixed": ["2024-01-01T10:00:00Z", "2024-01-02"],
  "empty": null
}
```

## 4.6 Numbers <a id="dyn.numbers"></a>

Numbers are arbitrary-precision decimals: an unscaled integer and a scale, so `1.50` is 150 with scale 2. Arithmetic is exact except for division and the functions computed in binary floating point. Integers have no size limit (`2 pow 100` is `1267650600228229401496703205376`), up to the overflow bound in [4.6.3](#dyn.numbers.overflow).

### 4.6.1 Printing <a id="dyn.numbers.printing"></a>

A computed number prints in canonical form: trailing fractional zeros are removed, and the stripped value is written in plain notation unless its scale is negative or its adjusted exponent (the exponent of its first digit) is below -6. Such a value is written in scientific notation: the first digit, the other digits after a point if there are any, then `E`, `+` or `-`, and the adjusted exponent (`1.2E+5`, `1E-7`).

| Expression | Prints |
| --- | --- |
| `1.50`, `20.00` | `1.5`, `20` |
| `0.00`, `-0` | `0`, `0` |
| `1e3` | `1E+3` |
| `1e3 + 0` | `1000` |
| `1e30` | `1E+30` |
| `0.0000001`, `1.5e-7` | `1E-7`, `1.5E-7` |
| `0.000001` | `0.000001` |

Literals that are already in exponent form keep their digits: `1.0E+20` prints `1.0E+20` and `1.20E+5` prints `1.20E+5`. `+`, `-` and `*` on two integral values that fit in 64 bits compute with integers, so `1e2 * 1` is `100`, while `1e2 * 1.5` is `1.5E+2`.

Numbers read from a JSON input keep the text they were written with, and the JSON writer prints that text when the number reaches the output unchanged (`1.50` stays `1.50`, `1e2` stays `1e2`). Any computation (arithmetic, `sum` and the other aggregates, `as String`, interpolation) produces a number that prints canonically, even when it has one operand: `sum([payload.price])` prints `1.5`. The details are in [formats](formats.md#formats.json.numbers).

With this `payload.json` as `payload`:

<!-- test -->
```json
{ "price": 1.50 }
```

```lina
---
[payload.price, payload.price * 1, 0.0000001 + 0, 0.000001 + 0, 100 / 0.5]
```

```json
[1.50, 1.5, 1E-7, 0.000001, 2.0E+2]
```

### 4.6.2 Division <a id="dyn.numbers.division"></a>

`/` rounds to 34 significant digits, half to even (the precision of IEEE 754 decimal128), and then removes trailing zeros down to the preferred scale, which is the dividend's scale minus the divisor's. Division of two integers that fit in 32 bits gives the exact quotient when it has a finite expansion.

| Expression | Result |
| --- | --- |
| `10 / 4` | `2.5` |
| `1 / 3` | `0.3333333333333333333333333333333333` |
| `2 / 3` | `0.6666666666666666666666666666666667` |
| `10 / 3 * 3` | `9.999999999999999999999999999999999` |
| `120 / 1.2` | `1.0E+2` |
| `100 / 0.5` | `2.0E+2` |
| `1000 / 10` | `100` |
| `6 / 2.0` | `3` |

Division by zero (`1 / 0`, `0.0 / 0.0`) fails with `LR003`, kind `DivisionByZero`. It never produces infinity or NaN.

<!-- test -->
```lina
---
[10 / 4, 1 / 3, 2 / 3, 10 / 3 * 3, 120 / 1.2, 1000 / 10, 6 / 2.0]
```

```json
[
  2.5,
  0.3333333333333333333333333333333333,
  0.6666666666666666666666666666666667,
  9.999999999999999999999999999999999,
  1.0E+2,
  100,
  3
]
```

### 4.6.3 Overflow and non-finite results <a id="dyn.numbers.overflow"></a>

A result fails with `LR003` ("numeric overflow") when its integer part would have more than 100,000 decimal digits, when it would be written with more than 100,000 significant digits, or when its scale would exceed 10,000,000. The integer part counts the zeros an exponent stands for: `1E+99999 * 9` is fine, `1E+99999 * 10` (`1.0E+100000`) fails, and so does `10 pow 100000`, while `2 pow 300000` (90,309 digits) is computed. `1E-9999999 * 0.1` and `1E-9999999 / 10` reach the scale bound; `1E-9999999 / 1000` fails. Text converted with `as Number` or `Coercions::toNumber` is bounded the same way: `"1e100000" as Number` fails with `LR003`, and so does text of more than 100,000 significant digits, which is refused before it is parsed, so converting text takes time linear in its length. The `Numbers` functions `fromBinary`, `fromHex` and `fromRadixNumber` are bounded the same way; readers apply the bound to the numbers they read ([5.1.8](formats.md#formats.common.limits)). This bound keeps expressions such as `10 pow 1000000` from exhausting memory.

Most functions compute exactly in decimal: `+`, `-`, `*`, `mod`, `pow` with an integer exponent, `abs`, `round`, `ceil`, `floor`, `sum`, and, rounding to 34 significant digits as `/` does, `avg` and `Math::toDegrees` and `Math::toRadians`. These functions compute in binary floating point: `sqrt`, `pow` with a fractional exponent, and the trigonometric functions and logarithms of `lina::util::Math` (`sin`, `cos`, `tan`, `asin`, `acos`, `atan`, `log10`, `logn`). They give the shortest decimal that converts back to the same binary floating-point result (`sqrt(2)` is `1.4142135623730951`), and a result that is a whole number prints as an integer (`sqrt(144)` is `12`). Every one of them gives the same bits on every host, target and operating system: `sqrt` and the basic IEEE 754 operations are correctly rounded everywhere, and `pow` with a fractional exponent, the trigonometric functions and the logarithms are computed by one implementation in Lina itself (the pure-Rust `libm`), never by the platform's math library, whose last digit differs between systems. So `pow(2, 1.5)` is `2.82842712474619` on the command line, in every embedding host and in the playground alike, although the correctly rounded result would end in `903`. Their arguments and results must lie in the range of a double: a non-zero argument or result above about `1.8E+308` or below about `2.2E-308` in magnitude fails with numeric overflow, `LR003`, and is never rounded to zero, to infinity or to `null` (`sqrt(1E+400)`, `Math::log10(1E-400)` and `10 pow 400.5` fail). A NaN result fails with `LR003` too (`sqrt(-4)`, `(-8) pow 0.5`). `Math::log10` and `Math::logn` of zero or a negative number, and `Math::asin` and `Math::acos` outside -1..1, are `null` instead, as [the standard library](../reference/stdlib.md) documents.

### 4.6.4 `mod`, `pow` and rounding <a id="dyn.numbers.ops"></a>

- `a mod b` has the sign of the dividend: `-7 mod 3` is `-1`, `7 mod -3` is `1`, `7.5 mod 2` is `1.5`. `a mod 0` fails with `LR003`.
- `a pow b` with a non-negative integer exponent is exact (`1.5 pow 2` is `2.25`, `0 pow 0` is `1`). A negative integer exponent fails ("cannot raise 2 to the negative integer power -2"); write `1 / (2 pow 2)` instead. A fractional exponent, positive or negative, is computed in floating point ([4.6.3](#dyn.numbers.overflow)): `9 pow 0.5` is `3` and `4 pow -0.5` is `0.5`.
- `round` rounds half away from zero (`round(2.5)` is `3`, `round(-2.5)` is `-3`); `ceil` and `floor` round towards positive and negative infinity.
- Number formatting with a pattern (`as String {format: "0.00"}`) rounds half up on the exact decimal: `0.125` gives `"0.13"`. A negative value that the pattern rounds to zero prints no sign, as `-0` and `formatNumber` print none: `(-0.001) as String {format: "0.00"}` is `"0.00"`, and so is the negative subpattern of `"0.00;(0.00)"`.

<!-- test -->
```lina
---
[-7 % 3, 7 % -3, 7.5 % 2, pow(1.5, 2), pow(9, 0.5), pow(4, -0.5), round(2.5), round(-2.5), ceil(1.2), floor(-1.2), 0.125 as String { format: "0.00" }, (-0.001) as String { format: "0.00" }]
```

```json
[-1, 1, 1.5, 2.25, 3, 0.5, 3, -3, 2, -2, "0.13", "0.00"]
```

## 4.7 Coercion <a id="dyn.coercion"></a>

Values change type only explicitly: with `as` ([4.7.2](#dyn.coercion.table)), the conversion functions of `lina::util::Coercions`, `toString`, and interpolation. Operators, comparisons, conditions and typed parameters take values of the right type and nothing else.

### 4.7.1 No implicit conversions <a id="dyn.coercion.implicit"></a>

Where an operator, a condition or a parameter needs a type, a value of another type is an error, `LR001` (kind `TypeMismatch`). When the value is a String that spells what was needed, the help shows the `as` that converts it. The checker reports `LC017` where it can see the types before the run ([3.4](static.md#static.check)).

| Where | Takes | Fails | Help |
| --- | --- | --- | --- |
| `+`, `-`, `*`, `/`, unary `-` | the operand types of their overloads: Numbers, dates and times with Periods, Periods, Arrays ([4.2.8](#dyn.values.collections)), an Object minus a key | `"1" + 1`, `"3" * "4"`, `-"3"`, `"2024-03-07" + \|P1D\|` | ``a String is not a Number: write `"1" as Number` ``; ``… write `"2024-03-07" as Date` `` |
| `<`, `<=`, `>`, `>=`, `max`, `min` | two values of one ordered type ([4.5](#dyn.ordering)) | `"10" > 9`, `max([3, "10"])` | ``write `"10" as Number` `` |
| `if`, `&&`, `\|\|`, `!`, filter selectors `[?( )]` and criteria results (`filter`, `every`, `some`, …) | a Boolean | `if ("true") 1 else 2`, `!"FALSE"`, `"TRUE" && true`, `[1] filter (x) -> "true"` | ``a String is not a Boolean: write `"true" as Boolean` `` |
| declared parameter types, builtin parameters | a value of the type; a Range for an Array; text (a String or a Key) for a String, a Key or a Regex; a String for a Binary, as its UTF-8 bytes; for a function type, a function that can be called with its parameters | `abs("-3")`, `sqrt("16")`, `(x: Number) -> x` called with `"21"`, `isLeapYear(1)`, `toBase64(2)`, `daysBetween("2024-01-01", "2024-02-01")`, `dateTime({…, timeZone: "Europe/Berlin"})`, `onNull(null, 0)` | ``write `"-3" as Number` `` |
| `match` literal cases, `--` on arrays | equal values of the same type, as `==` compares | `"1"` does not match `case 1`; `[42] -- ["42"]` removes nothing | |
| `join`, `leftJoin`, `outerJoin` | criteria values that are equal, of the same type | `1` does not match `"1"` | |

**A builtin checks every argument, also one it does not use.** A builtin takes exactly what its signature declares, so the checker's `LC017` and the run agree: `onNull("a", (x) -> x)`, `then(null, null)`, `maxBy([], (a, b, c) -> a)` and `null replace "b" with 1` fail although the function or the replacement would never be called. `with` takes what the function it completes declares: text or a function after `replace`, any value after `Values::update`. A builtin that declares `Null` for an optional parameter, such as the options of `read`, `write` and `diff`, takes `null` as that parameter's default.

**Nothing becomes text implicitly.** Only a String, or a Key (standing for its name), is accepted where text is expected: by `++`, by every function parameter of type `String` (`upper`, `contains`, `startsWith`, `splitBy`, `replace`, the separator and the items of `joinBy`, …), as an index or a range selector's subject (`"abc"[0]`), as a dynamic key (`{(k): v}`), as the result of a `groupBy` criterion (it becomes a key) and as the subject of a regex case of `match`. Any other value fails with `LR001` (kind `TypeMismatch`), and the help shows the explicit form: `upper(3)` fails with "`upper` cannot take Number `3`" and the help ``only a String is text: write `3 as String` or `"$(3)"` ``; `"a" ++ 1`, `sizeOf(123)`, `42[0]`, `[1, 2] joinBy "-"`, `{(1): "a"}`, `[1, 2] groupBy ($ mod 2)` and a Namespace used as its URI fail the same way. A regex case does not match a value that is not text. Three forms write a value as text explicitly: `x as String` (with the format options of [4.7.3](#dyn.coercion.explicit)), `toString(x)`, and interpolation, `"$(x)"` or `` `${x}` ``: a template is a request to format its parts, so it formats any scalar ([4.8](#dyn.strings)).

Nothing is read as another type either: a Number is not an epoch date-time (`isLeapYear(1)`, `5.year`) or a byte (`toBase64(2)`), a date or time is not brought to another kind of date or time by an operator (`|2024-01-01| - |2024-01-01T10:00:00Z|` fails), and text is not a date for a selector (`"2024-02-29".year` fails; `("2024-02-29" as Date).year` is `2024`). `null` is never converted: `"$(null)"` fails. Objects and arrays are not text (`"o=$({a: 1})"` fails). `sum`, `avg` and `sumBy` take numbers only (`sum(["1"])` fails).

`++` joining a Date and a Time (or a LocalTime, or a TimeZone) builds a date-time; that is composition, not conversion. `~=` ([4.4.2](#dyn.equality.similar)) is the one operator that compares across types on purpose.

A failed operator or call on a non-null value is a type error, which `default` does not replace ([4.11.3](#dyn.errors.catching)): write the conversion, `"abc" as Number default 0`, to get a value `default` catches.

<!-- test -->
```lina
---
["1" as Number + 1, ("3" as Number) * ("4" as Number), "$(1)$(2)", "a" ++ (true as String), "a$(1.50)", if ("true" as Boolean) 1 else 2, !("false" as Boolean), ("10" as Number) > 9, { ("$(1)"): "a", (true as String): "b" }]
```

```json
[2, 12, "12", "atrue", "a1.5", 1, true, true, { "1": "a", "true": "b" }]
```

### 4.7.2 Coercion table for `as` <a id="dyn.coercion.table"></a>

`v as T` converts `v` to type `T` or fails with `LR002` (kind `CoercionFailed`, or `InvalidNumber` for a String that is not a number). A value that already has type `T` is returned unchanged. For a union target, the first member type that the value already has wins, then the first one it coerces to: `"12" as Number | String` stays `"12"`.

| From | To | Rule |
| --- | --- | --- |
| String | Number | decimal text, with optional sign and exponent: `"12"`, `"+5"`, `".5"`, `"5."` (is `5`), `"007"`, `"1e3"` (prints `1E+3`). The text needs a digit before or after the point: `"."`, `"-."` and `".e5"` fail. Padding (`" 15 "`), hex (`"0x1F"`) and `Infinity` fail. `Coercions::toNumber` without a format reads text by the same rule. |
| Number, Boolean, Key, temporal, Type | String | their canonical text: `1.50 as String` is `"1.5"`, `true as String` is `"true"` |
| String | Boolean | `"true"` or `"false"` in any letter case, not trimmed |
| Number | Boolean | always fails |
| Binary | Number | the byte of a one-byte Binary, 0 to 255 (`b[0] as Number`); a longer or empty Binary fails |
| String | Date, Time, LocalTime, DateTime, LocalDateTime | ISO-8601 text; a DateTime or Time without an offset gets `Z` (`"2024-03-01T10:00:00" as DateTime` is `2024-03-01T10:00:00Z`) |
| Number | DateTime | seconds since the epoch, or the `unit` given (`1700000000000 as DateTime {unit: "milliseconds"}`); fractional seconds are dropped |
| DateTime | Number | seconds since the epoch, or the `unit` given (only DateTime converts to Number); a fraction rounds toward negative infinity, so before 1970 `\|1969-12-31T23:59:59.5Z\| as Number` is `-1` |
| String | Period | ISO-8601 periods (`"P1D"`, `"P2W"` is `P14D`, `"P1DT12H"` is `PT36H`) |
| Period | Number | durations in seconds, date periods in months, periods of days only in days (or `unit`); truncated toward zero (`\|PT-1.5S\| as Number` is `-1`). A period with both months and days, or both date and time parts, fails without a unit that fits it |
| String | Binary | UTF-8 bytes (or `encoding`); a character the encoding cannot represent fails, it is never replaced |
| String | Regex, Key, Uri, TimeZone | the text as pattern, key name, URI or zone |
| DateTime, Time | TimeZone | its zone, as `.timezone` gives it ([4.9.1](#dyn.temporal.types)) |
| Object | Array | fails |
| Object | object type | not converted: the object is returned unchanged when it conforms to the type as for `is` ([3.3.3](static.md#static.types.objects)), field values included, else it fails: `{city: 5} as {city: String}` fails with "cannot convert Object `{city: 5}` to {city: String}" and `{city: "5"} as {city: Number}` fails too. Extra fields are kept unless the type is closed. |
| Array | `Array<T>` | unchanged when every item has the type `T`, as for `is`; the items are not converted (`[1, "a"] as Array<Number>` fails with `LR002`) |
| Range | `Array<T>` | build the array within the run's limits and check every item against `T`, including when the array is a member of a union or intersection |
| any | `A & B` | keep a value that satisfies every member. Otherwise convert it to the first member it fails to satisfy. The result must satisfy all members or the conversion fails with `LR002` |
| Array, Object | String | fails |
| Null | anything but `Null`, `Any` | fails |

<!-- test -->
```lina
---
[
  "12" as Number | String, "007" as Number, "1e3" as Number, "TRUE" as Boolean,
  "2024-03-01T10:00:00" as DateTime, "P2W" as Period,
  1700000000000 as DateTime { unit: "milliseconds" },
  ("2024-01-01T00:00:00Z" as DateTime) as Number
]
```

```json
["12", 7, 1E+3, true, "2024-03-01T10:00:00Z", "P14D", "2023-11-14T22:13:20Z", 1704067200]
```

### 4.7.3 Coercion options <a id="dyn.coercion.explicit"></a>

`v as T {options}` passes options to the conversion and records them as metadata on the result ([4.2.3](#dyn.values.metadata)). The options below are Strings; another value, such as `locale: 5`, fails with `LR001`:

- `format`: a decimal pattern for Number to and from String (`#` an optional digit, `0` a required one, `,` the grouping separator, `.` the decimal separator, `%` per cent, `E` an exponent, `;` before a pattern for negative numbers, `'…'` literal text), or a date and time pattern for temporal types (`yyyy` year, `MM` month, `dd` day, `HH` hour, `mm` minutes, `ss` seconds, `SSS` fraction, `XXX` offset (`Z` for a zero offset, else `+02:00`), `VV` zone, `ww` week of the year, `YYYY` its week-based year, `'…'` literal text). Weeks follow the `locale`: without a region, as by default, they start on Sunday and week 1 is the one holding 1 January, which is not ISO 8601 (`|2025-12-28| as String {format: "YYYY-ww"}` is `"2026-01"`); a region that uses ISO weeks gives them (`locale: "de-DE"` gives `"2025-52"`). Parsing with a format is strict: the whole text must fit the pattern (`"12abc" as Number {format: "#"}` and `"1.5.5" as Number {format: "#.#"}` fail with `LR002`), grouping separators must group the integer digits as the pattern does, or be left out (`"1234.5"` and `"1,234.5"` fit `#,##0.0`, while `"12,50" as Number {format: "#,##0.00"}` fails), and every date and time field must be in its range: a day the month does not have (`"31.02.2024" as Date {format: "dd.MM.yyyy"}`) and the hour 24 under `HH` fail, as they do in literals. Every field the text gives must also agree with the others: `"2024-03-15" as Date {format: "yyyy-MM-DD"}` fails, as `DD` is the day of the year and day 15 is not in March, and so do `"10:00 PM"` under `HH:mm a`, a month given twice with two values, and a weekday or quarter that is not the date's. An offset beside a zone (`XXX VV`) fixes the instant, as in ISO text. `kk` counts hours 1 to 24, where 24 is midnight. A two-digit year (`yy`) reads as 2000 to 2099.
- `locale`: a language tag for formatting and parsing (`1234.5 as String {format: "#,##0.00", locale: "de"}` is `"1.234,50"`). Without it, English data is used. Lina has locale data for English, German, French, Spanish, Italian, Portuguese, Dutch, Japanese and Russian (`en`, `de`, `fr`, `es`, `it`, `pt`, `nl`, `ja`, `ru`), with an optional region (`de-CH`, `pt-BR`) that selects the number symbols, the currency and the weeks. Another language (`locale: "pl"`) and a tag that is not well-formed (`"de_DE"`) fail with `LR001`, here and in the `locale` arguments of `lina::util::Coercions`, rather than format or read with other data.
- `roundMode` for numbers with a `format` selects `UP`, `DOWN`, `CEILING`, `FLOOR`, `HALF_UP` (the default), `HALF_DOWN` or `HALF_EVEN`. The `formatNumber` and `withScale` functions take their mode as a separate argument, spelled `up`, `down`, `ceiling`, `floor`, `halfUp`, `halfDown` or `halfEven`.
- `unit`: `"seconds"` or `"milliseconds"` for epoch and duration conversions.
- `encoding`: for String to Binary and Binary to String. Encoding text with a character the encoding cannot represent (`"€" as Binary {encoding: "ISO-8859-1"}`) and decoding bytes that are not valid in it (the byte `FF` as UTF-8) fail with `LR002`; nothing is replaced by `?` or U+FFFD.

When reading a number, a pattern with fraction places requires each `0` after the decimal separator and accepts one more digit per `#`. For example, `0.0#` accepts `"1.2"` and `"1.23"`. Under `0.00` both `"1.2"` and `"1.999"` fail with `LR002`. A pattern without fraction places, such as `#`, leaves the input precision unrestricted. Engineering notation can use spare integer places for fractional digits, so `12.345E3` fits `##0.##E0`. Both the prefix and suffix identify negative numbers. The pattern `0.00;0.00-` reads `"1.25-"` as `-1.25`.

Other keys carry application metadata. When the spelling of a literal key is one edit away from a conversion option, `lina check` reports `LC019` and suggests the option. For example, `fromat` stores metadata and leaves the number format unchanged.

`x as String` of a temporal value ignores any `format` metadata the value already carries: `("5/3/2024" as Date {format: "d/M/yyyy"}) as String` is `"2024-03-05"`, while the JSON writer prints that date as `"5/3/2024"`.

<!-- test -->
```lina
var day = "5/3/2024" as Date { format: "d/M/yyyy" }
---
[day as String, day, "12abc" as Number { format: "#" } default "no match", 1234.5 as String { format: "#,##0.00", locale: "de" }]
```

```json
["2024-03-05", "5/3/2024", "no match", "1.234,50"]
```

## 4.8 Strings <a id="dyn.strings"></a>

Strings are sequences of Unicode scalar values (characters), stored as UTF-8. All positions and lengths that scripts observe are counted in characters: `sizeOf`, indexing, range selectors, `substring`, `first`, `last`, `reverse`, `indexOf`, `lastIndexOf`, `find`, `charCodeAt`, `toArray` and character callbacks. A character outside the Basic Multilingual Plane, such as an emoji, counts as one.

<!-- test -->
```lina
import reverse, charCode from lina::core::Strings
---
{ size: sizeOf("😀a"), first: "😀a"[0], second: "😀a"[1], rev: reverse("a😀"), code: charCode("😀") }
```

```json
{ "size": 2, "first": "😀", "second": "a", "rev": "😀a", "code": 128512 }
```

Indexing out of range gives `null`; negative indices count from the end (`"hello"[-1]` is `"o"`); a reversed range reverses (`"hello"[3 to 1]` is `"lle"`); a fractional index is an error (`"abc"[1.5]` fails with `LR001` "the index must be a whole number, got 1.5"), as are fractional indexes, counts and sizes passed to functions. An index is a Number, a String or Key (a field name) or a range; a Boolean or a date fails (`"abc"[true]` fails with `LR001`), and a null index gives `null`. Case mapping is full Unicode (`upper("straße")` is `"STRASSE"`). Comparison is by code point ([4.5](#dyn.ordering)).

**Lone surrogates.** A Lina string cannot hold an unpaired surrogate. `"\uD83D"` in a script becomes U+FFFD, so `charCode("\uD83D")` is `65533` and its length is still 1. In a JSON input an unpaired surrogate escape is an error ([5.2.2](formats.md#formats.json.reader)).

**Interpolation.** `"a$(x)b"` formats `x` as text, as `x as String` does: numbers print canonically (`"$(1.50)"` is `"1.5"`), Booleans as `true`/`false`, temporal values in ISO form, Keys as their name. Interpolation is one of the explicit ways to write a scalar as text, so it accepts any scalar, while `++` and String parameters take only text ([4.7.1](#dyn.coercion.implicit)). Null, Arrays, Objects and Functions have no text form and fail as `as String` does, with the coercion error `LR002` (kind `CoercionFailed`), which `default` catches: `"x$([1])" default "c"` is `"c"` (`language/str-interpolation-array-default`).

Range selectors count characters too: `"😀abc"[0 to 1]` is `"😀a"`, and `"a😀b"[1 to 2]` is `"😀b"` (`strings/range-utf16-units`).

**Whitespace.** Where this specification or a function's documentation says whitespace, it means one set of characters: those with the Unicode `White_Space` property except the no-break spaces U+00A0, U+2007 and U+202F and the next-line character U+0085, plus the information separators U+001C to U+001F. That is U+0009 to U+000D, U+001C to U+0020, U+1680, U+2000 to U+2006, U+2008 to U+200A, U+2028, U+2029, U+205F and U+3000. `Strings::isWhitespace` is true for text made of them; `trim` removes them from both ends; `isBlank` is true when every character is one; `Strings::words` splits at runs of them; `underscore`, `dasherize` and `capitalize` separate words at them; `pluralize` and `singularize` set them aside at the end of the text; `base64Decode` and `Binaries::fromBase64` skip them. Other control characters (U+0001, U+001B) and zero-width characters (U+200B, U+FEFF) are not whitespace, so `trim("\u0001a ")` is `"\u0001a"` (`strings/whitespace-one-set`). The source text of a script has its own whitespace ([1.1](lexical.md#lex.whitespace)), and the readers and writers of data formats follow their format's rules: XML whitespace is space, tab, carriage return and line feed, and CSV treats only characters up to U+0020 as padding ([5.4.2](formats.md#formats.csv.reader)), since a format's padding is part of its syntax and other characters in a field are data.

<!-- test -->
```lina
import isWhitespace, words from lina::core::Strings
---
{ trimmed: trim("\u3000 a b\u2028"), blank: isBlank(" \u3000"), nel: isWhitespace("\u0085"), words: words("a\u3000b\u0001c") }
```

```json
{ "trimmed": "a b", "blank": true, "nel": false, "words": ["a", "b\u0001c"] }
```

**Combining marks.** A combining mark (general category `Mn`) belongs to the character before it. The case-style functions `underscore`, `dasherize`, `capitalize`, `pluralize` and `singularize` judge a word boundary by the case of that base character, so the decomposed `"cafe\u0301Bar"` splits like `"caféBar"`: `underscore` gives `"cafe\u0301_bar"` (`strings/underscore-combining-mark`).

## 4.9 Temporal values <a id="dyn.temporal"></a>

### 4.9.1 Types and offsets <a id="dyn.temporal.types"></a>

| Literal | Type |
| --- | --- |
| `\|2024-01-01\|` | `Date` |
| `\|10:00:00\|` | `LocalTime` |
| `\|10:00:00Z\|` | `Time` |
| `\|2024-01-01T10:00:00\|` | `LocalDateTime` |
| `\|2024-01-01T10:00:00+02:00\|` | `DateTime` |
| `\|+01:00\|` | `TimeZone` |
| `\|P1D\|`, `\|PT1H\|` | `Period` |

Dates and LocalDateTimes cover the years -9999 to 9999. A DateTime holds the instants from `-9999-01-02T01:59:59Z` to `9999-12-30T22:00:00.999999999Z`, which are dates of those years at every offset; text or arithmetic beyond them fails (`"9999-12-31T23:59:59Z" as DateTime` with `LR002`). Text converted with `as DateTime` or `as Time` without an offset gets `Z`. `now()` is a DateTime fixed for the whole run, in the run's time zone (`--time-zone`, default the system's). Selectors read fields: `.year`, `.month`, `.day`, `.hour`, `.minutes`, `.seconds`, `.nanoseconds`, `.timezone`, `.dayOfWeek` (Monday is 1), `.dayOfYear`, `.quarter`; a field the value lacks gives `null` (`|2024-03-05|.hour`). A DateTime keeps the zone it was built in or shifted into, also through arithmetic, and `.timezone` gives that zone: the region for a region zone (`(|2024-06-01T08:00:00Z| >> "Europe/Berlin").timezone` is `|Europe/Berlin|`), else the offset (`|2024-06-01T08:00:00+05:30|.timezone` is `|+05:30|`). A Time's `.timezone` is its offset; `.offsetSeconds` is always the offset in seconds.

<!-- test -->
```lina
var d = "2024-03-05" as Date
---
{ year: d.year, month: d.month, dayOfWeek: d.dayOfWeek, hour: d.hour }
```

```json
{ "year": 2024, "month": 3, "dayOfWeek": 2, "hour": null }
```

### 4.9.2 Arithmetic <a id="dyn.temporal.arith"></a>

- `t + p` and `t - p` add or subtract a Period. Calendar periods respect month lengths (`|2024-01-31| + |P1M|` is `2024-02-29`). A LocalTime plus a date period, or a Date plus a time period, fails ("cannot add a period of days to LocalTime `|10:00:00|`"), even when the period is zero (`|2024-01-01| + |PT0S|`).
- A period with both date and time parts (`|P1MT2H|`) adds its date part, then its time part.
- `d1 - d2` of two Dates is a period of days (`|2024-01-10| - |2024-01-01|` is `P9D`, `tomorrow() - today()` is `P1D`). Two DateTimes, two LocalDateTimes, two Times or two LocalTimes give a duration (`PT26H`). Values of different kinds do not subtract: `dt - d` with a DateTime and a Date fails with `LR001`; write `dt as Date - d` for a period of days.
- `p1 + p2` and `p1 - p2` add periods component by component: `|P1M| + |PT2H|` is `|P1MT2H|`, `|P1Y| - |P2M|` is `|P1Y-2M|`, and `|P1D| + |PT1H|` is `|PT25H|` (days next to a time part count as 24 hours). `-p` negates each component of a period and keeps its kind (`-|P1D|` is `|P-1D|`, `-|PT0S|` is `|PT0S|`).
- `p * n` and `n * p` multiply every component of a period by a whole number: `|P1M2D| * 3` is `|P3M6D|`, `|PT1H| * 2` is `|PT2H|`. A fractional factor fails with `LR001` (half a month has no single meaning), and a period cannot be divided.
- Periods cannot be ordered.

**DST.** In a region zone, adding a date period keeps the local wall-clock time and adding a duration adds exact time:

<!-- test -->
```lina
var t = |2024-03-30T12:00:00Z| >> "Europe/Berlin"
---
[t + |P1D|, t + |PT24H|]
```

```json
["2024-03-31T13:00:00+02:00", "2024-03-31T14:00:00+02:00"]
```

A local time that falls into a DST gap moves forward by the gap. One that falls into a DST overlap, where the wall-clock time occurs twice, takes the earlier offset, as building it with `++` or `Dates::dateTime` does; a zero period leaves the value unchanged.

<!-- test -->
```lina
---
(|2024-11-04T06:30:00Z| >> "America/New_York") - |P1D|
```

```json
"2024-11-03T01:30:00-04:00"
```

### 4.9.3 `>>` <a id="dyn.temporal.shift"></a>

`dt >> zone` converts a DateTime to the same instant in another zone, given as a TimeZone (`|+05:30|`) or a region name (`"Europe/Berlin"`). A LocalDateTime is treated as UTC first. `x >> array` prepends `x` to the array (`1 >> [2, 3]` is `[1, 2, 3]`). Other operand types fail (`1 >> 2`, `LR001`).

<!-- test -->
```lina
---
[("2024-01-01T10:00:00Z" as DateTime) >> "+02:00", 1 >> [2, 3]]
```

```json
["2024-01-01T12:00:00+02:00", [1, 2, 3]]
```

### 4.9.4 Printing <a id="dyn.temporal.printing"></a>

Temporal values print in ISO-8601 form. Fractional seconds are trimmed (`.120` prints `.12`); offsets `+00:00` and `-00:00` print as `Z`; a value in a region zone prints its offset. Periods are normalized: `|PT90M|` prints `PT1H30M`, `|P1DT2H|` prints `PT26H`. A value parsed with `format` metadata is written in that format by some writers ([4.7.3](#dyn.coercion.explicit), [formats](formats.md#formats)).

<!-- test -->
```lina
---
["2024-01-01T10:00:00.120+00:00" as DateTime, "PT90M" as Period, "P1DT2H" as Period]
```

```json
["2024-01-01T10:00:00.12Z", "PT1H30M", "PT26H"]
```

## 4.10 Execution limits <a id="dyn.limits"></a>

Every run is bounded by the limits in `lina_runtime::Limits` (`crates/lina-runtime/src/ctx.rs`). A host MAY change them; the CLI flags of `lina run` map onto them (`crates/lina-cli/src/cli.rs`), and `lina serve` accepts the same limits per run request.

| Limit | Default | `lina run` flag | Checked |
| --- | --- | --- | --- |
| Call depth | 10,000 | `--max-depth N` | on every call that is not a self tail call ([4.1.7](#dyn.eval.recursion)) |
| Evaluation steps | unlimited | `--max-steps N` | one step per function call and per item a builtin processes |
| String size | 256 MiB | `--max-string-size SIZE` (bytes, or with `K`, `M`, `G`) | strings in the script and built by builtins (`++`, `replace`, `write`) and by interpolation, as they grow; the whole output of writers other than JSON |
| Collection size | 100,000,000 items | `--max-items N` | array and object literals, and arrays and objects built by builtins (`++`, `filter`, `groupBy`), as they grow |
| Output size | unlimited | `--max-output-size SIZE` | the bytes the writer produces, as it writes them, also when the output is streamed |
| JSON nesting | 1,000 levels | `--max-json-depth N` | JSON inputs, streamed payloads and `read` (an `LR007` format error) |
| Memory | unlimited | `--max-memory SIZE` (bytes, or with `K`, `M`, `G`) | with the deadline, and as builtins build strings (every 64 KiB) and arrays and objects (every 4,096 items) |
| Wall-clock time | none | `--timeout DURATION` (`500ms`, `10s`, `2m`, or seconds) | every 4,096 steps, every 65,536 bytes or items of builtin arguments, of the operands of operators, conversions and interpolations (the bytes of a text or binary and of a long number's digits) and of the work of one builtin call, before every search of a regex that backtracks ([4.2.5](#dyn.values.other)), every 64 KiB as readers read, every 64 streamed records, as writers write, and every 65,536 values freed |
| Cancellation | none | (host API: a cancel flag) | with the deadline |

Exceeding a size, depth or step limit ends the run with `LR010`; a streamed output has been written up to the output limit when it stops; the deadline or a host cancellation ends it with `LR011`, also during `wait`, which stops at the deadline. Neither can be caught by `try`, `orElse` or `default` ([4.11.2](#dyn.errors.kinds)). On the command line both exit with code 1.

```text
$ lina run --max-depth 50 'var d = (n) -> if (n == 0) 0 else 1 + d(n - 1) --- d(100) default 7'
error[LR010]: the call depth exceeded its limit of 50
```

The memory limit bounds the heap memory the run holds: what the run's thread allocated since the run started and did not free, which takes in the values the run builds, the inputs it parses, the output it writes into memory and the scripts `eval` and `run` start, but not the buffers or values the host passes in. When it is exceeded the message names it: "the run exceeded its memory limit of 16777216 bytes (`max_memory_bytes`)". The host's allocator counts the memory, so between two checks a run can go past the limit by what it allocates there, at most one string up to the string size limit or one array or object up to the collection size limit that a builtin allocates in one piece; [hosts.md](../hosts.md#the-memory-limit) describes the counting.

A builtin whose result size is not known in advance checks the size limits as the result grows, not once it is complete: `sizeOf((1 to 1e12) filter ($ > 0))` with `--max-items 1000` fails at the 1,001st item.

Every writer the run uses, for its output and for `write`, checks the limits, the deadline and cancellation as it writes, also for a value whose parts are shared (`[acc, acc]` built in a `reduce`), which can be exponentially larger as text than in memory:

- `write` returns a string, so its writer stops at the string size limit (`LR010`, "a string would exceed the limit of … bytes").
- The JSON writer passes the output on as it writes it, so only the output size limit bounds the output.
- Every other writer (XML, YAML, CSV, `application/lina`, …) builds its whole output as one string before it is written, so the string size limit bounds that output too, 256 MiB by default, even when no output size limit is set: the run fails with `LR010` "the output would exceed the string size limit of 268435456 bytes (`max_string_bytes`)". When the output size limit is the smaller one, it stops the run, and the message names it: "the output exceeds the limit of 1024 bytes (`max_output_bytes`)".
- `log` and the `log*` functions write the logged value in the `application/lina` format, as a string, when the host shows it (`lina run` does): that writer stops at the string size limit (`LR010`, "a string would exceed the limit of … bytes") and at the deadline or a cancellation (`LR011`), and the run fails with that error, as it would for `write`. A host that does not show logs does not write the value.

An error message shows a value by a preview of at most 60 characters ([4.11.1](#dyn.errors.model)), and writes no more of the value than the preview needs: a message about a range of 10^12 items, a value of exponentially many shared parts or a string of 256 MiB costs no more than one about a short value, and stays within any limit.

`lina::Runtime::wait` sleeps at most the remaining timeout.

A script that `lina::Runtime::eval` or `run` starts runs within the limits of the run that starts it: its steps count against the run's step limit, and its calls nest on the call depth of the `eval` or `run` call, so that `eval` neither resets the counters nor nests without bound. Such a script is also compiled within the run's deadline, cancellation and memory limit: a compilation that reaches one ends the run with `LR011` or `LR010`.

A run stops promptly at its deadline and on cancellation: in a release build, with inputs of up to 64 MiB and arrays of up to 2 million items, it ends with `LR011` within 50 ms of its deadline or of the cancellation, besides one copy of the longest string the run makes, and a debug build within 250 ms. `crates/lina/tests/concurrency.rs` measures this for every path below, on macOS and on Linux. A run checks the deadline and the cancel flag:

- while inflating Excel parts and Avro blocks, and before growing the buffers that hold them,
- as readers read: every 4,096 values, and every 64 KiB of a long string, text, field, line, scalar or part, in JSON, NDJSON, CSV, XML, YAML, `application/lina` and multipart, streamed or not;
- as one builtin call works, every 65,536 bytes of text or items: `upper` and `lower`, `Strings::camelize`, `capitalize`, `dasherize` and `underscore` (a piece at a time, cut after whitespace, or after a character other than `_` for `camelize`), `Strings::reverse`, `substring`, `remove`, `replaceAll`, `countMatches`, `lines`, `words`, `collapse`, `isAlpha`, `isAlphanumeric`, `isNumeric`, `isLowerCase`, `isUpperCase` and `isWhitespace`; `find`, `indexOf`, `lastIndexOf` and `splitBy`; `replace`, `scan`, `splitBy`, `find` and `countMatches` with a regex, between matches; `orderBy`, which sorts runs of 65,536 items and merges them; `joinBy`, `flatten`, `groupBy`, `distinctBy`, `++`, and the builtins that call a function for each item (`map`, `filter`, `reduce`, …); `Binaries::toBase64`, `fromBase64`, `toHex` and `fromHex`; and the hashes and HMACs of `lina::Crypto`;
- as values are walked, every 65,536 values: equality and order (`==`, `!=`, `~=`, `contains`, `indexOf`, `orderBy`, `match` on a literal), hashing (`distinctBy`, `groupBy`), type tests (`is`, `as`, `match` on a type, declared parameter and result types), and the walks of `try`, `deepMerge` and the `lina::util::Tree` and `Values` functions. A value whose parts are shared (`[acc, acc]` built in a `reduce`) can hold exponentially more values than it takes memory, so such a walk might otherwise not end; `deepMerge`, `try` and the `Tree` and `Values` functions, whose results can grow as large, check the memory limit there too;
- as values are freed: once a run stops, the values it read and built are freed on one thread of the host process, so that the host has the error first, and a value freed while the run goes on checks the deadline every 65,536 values. A host without threads (WebAssembly) frees them before the error returns.

The other builtins run each call to completion. Measured in a release build on an Apple M3 Pro, the slowest are `matches` with a regex, one search for a whole match (360 ms on 256 MiB of text), `Strings::leftPad` and `rightPad` (85 ms on 128 MiB), `as Binary` and `as String` on text (60 ms on 128 MiB), and `++` of two texts (30 ms for 256 MiB); a regex search that finds nothing, in `contains`, `replace` or `scan`, takes 15 ms on 256 MiB, and `trim`, `sizeOf`, `contains`, `startsWith` and `endsWith` with text under 10 ms. A long string becomes a value by one copy into memory the process has not used yet, in one pass a stop waits for: 2 ms for 64 MiB on the Apple M3 Pro, 17 ms on an 8-vCPU Linux x86_64 machine with 4 KiB pages (89 ms for 256 MiB), and up to 45 ms on a 4-vCPU one. A builtin that builds an array copies its items once at the end, 1.2 ms for 2 million items on the Apple M3 Pro and 15 ms on the 8-vCPU Linux machine (69 ms for 11 million). The YAML parser checks a plain or block scalar for characters YAML does not allow in one pass once it has read the whole scalar, about 0.7 ms per MiB of text outside ASCII and less for ASCII (184 ms for a 256 MiB block scalar); a stop while the scalar is read is prompt.

No limit bounds how deeply a script nests the values it builds: `(1 to 200000) reduce (i, acc = [1]) -> [acc]` is an array 200,000 levels deep. Readers stop at 1000 levels ([5.1.8](formats.md#formats.common.limits)), but no value, at any depth, may crash a run or the host that embeds it. Every operation that walks a value MUST work at any depth or fail with a documented error:

- equality and order (`==`, `!=`, `~=`, `contains`, `indexOf`), hashing (`distinctBy`), type tests (`is`, also with a recursive type such as `type T = Array<T> | Number`), `flatten`, `deepMerge`, `with`, `try`, and releasing a value once the run no longer uses it, also a value held in metadata, in key attributes or by a closure, work at any depth;
- the writers, `write` and the output fail with `LR007` past 1000 levels, as [5.1.8](formats.md#formats.common.limits) says; `diff` counts each level against the call depth limit (`LR010`);
- `lina repl`'s `:type` describes the first 100 levels and shows deeper parts as `Any`, and values printed for diagnostics show `…` past a fixed depth.

An implementation walks values with an explicit stack, or grows its stack, rather than recursing on the host's stack once per level.

## 4.11 Errors <a id="dyn.errors"></a>

### 4.11.1 Runtime errors <a id="dyn.errors.model"></a>

A runtime error has a class with a stable code, a kind, a message, the source location of the innermost failing expression, and a call trace. The kind is one of a small fixed set of names, each belonging to one code, which `try` reports as `error.kind`:

| Kind | Code | Raised for |
| --- | --- | --- |
| `TypeMismatch` | `LR001` | a value of the wrong type; no overload fits |
| `WrongArgumentCount` | `LR001` | too few or too many arguments |
| `InvalidArgument` | `LR001` | an argument value the function does not accept (a radix out of range, an invalid URI, an unknown charset or hash algorithm, a fractional index or count, a size below 1) |
| `CoercionFailed` | `LR002` | a failed `as` or conversion function |
| `InvalidNumber` | `LR002` | a String that is not a number where a Number is needed |
| `InvalidEncoding` | `LR002` | text that is not valid hexadecimal, Base64 or URL encoding |
| `DivisionByZero` | `LR003` | division or remainder by zero, the average of an empty array |
| `ArithmeticFailed` | `LR003` | any other arithmetic failure |
| `UnresolvedReference` | `LR004` | a name that is not defined |
| `MissingValue` | `LR005` | a required value is missing |
| `UserFailure` | `LR006` | `fail`, `failIf`, failed assertions |
| `InvalidData` | `LR007` | reading or writing a data format failed |
| `InputReadFailed` | `LR007` | an input could not be read when the script first used it |
| `ResourceUnavailable` | `LR008` | a host resource cannot be loaded |
| `PermissionDenied` | `LR009` | a capability the host does not grant |
| `BacktrackLimit` | `LR012` | a regex search gave up |
| `CompileFailed` | `LP`, `LC` | in the results of `eval` and `run` only: the script does not compile |

Kinds and codes are stable; messages MAY change between releases ([errors](errors.md#errors.catalogue)). Messages start in lower case, have no closing period, and name a value by its type and a preview of at most 60 characters (``Number `5` ``, ``Object `{city: 5}` ``).

### 4.11.2 Kinds and codes <a id="dyn.errors.kinds"></a>

| Code | Class | Raised by | Catchable |
| --- | --- | --- | --- |
| `LR001` | type | a value of the wrong type for an operator, condition or function; no overload fits | yes |
| `LR002` | coercion | a failed `as`, interpolation of a value that has no text form | yes |
| `LR003` | arithmetic | division by zero, overflow, non-finite results, negative `pow` exponents | yes |
| `LR004` | unresolved reference | evaluating a name that is not bound, such as an input the run does not give | yes |
| `LR005` | missing value | a `!` selector that found nothing | yes |
| `LR006` | user | `fail`, `failIf`, failed assertions | yes |
| `LR007` | format | `read`/`write` failures, reading inputs, writing the output | yes, inside the script |
| `LR008` | resource | a host resource (`readUrl`) cannot be loaded | yes |
| `LR009` | permission | a capability the host does not grant (environment, `eval`/`run`, URLs) | yes |
| `LR012` | backtracking | a search of a regex that needs backtracking exceeded 1,000,000 steps ([4.2.5](#dyn.values.other)); `try` reports the kind `BacktrackLimit` | yes |
| `LR010` | limit | an execution limit ([4.10](#dyn.limits)) | no |
| `LR011` | cancelled | the timeout passed or the host cancelled the run | no |
| `LR099` | internal | a bug in Lina | no |

An unresolved name is only an error when it is evaluated: `if (false) foo(1) else 2` is `2`.

<!-- test -->
```lina
output application/json
---
if (false) foo(1) else 2
```

```json
2
```

### 4.11.3 Catching errors <a id="dyn.errors.catching"></a>

`lina::Runtime::try(f)` calls `f` and returns a result object instead of failing. For this `script.lina`:

<!-- test -->
```lina
import try, fail from lina::Runtime
---
{ ok: try(() -> 1), bad: try(() -> fail("boom")) }
```

```json
{
  "ok": { "success": true, "result": 1 },
  "bad": {
    "success": false,
    "error": {
      "kind": "UserFailure",
      "message": "boom",
      "location": "\n3| { ok: try(() -> 1), bad: try(() -> fail(\"boom\")) }\n                                      ^^^^^^^^^^^^",
      "stack": ["main (script:3:36)"]
    }
  }
}
```

`error.kind` is the error's kind name, `error.message` the message. `error.location` is the source line with a caret marker under the failing expression; `error.stack` lists frames as `name (source:line:column)`, innermost first, ending with `main`. `location` points at the call of `fail`. An error raised inside a builtin has the same shape, with the builtin's own kind: `sqrt(-4)` is `ArithmeticFailed` ("cannot take the square root of the negative number -4"), `fromRadixNumber("zz", 2)` and `toUri("a b")` are `InvalidArgument` (`runtime/try-internal-error-kind`). `try(f) orElse () -> v` gives the result or `v` (a successful `null` is kept); `orElseTry` chains another `try`. `try` catches every catchable kind.

`default` catches less. `x default y` gives `y` when `x` is `null`, or when evaluating `x` fails with:

- a coercion error (`LR002`): `"abc" as Number default 0` is `0`, `"a$(payload.missing)b" default "x"` is `"x"`;
- an error caused by a `null` operand or argument: `(payload.missing + 1) default "c"`, and calls such as `f(payload.missing) default "c"` where `f` fails on the null.

It does not catch division by zero (`(payload.n / 0) default 5` fails), type errors on non-null values (`(payload.s + 1) default "c"` fails when `payload.s` is `"x"`), also in a function that a builtin called with a `null` argument (`(null onNull () -> "a" + 1) default "c"` fails), `fail`, or the fatal kinds. `??` behaves like `default`.

An ordering comparison with a null operand is not replaced by `default`: `(payload.missing < 1) default "x"` fails (`errors/compare-null-default-not-caught`). A comparison of two values of different types is a type error, which `default` does not replace either: `"a" < 1 default "x"` fails with `LR001` (`errors/compare-types-default`).

<!-- test -->
```lina
var record = { id: 1 }
---
["abc" as Number ?? 0, (record.missing + 1) ?? "c"]
```

```json
[0, "c"]
```

### 4.11.4 `fail` and `failIf` <a id="dyn.errors.fail"></a>

`lina::Runtime::fail(message)` raises `LR006` with that message (`fail()` has an empty message). `value failIf ((v) -> cond)` returns `value` when the condition is false and otherwise raises `LR006` with the message given as third argument, by default `"the check failed"`.

The condition MAY be an implicit lambda: `5 failIf ($ > 1)` fails with `the check failed`.

### 4.11.5 Errors on the command line <a id="dyn.errors.cli"></a>

An uncaught error ends the run. `lina run` prints it on standard error as `error[CODE]: message` with a source excerpt, or as one JSON object per line with `--diagnostics json`, and exits with the codes below. An error raised in an imported module's code, like one found when the module compiles, is located in the module: the location names the module (`--> acme::Utils:4:3`) and the excerpt is the module's line.

| Exit | Cause |
| --- | --- |
| 1 | a runtime error (`LR…`), including `LR010` and `LR011`, and `LR007` raised by `read`/`write` inside the script |
| 3 | `LR007` while reading an input or writing the output (for example a function value in JSON output) |
| 4 | a syntax or compile error (`LP…`, `LC…`) |
| 2 | an invalid command line (`LI002`) |

The full mapping, including host errors, is in [6.4](errors.md#errors.exit).
