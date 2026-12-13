# 2 Syntax <a id="syntax"></a>

This chapter defines the grammar: the header and its directives, the expression grammar, operator precedence, selectors, patterns and type expressions. Lina source is parsed by `crates/lina-parser` and lowered to the tree of `crates/lina-tree` (`implicit.rs` there builds implicit lambdas). Tokens are defined in [chapter 1](lexical.md#lex), the meaning of types in [3.3](static.md#static.types), and evaluation in [4](dynamic.md#dyn).

A script that does not match the grammar MUST be rejected with `LP001` ([errors](errors.md#errors.catalogue)) before it runs. Only the first syntax error is reported.

Grammar notation. The grammars use ISO-style EBNF: `=` defines, `,` is omitted between adjacent items, `|` separates alternatives, `[ … ]` is optional, `{ … }` repeats zero or more times, `"…"` is a terminal and `(* … *)` is a comment. `identifier`, `string`, `number`, `regex` and `temporal` are the tokens of chapter 1. `name` is an identifier that is not reserved in that position. The grammars describe valid scripts; error recovery is not part of them. Where the parser decides by lookahead or by what it has already seen, the grammar says so in a comment.

## 2.1 Header <a id="syntax.header"></a>

A script consists of an optional header and a body expression. The header is a sequence of directives; the `---` separator ends it.

```ebnf
module      = { declaration } [ "---" ] expr
            | declaration { declaration } ;        (* a library module: no body *)
declaration = version | output-decl | input-decl | import-decl | ns-decl
            | [ "export" ] ( type-decl | schema-decl )
            | { annotation } [ "export" ] var-decl | annotation-decl ;
version     = "%lina" ( number | string | identifier ) ;
output-decl = "output" format-text ;
input-decl  = "input" identifier ( ":" type [ "format" format-text ] | "schema" qualified-name
                                 | format-text ) ;   (* a format right after the name *)
import-decl = "import" ( identifier | "*" | import-names ) "from" string
            | "import" ( "*" | import-names | import-name { "," import-name } ) "from" module-path
            | "import" identifier "::" module-path [ "as" identifier ] ;   (* a module alone has a "::" *)
module-path = identifier { "::" identifier } ;   (* unquoted: lina::core::Strings, or Util for Util.lina *)
import-names = "{" import-name { "," import-name } [ "," ] "}" ;
import-name = identifier [ "as" identifier ] ;
annotation-decl = { annotation } "annotation" identifier [ "(" [ lambda-param { "," lambda-param } ] ")" ] ;
ns-decl     = "ns" identifier ( string | uri ) ;   (* uri: the text up to the next whitespace *)
var-decl    = "var" identifier [ ":" type ] "=" expr ;
annotation  = "@" identifier [ "(" [ annotation-arg { "," annotation-arg } [ "," ] ] ")" ] ;
annotation-arg = [ identifier "=" ] expr ;
type-decl   = "type" identifier [ type-params ] "=" type ;
type-params = "<" type-param { "," type-param } ">" ;
type-param  = identifier [ "<" ":" type ] ;     (* "<:" bounds the parameter *)
schema-decl = "schema" identifier ( "=" type | "from" string ) "format" format-text ;
format-text = { token } ;          (* the rest of the line, up to a line break or "---" *)
qualified-name = identifier { "." identifier } ;
```

Rules:

- Each declaration starts on its own line and ends at a line break, with these exceptions:
  - A `var` value continues on following lines until a line starts another declaration or `---` ([1.1](lexical.md#lex.whitespace)); each further line must continue the expression.
  - A type (of `type`, `schema`, `input`, and the annotation of a `var`) may start on the line after `=` or `:`, and continues across line breaks inside brackets (`{}`, `<>`, `()`) and after a `|` or `&` that ends a line. A line MUST NOT start with `|` or `&`.
  - The arguments of an annotation and the names of `import { … }` may span lines inside their brackets.
  - `%lina`, `ns` with its URI, `output` with its format and properties, and `format` with its properties in `input` and `schema` (on the line where the type ends) never continue on the next line.

  A line that continues no declaration must start one or be `---`; anything else is `LP001` ("expected a declaration or `---`").
- The `---` separator is optional. Declarations that the end of the file follows, without `---`, make a library module, which other scripts import; run as a script, it fails with `LR005` ([3.2.1](static.md#static.modules.forms)). After `---` a body is required.
- The grammar takes a number, a string or a name after `%lina`; which levels are valid, and what an unknown one gives (`LC021`), is decided by [3.1](static.md#static.levels). `%lina 0.1` is the current version.
- `output` takes the rest of the line as the format and its properties, for example `output application/json indent=false`. Whitespace runs inside the format text collapse to one space. A quoted property value reads the escapes `\t`, `\n`, `\r`, `\"`, `\\` and `\uXXXX` and may hold spaces and commas: `separator="\t"`.
- `schema Name from "file#pointer" format …` declares a type read from an external schema (JSON Schema, OpenAPI, YAML or XSD). A relative path is looked up in the script's directory, when the script has one, then in each module root in order, as codec resources are ([5.1.10](formats.md#formats.common.resources)); a module's own schemas are looked up in the module's directory first. The first that has the file gives it, and the file MUST resolve, after symlinks, inside the script's directory or a module root. A file found nowhere, or outside them, is `LC020`, whose message names the file relative to the first place looked in.
- `export` marks a `var`, `type` or `schema` as visible to importing modules; it MUST NOT precede other declarations. Only exported declarations are visible: `alias.name`, `alias::name`, `x is alias::Type`, `import { name }` and `import *` see them and nothing else, and naming a declaration the module does not export is `LC014` ("module `util` does not export `hidden`"). An overloaded function is exported when one of its declarations is. A module's unexported declarations remain usable inside it, also through its exported functions.
- `ns h http://example.com/html` declares an XML namespace prefix for `h#name` keys and selectors. An unquoted URI runs to the next whitespace, so its `//` does not start a comment; a comment may follow it.
- There is no `fun` declaration; a function is a `var` bound to a lambda. A name MAY be declared several times when every declaration is a lambda without a declared type: the declarations form one overloaded function, which dispatches on the number and types of the arguments ([4](dynamic.md#dyn)); this holds in the header and in a `do` block. Otherwise a name declared twice is `LC001`, and so is a second `input` of the same name, a second `output` or a second `%lina`.
- Annotations precede a `var`, each written `@Name` or `@Name(arg = value, …)`, on the lines before it or on its line. An annotation MUST name one of the language's annotations or one an `annotation` declaration of the module declares; another name is `LC003` (it is not checked in a module that imports a module outside the standard library, which may declare it). The language's annotations take these parameters, and may annotate any declaration:
  - `@AnnotationTarget(targets)`: on an `annotation` declaration, the targets it may annotate (see below);
  - `@Deprecated(since, replacement = …)`: the version that deprecated the declaration, and optionally the name to use instead;
  - `@Experimental`: the declaration may still change;
  - `@Since(version)`: the version that added the declaration;
  - `@TailRec`: asks for a function that calls itself, and only in tail position (`LC016`, [4.1.7](dynamic.md#dyn.eval.recursion)).

  Arguments are checked like those of a declared annotation (below): `@Deprecated()` is `LC002` "`@Deprecated` takes 1 to 2 arguments, but was given 0". Except for `@TailRec`, annotations change nothing when the script runs. There is no `private`.
- `input payload application/json` names the input's format right after its name, with optional reader properties (`input payload application/csv separator=";"`), and declares no type; `input payload: Type format application/json` declares both.
- `import name from "path"` binds the module to `name`; its members are `name.member` or `name::member`. `import * from "path"` binds every member as a plain name. `import { a, b as c } from "path"` binds the members listed, each under its own name or the one after `as`; a name the module does not export is `LC014`. When two imports bring the same name, the first one wins; the module's own declarations win over every import.
- A module path MAY also be written unquoted, and then the forms have these meanings: `import * from lina::core::Strings` binds every member; `import camelize, capitalize as cap from lina::core::Strings` (or with braces) imports those members, so a bare name after `import` is a member, not an alias; `import lina::core::Strings` binds the module to its last segment, `Strings`; `import lina::core::Strings as S` binds it to `S`. The quoted form keeps its meaning: `import camelize from "lina::core::Strings"` binds the module to `camelize`. With a quoted path a list of names needs braces (`import a, b from "m"` is an error that says so). A file is always a quoted path, `"./util.lina"`.
- `annotation Unit(name: String, scale: Number = 1)` declares an annotation and its parameters. A use of it MUST give one argument for each parameter without a default and MAY give the others; otherwise it is `LC002` "`@Unit` takes R to N arguments, but was given M", where `R` is the number of parameters without a default, `N` the number of parameters and `M` the number of arguments given (`@Unit()` is "`@Unit` takes 1 to 2 arguments, but was given 0"; without defaults it is "takes N arguments"). An argument named after no parameter is `LC002` "`@Unit` has no argument `x`; its arguments are `name` and `scale`", which lists the parameters. A declaration annotated `@AnnotationTarget(targets = ["Parameter", …])` may annotate only those targets (`Function`, `Variable`, `Parameter`, `Annotation`); elsewhere it is `LC002` "`@Unit` can only be used on `Parameter`". Argument types are not checked. Annotations before it, such as `@AnnotationTarget(targets = ["Parameter"])`, annotate the declaration. `annotation` is not a keyword: it starts a declaration only at the start of a header line and followed by a name and `(` or the end of the line. A lambda parameter MAY carry annotations: `(@Unit(name = "cm") length) -> …`. A `var` bound to a lambda without a declared type counts as a function and as a variable for `@AnnotationTarget`, since that is how Lina declares functions.

With this `payload.json` as `payload`:

<!-- test -->
```json
{ "items": [{ "id": 1 }, { "id": 4 }] }
```

```lina
%lina 0.1
output application/json
input payload: { items: Array<{ id: Number }> }
type Item = { id: Number, name?: String }
var double = (n: Number): Number -> n * 2
---
payload.items map (item) -> double(item.id)
```

```json
[2, 8]
```

## 2.2 Expressions <a id="syntax.lina"></a>

### 2.2.1 Grammar <a id="syntax.lina.grammar"></a>

```ebnf
expr        = match-expr | if-expr | transform ;
match-expr  = "match" "(" expr ")" "{" [ arm { "," arm } [ "," ] ] "}" ;
arm         = ( pattern [ "if" expr ]          (* a guard needs a binding pattern: x, or x: a literal or a type *)
              | [ identifier ] "matches" expr ) "->" expr ;   (* no guard after a regex *)
if-expr     = "if" "(" expr ")" expr "else" expr ;

transform   = update { ( transform-op | identifier | "with" | "match" | "<~" ) operand } ;
                                                 (* identifier, "with", "match": an infix call *)
operand     = update
            | ( "(" expr ")" | word | string ) ":" update ;   (* one field without braces *)
transform-op = "map" | "flatMap" | "filter" | "groupBy" | "orderBy"
            | "some" | "every" | "find" | "takeWhile" | "dropWhile"
            | "distinctBy" | "mapObject" | "filterObject" ;
update      = default { "with" "{" [ update-field { "," update-field } [ "," ] ] "}"
                      | "update" "{" [ update-case { "," update-case } [ "," ] ] "}" } ;
update-case = [ ( identifier | "(" identifier "," identifier ")" ) "at" ] update-step { update-step }
              [ "!" ] [ "if" expr ] "->" expr ;
update-step = "." [ "@" | "*" ] property | "[" "*" "]" | "[" "?" expr "]" | "[" expr "]" ;
update-field = segment { "." segment } ":" expr ;
segment     = word | string ;                    (* word: an identifier or a keyword *)

default     = nullish { "default" nullish } ;
nullish     = or { "??" or } ;
or          = and { "||" and } ;
and         = equality { "&&" equality } ;
equality    = comparison { ( "==" | "!=" | "~=" ) comparison } ;
comparison  = additive { ( "<" | "<=" | ">" | ">=" | "to" ) additive | "is" type } ;
additive    = multiplicative { ( "+" | "-" | "++" | "--" | ">>" | "<<" ) multiplicative } ;
multiplicative = unary { ( "*" | "/" | "%" ) unary } ;
unary       = ( "!" | "-" ) unary | as ;
as          = postfix { "as" type [ object ] } ;   (* options: the object starts on the type's line *)
postfix     = primary { selector | "?" | "!" | arguments } ;
arguments   = "(" [ expr { "," expr } ] ")" ;

primary     = lambda
            | "null" | "true" | "false" | number | string | regex | temporal | identifier
            | "$" | "$$" | "$$$" | identifier "::" word { "::" word }
            | array | object | do-block | "(" expr ")" ;
do-block    = "do" "{" { local-decl } [ "---" ] expr "}" ;   (* "---" is required after declarations *)
local-decl  = { annotation } var-decl | type-decl | import-decl | ns-decl ;
                                                 (* as in the header (2.1), one per line *)
lambda      = identifier "->" expr
            | [ type-params ] "(" [ lambda-param { "," lambda-param } ] ")" [ ":" type ] "->" expr ;
lambda-param = { annotation } identifier [ ":" type ] [ "=" expr ] ;   (* a default value *)
array       = "[" [ item { "," item } [ "," ] ] "]" ;
item        = expr | "(" expr ")" "if" expr ;   (* a conditional item *)
object      = "{" [ field { "," field } [ "," ] ] "}" ;
field       = plain-field | "(" plain-field ")" "if" expr | spread ;
plain-field = key [ "@" "(" [ field { "," field } ] ")" ] ":" expr ;   (* XML attributes; spreads too *)
key         = word | string | word "#" ( word | string )   (* "ns#name": a declared prefix *)
            | "(" expr ")" ;                    (* a dynamic key; a template string is one too *)
spread      = "(" expr ")" ;                    (* a field of its own: { (other), a: 1 } *)
```

`selector` is defined in [2.4](#syntax.selectors), `pattern` in [2.5](#syntax.patterns) and `type` in [2.6](#syntax.types).

Rules and context-sensitive points:

- `match` and `if` are recognized only at the start of an expression: `1 + if (c) 1 else 2` is an error; `1 + (if (c) 1 else 2)` is fine.
- `$`, `$$` and `$$$` in the right operand of a transform operator or an infix call are the parameters of an implicit lambda: `xs map $.name` is `xs map ($, $$) -> $.name`, `[1, 2] reduce ($$ + $)` adds the item `$` to the accumulator `$$`, and in `mapObject`, `filterObject` and `pluck` `$` is the value, `$$` the key and `$$$` the index. The operand becomes the lambda's body when it uses `$`, `$$` or `$$$` anywhere (inside an object, a call or an interpolation such as `"$($.name)!"` too). An operand that does not use them and is never a function, such as a literal, an array, an object or an operator's result, is a compile error (`LC024`): `[1, 2] map 0` fails, and `[1, 2] map (x) -> 0` is `[0, 0]`; so does the fallback of `onNull`, `orElse` and `orElseTry`, a function without parameters (`x onNull "n/a"` fails, `x onNull () -> "n/a"` does not). The replacement after `with` (`text replace "-" with "+"`) is text or a function, not a function operand. A name stays a function value (`xs map f` passes `f`; a value that is not a function fails when the call runs) and a lambda is passed as it is. `find` never wraps, and neither do prefix calls. A `var` bound to a lambda whose second parameter has a function type, `var by = (xs, f: (Item) -> Number) -> …`, wraps with that type's arity; overloads that disagree wrap nothing, and another `var` of a function's name turns its wrapping off. An imported member keeps its arity under an alias.
- `(key): value` or `name: value` as the right operand of a transform or infix call is an object of that one field: `o mapObject ($$): $ + 1`. A `(` that starts a lambda (`(x): T -> …`) is not a key.
- `Strings::camelize(…)` names a member of an imported module, and `lina::core::Strings::camelize(…)` one of any module, without an import; `M.name` works for an import alias as before.
- A temporal literal, `|2024-01-15|`, `|10:30:00Z|`, `|P1D|`, `|+02:00|`, is a value of its type ([1.8](lexical.md#lex.literals.temporal)).
- `(` starts a lambda when the tokens up to the matching `)` are a parameter list and `->` (or `: Type ->`) follows; otherwise it is a parenthesized expression. An identifier directly followed by `->` is a one-parameter lambda.
- A lambda body is a full `expr`, so it extends to the right: in `xs map (x) -> x * 2 filter (y) -> y > 2` the `filter` is part of the first lambda's body. Write `xs map ((x) -> x * 2) filter ((y) -> y > 2)`.
- The right operand of a transform operator is an `update`, which includes `default` and `??`: `xs map f ?? g` is `xs map (f ?? g)`. A transform's left operand is everything before it: `a ?? b map f` is `(a ?? b) map f`.
- A `with { … }` block applies to everything before it up to a transform operator or an infix call, `??` and `default` included: `a ?? b with { c: 1 }` is `(a ?? b) with { c: 1 }` (level 2 of [2.3](#syntax.prec)). `??` and `default` may follow the block: `x with { a: 1 } ?? 2` is `(x with { a: 1 }) ?? 2`.
- Newlines inside expressions are whitespace ([1.1](lexical.md#lex.whitespace)).
- To select a field from an updated value, put parentheses around the update. For example, `({ a: 1 } update { .a -> 2 }).a` gives `2`. A selector after the closing brace without parentheses is a syntax error.
- `x update { s at .status if s == "pending" -> "queued", .note! -> "new" }` updates parts of `x`: each case names a path, optionally binds the value at it (and its index, `(v, i) at`), creates a missing path with `!`, applies only when its `if` holds, and gives the new value; without a binding the value is not named. `update` is read this way only when `{` and a case (`.`, `[`, `name at`, `(`) follow, so `update(x, y)` and `x update y` still call a function named `update`. A guard or an update case's condition ends at its `->`, so `n if ok -> …` does not read `ok -> …` as a lambda.
- `>>` and `<<` are two adjacent `>` or `<` at the level of `+`: `x >> xs` prepends an item to an array and `dt >> zone` shifts a date-time to a time zone ([4.9.3](dynamic.md#dyn.temporal.shift)); `xs << x` appends an item to an array ([4.2.8](dynamic.md#dyn.values.collections)). `Array<Array<T>>` in a type is unaffected.
- `x as String { format: "#,##0.00" }` passes coercion options. The object must start on the line of the type, so a header `var` followed by a body object on the next line is not read as options.
- Lambda parameters MAY have default values, `(text, width = 5) -> …`; a default sees the parameters before it.
- `key @(id: 1, (draft: true) if c, (more)): value` gives a key XML attributes. An attribute is any field: a spread `(more)` adds the entries of an object as attributes. A dynamic key takes attributes too: `(name) @(id: 1): value`.
- `value <~ { class: "x" }` gives the value metadata ([4.2.3](dynamic.md#dyn.values.metadata)). `<~` is at the level of the transform operators and infix calls and left-associative: `a ++ b <~ m` is `(a ++ b) <~ m`, and `x <~ m1 <~ m2` is `(x <~ m1) <~ m2`. Its right operand is an `update`.
- A function of two arguments can be called infix, at the level of the transform operators: `xs joinBy ","` is `joinBy(xs, ",")`, and `a f b g c` is `g(f(a, b), c)`. The right operand is an `operand`, as for the transforms. Any identifier other than `to` (the range operator) can be called this way; the callee is the named function, never an implicit lambda.
- Object keys are words, strings, `ns#name`, `(expr)` or a template such as `` `id-${n}` ``. `(key: value) if condition` keeps the field only when the condition is true; it can hold any key form but not another conditional field. `(other)` alone splices in the entries of an object or of an array of objects; a spread cannot be conditional.
- `if` MUST have an `else`; `else if` chains.
- `do { var x = 1 --- x + 1 }` is a `do` block: its declarations are visible in the declarations after them and in the body, and nowhere else, and they shadow names of the same spelling outside. A block declares `var`, `type`, `import` and `ns` as the header does ([2.1](#syntax.header)), each ending at a line break, at the next declaration or at `---`, then `---` and the body; `do { expr }` without declarations is just the expression. `input`, `output`, `schema` and `export` MUST NOT appear in a block. A `var` bound to a lambda without a declared type is a local function: it may call itself and the block's other functions, so local recursion and mutual recursion work. `do` starts a block only where an operand starts and `{` follows; elsewhere it is an ordinary name.
- `a to b` is a Range ([4.2.4](dynamic.md#dyn.values.range)), at the level of `<` and left-associative: `1 to n - 1` is `1 to (n - 1)`, `1 to 3 is Range` is `(1 to 3) is Range`, and `1 to 3 map $ * 2` is `(1 to 3) map ($ * 2)`. In a selector it selects a slice: `xs[1 to 2]`. It calls the function `to`, so `to(1, 3)` is the same Range.
- `value is Type` tests a value against a type, at the level of `<`: `1 + 1 is Number == true` is `((1 + 1) is Number) == true`. Any type ([2.6](#syntax.types)) may follow, including literal types (`x is "a"`), object types (`x is { id: Number }`), function types (`f is (Number) -> String`, which compares the number of parameters) and unions. `is` is the operator only when what follows starts a type: an upper-case name, `module.Type` or `module::Type`, a literal, `null`, `{` or `(`; `a is b` still calls a function named `is` infix. Since `null` is not a type, `x is null` is `LP001` ("`null` is not a type; use `Null`").
- `<T>(x: T): T -> x` is a lambda with type parameters; `var id = <T>(x: T): T -> x` declares a generic function. `<` starts type parameters only where an operand starts.
- `a ~= b` is the similar-to comparison ([4.4.2](dynamic.md#dyn.equality.similar)), at the level of `==`.
- `[a, (b) if c]` keeps the item `b` only when `c` is true; `b` is evaluated only then. The form matches conditional object fields. An Array `b` stays one item: `[1, ([2, 3]) if true]` is `[1, [2, 3]]`.
- `/[0-9]+/` is a regex literal ([1.7](lexical.md#lex.literals.regex)), where an operand starts. `1e3` and `1.5E-2` are number literals with an exponent ([1.6](lexical.md#lex.literals.number)).
- `with` and `match` call the functions of those names infix when they follow an operand and no `{` follows them: `text replace /-/ with "+"` calls `with` with `replace(text, /-/)` and `"+"`, and `"abc" match /b/` calls `match` with `"abc"` and `/b/`. They have no prefix form: `match(…)` starts a match expression and `with(…)` is no expression, so both are `LP001`, with help that names the infix form and `lina::Core::match(…)` or `lina::Core::with(…)`. `x with { … }` stays an update, and a `match` at the start of a line, or followed by `(value) {`, starts a match expression.
- `find` is the transform operator (the first item a function accepts) when its right operand is a function; with a literal that is no function (a string, a number, a regex, an array, an object, a Boolean or `null`) it calls the standard library's `find`, which gives the indexes of the matches: `"banana" find "an"` is `[1, 3]`. When the right operand is a name or another expression, which of the two applies is decided when the script runs. The other transform words name standard library functions that take a function, so they need no such rule.
- Parentheses around a selection, followed by `[` or `..`, end null-safe navigation: `x.missing[0 to 1]` is `null`, but `(x.missing)[0 to 1]` applies the range to `null` and fails. Parentheses leave no trace elsewhere.
- Several lambdas bound to one name in the header or a `do` block form one overloaded function ([2.1](#syntax.header)).

<!-- test -->
```lina
%lina 0.1
---
{ id: 1, meta: { region: "us" } } with { meta.region: "eu", active: true }
```

```json
{ "id": 1, "meta": { "region": "eu" }, "active": true }
```

<!-- test -->
```lina
var order = { id: 1, status: "pending", note: null }
---
order update { s at .status if s == "pending" -> "queued", .extra! -> "new" }
```

```json
{ "id": 1, "status": "queued", "note": null, "extra": "new" }
```

<!-- test -->
```lina
var pad = (text, width = 5) -> leftPad(text, width, ".")
var xs = [1, 2, 3]
---
[pad("ab"), pad("ab", 3), ["a", "b"] joinBy ",", xs map ((x) -> x * 2) filter ((y) -> y > 2)]
```

```json
["...ab", ".ab", "a,b", [4, 6]]
```

<!-- test -->
```lina
var twice = (x, f: (Number) -> Number) -> f(f(x))
---
{
  a: [1, 2, 3] map $ * 10,
  b: 3 twice $ + 1,
  c: { a: 1 } mapObject ($$): $ + 1,
  d: [1, 2, 3] filter $ > 1 map "#$$: $",
  e: [1, 2, 3] reduce ($$ + $),
  f: [1, 2] map (x) -> 0,
  g: lina::core::Strings::camelize("a_b")
}
```

```json
{
  "a": [10, 20, 30],
  "b": 5,
  "c": { "a": 2 },
  "d": ["#0: 2", "#1: 3"],
  "e": 6,
  "f": [0, 0],
  "g": "aB"
}
```

<!-- test -->
```lina
var rate = 10
---
do {
  var rate = 2
  var fact = (n) -> if (n <= 1) 1 else n * fact(n - 1)
  ---
  [fact(4) * rate, 1 + 1 is Number, "1" ~= 1, (rate) if rate > 5]
}
```

```json
[48, true, true]
```

### 2.2.2 Depth limits <a id="syntax.lina.limits"></a>

An implementation MUST NOT exhaust its stack on any script; it limits how deeply a script may nest instead, and reports a deeper script as a syntax error (`LP001`). Lina's limits:

- Brackets, parentheses, braces, unary operators, lambdas and other constructs that contain an expression, a type or a pattern nest at most 64 levels ("nesting limit of 64 levels exceeded").
- The expression tree is at most 2,000 levels deep ("expression nested too deeply"). A chain of binary operators (`1 + 2 + 3`), selectors (`a.b.c`), calls (`f(1)(2)`), transform operators (`xs map f map g`), `as` coercions and `else if` branches counts one level per link, and a string interpolation counts with the depth of the string that holds it.

Long chains fit in `var` declarations: `var head = a ++ b ++ c` and then `head ++ d ++ e`.

## 2.3 Precedence <a id="syntax.prec"></a>

The tables list levels from loosest (top) to tightest (bottom). They are taken from the parser's `parse_*` chain in `crates/lina-parser/src/lib.rs`. Binary operators are left-associative.

| Level | Operators | Notes |
| --- | --- | --- |
| 0 | `match (…) {…}`, `if (…) … else …`, lambdas | only at the start of an expression (lambdas: of an operand); extend right |
| 1 | transform operators `map`, `flatMap`, `filter`, `some`, `every`, `find`, `takeWhile`, `dropWhile`, `distinctBy`, `groupBy`, `orderBy`, `mapObject`, `filterObject`, infix calls `a f b` (also `a with b` and `a match b`), and `<~` | the right operand is parsed at level 2 |
| 2 | `with {…}`, `update {…}` | postfix blocks |
| 3 | `default` | same meaning as `??` |
| 4 | `??` | |
| 5 | `\|\|` | |
| 6 | `&&` | |
| 7 | `==` `!=` `~=` | |
| 8 | `<` `<=` `>` `>=`, `is Type`, `to` | `1 to n - 1` is `1 to (n - 1)` |
| 9 | `+` `-` `++` `--` `>>` `<<` | one level: `"x" ++ 1 - 1` is `("x" ++ 1) - 1`, an error |
| 10 | `*` `/` `%` | |
| 11 | prefix `!`, prefix `-` | apply to the `as` expression after them |
| 12 | `as Type` | `-x as Number` is `-(x as Number)`; `!x as Boolean` is `!(x as Boolean)` |
| 13 | selectors, calls, postfix `?` and `!`, literals, `do {…}` | |

| Script | Parsed as | Result |
| --- | --- | --- |
| `10 + 7 % 3` | `10 + (7 % 3)` | `11` |
| `1 + 2 as String` | `1 + (2 as String)` | error: `+` takes no String |
| `"1" as Number + 2` | `("1" as Number) + 2` | `3` |
| `!true == false` | `(!true) == false` | `true` |
| `- 2 * 3` | `(-2) * 3` | `-6` |
| `null ?? 1 ++ [2]` | `null ?? (1 ++ [2])` | error |
| `null default 1 ?? 2` | `null default (1 ?? 2)` | `1` |
| `null ?? [1] map (x) -> x` | `(null ?? [1]) map ((x) -> x)` | `[1]` |
| `true \|\| false && false` | `true \|\| (false && false)` | `true` |
| `[1] ++ [2] <~ {n: 2} map (x) -> x` | `(([1] ++ [2]) <~ {n: 2}) map ((x) -> x)` | `[1, 2]`, without the metadata |

Comparison and logical operators bind looser than arithmetic; the null fallback and the transforms are separate, explicit levels; prefix operators bind tighter than `*`; and `as` binds tighter than prefix `!`.

<!-- test -->
```lina
---
[10 + 7 % 3, "1" as Number + 2, !true == false, - 2 * 3, null default 1 ?? 2, null ?? [1] map (x) -> x, true || false && false]
```

```json
[11, 3, true, -6, 1, [1], true]
```

## 2.4 Selectors <a id="syntax.selectors"></a>

Selectors follow a primary and chain left to right. Their results, and in particular what happens when the target is `null`, are defined in [4.3](dynamic.md#dyn.null) (selectors on `null` give `null`; strictness comes from types and `!`).

```ebnf
selector  = ( "." | "?." ) property          (* field; "?." is optional member *)
          | ( "." | "?." ) "@" [ property ]  (* attribute / all attributes *)
          | "." "*" [ property ]             (* all fields with that name / all values *)
          | "." "*" "@" property             (* that attribute of every match *)
          | "." "&" property                 (* key-value pairs *)
          | "." "^" [ meta-name ]            (* one metadata entry / all metadata *)
          | ( "." | "?." ) "#"               (* namespace of the value's key *)
          | ".." property                    (* the first field with the name of each object, at any depth *)
          | ".." "*" [ property ]            (* every field with the name / all values, at any depth *)
          | ".." ( "@" [ property ] | "^" [ meta-name ] | "&" property | "#" )
                                             (* that selector on all descendants *)
          | "[" expr "]"                     (* index or key *)
          | "[" expr "to" expr "]"           (* range: a range expression as the index *)
          | "[" "?" expr "]"                 (* filter: a condition on $ and $$, or a predicate function *)
          | "[" [ "*" | "@" | "&" ] "(" expr ")" "]" ; (* dynamic name *)
property  = [ "#" ] part | word "#" part ;   (* "#name": default namespace; "ns#name" *)
part      = word | string ;
meta-name = word | string ;                  (* directly after "^"; "#" and "@" are plain characters *)
```

- Any word, including a keyword, MAY be a property name: `payload.type`, `payload.map`.
- A quoted name is taken literally: `x."a#b"` selects the field `a#b`, and `x."@id"` the field `@id`, not an attribute. Only an unquoted word before `#` is a namespace prefix.
- `.#` is the namespace selector when no name follows the `#` directly; `.#name` selects `name` in any namespace.
- `..@id`, `..^k`, `..&k` and `..#` apply the selector after `..` to all descendants; `..name` takes the first field with the name of each object, `..*name` all of them.
- `.*` alone selects all values of an object. The name after `.*`, `.@` and `.*@` MUST directly follow them, as after `.^`: in `x.* default [0]` the word after the space is the operator, so the values are the left operand of `default`.
- A filter's expression that uses `$` or `$$` is a condition: `xs[?($.price > 1)]`, with `$` the item and `$$` its index (the key, for an object). Any other expression is a predicate function, called with the item: `xs[? (x) -> x > 1]`. The same holds in an `update` path step `[? …]`.
- Postfix `?` (exists) and `!` (required) follow a selector and do not end the chain; after another expression, such as a variable or a call, they are `LP001`. `x.name?` is `true` when the object has a field `name`, even with the value `null`; `xs[i]?` is `true` when the item is there and not `null`. On an Array, `xs.name?` is `true` when the selection from its items is not `null` (`[{a: 1}, 5].a?` is `true`, `[1, {b: 2}].a?` is `false`); on a scalar it is `false`. `!` fails when the selection is missing or `null` ([4.3.3](dynamic.md#dyn.null.bang)).
- `.^` selects all metadata of a value as an object and `.^name` one entry ([4.2.3](dynamic.md#dyn.values.metadata)). The name MUST directly follow `^`: in `x.^ map f` the word after the space is the operator, so the metadata object is mapped. There is no `?.^`.

<!-- test -->
```lina
%lina 0.1
var o = {a: 1, b: {c: 2}, a: 3}
---
{ m: o.*a, desc: o..c, opt: o?.z, rng: [1, 2, 3, 4][1 to 2], filt: [1, 2, 3][? (x) -> x > 1], dyn: o[("b")] }
```

```json
{
  "m": [1, 3],
  "desc": [2],
  "opt": null,
  "rng": [2, 3],
  "filt": [2, 3],
  "dyn": { "c": 2 }
}
```

<!-- test -->
```lina
%lina 0.1
var tagged = "PX-12" <~ { source: "erp", "content-type": "text/plain" }
---
{ all: tagged.^, source: tagged.^source, quoted: tagged.^"content-type", none: "x".^, missing: tagged.^zzz }
```

```json
{
  "all": { "source": "erp", "content-type": "text/plain" },
  "source": "erp",
  "quoted": "text/plain",
  "none": {},
  "missing": null
}
```

With this `payload.xml` as `payload`:

<!-- test -->
```xml
<order id="7" xmlns:h="http://example.com/h"><item sku="A">Pen</item><item sku="B">Ink</item><h:note>fragile</h:note></order>
```

```lina
ns h http://example.com/h
---
{
  id: payload.order.@id,
  items: payload.order.*item,
  pairs: payload.order.&item,
  note: payload.order.h#note,
  byName: payload.order[@("id")]
}
```

```json
{
  "id": "7",
  "items": ["Pen", "Ink"],
  "pairs": { "item": "Pen", "item": "Ink" },
  "note": "fragile",
  "byName": "7"
}
```

## 2.5 Patterns <a id="syntax.patterns"></a>

Patterns appear in the arms of `match`:

```ebnf
pattern      = "_"                            (* anything *)
             | identifier ":" pattern         (* binds the value; the pattern is a literal or a type *)
             | "null" | "true" | "false" | number | string
             | type                           (* when the identifier starts with an upper-case letter *)
             | identifier                     (* binds the value *)
             | "(" ... ")" "->" type           (* a function type *)
             | "[" [ pattern { "," pattern } [ "," ] ] "]"
             | "[" name "," "..." name [ "," ] "]"              (* head and tail *)
             | "{" [ field-pattern { "," field-pattern } [ "," ] ] "}"
             | "{" "(" name ")" ":" name "," "..." name [ "," ] "}" ; (* first key, its value, rest *)
field-pattern = ( word | string ) [ ":" pattern ] ;   (* "{ id }" binds id *)
name         = identifier | "_" ;
```

- An identifier that starts with an upper-case letter begins a type pattern (`String`, `Number | String`, or a declared type such as `Item`); any other identifier binds. An unknown type name is `LC003`.
- Arms are tried in order, and the first that applies gives the result, also when a later one is more specific. When none applies, the `match` fails with `LR005`: `match (5) { 1 -> 1 }` fails with "no case of the `match` matches Number `5`".
- An array pattern matches arrays of exactly that length. An object pattern matches objects that have the listed fields; other fields are allowed.
- Negative numbers are not patterns.
- `s: String -> …` and `x: "a" -> …` bind the value of a type or literal pattern.
- `x if condition -> …` binds `x` and applies when the condition holds. A guard follows a binding pattern: a name, or a name bound to a type or literal pattern, where the arm applies when the pattern matches and then the condition holds (`n: Number if n > 3 -> "big"`, `language/match-typed-binding-guard`). After any other pattern a guard is `LP001`; bind the value and test it in the guard instead.
- `m matches re -> …` (or `matches re -> …`) applies when the value matches the regex `re`, such as `toRegex("([a-z]+)")`, and binds `m` to the match and its groups. A `matches` arm takes no guard (`m matches re if c -> …` is `LP001`); test the groups in the arm's body instead.
- An arm that binds no name binds `$`: the value for a literal, a type and the `_` arm, the match and its groups for `matches re -> $[1]`. In an `update` case without a binding, `$` is the value at the path.
- `[head, ...tail]` matches a non-empty array and binds its first item and the array of the others; `{(key): value, ...rest}` matches a non-empty object and binds its first key, that key's value and an object of the other entries. The array patterns also match ranges ([4.2.4](dynamic.md#dyn.values.range)). These patterns are the usual way to recurse over a collection. `_` in place of a name binds nothing.
- A function type such as `(Number) -> String` is a type pattern; it compares the number of parameters, not their types. Object and literal types are patterns only through a guard: `o if o is { id: Number } -> …`.
- The `{}` pattern matches any object; to match only the empty object, write `o if o ~= {} -> …`. `[]` matches only the empty array.

<!-- test -->
```lina
%lina 0.1
---
[[1, 2], {name: "x", age: 3}, "s", 7, [4, 5, 6]] map (v) -> match (v) {
  [a, b] -> a + b,
  {name, age: n} -> "$(name)$(n)",
  String -> "str",
  [first, ...others] -> first + sizeOf(others),
  _ -> "other"
}
```

```json
[3, "x3", "str", "other", 6]
```

<!-- test -->
```lina
---
["ab12", "zz", 5] map (v) -> match (v) {
  m matches /([a-z]+)([0-9]+)/ -> m,
  s if s == "zz" -> "two",
  n: Number -> n * 10,
  _ -> "other"
}
```

```json
[["ab12", "ab", "12"], "two", 50]
```

## 2.6 Type expressions <a id="syntax.types"></a>

Types appear after `:` in declarations and parameters, after `as` and `is`, in `type` declarations and in patterns. This section gives their syntax; their meaning is defined in [3.3](static.md#static.types).

A type of a module is written `Module::Type` (or `lina::core::Strings::Type`), and of an import alias also `module.Type`:

```ebnf
type          = intersection { "|" intersection } ;
intersection  = type-postfix { "&" type-postfix } ;
type-postfix  = type-primary { "." ( word | string ) | object } ;  (* selector / metadata *)
type-primary  = "(" type ")"
              | function-type
              | object-type
              | named-type
              | literal-type ;
named-type    = identifier { "::" word } { "." word } [ "<" type { "," type } ">" ] ;
function-type = "(" [ fn-param { "," fn-param } [ "," ] ] ")" "->" type ;
fn-param      = [ identifier [ "?" ] ":" ] type ;
object-type   = "{"   [ fields ] "}"
              | "{|"  [ fields ] "|}"         (* closed *)
              | "{-"  [ fields ] "-}"         (* ordered *)
              | "{-|" [ fields ] "|-}" ;      (* closed and ordered *)
fields        = field-type { "," field-type } [ "," ] ;
field-type    = field-name [ "*" ] [ "?" ] [ "@" "(" [ attr-type { "," attr-type } ] ")" ] ":" type ;
attr-type     = field-name [ "?" ] ":" type ;
field-name    = word [ "#" ( word | string ) ]   (* "ns#name": a declared prefix *)
              | "_"                              (* any name *)
              | string                           (* "_" quoted is a field named _ *)
              | "(" type ")" ;                   (* a key type: any name *)
literal-type  = string | [ "-" ] number | "true" | "false" ;
```

- `a.b.c` is a type of an imported module when `a` is an import alias (`util.Customer`), else a type selector: `User.address.city` is the type of field `city` of field `address` of `User`. After an alias, the name after the type selects too: `util.Customer.id`. A selector that names no field of the type, or a selector on a type that is not an object type, is `LC003`; so is an unknown first name.
- `&` binds tighter than `|`. `*` after a field name marks a repeated field; `?` an optional one.
- `Array` alone is `Array<Any>`; `Array` takes at most one type argument. Other names take the arguments of their declaration (`type Box<T> = …`, `Box<Number>`), and `Type<T>` and `Dictionary<T>` take one. Type arguments are read only when a well-formed `<…>` follows, so `x is Number < 3` still compares.
- `{` after a type, on the same line, attaches metadata (`type Euro = Number { format: "#.00" }`), except after the type of `as`, where the braces are the coercion options (`x as Number { format: "#.00" }`); `x as (Number { format: "#.00" })` puts metadata on the type there.
- The marks of closed and ordered object types are written together with the brace: `{|`, `|}`, `{-`, `-}`, `{-|`, `|-}`; `{||}` is the empty closed object.
- `(T)` groups; `(T) -> R`, `(A, b?: B) -> R` and `() -> R` are function types; a list of several types, or with names, must be followed by `->`.
- `null` is not a type; write `Null` (`LP001`).

<!-- test -->
```lina
%lina 0.1
type Item = { id: Number, tags?: Array<String> }
type Id = Number | String
type Check = (Item, strict?: Boolean) -> Boolean
type Tagged = Item & { tag: String }
type Strict = {| id: Number |}
type Box<T> = { value: T }
type ItemId = Item.id
var item: Item = { id: 1 }
---
[item is Strict, { id: 1, tag: "a" } is Tagged, { value: 1 } is Box<Number>, 7 is ItemId]
```

```json
[true, true, true, true]
```
