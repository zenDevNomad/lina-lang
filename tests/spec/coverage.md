# Specification claims

Each entry names a [test case](../corpus/spec/), checks an [equivalence](equivalences.txt), or [explains why the check is skipped](skipped.txt). The website tests the examples marked `<!-- test -->` separately.

Regenerate this report with `cargo run -p xtask -- spec-claims --write`.

| Chapter | Cases | Equivalences | Skipped |
| --- | --- | --- | --- |
| [`README.md`](../../docs/spec/README.md) | 2 | 0 | 0 |
| [`lexical.md`](../../docs/spec/lexical.md) | 70 | 1 | 4 |
| [`syntax.md`](../../docs/spec/syntax.md) | 127 | 39 | 2 |
| [`static.md`](../../docs/spec/static.md) | 148 | 0 | 9 |
| [`dynamic.md`](../../docs/spec/dynamic.md) | 289 | 0 | 18 |
| [`formats.md`](../../docs/spec/formats.md) | 194 | 0 | 6 |
| [`errors.md`](../../docs/spec/errors.md) | 8 | 0 | 6 |

## 0.1 Scope (`spec.scope`)

- `readme-body-only`: A Lina module is a `.lina` file with an optional header
- `readme-module-shape`: A Lina module is a `.lina` file with an optional header (`%lina <level>`, inputs, outputs, types, imports and declarations) and a body expression after `---`.

## 1 Lexical structure (`lex`)

- `lexical-non-ascii-in-strings-and-comments`: Source text is UTF-8. Outside string literals and comments, only ASCII is allowed
- `lexical-non-ascii-outside-strings`: Outside string literals and comments, only ASCII is allowed: any other character outside a string or comment MUST be reported as an error ("unexpected character").
- skipped: Lina source (`.lina`, `%lina 0.1`) is tokenized by `crates/lina-lexer/src/lib.rs`, which produces the whole token stream up front, including whitespace, newline and comment tokens, so that the concrete syntax tree is lossless. (describes the implementation)

## 1.1 Whitespace and line breaks (`lex.whitespace`)

- `lexical-bom-at-start`: A byte order mark (U+FEFF) at the very start of a file is ignored; anywhere else it is an error.
- `lexical-bom-inside`: A byte order mark (U+FEFF) at the very start of a file is ignored; anywhere else it is an error.
- `lexical-carriage-return-newline`: A line feed, a carriage return, or a carriage return followed by a line feed is one newline token.
- `lexical-form-feed`: Form feed and other control characters are errors, which name the character by its code point (`unexpected character U+000C`).
- `lexical-var-continues-on-next-line`: The value of a `var` declaration ends at a line break only when the next non-blank line starts another declaration … or the `---` separator. Any other line continues the value.

## 1.2 Comments (`lex.comments`)

- `lexical-block-comments-do-not-nest`: Block comments do not nest: in `/* a /* b */ c */` the comment ends after `b`, and `c */` is source text.
- `lexical-empty-regex`: `//` always starts a comment, so the empty regex cannot be written.
- `lexical-no-comments-in-strings`: Comments are not recognized inside string literals.
- `lexical-unclosed-block-comment`: A block comment without a closing `*/` MUST be reported as an error.
- skipped: Comments are kept as trivia tokens, and `lina fmt` preserves them. (about the formatter, which lina-formatter's tests check)

## 1.3 Identifiers (`lex.identifiers`)

- `lexical-identifier-case-underscore`: Identifiers are case-sensitive. … An identifier MAY start with `_`.
- `lexical-non-ascii-key-bare`: Letters outside ASCII are not identifier characters; a key such as `über` MUST be quoted (`"über": 1`).
- `lexical-non-ascii-key-quoted`: Letters outside ASCII are not identifier characters; a key such as `über` MUST be quoted (`"über": 1`).

## 1.4 Keywords (`lex.keywords`)

- `lexical-and-not-keyword`: `and`, `or`, `not`, `case`, `fun`, `unless`, `using` and `update` are not keywords.
- `lexical-and-unresolved`: A parse error next to one of the first seven used as a keyword, and an unresolved reference to one, comes with help that names the Lina spelling, such as `a && b` for `a and b`.
- `lexical-contextual-words`: after an operand: a transform operator, like the keywords `map`, `flatMap`, `filter`, `groupBy`, `orderBy`
- `lexical-contextual-words-are-names`: These identifiers have a meaning in a certain position and are otherwise ordinary names
- `lexical-keywords-as-keys`: Any keyword MAY be used as an object key, a selector name, an object type field, an object pattern field or an update path segment: `{ if: 1, map: 2 }`, `payload.type` and `x with { type: 1 }` are valid.
- `lexical-not-parse-error`: A parse error next to one of the first seven used as a keyword, and an unresolved reference to one, comes with help that names the Lina spelling, such as `a && b` for `a and b`.
- `lexical-transform-keyword-call`: Where an expression starts, `map`, `flatMap`, `filter`, `groupBy` and `orderBy` followed by `(` call the function of that name: `map(xs, (x) -> x + 1)` is `xs map (x) -> x + 1`.
- `lexical-with-match-infix`: The keywords `with` and `match` also name functions: after an operand and before anything but `{`, they call the function of that name infix (`text replace /a/ with "b"`, `"abc" match /b/`).
- equivalence: `map(xs, (x) -> x + 1)` ≡ `xs map (x) -> x + 1`

## 1.5 String literals (`lex.literals.string`)

- `lexical-backtick-multiline`: Backtick strings MAY span lines.
- `lexical-dollar-brace-in-quotes`: In a double- or single-quoted string, `${` is not a template: it is `$` followed by the text `{`.
- `lexical-dollar-dollar-paren`: `$$(` and `$$$(` are errors.
- `lexical-interpolated-key`: A string key that interpolates is a computed key: `{ "k$(i)": 1 }`.
- `lexical-nested-template-braces`: The expression ends at the `}` that matches the opening brace, skipping braces inside nested quoted strings and nested templates.
- `lexical-short-unicode-escape`: Any other escape, a backslash before a line break in a backtick string, and `\u` without four hex digits, MUST be reported as an error.
- `lexical-string-escapes`: Escapes are `\n`, `\r`, `\t`, `\b`, `\f`, `\\`, `\"`, `\'`, `` \` ``, `\$`, `\/` and `\uXXXX` with exactly four hex digits. Each of the quote escapes works in every style.
- `lexical-string-raw-line-break`: Double- and single-quoted strings MUST NOT contain a raw line break; a line break before the closing quote makes the string unterminated.
- `lexical-surrogate-pair-escape`: A `\uXXXX` high surrogate followed by a `\uXXXX` low surrogate is joined into one character.
- `lexical-unescaped-dollar`: An unescaped `$` that is not part of `$(…)`, `${…}` or `$name` is the implicit parameter; outside an implicit lambda it is a compile error (`LC003`, whose help names `\$`).
- `lexical-unknown-escape`: Any other escape, a backslash before a line break in a backtick string, and `\u` without four hex digits, MUST be reported as an error.

## 1.6 Number literals (`lex.literals.number`)

- `lexical-exponent-needs-digits`: An exponent is taken only when digits follow: `1.5e3` is one literal, `1e` is `1` followed by the name `e`.
- `lexical-exponent-prints-scientific`: A literal with an exponent prints in scientific notation, so `1e3` prints as `1E+3`, until arithmetic gives a new value. Leading zeros are allowed (`007` is `7`).
- `lexical-no-hex-numbers`: There are no hex, octal or binary forms, no digit separators, and no leading `.`.
- `lexical-number-literal-too-large`: a literal whose value cannot be represented (an exponent that is too large) MUST be reported as `LC004`.

## 1.7 Regex literals (`lex.literals.regex`)

- `lexical-regex-backtrack-limit`: One search of such a pattern may take at most 1,000,000 backtracking steps; a search that needs more fails at run time with `LR012`, which scripts can catch
- `lexical-regex-backtracking-constructs`: Patterns that need backtracking run on a backtracking engine (`fancy-regex`) instead: backreferences (`\1`, `\k<name>`), lookahead and lookbehind (`(?=…)`, `(?!…)`, `(?<=…)`, `(?<!…)`, lookbehind also of bounded variable width), `\G`, atomic groups (`(?>…)`) and possessive quantifiers (`a*+`, `a++`, `a?+`, `a{2,3}+`).
- `lexical-regex-invalid`: A pattern that neither engine accepts MUST be reported as `LC006`.
- `lexical-regex-matches-whole`: Successive matches are found from left to right, `\G` matches where the previous match ended, and `matches` needs the whole text to match
- `lexical-regex-no-flags`: There are no flags after the closing `/`; `/abc/i` is the regex `abc` followed by the name `i`. Use inline flags such as `(?i)abc`.
- `lexical-regex-posix-classes`: Lina also accepts these constructs and translates them for the `regex` crate: the POSIX classes `\p{Alpha}`, `\p{Digit}`, `\p{Alnum}`, `\p{Upper}`, `\p{Lower}`, `\p{Punct}`, `\p{Space}`, `\p{XDigit}`, `\p{ASCII}`, `\p{javaLowerCase}`, `\p{javaUpperCase}`, the quoting `\Q…\E`, and `\h`.
- `lexical-regex-slash-escape`: `\/` stands for `/` and is the only escape the lexer interprets.
- `lexical-regex-trailing-backslash`: Because of this, a pattern cannot end in a backslash: `/\\/` is unterminated.
- `lexical-regex-unterminated`: An unterminated regex MUST be reported as an error. A regex literal ends at the end of its line.
- `lexical-slash-after-infix-word`: After a run of words, such as `a contains b / 2` or `text replace /a/`, the words alternate between operands and functions called infix, counted from the token before the run: a `/` after a function's name starts a regex, one after an operand divides.
- `lexical-slash-divides-or-regex`: Where an operand can start, a `/` starts a regex literal; after an operand it is the division operator, so `4 / 2` divides and `xs splitBy /,/` passes a regex.
- skipped: On an `output` or `input` line, in the format text of `schema … format`, and in an `ns` line, `/` is plain text. (every case with an `output` directive or an `ns` line relies on it)
- skipped: Regex literals are compiled before the script runs. A pattern runs on the `regex` crate, whose matching time is linear in the input, whenever that crate accepts it. (describes the implementation; the patterns that need backtracking are checked by their cases)

## 1.8 Temporal literals (`lex.literals.temporal`)

- `lexical-date-with-offset`: A date with an offset and no time, `|2024-01-01+01:00|` or `|2024-01-01Z|`, is the Date `2024-01-01`; the offset is dropped
- `lexical-period-component-order`: at least one component MUST be present, and the components MUST appear in the order `Y`, `M`, `W`, `D`, then `T` and `H`, `M`, `S`
- `lexical-period-days-as-hours`: Days next to a time part count as 24 hours when the period has no years or months (`|P1DT2H|` is `|PT26H|`). Years or months with a time part make a period with both parts, whose days stay calendar days: `|P1M1DT2H|` keeps its day and is not `|P1MT26H|`.
- `lexical-period-empty`: at least one component MUST be present
- `lexical-period-iso-forms`: every ISO 8601 period and duration in designator form is accepted, such as `|P1W|` (7 days), `|P1MT2H|` and `|P1Y2M3DT4H5M6S|`.
- `lexical-period-negative-components`: In a period, each number MAY be negative (`|P-1Y|`, `|PT-45M|`), the whole period MAY be negated (`|-P1D|`)
- `lexical-temporal-bracket-zone`: Region-based zones are not literal forms: `|Europe/Berlin|` and `|2020-01-01T00:00:00Z[Europe/Berlin]|` are rejected; use a string with a coercion instead.
- `lexical-temporal-forms`: The text between the bars MUST have one of these forms, which determine the value's type
- `lexical-temporal-hour-24`: the hour is 0 to 23 (`|24:00|` is rejected)
- `lexical-temporal-leap-day`: leap years count, so `|2024-02-29|` is valid and `|2023-02-29|` is not
- `lexical-temporal-minute-range`: minutes and seconds are 0 to 59
- `lexical-temporal-month-range`: Field values MUST be valid: the month is 1 to 12
- `lexical-temporal-offset-range`: an offset is at most 18:00
- `lexical-temporal-or-union`: elsewhere `|` separates the members of a union type (`Array<String> | Null`), and `||` is always the logical or.
- `lexical-temporal-region-coercion`: Region-based zones are not literal forms … use a string with a coercion instead.
- `lexical-temporal-region-zone`: Region-based zones are not literal forms: `|Europe/Berlin|` and `|2020-01-01T00:00:00Z[Europe/Berlin]|` are rejected; use a string with a coercion instead.
- `lexical-temporal-unbuildable`: a literal that passes those checks but still cannot be built is reported as `LC005`.

## 1.9 Operators and punctuation (`lex.operators`)

- `lexical-closed-type-marks`: The marks of closed and ordered object types are the separate tokens `{`, `|`, `-` and `}` written together (`{|`, `|-}`); `{||}` and `{--}` are `{`, `||` or `--`, and `}`.
- `lexical-longest-match`: The lexer takes the longest match: `---` is always the separator (never `--` followed by `-`), `==` is never two `=`, and `->` is never `-` followed by `>`.
- `lexical-shift-two-tokens`: `>>` and `<<` are two adjacent `>` or `<` tokens
- `lexical-tilde-alone`: Lina has no `~`, `>>` or `<<` tokens; `~` alone is an error.
- `lexical-type-params-ge-split`: A `>=` that closes type parameters or arguments is split, so `type Box<T>={ value: T }` works. Type parameter bounds `<:` are `<` followed by `:`.

## 2 Syntax (`syntax`)

- skipped: Only the first syntax error is reported. (a corpus case records one error; lina-parser's tests check the recovery)

## 2.1 Header (`syntax.header`)

- `syntax-annotation-args-span-lines`: The arguments of an annotation and the names of `import { … }` may span lines inside their brackets.
- `syntax-annotation-arity`: (`@Unit()` is "`@Unit` takes 1 to 2 arguments, but was given 0"; without defaults it is "takes N arguments")
- `syntax-annotation-arity-no-defaults`: without defaults it is "takes N arguments"
- `syntax-annotation-on-function-var`: A `var` bound to a lambda without a declared type counts as a function and as a variable for `@AnnotationTarget`, since that is how Lina declares functions.
- `syntax-annotation-on-parameter`: A lambda parameter MAY carry annotations: `(@Unit(name = "cm") length) -> …`.
- `syntax-annotation-target`: A declaration annotated `@AnnotationTarget(targets = ["Parameter", …])` may annotate only those targets (`Function`, `Variable`, `Parameter`, `Annotation`); elsewhere it is `LC002` "`@Unit` can only be used on `Parameter`".
- `syntax-annotation-unknown-argument`: An argument named after no parameter is `LC002` "`@Unit` has no argument `x`; its arguments are `name` and `scale`", which lists the parameters.
- `syntax-annotations-change-nothing`: Except for `@TailRec`, annotations change nothing when the script runs.
- `syntax-body-after-separator`: After `---` a body is required.
- `syntax-deprecated-arguments`: Arguments are checked like those of a declared annotation (below): `@Deprecated()` is `LC002` "`@Deprecated` takes 1 to 2 arguments, but was given 0".
- `syntax-duplicate-input`: Otherwise a name declared twice is `LC001`, and so is a second `input` of the same name, a second `output` or a second `%lina`.
- `syntax-duplicate-output`: Otherwise a name declared twice is `LC001`, and so is a second `input` of the same name, a second `output` or a second `%lina`.
- `syntax-duplicate-var`: Otherwise a name declared twice is `LC001`, and so is a second `input` of the same name, a second `output` or a second `%lina`.
- `syntax-export-before-import`: `export` marks a `var`, `type` or `schema` as visible to importing modules; it MUST NOT precede other declarations.
- `syntax-export-unexported`: Only exported declarations are visible … naming a declaration the module does not export is `LC014` ("module `util` does not export `hidden`").
- `syntax-export-visible`: An overloaded function is exported when one of its declarations is. A module's unexported declarations remain usable inside it, also through its exported functions.
- `syntax-header-junk-line`: A line that continues no declaration must start one or be `---`; anything else is `LP001` ("expected a declaration or `---`").
- `syntax-import-first-wins`: When two imports bring the same name, the first one wins; the module's own declarations win over every import.
- `syntax-import-quoted-binds-module`: The quoted form keeps its meaning: `import camelize from "lina::core::Strings"` binds the module to `camelize`.
- `syntax-import-quoted-list-needs-braces`: With a quoted path a list of names needs braces (`import a, b from "m"` is an error that says so).
- `syntax-import-unquoted-members`: `import camelize, capitalize as cap from lina::core::Strings` (or with braces) imports those members, so a bare name after `import` is a member, not an alias; `import lina::core::Strings` binds the module to its last segment, `Strings`; `import lina::core::Strings as S` binds it to `S`.
- `syntax-input-format-after-name`: `input payload application/json` names the input's format right after its name, with optional reader properties (`input payload application/csv separator=";"`), and declares no type
- `syntax-input-type-and-format`: `input payload: Type format application/json` declares both.
- `syntax-library-module-run`: Declarations that the end of the file follows, without `---`, make a library module, which other scripts import; run as a script, it fails with `LR005`
- `syntax-ns-unquoted-uri`: An unquoted URI runs to the next whitespace, so its `//` does not start a comment; a comment may follow it.
- `syntax-output-does-not-continue`: `%lina`, `ns` with its URI, `output` with its format and properties, and `format` with its properties in `input` and `schema` (on the line where the type ends) never continue on the next line.
- `syntax-output-quoted-property`: A quoted property value reads the escapes `\t`, `\n`, `\r`, `\"`, `\\` and `\uXXXX` and may hold spaces and commas: `separator="\t"`.
- `syntax-output-whitespace-collapses`: `output` takes the rest of the line as the format and its properties, for example `output application/json indent=false`. Whitespace runs inside the format text collapse to one space.
- `syntax-overloads-in-do-block`: A name MAY be declared several times when every declaration is a lambda without a declared type: the declarations form one overloaded function, which dispatches on the number and types of the arguments ([4](../../docs/spec/dynamic.md#dyn)); this holds in the header and in a `do` block.
- `syntax-schema-file-missing`: A file found nowhere, or outside them, is `LC020`, whose message names the file relative to the first place looked in.
- `syntax-type-continues-lines`: A type (of `type`, `schema`, `input`, and the annotation of a `var`) may start on the line after `=` or `:`, and continues across line breaks inside brackets (`{}`, `<>`, `()`) and after a `|` or `&` that ends a line.
- `syntax-type-line-starts-with-bar`: A line MUST NOT start with `|` or `&`.
- `syntax-unknown-annotation`: An annotation MUST name one of the language's annotations or one an `annotation` declaration of the module declares; another name is `LC003`
- `syntax-version-grammar`: The grammar takes a number, a string or a name after `%lina`; which levels are valid, and what an unknown one gives (`LC021`), is decided by [3.1](../../docs/spec/static.md#static.levels).

## 2.2.1 Grammar (`syntax.lina.grammar`)

- `syntax-as-options-same-line`: `x as String { format: "#,##0.00" }` passes coercion options. The object must start on the line of the type, so a header `var` followed by a body object on the next line is not read as options.
- `syntax-conditional-array-item-one`: An Array `b` stays one item: `[1, ([2, 3]) if true]` is `[1, [2, 3]]`.
- `syntax-conditional-field`: `(key: value) if condition` keeps the field only when the condition is true; it can hold any key form but not another conditional field. `(other)` alone splices in the entries of an object or of an array of objects
- `syntax-conditional-field-nested`: it can hold any key form but not another conditional field.
- `syntax-conditional-item`: `[a, (b) if c]` keeps the item `b` only when `c` is true; `b` is evaluated only then.
- `syntax-declared-function-type-wraps`: A `var` bound to a lambda whose second parameter has a function type, `var by = (xs, f: (Item) -> Number) -> …`, wraps with that type's arity
- `syntax-do-block-export`: `input`, `output`, `schema` and `export` MUST NOT appear in a block.
- `syntax-do-block-local-recursion`: A `var` bound to a lambda without a declared type is a local function: it may call itself and the block's other functions, so local recursion and mutual recursion work.
- `syntax-do-block-no-input`: `input`, `output`, `schema` and `export` MUST NOT appear in a block.
- `syntax-do-block-scope`: `do { var x = 1 --- x + 1 }` is a `do` block: its declarations are visible in the declarations after them and in the body, and nowhere else, and they shadow names of the same spelling outside.
- `syntax-do-is-a-name`: `do` starts a block only where an operand starts and `{` follows; elsewhere it is an ordinary name.
- `syntax-else-if`: `if` MUST have an `else`; `else if` chains.
- `syntax-find-decided-at-run-time`: When the right operand is a name or another expression, which of the two applies is decided when the script runs.
- `syntax-find-literal-or-function`: `find` is the transform operator (the first item a function accepts) when its right operand is a function; with a literal that is no function … it calls the standard library's `find`, which gives the indexes of the matches: `"banana" find "an"` is `[1, 3]`.
- `syntax-find-never-wraps`: `find` never wraps, and neither do prefix calls.
- `syntax-generic-lambda`: `<T>(x: T): T -> x` is a lambda with type parameters; `var id = <T>(x: T): T -> x` declares a generic function. `<` starts type parameters only where an operand starts.
- `syntax-if-in-parentheses`: `match` and `if` are recognized only at the start of an expression: `1 + if (c) 1 else 2` is an error; `1 + (if (c) 1 else 2)` is fine.
- `syntax-if-needs-else`: `if` MUST have an `else`; `else if` chains.
- `syntax-if-not-at-start`: `match` and `if` are recognized only at the start of an expression: `1 + if (c) 1 else 2` is an error; `1 + (if (c) 1 else 2)` is fine.
- `syntax-implicit-lambda-in-interpolation`: The operand becomes the lambda's body when it uses `$`, `$$` or `$$$` anywhere (inside an object, a call or an interpolation such as `"$($.name)!"` too).
- `syntax-implicit-lambda-params`: `$`, `$$` and `$$$` in the right operand of a transform operator or an infix call are the parameters of an implicit lambda: `xs map $.name` is `xs map ($, $$) -> $.name`, `[1, 2] reduce ($$ + $)` adds the item `$` to the accumulator `$$`, and in `mapObject`, `filterObject` and `pluck` `$` is the value, `$$` the key and `$$$` the index.
- `syntax-imported-alias-arity`: An imported member keeps its arity under an alias.
- `syntax-is-as-function-name`: `is` is the operator only when what follows starts a type: an upper-case name, `module.Type` or `module::Type`, a literal, `null`, `{` or `(`; `a is b` still calls a function named `is` infix.
- `syntax-is-types`: Any type ([2.6](../../docs/spec/syntax.md#syntax.types)) may follow, including literal types (`x is "a"`), object types (`x is { id: Number }`), function types (`f is (Number) -> String`, which compares the number of parameters) and unions.
- `syntax-key-attributes`: `key @(id: 1, (draft: true) if c, (more)): value` gives a key XML attributes. An attribute is any field: a spread `(more)` adds the entries of an object as attributes. A dynamic key takes attributes too: `(name) @(id: 1): value`.
- `syntax-lambda-default-sees-earlier`: Lambda parameters MAY have default values, `(text, width = 5) -> …`; a default sees the parameters before it.
- `syntax-map-constant`: `[1, 2] map 0` fails, and `[1, 2] map (x) -> 0` is `[0, 0]`
- `syntax-map-lambda-constant`: `[1, 2] map 0` fails, and `[1, 2] map (x) -> 0` is `[0, 0]`
- `syntax-match-no-prefix`: They have no prefix form: `match(…)` starts a match expression and `with(…)` is no expression, so both are `LP001`
- `syntax-name-not-function`: a value that is not a function fails when the call runs
- `syntax-name-stays-function`: A name stays a function value (`xs map f` passes `f`; a value that is not a function fails when the call runs) and a lambda is passed as it is.
- `syntax-nested-generic-closes`: `Array<Array<T>>` in a type is unaffected.
- `syntax-onnull-constant`: so does the fallback of `onNull`, `orElse` and `orElseTry`, a function without parameters (`x onNull "n/a"` fails, `x onNull () -> "n/a"` does not)
- `syntax-onnull-function`: (`x onNull "n/a"` fails, `x onNull () -> "n/a"` does not)
- `syntax-paren-ends-null-safety`: Parentheses around a selection, followed by `[` or `..`, end null-safe navigation: `x.missing[0 to 1]` is `null`, but `(x.missing)[0 to 1]` applies the range to `null` and fails.
- `syntax-paren-range-on-null`: but `(x.missing)[0 to 1]` applies the range to `null` and fails.
- `syntax-qualified-member`: `Strings::camelize(…)` names a member of an imported module, and `lina::core::Strings::camelize(…)` one of any module, without an import; `M.name` works for an import alias as before.
- `syntax-range-slice-and-call`: In a selector it selects a slice: `xs[1 to 2]`. It calls the function `to`, so `to(1, 3)` is the same Range.
- `syntax-shadowing-var-stops-wrapping`: another `var` of a function's name turns its wrapping off
- `syntax-similar-comparison`: `a ~= b` is the similar-to comparison ([4.4.2](../../docs/spec/dynamic.md#dyn.equality.similar)), at the level of `==`.
- `syntax-single-field-operand`: `(key): value` or `name: value` as the right operand of a transform or infix call is an object of that one field: `o mapObject ($$): $ + 1`. A `(` that starts a lambda (`(x): T -> …`) is not a key.
- `syntax-spread-not-conditional`: a spread cannot be conditional.
- `syntax-update-guard-ends-at-arrow`: A guard or an update case's condition ends at its `->`, so `n if ok -> …` does not read `ok -> …` as a lambda.
- `syntax-update-is-a-function-name`: `update` is read this way only when `{` and a case (`.`, `[`, `name at`, `(`) follow, so `update(x, y)` and `x update y` still call a function named `update`.
- `syntax-with-match-infix`: `with` and `match` call the functions of those names infix when they follow an operand and no `{` follows them: `text replace /-/ with "+"` calls `with` with `replace(text, /-/)` and `"+"`, and `"abc" match /b/` calls `match` with `"abc"` and `/b/`.
- `syntax-with-no-prefix`: They have no prefix form: `match(…)` starts a match expression and `with(…)` is no expression, so both are `LP001`
- `syntax-with-replacement-text`: The replacement after `with` (`text replace "-" with "+"`) is text or a function, not a function operand.
- equivalence: `xs map (x) -> x * 2 filter (y) -> y > 2` ≡ `xs map (x) -> (x * 2 filter (y) -> y > 2)`
- equivalence: `xs map f ?? g` ≡ `xs map (f ?? g)`
- equivalence: `a ?? b map f` ≡ `(a ?? b) map f`
- equivalence: `x with { a: 1 } ?? 2` ≡ `(x with { a: 1 }) ?? 2`
- equivalence: `a ?? b with { c: 1 }` ≡ `(a ?? b) with { c: 1 }`
- equivalence: `a ++ b <~ m` ≡ `(a ++ b) <~ m`
- equivalence: `x <~ m1 <~ m2` ≡ `(x <~ m1) <~ m2`
- equivalence: `xs joinBy ","` ≡ `joinBy(xs, ",")`
- equivalence: `a f b g c` ≡ `g(f(a, b), c)`
- equivalence: `1 to n - 1` ≡ `1 to (n - 1)`
- equivalence: `1 to 3 is Range` ≡ `(1 to 3) is Range`
- equivalence: `1 to 3 map $ * 2` ≡ `(1 to 3) map ($ * 2)`
- equivalence: `to(1, 3)` ≡ `1 to 3`
- equivalence: `1 + 1 is Number == true` ≡ `((1 + 1) is Number) == true`
- equivalence: `x -> x + 1` ≡ `(x) -> x + 1`
- equivalence: `(x.a).b` ≡ `x.a.b`
- equivalence: `a default b` ≡ `a ?? b`

## 2.2.2 Depth limits (`syntax.lina.limits`)

- `syntax-expression-depth-limit`: The expression tree is at most 2,000 levels deep ("expression nested too deeply"). A chain of binary operators (`1 + 2 + 3`), selectors (`a.b.c`), calls (`f(1)(2)`), transform operators (`xs map f map g`), `as` coercions and `else if` branches counts one level per link
- `syntax-long-chain-in-vars`: Long chains fit in `var` declarations: `var head = a ++ b ++ c` and then `head ++ d ++ e`.
- `syntax-nesting-at-limit`: Brackets, parentheses, braces, unary operators, lambdas and other constructs that contain an expression, a type or a pattern nest at most 64 levels
- `syntax-nesting-limit`: Brackets, parentheses, braces, unary operators, lambdas and other constructs that contain an expression, a type or a pattern nest at most 64 levels ("nesting limit of 64 levels exceeded").
- skipped: An implementation MUST NOT exhaust its stack on any script (the fuzz targets check it; the limits themselves have cases)

## 2.3 Precedence (`syntax.prec`)

- `syntax-prec-as-binds-tighter`: 12 | `as Type` | `-x as Number` is `-(x as Number)`; `!x as Boolean` is `!(x as Boolean)`
- `syntax-prec-concat-minus`: one level: `"x" ++ 1 - 1` is `("x" ++ 1) - 1`, an error
- `syntax-prec-errors`: `1 + 2 as String` | `1 + (2 as String)` | error: `+` takes no String
- `syntax-prec-metadata-dropped`: `[1] ++ [2] <~ {n: 2} map (x) -> x` | `(([1] ++ [2]) <~ {n: 2}) map ((x) -> x)` | `[1, 2]`, without the metadata
- `syntax-prec-null-concat`: `null ?? 1 ++ [2]` | `null ?? (1 ++ [2])` | error
- equivalence: `10 + 7 % 3` ≡ `10 + (7 % 3)`
- equivalence: `1 + 2 as String` ≡ `1 + (2 as String)`
- equivalence: `"1" as Number + 2` ≡ `("1" as Number) + 2`
- equivalence: `!true == false` ≡ `(!true) == false`
- equivalence: `- 2 * 3` ≡ `(-2) * 3`
- equivalence: `null ?? 1 ++ [2]` ≡ `null ?? (1 ++ [2])`
- equivalence: `null default 1 ?? 2` ≡ `null default (1 ?? 2)`
- equivalence: `null ?? [1] map (x) -> x` ≡ `(null ?? [1]) map ((x) -> x)`
- equivalence: `true || false && false` ≡ `true || (false && false)`
- equivalence: `[1] ++ [2] <~ {n: 2} map (x) -> x` ≡ `(([1] ++ [2]) <~ {n: 2}) map ((x) -> x)`
- equivalence: `"x" ++ 1 - 1` ≡ `("x" ++ 1) - 1`
- equivalence: `-x as Number` ≡ `-(x as Number)`
- equivalence: `!x as Boolean` ≡ `!(x as Boolean)`
- equivalence: `a == b < c` ≡ `a == (b < c)`
- equivalence: `a && b == c` ≡ `a && (b == c)`
- equivalence: `a ?? b || c` ≡ `a ?? (b || c)`
- equivalence: `a - b - c` ≡ `(a - b) - c`
- equivalence: `a + b * c` ≡ `a + (b * c)`

## 2.4 Selectors (`syntax.selectors`)

- `syntax-descendant-selectors`: `..@id`, `..^k`, `..&k` and `..#` apply the selector after `..` to all descendants; `..name` takes the first field with the name of each object, `..*name` all of them.
- `syntax-exists-on-array`: (`[{a: 1}, 5].a?` is `true`, `[1, {b: 2}].a?` is `false`)
- `syntax-filter-condition-or-predicate`: A filter's expression that uses `$` or `$$` is a condition: `xs[?($.price > 1)]`, with `$` the item and `$$` its index (the key, for an object). Any other expression is a predicate function, called with the item: `xs[? (x) -> x > 1]`. The same holds in an `update` path step `[? …]`.
- `syntax-keyword-property`: Any word, including a keyword, MAY be a property name: `payload.type`, `payload.map`.
- `syntax-metadata-selector`: The name MUST directly follow `^`: in `x.^ map f` the word after the space is the operator, so the metadata object is mapped. There is no `?.^`.
- `syntax-namespace-selectors`: `.#` is the namespace selector when no name follows the `#` directly; `.#name` selects `name` in any namespace.
- `syntax-postfix-exists`: `x.name?` is `true` when the object has a field `name`, even with the value `null`; `xs[i]?` is `true` when the item is there and not `null`.
- `syntax-postfix-on-variable`: Postfix `?` (exists) and `!` (required) follow a selector and do not end the chain; after another expression, such as a variable or a call, they are `LP001`.
- `syntax-quoted-property`: A quoted name is taken literally: `x."a#b"` selects the field `a#b`, and `x."@id"` the field `@id`, not an attribute.
- `syntax-star-alone`: `.*` alone selects all values of an object.
- equivalence: `x.^ map f` ≡ `(x.^) map f`
- equivalence: `x.* default [0]` ≡ `(x.*) default [0]`

## 2.5 Patterns (`syntax.patterns`)

- `syntax-arm-binds-dollar`: An arm that binds no name binds `$`: the value for a literal, a type and the `_` arm, the match and its groups for `matches re -> $[1]`. In an `update` case without a binding, `$` is the value at the path.
- `syntax-array-object-patterns`: An array pattern matches arrays of exactly that length. An object pattern matches objects that have the listed fields; other fields are allowed.
- `syntax-bound-type-literal-patterns`: `s: String -> …` and `x: "a" -> …` bind the value of a type or literal pattern.
- `syntax-empty-patterns`: The `{}` pattern matches any object; to match only the empty object, write `o if o ~= {} -> …`. `[]` matches only the empty array.
- `syntax-function-type-pattern`: A function type such as `(Number) -> String` is a type pattern; it compares the number of parameters, not their types. Object and literal types are patterns only through a guard: `o if o is { id: Number } -> …`.
- `syntax-guard-after-array-pattern`: After any other pattern a guard is `LP001`; bind the value and test it in the guard instead.
- `syntax-head-tail-patterns`: `[head, ...tail]` matches a non-empty array and binds its first item and the array of the others; `{(key): value, ...rest}` matches a non-empty object and binds its first key, that key's value and an object of the other entries. … `_` in place of a name binds nothing.
- `syntax-match-first-arm`: Arms are tried in order, and the first that applies gives the result, also when a later one is more specific.
- `syntax-match-no-arm`: When none applies, the `match` fails with `LR005`: `match (5) { 1 -> 1 }` fails with "no case of the `match` matches Number `5`".
- `syntax-matches-arm`: `m matches re -> …` (or `matches re -> …`) applies when the value matches the regex `re`, such as `toRegex("([a-z]+)")`, and binds `m` to the match and its groups.
- `syntax-matches-arm-no-guard`: A `matches` arm takes no guard (`m matches re if c -> …` is `LP001`); test the groups in the arm's body instead.
- `syntax-negative-number-pattern`: Negative numbers are not patterns.
- `syntax-typed-guard`: A guard follows a binding pattern: a name, or a name bound to a type or literal pattern, where the arm applies when the pattern matches and then the condition holds (`n: Number if n > 3 -> "big"`
- `syntax-unknown-type-pattern`: An unknown type name is `LC003`.
- `syntax-uppercase-type-pattern`: An identifier that starts with an upper-case letter begins a type pattern (`String`, `Number | String`, or a declared type such as `Item`); any other identifier binds. An unknown type name is `LC003`.

## 2.6 Type expressions (`syntax.types`)

- `syntax-array-alone`: `Array` alone is `Array<Any>`
- `syntax-array-type-arguments`: `Array` alone is `Array<Any>`; `Array` takes at most one type argument.
- `syntax-function-types`: `(T)` groups; `(T) -> R`, `(A, b?: B) -> R` and `() -> R` are function types
- `syntax-null-not-a-type`: `null` is not a type; write `Null` (`LP001`).
- `syntax-repeated-optional-fields`: `*` after a field name marks a repeated field; `?` an optional one.
- `syntax-type-arity`: Other names take the arguments of their declaration (`type Box<T> = …`, `Box<Number>`), and `Type<T>` and `Dictionary<T>` take one.
- `syntax-type-list-needs-arrow`: `(T)` groups; `(T) -> R`, `(A, b?: B) -> R` and `() -> R` are function types; a list of several types, or with names, must be followed by `->`.
- `syntax-type-metadata`: `{` after a type, on the same line, attaches metadata (`type Euro = Number { format: "#.00" }`), except after the type of `as`, where the braces are the coercion options (`x as Number { format: "#.00" }`); `x as (Number { format: "#.00" })` puts metadata on the type there.
- `syntax-type-selector-on-scalar`: A selector that names no field of the type, or a selector on a type that is not an object type, is `LC003`; so is an unknown first name.
- `syntax-type-selector-unknown-field`: A selector that names no field of the type, or a selector on a type that is not an object type, is `LC003`; so is an unknown first name.
- `syntax-type-selector-unknown-name`: so is an unknown first name.
- `syntax-type-selectors`: `a.b.c` is a type of an imported module when `a` is an import alias (`util.Customer`), else a type selector: `User.address.city` is the type of field `city` of field `address` of `User`. After an alias, the name after the type selects too: `util.Customer.id`.
- equivalence: `type T = A | B & C⏎---⏎1` ≡ `type T = A | (B & C)⏎---⏎1`
- equivalence: `x is Number < 3` ≡ `(x is Number) < 3`

## 3 Static semantics (`static`)

- skipped: Language levels live in `crates/lina-runtime/src/levels.rs`; module loading in `crates/lina/src/loader.rs` and `crates/lina-runtime/src/compile.rs` (describes the implementation)

## 3.1 Language levels (`static.levels`)

- `static-level-default`: A module without `%lina` MUST be compiled at the current level.
- `static-level-leading-zero`: where `<level>` is `major.minor` written as two integers (no leading zero in the minor part)
- `static-level-major`: whether it is newer than the current level (`%lina 0.2`, `%lina 1.0`)
- `static-level-newer`: A level the implementation does not know MUST be rejected with `LC021`, whether it is newer than the current level (`%lina 0.2`, `%lina 1.0`), an unknown older level (`%lina 0.0`) or not a level at all (`%lina latest`).
- `static-level-not-a-level`: or not a level at all (`%lina latest`)
- `static-level-older`: an unknown older level (`%lina 0.0`)
- `static-level-quoted`: A quoted level (`%lina "0.1"`) is accepted with a deprecation warning `LC022` that suggests the unquoted form.

## 3.2.1 Import forms (`static.modules.forms`)

- `static-import-alias`: `import M as A` | the module under the alias `A`: `A::name`
- `static-import-first-wins-stdlib`: When two imports bring the same name, the first one wins (`import * from lina::core::Dates` before `import * from lina::util::Timer` makes `time` the Dates function); an import in a `do` block wins over the imports outside it.
- `static-import-missing-member`: `import a, b as c from M` | the listed names; `as` renames one. A name the module does not define is an error (`LC014`)
- `static-import-quoted-forms`: There are also forms with a quoted path, which is how a file is named: `import util from "path"` binds the module under an alias, `import * from "path"` binds every function, variable, type and namespace the module defines, unqualified, and `import { a, b as c } from "path"` binds the names listed.
- `static-import-star-last-segment`: `import * from M` | every function, variable, type and namespace the module defines, unqualified; the module is also reachable under its last segment
- `static-library-module-check`: Running such a file as a script fails with `LR005` ("the script has no body: write `---` and the expression it evaluates to"); checking it succeeds.
- `static-qualified-member-missing`: A qualified reference whose module resolves, by its path or an alias, but has no such member or does not export it is `LC014`
- `static-qualified-unresolved`: A qualified reference whose prefix names no module is `LC003`
- `static-qualified-without-import`: A qualified reference `M::name` MAY also be used without any import (`lina::core::Strings::capitalize("abc")` is `"Abc"`); the module is then loaded on first use.

## 3.2.2 Module resolution (`static.modules.paths`)

- `static-module-directory`: a FIFO, a device or a directory is no module (`LC013`).
- `static-module-not-found`: A module path that names no standard library module and no file is `LC013` ("there is no module `Nope`").
- `static-module-outside-root`: A path that leaves them is an error (`LC011`, "resolves outside the allowed module directories") whether or not a file is there
- `static-module-path-not-found`: A module path that names no standard library module and no file is `LC013` ("there is no module `Nope`").
- `static-module-path-root`: A module path `a::b::C` names the file `a/b/C.lina` under a module root.
- skipped: The directories in the `LINA_PATH` environment variable, in the same form, follow those given with `--path`. (the corpus passes no environment variables; crates/lina-cli/tests/cli.rs checks it)
- skipped: a symbolic link is followed only when its target is relative and stays inside the directory it is in. (the corpus holds no symbolic links; the loader's tests check them)
- skipped: A file that exists but cannot be read is also `LC011` (the corpus cannot hold an unreadable file)

## 3.2.3 The standard library (`static.modules.stdlib`)

- `static-core-in-scope`: The functions of `lina::Core` are in scope in every module without an import.
- `static-prelude-order`: A module additionally sees, without an import and after `lina::Core`, the Lina prelude: the module `lina::Prelude` and then `lina::core::Arrays`, `lina::core::Strings`, `lina::core::Objects`, `lina::core::Numbers`, `lina::core::Dates`, `lina::util::Coercions` and `lina::core::Binaries`, looked up in that order.

## 3.2.4 Module errors and cycles (`static.modules.errors`)

- `static-import-cycle`: A module that imports itself, directly or through other modules, is an error (`LC010`, "the module `M` imports itself"), reported as itself at the script's import
- `static-import-name-missing`: `import name from M` where `M` has no `name` is `LC014`.
- `static-module-compiled-once`: Each module is compiled once per program, however often it is imported.
- `static-module-error-compile`: Any other error of an imported module makes the import fail. It is reported with its own code
- `static-module-error-own-code`: Any other error of an imported module makes the import fail. It is reported with its own code, at its line and column in the module; a syntax error of a module is `LC011` there.
- skipped: Analysis (`lina analyze`, the language server) reports an error of an imported module at the analyzed script's import that leads to it, as `LC012`, with the module's error as the help. (about `lina analyze` and the language server, which `xtask lsp-parity` and lina-lsp's tests check)

## 3.2.5 Name resolution (`static.modules.names`)

- `static-declared-input-missing`: An input that an `input` directive declares is different: a run that does not give it fails before the script runs (`LI007`, [5.1.3](../../docs/spec/formats.md#formats.common.inputs)).
- `static-do-duplicate-var`: A top-level `var` declared twice is `LC001`, and so is a `do`-block `var` declared twice, unless every declaration is a lambda without a declared type
- `static-dollar-outside-lambda`: `$`, `$$` and `$$$` outside an implicit lambda match nothing and are `LC003`, in the main script too.
- `static-missing-input`: a script that uses an input it is not given fails when it runs (`LR004`).
- `static-module-reads-no-inputs`: An imported module reads no inputs: a name in a module that matches nothing in steps 1 to 5 is `LC003`, reported in the module.
- `static-names-declared-later`: a top-level `var` of the module (declarations are visible in the whole module, before and after their position)
- `static-names-input-last`: an input, in the main script only.
- `static-names-order`: An unqualified name in an expression resolves to the first of: 1. a local binding … 2. a top-level `var` of the module … 3. an imported name; 4. a function of `lina::Core`, then the Lina prelude; 5. a type name … or a declared namespace prefix; 6. an input, in the main script only.
- `static-undeclared-namespace`: A namespace prefix used without an `ns` declaration (`{ x#a: 1 }`) is `LC007`.
- `static-unknown-type-name`: A type name that does not resolve is always `LC003`.

## 3.3.1 Basic types (`static.types.builtin`)

- `static-basic-types`: `Any` | every value … `Null` | `null` … `Binary` | byte sequences … `Regex` | regular expressions … `Range` | ranges such as `1 to 3` … `Uri` | URIs … `Object` | every object … `Function` | every function, whatever its parameters
- `static-cdata-alias`: `CData` | an alias of `String`, kept by name for XML output
- `static-dictionary`: `Dictionary<T>` | objects whose values are all `T`, `{ _?: T }`
- `static-key-type`: `Key` | object keys; a String fits where a `Key` is expected ([3.3.10](../../docs/spec/static.md#static.types.assignability)), but is no Key: `"a" is Key` is `false`
- `static-simple-type`: `SimpleType` | `String \| Boolean \| Number \| DateTime \| LocalDateTime \| Date \| LocalTime \| Time \| TimeZone \| Period`

## 3.3.2 Arrays and type values (`static.types.compound`)

- `static-array-param-rejects`: a declared parameter of type `Array<String>` rejects `[1, 2]`.
- `static-array-type-items`: At run time every item is tested: `[1, "a"] is Array<Number>` is `false`, `[1, 2] is Array<Number>` is `true`, and a declared parameter of type `Array<String>` rejects `[1, 2]`.
- `static-range-not-array`: A `Range` is not an `Array` for `is`, but a Range fits wherever the checker expects an `Array<Number>`.
- `static-type-names-are-values`: Only type names are values: a builtin type, a declared `type` (`type Nums = Array<Number>`, then `isArrayType(Nums)`) or a type of a module.
- `static-type-of-type`: `Type<T>` is the type values describing `T`: `String is Type<String>` is `true`.
- `static-type-with-arguments-not-expression`: A type with arguments or an object type is not an expression; declare it with a name to pass it to a function.

## 3.3.3 Object types (`static.types.objects`)

- `static-object-type-forms`: `{ _: T }` | any key; every value is `T` … `{ ns#a: T }` | a key in namespace `ns` … `{ a @(id: String, lang?: String): T }` | a key with declared attributes
- `static-ordered-not-tested`: Field order is not tested at run time
- `static-type-selector-missing-field`: A selector naming a field `T` does not have is `LC003` ("the type `User.address` has no field `zip`")
- `static-type-selector-union`: On a union it is the union of the members' field types, on an intersection the field type of the first member that has the field.

## 3.3.4 Unions, intersections and literal types (`static.types.unions`)

- `static-intersection-objects`: For object types this requires the fields of both: `{ a: 1, b: "x" } is { a: Number } & { b: String }` is `true`, `{ a: 1 }` is not.
- `static-literal-type-interpolates`: A literal type that is not a constant, such as a string that interpolates (`type Code = "$(prefix)-1"`), is `LC009`
- `static-literal-type-prints`: `typeOf("A")` is `String`: a literal type prints as the type of its value.
- `static-literal-type-too-large`: a number literal too large to represent is `LC004` there as in an expression.
- `static-literal-types`: A literal type is a String, Number or Boolean constant used as a type: `type Code = "A" | "B"`, then `"A" is Code` is `true` and `"C" is Code` is `false`.
- `static-union-nothing-any`: Unions are flattened and deduplicated; `Nothing` disappears from a union and `Any` absorbs it.

## 3.3.5 Function types (`static.types.functions`)

- `static-function-type-arity`: Parameter and result types are not compared: `((s: String) -> s) is (Number) -> String` is `true`, `((a, b) -> a) is (Number) -> String` is `false`

## 3.3.6 Generics (`static.types.generics`)

- `static-generic-alias-args`: Type arguments of a generic alias are applied where the alias is used: `{ value: "a" } is Box<Number>` is `false` and `x: Box<String>` checks the field
- `static-generic-alias-param-checked`: `x: Box<String>` checks the field
- `static-generic-call-binds`: (`var n: String = first([1, 2])` is `LC017`, "expected `String` for the variable, got `1 | 2 | Null`")
- `static-generic-nested-alias`: Inside another `type` declaration the same rule applies. For `type Text = Box<String>`, `objectFields(Text)` reports `String` for the field, and `{ value: 1 } is Text` is `false`.

## 3.3.7 Type aliases and metadata (`static.types.aliases`)

- `static-alias-cycle-any`: A cycle of aliases with nothing in between … is not an error: each reference that closes the cycle stands for `Any`, so `C` accepts every value and `type D = D & { a: Number }` is `{ a: Number }`.
- `static-alias-declared-later`: Type declarations are compiled in the order of their dependencies, so a type selector may name a type declared later (`type City = Address.city` before `type Address = …`).
- `static-alias-recursive`: The alias keeps its name for `nameOf` and messages, and may be recursive (`type Category = { name: String, children: Array<Category> }`)
- `static-module-type-qualified`: Types of a module are exported with it and can be named qualified (`Module::Type`) or imported.
- `static-nested-alias-metadata`: A type MAY carry metadata, `T { key: value, ... }`. The metadata are the options of `as` with that type and are visible through `.^` (and `metadataOf`). Metadata of nested aliases combine, the outermost keys first.

## 3.3.8 Imported and input types (`static.types.lina`)

- `static-csv-declared-number`: an input in a format that has only text, such as CSV or XML, is read as the declared type before the script runs … so a CSV column declared `qty: Number` holds Numbers.
- `static-dotted-unknown`: any other dotted name is a type selector, and a dotted name whose first part is neither an import alias nor a type is `LC003`.
- `static-input-type-checked`: `input name: T` declares an input's type, which a host checks the input against before running (`LI006`)

## 3.3.9 Static types of expressions (`static.types.static`)

- `static-array-literal-type`: An array literal is `Array<U>` where `U` is the union of its items' types: `[1, 2]` is `Array<1 | 2>`.
- `static-default-type`: `x as T` has the type `T`; `x is T` is `Boolean`; `a default b` (and `a ?? b`) is the non-null part of `a` united with `b`; `if`/`else` and `match` give the union of their branches.
- `static-literal-static-type`: A `var` without a declared type has the type of its value, so `var s = "a"` makes `s` have the type `"a"`.
- `static-literal-widening`: Literal widening: the result of an operator keeps a literal type only when both operands are literals (`1 + 2` is `3`); otherwise a literal result is widened to its value's type (`n + 1`, with `n: Number`, is `Number`).
- `static-literal-widening-number`: otherwise a literal result is widened to its value's type (`n + 1`, with `n: Number`, is `Number`).

## 3.3.10 Assignability (`static.types.assignability`)

- `static-closed-rejects-extra`: A closed `E` rejects fields of `S` it does not declare.
- `static-literal-no-conversion`: Nothing is converted: `"12"` does not fit `Number`, `1` does not fit `String` or `Date`.
- `static-null-does-not-fit`: `Null` fits only types that accept `null` (`Null`, a union with `Null`, `Any`, a type variable). A type with a `Null` member therefore does not fit a parameter that does not take `Null`, even when its other members do.
- `static-object-literal-missing-field`: A field missing from `S` makes it "no" only when `S` is exactly known (an object literal, a closed type); declared object types are open, so it is "maybe".
- `static-scalar-mismatch`: No other scalar type fits `String`, `Key`, `Number`, `Boolean`, a date or time, `TimeZone`, `Period` or `Binary` ("no": `upper(3)`, `abs("3")` and `isLeapYear(1)` are reported as `LC017`).
- `static-scalar-mismatch-abs`: `upper(3)`, `abs("3")` and `isLeapYear(1)` are reported as `LC017`
- `static-scalar-mismatch-leap`: `upper(3)`, `abs("3")` and `isLeapYear(1)` are reported as `LC017`
- `static-user-array-items-exact`: For arguments of user functions the item types are compared exactly: `Array<1 | 2>` does not fit `Array<String>`.

## 3.4.1 Principles (`static.check.principles`)

- `static-checker-any`: Whatever it cannot follow is `Any`, which fits everywhere: the checker MUST NOT reject a script because it does not understand it.
- skipped: Builtin signatures come from the registry's signature texts (`upper(text: String): String`, one overload per line); a type name in a signature that the parser does not know becomes `Any`. (describes the implementation)

## 3.4.2 Inference (`static.check.inference`)

- `static-lambda-param-from-builtin`: Lambda parameters passed to builtins get the types the builtin's signature gives them after binding the other arguments (`xs map (x) -> ...` gives `x` the item type of `xs`).
- `static-optional-field-nullable`: Selecting `.name` from an object type gives the field's type (`T | Null` for an optional field, `Array<T>` for `.*name` or a repeated field)

## 3.4.3 Narrowing (`static.check.narrowing`)

- `static-narrowing-combined`: `&&`, `||` and `!` combine these as expected; `match` cases narrow the scrutinee for later cases and bind typed names.
- `static-narrowing-is`: `x is T` splits `x` into the members that are `T` and the rest.
- `static-narrowing-not-null`: `x != null` removes `Null` from `x` in the then branch; `x == null` makes it `Null` there and non-null in the else branch.
- `static-narrowing-unchecked-rejected`: is accepted, while `f(max([1, 2]))` is rejected

## 3.4.4 Calls (`static.check.calls`)

- `static-arity-builtin`: A call with a number of arguments that no definition of the function takes is `LC018` ("`upper` takes 1 argument, but was called with 2").
- `static-arity-defaults`: (parameters with defaults may be left out: "`g` takes 1 to 2 arguments, but was called with 0")
- `static-arity-imported`: for imported ones
- `static-arity-local`: for local functions
- `static-arity-local-imported-typed`: This holds for builtins, for functions declared with `var f = (…) -> …` … for local functions, for imported ones, and for a parameter or variable of a declared function type.
- `static-arity-unknown-overloads`: A function whose parameters are not known, such as a builtin with overloads of different arities stored in a `var`, is not checked.
- `static-constant-for-function`: A constant where a transform operator expects a function is a compile error before the check (`[1, 2] map 5`, `LC024`); a name of an unknown type passed where a function is expected is accepted, and fails when it runs if it holds no function.
- `static-literal-argument-by-value`: A literal argument is checked by value: `var f = (x: "a" | "b") -> …` rejects `f("c")`; `var f = (x: Object) -> …` rejects `f("a")`, and `upper(1)` is rejected because nothing but text fits `String`; `upper(null)` is accepted.
- `static-literal-argument-object`: `var f = (x: Object) -> …` rejects `f("a")`
- `static-nullable-to-param`: The common case is a nullable result passed to a parameter that does not take `Null`: `max`/`min` results, `functionReturnType(...)`, `fromString(...).result`
- `static-overload-cannot-take`: An argument that fits no overload is `LC017`, with the message "expected `E`, got `S`" naming the members that do not fit, or "`f` cannot take `S`" when several overloads are involved.
- `static-union-argument`: A union argument is accepted when each member fits some overload.
- `static-unknown-name-for-function`: a name of an unknown type passed where a function is expected is accepted, and fails when it runs if it holds no function.
- `static-upper-null`: `upper(null)` is accepted.

## 3.4.5 Operators (`static.check.operators`)

- `static-compare-check`: operand types that never compare are `LC017` ("`>` cannot compare `String` with `9`: they have different types", for `s > 9` with `s: String`: the literal keeps its literal type)
- `static-condition-boolean`: An `if` condition, an operand of `!`, `&&` or `||` whose type is known and has no Boolean member is `LC017` ("the condition must be a Boolean, got `"true"`").
- `static-operator-check`: A pair that fails with a type or coercion error is `LC017`. For a union, the message identifies the member pair that fails. Division expects two numbers and identifies which operand has the wrong type. Unary `-` on text or a Boolean is `LC017` too (`-"3"`).
- `static-unary-minus-text`: Unary `-` on text or a Boolean is `LC017` too (`-"3"`).

## 3.4.6 Declared types (`static.check.declared`)

- `static-csv-not-array-warning`: a CSV input declared as anything but an array, an XML input declared as anything but an object … warn too.
- `static-csv-object-field-warning`: a CSV input is an array of rows whose fields are text, so `input payload: Array<{ address: { city: String } }> format application/csv` warns that the field `address` is declared as Object
- `static-declared-result`: a function with a declared result type are checked in exact mode
- `static-declared-union-absorbs-literal`: A union absorbs literals of its member kinds: `Number | 2` is `Number`.
- `static-declared-var-exact`: A `var` with a declared type and a function with a declared result type are checked in exact mode: a value that cannot have the declared type is `LC017` ("expected `String` for the variable, got `1`").
- `static-items-not-coerced-at-run-time`: with an argument whose items are only known at run time the call fails there (`LR001`).
- `static-nullable-operand-declared`: An operator applied to a nullable operand whose type is known, such as `min([n, 2]) - 1` for a declared `n: Number`, is `LC017` ("`-` cannot be applied to `Number | Null` and `1`: it fails for `Null` and `1`").
- `static-text-input-object-warning`: a Java properties or URL-encoded input whose fields are declared as objects, and a plain-text input declared as an object or array warn too.
- `static-text-scalar-no-warning`: Text can be read as any scalar type, a literal type, or a union with one
- `static-union-absorbs-literal`: A union absorbs literals of its member kinds: `Number | 2` is `Number`.
- `static-unknown-parts-pass`: Parts whose type is not known (inputs, results of functions with untyped parameters) never fail.

## 3.4.7 Selectors (`static.check.selectors`)

- `static-range-selector-check`: a range index (`x[0 to 1]`) on a type that is not an array, a string or a Binary: "a range selector needs an Array, a String or a Binary, got `Number`"
- `static-selector-on-scalar`: `.name` or `.*name` on a scalar type: "the selector `.name` needs an Object or an Array, got `String`"
- `static-undeclared-field-union`: or "… is not declared on every member of `…`" for a union of object types that declare it only in part.
- `static-undeclared-field-warning`: a field that a declared object type does not declare: "the field `name` is not declared on `{ id: Number }`" … Because declared object types are open, this one is always a warning.

## 3.4.8 Compile-time checks outside the checker (`static.check.compile`)

- `static-bare-output`: a bare `output`
- `static-host-outputs-left`: (a host's native outputs `application/java` and `application/vnd.lina.value` are left to the host)
- `static-literal-null-index`: an index that is literally `null`, `xs[null]` (`LC015`)
- `static-literal-selection-filter`: `null[?(...)]`
- `static-literal-selection-null`: Selections that cannot apply to a literal: `null..x`, `1..x`, `null[?(...)]`, and an index that is literally `null`, `xs[null]` (`LC015`).
- `static-literal-selection-number`: `1..x`
- `static-property-wrong-kind`: or a property value of the wrong kind (`LC002`
- `static-runtime-null-selected-safely`: A value that turns out `null` at run time is selected null-safely.
- `static-tailrec-never`: one that never calls itself is `LC016` ("`f` is marked `@TailRec` but never calls itself").
- `static-tailrec-not-tail`: A function annotated `@TailRec()` that calls itself outside a tail position is `LC016` ("`f` is marked `@TailRec` but calls itself outside a tail position")
- `static-unknown-output-format`: an `input` or `output` directive whose format is unknown … a bare `output`, text on such a line that is no `name=value` pair (`output application/csv header false`), a property its format does not have, or a property value of the wrong kind (`LC002`, with the message reading or writing would give, such as "unknown writer property `foo` for JSON; known properties are …")
- `static-unknown-property`: such as "unknown writer property `foo` for JSON; known properties are …"
- `static-update-descendant`: `..` inside an `update` path (`LC008`).

## 3.5 Gating (`static.gating`)

- skipped: or a warning, which a host can read (`Program::warnings`) while the script runs. (a host API, which the lina crate's tests check)

## 3.5.2 Errors and warnings (`static.gating.lina`)

- `static-match-guards-cover-nothing`: guards and regex cases cover nothing
- `static-match-literals-cover`: literal cases cover their value, so `"open"` and `"closed"` cover `"open" | "closed"` and `true` and `false` cover Boolean; guards and regex cases cover nothing
- `static-match-not-exhaustive`: The exception is `LC023`, which is always a warning: a `match` on a value of a known type whose cases leave some of its values without a case … Such a value fails the run with "no case of the `match` matches …".
- `static-match-unknown-type`: A value whose type is not known gets no such warning.
- `static-typed-blocks`: `` error[LC017]: `+` cannot be applied to `Number | Null` and `1`: it fails for `Null` and `1` `` Checking first (`if (payload.a != null) payload.a + 1 else 0`) or a `match` with a `null` arm is accepted.
- `static-typed-checked-first`: Checking first (`if (payload.a != null) payload.a + 1 else 0`) or a `match` with a `null` arm is accepted.
- `static-undeclared-field-typed`: The warning for a field not declared on an open object type ([3.4.7](../../docs/spec/static.md#static.check.selectors)) stays a warning in typed code; strict mode makes it an error.
- `static-untyped-warns`: `lina check` prints `` warning[LC017]: `*` cannot be applied to `"a"` and `2` ... `` and succeeds; `lina run` fails at run time with `LR001`.

## 3.5.3 Strict mode and tools (`static.gating.strict`)

- skipped: Strict mode turns every checker warning except `LC023` into an error. It is set with `lina analyze <file> --strict` or by a host (`Engine::with_strict_types`). (crates/lina-cli/tests/cli.rs checks `--strict` and crates/lina/tests/exhaustiveness.rs checks `LC023` in strict mode)
- skipped: `lina check` compiles without running, prints errors and warnings, and exits with 4 when there is an error, 0 otherwise. (exit codes, which crates/lina-cli/tests/cli.rs checks; the corpus runs `lina check` on every case for its warnings)

## 3.5.4 Implicit coercions (`static.gating.coercion`)

- `static-implicit-coercions-fail`: The runtime converts nothing implicitly ([4.7.1](../../docs/spec/dynamic.md#dyn.coercion.implicit)): `"1" + 1`, `"10" > 9`, `if ("true")`, `abs("3")` and `isLeapYear(1)` fail with `LR001`, and the help names the explicit form (`"1" as Number`).
- `static-implicit-compare-fails`: `"10" > 9`

## 4 Dynamic semantics (`dyn`)

- `dynamic-one-line-script`: a one-line example such as `var x = 1 --- x` puts the header and the body on one line, as `lina run` accepts them.
- skipped: The value model is implemented in `crates/lina-value` (describes the implementation)

## 4.1.1 Evaluation order (`dyn.eval.order`)

- `dynamic-constant-failure-left-for-run`: An operator on constants that would fail is left for the run, so `if (true) 1 else "x" * 2` gives `1`; the checker reports the doubtful operation
- `dynamic-object-members-evaluated`: Selecting one field does not skip the others: `{a: 1, b: 1 / 0}.a` fails.
- `dynamic-unused-argument-evaluated`: An argument the function never uses is still evaluated: `var k = (a, b) -> a --- k(1, 1 / 0)` fails with `LR003`.
- skipped: Side effects of `log` happen in that order: `[log("a", 1), log("b", 2)]` logs `a - 1` before `b - 2`. (the log goes to standard error, which the corpus does not compare)

## 4.1.2 What is lazy (`dyn.eval.laziness`)

- `dynamic-declared-input-read-early`: An input with a declared type (`input payload: Order`) is parsed when the run starts, so that it is checked against the type before the script runs (`LI006`
- `dynamic-declared-text-input-converted`: text where a Number, Boolean, date or other scalar is declared becomes that value, as `as` converts it, and the script sees the converted value ([5.1.11](../../docs/spec/formats.md#formats.common.declared)). Inputs without a declared type are lazy as above, and keep their text.
- `dynamic-default-lazy`: **`default`** (and `??`) evaluates its right operand only when the left one is `null` or fails in a way `default` catches
- `dynamic-do-vars-eager`: Variables declared in a `do` block are evaluated in order when the block is entered, whether or not the body uses them: `do { var x = 1 / payload.z --- "ok" }` fails with `LR003`.
- `dynamic-header-var-eager-failure`: Every header `var` of the main script is evaluated, so one that fails makes the script fail even when nothing uses it
- `dynamic-header-var-forward`: Header variables may refer to variables declared later in the header (`var b = a + 1  var a = 1` is valid).
- `dynamic-input-held-in-do`: (`var x = vars` in a `do` block
- `dynamic-input-held-is-read`: An input is also read when a `var` or an argument merely holds it without using it (`var x = vars` in a `do` block, `f(vars)` for an `f` that ignores its argument).
- `dynamic-input-metadata-unparsed`: The metadata of an input that does not depend on its content is available without parsing it: `input.^mediaType`, `input.^encoding` and `input.^raw` … `input.^` parses the input and, when it cannot be parsed, gives just those three entries
- `dynamic-malformed-input-try`: `try` catches it, with the kind `InputReadFailed`
- `dynamic-match-branch-lazy`: **`if`/`else`, `match` and its guards** evaluate only the taken branch.
- `dynamic-unused-malformed-input`: An input the script never uses is never parsed, so a malformed one does not fail the run
- `dynamic-used-malformed-input`: A malformed input that is used fails at that point with `LR007` and the message it would have had when read up front ("cannot read the input `vars` as JSON: …")
- skipped: on the command line this is still exit code 3. (exit codes, which crates/lina-cli/tests/cli.rs checks)
- skipped: An input given as a stream is read to its end before the script runs and then parsed in the same way; a `payload` that is streamed record by record is read as the script runs. (how a host reads streams; the streaming cases of the corpus run with `--stream`)

## 4.1.3 Scoping (`dyn.eval.scoping`)

- `dynamic-later-parameter-not-in-scope`: A later parameter is not in scope there; the name refers to whatever it names outside the function.
- `dynamic-shadowing-do`: An inner declaration shadows an outer one with the same name. `var x = 1 --- do { var x = 2 --- x }` is `2`, and `x` outside the block is still `1`.
- `dynamic-var-shadows-import`: A header `var` shadows an imported name and a `lina::Core` function of the same name. With `import capitalize from lina::core::Strings` and `var capitalize = (s) -> "mine:" ++ s`, `capitalize("a")` is `"mine:a"`.

## 4.1.4 Functions and closures (`dyn.eval.functions`)

- `dynamic-argument-not-converted`: an argument of another type fails with `LR001` ("the argument `a` of `f` must be Number, got String `"3"`" for `f(payload)` with `var f = (a: Number) -> a` and the payload `"3"`, with the help ``a String is not a Number: write `"3" as Number` ``)
- `dynamic-arity-runtime`: when the checker cannot see the function, the call fails with `LR001` when it runs (`fs[payload](1, 2)` with `var fs = { f: (a) -> a }` and the payload `"f"`: "the function takes 1 argument, but was called with 2 arguments").
- `dynamic-arity-static`: Calling a function with a number of arguments that none of its overloads takes is `LC018`
- `dynamic-callback-fewer-params`: Only a lambda that a builtin calls may declare fewer parameters than it is passed (`xs map (item) -> …` ignores the index).
- `dynamic-callback-parameter-error`: A builtin checks callback parameters just as a direct call does. The checker reports `LC017` when it knows the argument has the wrong type. Otherwise the call fails with `LR001` when it receives such a value.
- `dynamic-closure-captures`: A lambda captures the values of the variables it refers to when it is created, so it can be returned and called later
- `dynamic-do-function-before-declaration`: a `var` whose value calls a function declared after that `var` fails with `LR004` ("a function of the `do` block is used before its declaration").
- `dynamic-function-in-json`: A function value cannot be written by an output format: writing `{f: (x) -> x}` as JSON fails with `LR007` ("cannot write a Function as JSON").
- `dynamic-header-mutual-recursion`: Functions declared in the same header (or in the same `do` block) can call each other, so mutual recursion works.
- `dynamic-parameter-default`: Parameters MAY have defaults (`var f = (a, b = 10) -> a + b`; `f(1)` is `11`).
- `dynamic-range-for-array-param`: A Range passes for an Array whose items may be any Number, such as `Array` or `Array<Number>`
- `dynamic-return-type-checked`: It is also checked when the function returns: `var f = (x): Number -> x --- f("a")` fails with `LR001`.

## 4.1.5 Overload resolution (`dyn.eval.overloads`)

- `dynamic-overload-first-any`: The first declared overload whose parameter types accept the arguments as they are wins. An untyped parameter or `Any` accepts everything, so an `Any` overload declared first hides later, more specific ones.
- `dynamic-overload-none-fits`: If none fits, the call fails with `LR001`. When the arguments are known statically, the checker reports `LC017` instead.
- `dynamic-overload-none-fits-static`: Arguments are never converted to fit an overload ([4.7.1](../../docs/spec/dynamic.md#dyn.coercion.implicit)): `f(true)` fails, as neither `Number` nor `String` takes a Boolean
- `dynamic-overload-same-params`: Two declarations with the same parameter list are allowed; the first one is the one called. An overloaded function used as a value (`xs map f`) is called with as many arguments as its longest parameter list.

## 4.1.6 Implicit lambdas (`dyn.eval.implicit`)

- `dynamic-implicit-arities`: two for `map`, `filter`, `orderBy`, `groupBy`, `distinctBy`, `flatMap`, `maxBy`, `minBy`, `reduce` (`$` is the item, `$$` the index or, for `reduce`, the accumulator); three for `mapObject`, `filterObject`, `pluck` (`$` value, `$$` key, `$$$` index); one for `every`, `some` and similar
- `dynamic-implicit-fallback`: none for `onNull`, `orElse` and `orElseTry`, whose function is the fallback, called without arguments (`xs map ($.nickname onNull $.name)`: the `$` of the fallback is that of the outer lambda)
- `dynamic-implicit-nested`: Implicit lambdas nest; an inner `$` refers to the innermost one (`[[1, 2], [3]] map ($ map $ * 10)`).
- `dynamic-name-applies-function`: A name stays the function it holds: `xs map upper` applies `upper` to every item
- `dynamic-orelse-constant`: `x onNull "n/a"` and `try(f) orElse 0` fail too, `x onNull () -> "n/a"` and `try(f) orElse () -> 0` do not
- `dynamic-orelse-function`: `x onNull () -> "n/a"` and `try(f) orElse () -> 0` do not (`x default "n/a"` gives a value for null without a function)
- `dynamic-prefix-no-implicit`: Prefix calls never create implicit lambdas: `maxBy([1, 2], $ * -1)` is `LC003` (`$` is not defined).

## 4.1.7 Recursion and `@TailRec` (`dyn.eval.recursion`)

- `dynamic-depth-limit`: Exceeding the depth limit (default 10,000, `--max-depth`) ends the run with `LR010`
- `dynamic-mutual-recursion-depth`: Mutual recursion between functions always adds depth.
- `dynamic-tail-call-constant-depth`: A lambda bound to a `var` is such a function: `var sum = (n, acc) -> if (n <= 0) acc else sum(n - 1, acc + n)` calls itself in tail position and runs `sum(100000, 0)` at constant depth.
- `dynamic-tail-through-match-do`: except a function's call to itself in tail position (the result of the body, also through `if`, `match` and `do`), which reuses the current level
- `dynamic-tailrec-in-do`: otherwise compilation fails with `LC016` … also on a local function of a `do` block.

## 4.2 Values (`dyn.values`)

- `dynamic-metadata-keeps-type`: Any value MAY also carry metadata ([4.2.3](../../docs/spec/dynamic.md#dyn.values.metadata)). Metadata does not change a value's type.
- `dynamic-type-of-values`: Every value has exactly one of the types below; `typeOf(v)` returns it as a Type value.
- skipped: Values are immutable. Strings, arrays, objects and binaries are reference counted, so passing them around never copies data. (describes the implementation)

## 4.2.1 Objects (`dyn.values.objects`)

- `dynamic-json-duplicate-keys`: Writers emit members in order; the JSON writer writes duplicate keys as they are.
- `dynamic-spread-null-items`: A null spreads nothing, and so does a null item of an Array, as a null is no value to select from ([4.3](../../docs/spec/dynamic.md#dyn.null)): `{(xs)}` with `xs` = `[{a: 1}, null, {b: 2}]` is `{a: 1, b: 2}`.
- `dynamic-spread-other-fails`: Any other value, or an item that is neither an Object nor null, fails with `LR001`.

## 4.2.2 Keys, namespaces and attributes (`dyn.values.keys`)

- `dynamic-attributes-travel`: When a value is selected by a key that has attributes, the attributes travel with the value for `.@`: `{b: x.a}.b.@id` reads the `id` of `a`. A writer writes the attributes of the key a value is written under, so `{b: x.a}` written as XML gives `b` none; `b @((x.a.@)): x.a` copies them.
- `dynamic-key-as-date`: it does not convert to Date, Period or Binary.
- `dynamic-key-as-number`: `as Number` and `as Boolean` convert a Key like its name; it does not convert to Date, Period or Binary.
- `dynamic-key-empty-namespace`: An unqualified key has the empty namespace; equality treats no namespace and the empty namespace alike.
- `dynamic-key-equals-string`: A Key equals the String of its local name only when it has no namespace or attributes. The same rule applies to `contains` and `indexOf`. For a qualified key, `as String`, `~=` and interpolation still use its local name.
- `dynamic-key-namespace-travels`: An item of a multi-value selection (`o.*item`, `o..`, `o..item`) and a value that `mapObject`, `filterObject`, `pluck`, `groupBy`, `orderBy` or `distinctBy` passes to its function keep both: `o.*item map $.#` and `o mapObject (v, k) -> { (k): v.# }` give the namespace of each key.
- `dynamic-single-value-drops-namespace`: A single selected value keeps only the attributes: bound to a name or passed to a function, `o.s#item` gives `.#` null. `.#` of a selection of several values (`o.*item.#`, `o..#`) is null.

## 4.2.3 Metadata (`dyn.values.metadata`)

- `dynamic-coercion-options-metadata`: `as T {format: …, locale: …}` records its options as metadata on the result
- `dynamic-input-metadata`: Inputs carry `raw` (the input bytes as Binary), `encoding` and `mediaType`, in that order: `payload.^mediaType` is `"application/json"`. Fields inside an input carry no `raw`.
- `dynamic-metadata-dropped`: Operations build new values without metadata: `map`, `++`, `upper` and similar drop it.
- `dynamic-metadata-ignored-by-equality`: Metadata does not affect type tests or equality: `([1] <~ {k: 1}) == [1]` is `true`.
- `dynamic-metadata-replaced`: A second `<~` replaces the metadata rather than merging it, so `<~ {}` removes it, whatever the value and however the empty Object is given: `(5 <~ {x: 1} <~ {}).^` is `{}` and `.^x` of it is `null`. A value without metadata has `.^` equal to `{}` and `.^k` equal to `null`.
- `dynamic-metadata-variable-parameter`: with `var m = [1] <~ {x: 1}` and `var f = (v) -> v.^x`, `m.^x` and `f(m)` are both `1`.

## 4.2.4 Ranges (`dyn.values.range`)

- `dynamic-ranges`: `a to b` is a Range: the integers from `a` to `b` inclusive, counting down when `b < a` (`4 to 1` is `[4, 3, 2, 1]`). A non-integral start keeps its fraction (`1.5 to 3` is `[1.5, 2.5]`). … `(1 to 3) is Array` is `false` and `(1 to 3) == [1, 2, 3]` is `false`.

## 4.2.5 Regex, Type and Function values (`dyn.values.other`)

- `dynamic-backtrack-limit-caught`: A search that needs more fails with `LR012` ("the regular expression /…/ needs more than 1000000 backtracking steps on this input"), which `try` and `orElse` catch and `default` does not.
- `dynamic-backtrack-limit-default`: which `try` and `orElse` catch and `default` does not.
- `dynamic-function-equality`: Function values are equal only to themselves: `f == f` is `true`, and two lambdas written alike are not equal.
- `dynamic-regex-from-text`: `"re" as Regex` builds one at run time; a pattern that does not compile fails there, and is `LC006` as a literal.
- `dynamic-regex-successive-matches`: an empty match directly after a non-empty one counts (`"aaa" replace /a*/ with "X"` is `"XX"`), and `\G` matches where the previous match ended, also inside a lookbehind (`"ABCDEFG" splitBy /(?<=\G.{3})/` is `["ABC", "DEF", "G"]`
- `dynamic-regex-written`: `/re/` is a Regex value. It is written to JSON as its pattern and to `application/lina` as `/re/`.
- `dynamic-type-not-text`: A Type value is not text: `"kind:" ++ typeOf(1)` fails.
- `dynamic-type-values`: Type values (`String`, `typeOf(x)`, declared `type` names) compare equal to the builtin type they name and are written as their name: `typeOf(1) as String` is `"Number"`, and `"kind:$(typeOf(1))"` is `"kind:Number"`.
- skipped: A search checks the deadline and cancellation (`LR011`) before it starts. The limit covers all candidate starting positions together, even with a deadline. Native builds with unwinding enabled also check for cancellation as the backtracking engine reads the input. (the runtime's deadline and cancellation tests check this)

## 4.2.7 Binary (`dyn.values.binary`)

- `dynamic-binary-index`: Indexing a Binary (`b[0]`) gives a one-byte Binary, and a range selector (`b[0 to 1]`) gives a Binary
- `dynamic-binary-writers`: Writers decide how bytes appear: JSON writes them as Base64 text (hexadecimal with `base: "16"`), `application/lina` as `"…" as Binary {base: "64"}`.

## 4.2.8 Array and object operators (`dyn.values.collections`)

- `dynamic-collection-operators`: `a -- b` | an Array and an Array | the items of `a` that equal no item of `b`, by `==` … `a -- b` | an Object and an Array of names (Strings or Keys) | the members of `a` whose key is in `b` removed … `[1] + [2]` is `[1, [2]]`
- `dynamic-object-minus-non-name`: an item that is not a name fails with `LR001` (kind `TypeMismatch`): `{a: 1} -- [1]` and `{a: 1} -- [null]` fail
- `dynamic-object-minus-null`: `{a: 1} -- [null]` fail

## 4.2.9 `update` and `with` (`dyn.values.update`)

- `dynamic-update-binding-condition`: `$` is the current value there, unless the case binds it: `v at .a`, or `(v, i) at [*]` with its position too. … `.a if $ > 5 -> 0` replaces only when the condition holds.
- `dynamic-update-create-before-start`: `[n]!` creates nothing where its place would be a guess, and fails with `LR001` (kind `InvalidArgument`, "`update` cannot create `[-3]!`: …"): before the start of an array (`[1, 2] update { [-3]! -> 9 }`
- `dynamic-update-create-keeps-null`: `[n]!` past the end of an array appends. A `null` that is there is kept: `{a: null} update { .a.b! -> 1 }` is `{a: null}`.
- `dynamic-update-create-object-index`: and out of an object's range, since a new member needs a key (`{a: 1} update { [1]! -> 9 }`; write `.name!`).
- `dynamic-update-out-of-range`: A step that does not apply (a field step on an array, an index out of range, a field that is not there) leaves the value unchanged: `{a: 1, b: 2} update { [-1] -> 0 }` is `{a: 1, b: 0}`, and `{a: 1} update { [3] -> 0 }` is `{a: 1}`.
- `dynamic-update-paths`: `.name` selects the first field of that name, `.*name` every field of that name, `.@name` an attribute, `[n]` an item of an array or the n-th member of an object, as `o[n]` selects it (negative counts from the end), and `["name"]` a field, `[*]` every item of an array or every value of an object, and `[?(condition)]` the items for which the condition holds, with `$` the item and `$$` its index.
- `dynamic-with-array-fails`: on an Array, wherever it is on the path, `with` fails with `LR001` (kind `TypeMismatch`, "`with` cannot set `a` on Array"), as on a Number or a String
- `dynamic-with-in-order`: `x with { a.b: v, … }` sets each path in an Object, creating missing objects on the way, in the order written.
- `dynamic-with-nested-array-fails`: wherever it is on the path
- `dynamic-with-number-fails`: as on a Number or a String

## 4.3.1 Operations that give null (`dyn.null.propagate`)

- `dynamic-null-defined-results`: Some functions define a non-null result: `isEmpty(null)` is `true`, `null contains "a"` is `false`, `null find "x"` is `[]`.
- `dynamic-null-literal-range`: or on the literal `null` (`null[0 to 1]`), fails
- `dynamic-null-selection-skips-index`: with `payload` = `{"a": null}`, `payload.a[0 to 1]`, `payload.missing[0 to 2]` and `payload.a[(1 / 0)]` are `null`
- `dynamic-null-selectors`: `n.x`, `n.x.y`, `n[0]`, `n.*x`, `n..x`, `n[?(…)]`, `n[0 to 1]`, `n.@x`, `n.^x` are `null`.
- `dynamic-null-strings`: `upper`, `lower`, `trim` and most `lina::core::Strings` functions give `null` for a null string.
- `dynamic-null-transforms`: `map`, `filter`, `flatMap`, `mapObject`, `filterObject`, `pluck`, `groupBy`, `orderBy`, `distinctBy`, `reduce`, `splitBy`, `joinBy`, `sizeOf` on `null` give `null`.
- `dynamic-null-variable-range`: A range or descendant selector on a null value held by a variable or a parameter (`var f = (n) -> n[0 to 1] --- f(null)`), or on the literal `null` (`null[0 to 1]`), fails
- `dynamic-paren-null-index`: while index and field selectors stay null-safe (`(payload.missing)[0]` is `null`
- `dynamic-paren-null-range`: A parenthesized selection is a value of its own: `(payload.missing)[0 to 1]` and `(payload.missing)..x` fail as they do on a variable, while index and field selectors stay null-safe (`(payload.missing)[0]` is `null`

## 4.3.2 Operations that fail on null (`dyn.null.fail`)

- `dynamic-null-arithmetic`: arithmetic and concatenation: `null + 1`, `null ++ "a"` (`LR001`)
- `dynamic-null-as`: `as` with any target other than a type that admits `Null`: `null as String` (`LR002`)
- `dynamic-null-as-nullable`: `as` with any target other than a type that admits `Null`
- `dynamic-null-compare`: ordering comparisons: `null < 1` ("cannot compare null with Number `1`"), `null < null` (`LR001`); `==` and `!=` never fail
- `dynamic-null-compare-null`: `null < null` (`LR001`)
- `dynamic-null-concat`: arithmetic and concatenation: `null + 1`, `null ++ "a"` (`LR001`)
- `dynamic-null-condition`: `if (null)` and other conditions (`LR001`)
- `dynamic-null-equality`: `==` and `!=` never fail
- `dynamic-null-interpolation`: interpolation: `"a$(null)b"` (`LR002`, as for an Array or an Object: [4.8](../../docs/spec/dynamic.md#dyn.strings))
- `dynamic-null-maxby`: `maxBy`, `minBy` on null (`LR001`).
- `dynamic-null-minby`: `maxBy`, `minBy` on null (`LR001`).

## 4.3.3 `!` and `default` (`dyn.null.bang`)

- `dynamic-bang-falsy-values`: `0`, `false` and `""` are values and pass.
- `dynamic-bang-missing`: `payload.missing!` fails with `LR005` (kind `MissingValue`, "the required selection is missing") instead of giving `null`
- `dynamic-bang-null`: and so does a field that is present with the value `null` (`{a: null}.a!`, "the required selection is null")
- `dynamic-default-empty-values`: `x default y` gives `y` when `x` is `null`, and otherwise `x`; empty strings, arrays and objects are not null (`"" default 1` is `""`). … `x ?? y` has the same meaning.

## 4.3.4 Selectors on Arrays and empty selections (`dyn.null.arrays`)

- `dynamic-array-field-null`: An item whose field holds `null` gives that `null`: `[{k: null}, {k: 1}].k` is `[null, 1]`.
- `dynamic-array-selectors-skip`: `.k`, `.*k`, `.&k`, `.*` and a dynamic name (`[("k")]`) select from the Object items of an Array and skip its other items, in the order of the items: `[{k: 1}, 5, {k: 2}].k` is `[1, 2]`, and `.*k` flattens the matches of every item into one Array.
- `dynamic-descendant-order`: `..k` and `..*k` list an object's own matches before those of its children, and visit the values of an object's members and the items of an array in order: `{a: {k: 2}, k: 1}..k` is `[1, 2]`. `..*` lists every value below in pre-order: a member's value, then the values below it.
- `dynamic-empty-selections`: A selection that finds nothing gives `null`, never an empty Array: `[1, 2].k`, `{a: 1}.*b`, `{}.*`, `[]..k`, `{}..*` and `[1][?($ > 5)]` are `null`.
- `dynamic-object-range-fails`: `"ab".k` and `{a: 1}[0 to 1]` fail with `LR001`.
- `dynamic-range-out-of-bounds`: `[1, 2][1 to 5]` and `"ab"[0 to 5]` are `null`.
- `dynamic-selector-on-scalar`: `5.k` fails with "cannot select `.k` from Number `5`"

## 4.4.1 Rules for `==` (`dyn.equality.rules`)

- `dynamic-equality-arrays`: `[1] == [1.0]` is `true`, `[1, 2] == [2, 1]` is `false`. A Range never equals an Array.
- `dynamic-equality-different-types`: Values of different types are not equal, except as listed here: `1 == "1"` is `false`, `|2024-01-01| == "2024-01-01"` is `false`. A `Key` with no namespace or attributes equals a String of its local name (`keysOf({a: 1})[0] == "a"` is `true`).
- `dynamic-equality-misc`: A Type equals the builtin type it names (`typeOf(1) == Number`). … `null == null` is `true`; `null` equals nothing else. … Metadata is ignored.
- `dynamic-equality-numbers`: Numbers compare by numeric value, ignoring scale: `1 == 1.0`, `1.20 == 1.2` and `1e2 == 100` are true, and so is `0.1 + 0.2 == 0.3` (decimal arithmetic).
- `dynamic-equality-objects`: Key order matters (`{a: 1, b: 2} == {b: 2, a: 1}` is `false`), duplicates count (`{a: 1, a: 2} == {a: 1}` is `false`), and so do attributes (`{a @(x: 1): 1} == {a: 1}` is `false`) and namespaces.
- `dynamic-equality-strings`: Strings compare by their characters (no normalization).
- `dynamic-equality-temporal`: A `Date` never equals a `DateTime`, even at midnight UTC. DateTimes compare by instant … Times compare by their time of day in UTC, wrapping at midnight: `|01:00:00+02:00| == |23:00:00Z|` is `true`. … Periods compare by their components: `|PT1H| == |PT60M|` is `true`, `|P1D| == |PT24H|` and `|P12M| == |P1Y|` are `false`.

## 4.4.2 Rules for `~=` (`dyn.equality.similar`)

- `dynamic-regex-identity`: A Regex equals only itself: `/a+/ == /a+/` is `false`, and a variable holding a Regex equals itself
- `dynamic-similar`: `1 ~= "1"`, `1 ~= "1.0"`, `true ~= "true"`, `|2024-01-01| ~= "2024-01-01"`, `({x: 1} pluck $$)[0] ~= "x"` and `typeOf(1) ~= "Number"` are all `true`. Arrays are compared item by item with `~=` (`[1] ~= ["1"]` is `true`). `null ~= "null"` is `false`.
- `dynamic-similar-objects`: Objects are compared entry by entry in order: keys as `==` compares them (name, namespace and attributes), values with `~=`. `{a: 1, b: true} ~= {a: "1", b: "true"}` is `true`.
- `dynamic-similar-objects-keys`: A key with another namespace or other attributes differs too: `{a @(x: 1): 1} ~= {a: "1"}` and `{a @(x: 1): 1} ~= {a @(x: "1"): 1}` are `false`.
- `dynamic-similar-objects-order`: Key order and repeated keys count as they do for `==`: `{a: 1, b: 2} ~= {b: "2", a: "1"}` and `{a: 1, a: 2} ~= {a: "1"}` are `false`.

## 4.5 Ordering (`dyn.ordering`)

- `dynamic-max-empty`: `max` and `min` return `null` for `[]`.
- `dynamic-max-mixed`: `max` and `min` return `null` for `[]`. They compare as `<` does, so the items must be of one ordered type (or Dates and date-times, or times of day): `max([3, "10", 7])` and `max(["a", 1])` fail with `LR001`
- `dynamic-max-mixed-text-first`: `max(["a", 1])` fail with `LR001`
- `dynamic-max-null`: `max([null])`
- `dynamic-maxby-null-key`: `[{n: null}] maxBy $.n`
- `dynamic-min-array`: `min([[1]])`
- `dynamic-orderby-called-once`: The function of `orderBy`, `maxBy` and `minBy` is called for a single item too.
- `dynamic-orderby-date-datetime`: A Date and a DateTime order as `<` orders them: `[|2024-01-02|, |2024-01-01T10:00:00Z|] orderBy $` is `[|2024-01-01T10:00:00Z|, |2024-01-02|]`.
- `dynamic-orderby-mixed`: Items whose criteria cannot be compared fail: `[1, "a"] orderBy $` gives "cannot order by String `"a"` and Number `1`: they have different types", and `[3, null, 1] orderBy $` fails too.
- `dynamic-orderby-null-item`: `[3, null, 1] orderBy $` fails too.
- `dynamic-orderby-object-null`: `{a: null} orderBy $`
- `dynamic-orderby-objects`: `orderBy` is stable and sorts ascending by the criterion; objects are sorted by member (`{c: 3, a: 1} orderBy $$`).
- `dynamic-orderby-single-null`: `[null] orderBy $` fails with "cannot order by null: null has no order", as `[null, null] orderBy $` does
- `dynamic-orderby-single-object`: and so do `[{a: 1}] orderBy $`, `{a: null} orderBy $`, `max([null])`, `min([[1]])` and `[{n: null}] maxBy $.n`.
- `dynamic-orderby-two-nulls`: as `[null, null] orderBy $` does
- `dynamic-ordering-arrays`: Arrays, Objects and Periods fail too
- `dynamic-ordering-date-datetime`: A Date and a DateTime can be ordered (a Date counts as its start of day in UTC: `|2024-01-01| <= |2024-01-01T00:00:00Z|` is `true` while `<` is `false`), although they are never equal.
- `dynamic-ordering-periods`: `null < 1`, `null < null`, Arrays, Objects and Periods fail too ("cannot compare Period `|P1D|` with Period `|P2D|`: Period values have no order").
- `dynamic-ordering-strings`: Strings lexicographically by code point, with no locale collation: `"B" < "a"`, `"z" < "é"`, and `"￮" < "😀"` is `true`. … Booleans: `false < true`.
- `dynamic-ordering-times`: `|01:00:00+02:00|` is 23:00 UTC, so it equals `|23:00:00Z|` and `|01:00:00+02:00| < |22:00:00Z|` is `false`. A LocalTime counts as UTC. TimeZones by offset. A Key compares as its local name, also with a String.
- `dynamic-ordering-types-differ`: `"10" > 9` fails with "cannot compare String `"10"` with Number `9`: they have different types" and the help ``a String is not a Number: write `"10" as Number` ``.
- skipped: **Canonical order for hosts.** Apart from the comparison above, which scripts use, an implementation MUST give hosts a total order over all values that agrees with its equality and with hashing (scripts cannot reach this order; lina-value's tests check it)

## 4.6 Numbers (`dyn.numbers`)

- `dynamic-big-integers`: Integers have no size limit (`2 pow 100` is `1267650600228229401496703205376`)

## 4.6.1 Printing (`dyn.numbers.printing`)

- `dynamic-json-number-text`: Any computation (arithmetic, `sum` and the other aggregates, `as String`, interpolation) produces a number that prints canonically, even when it has one operand: `sum([payload.price])` prints `1.5`.
- `dynamic-number-exponent-literals`: Literals that are already in exponent form keep their digits: `1.0E+20` prints `1.0E+20` and `1.20E+5` prints `1.20E+5`. `+`, `-` and `*` on two integral values that fit in 64 bits compute with integers, so `1e2 * 1` is `100`, while `1e2 * 1.5` is `1.5E+2`.
- `dynamic-number-printing`: `1.50`, `20.00` | `1.5`, `20` … `0.00`, `-0` | `0`, `0` … `1e3` | `1E+3` … `1e3 + 0` | `1000` … `1e30` | `1E+30` … `0.0000001`, `1.5e-7` | `1E-7`, `1.5E-7` … `0.000001` | `0.000001`

## 4.6.2 Division (`dyn.numbers.division`)

- `dynamic-division-by-zero`: Division by zero (`1 / 0`, `0.0 / 0.0`) fails with `LR003`, kind `DivisionByZero`. It never produces infinity or NaN.
- `dynamic-division-exact-int`: Division of two integers that fit in 32 bits gives the exact quotient when it has a finite expansion.

## 4.6.3 Overflow and non-finite results (`dyn.numbers.overflow`)

- `dynamic-float-functions`: They give the shortest decimal that converts back to the same binary floating-point result (`sqrt(2)` is `1.4142135623730951`), and a result that is a whole number prints as an integer (`sqrt(144)` is `12`). … So `pow(2, 1.5)` is `2.82842712474619` on the command line
- `dynamic-float-log-tiny`: `Math::log10(1E-400)`
- `dynamic-float-nan`: A NaN result fails with `LR003` too (`sqrt(-4)`, `(-8) pow 0.5`).
- `dynamic-float-null-results`: `Math::log10` and `Math::logn` of zero or a negative number, and `Math::asin` and `Math::acos` outside -1..1, are `null` instead
- `dynamic-float-out-of-range`: a non-zero argument or result above about `1.8E+308` or below about `2.2E-308` in magnitude fails with numeric overflow, `LR003` … (`sqrt(1E+400)`, `Math::log10(1E-400)` and `10 pow 400.5` fail)
- `dynamic-float-pow-large`: `10 pow 400.5`
- `dynamic-overflow-from-hex`: The `Numbers` functions `fromBinary`, `fromHex` and `fromRadixNumber` are bounded the same way
- `dynamic-overflow-integer-digits`: The integer part counts the zeros an exponent stands for: `1E+99999 * 9` is fine, `1E+99999 * 10` (`1.0E+100000`) fails, and so does `10 pow 100000`, while `2 pow 300000` (90,309 digits) is computed.
- `dynamic-overflow-long-text`: and so does text of more than 100,000 significant digits, which is refused before it is parsed
- `dynamic-overflow-pow`: and so does `10 pow 100000`
- `dynamic-overflow-scale`: `1E-9999999 * 0.1` and `1E-9999999 / 10` reach the scale bound; `1E-9999999 / 1000` fails.
- `dynamic-overflow-scale-fails`: `1E-9999999 / 1000` fails.
- `dynamic-overflow-text`: Text converted with `as Number` or `Coercions::toNumber` is bounded the same way: `"1e100000" as Number` fails with `LR003`
- `dynamic-overflow-times-ten`: `1E+99999 * 10` (`1.0E+100000`) fails
- skipped: Every one of them gives the same bits on every host, target and operating system (one run sees one platform; CI runs the corpus on each of them)

## 4.6.4 `mod`, `pow` and rounding (`dyn.numbers.ops`)

- `dynamic-format-negative-zero`: A negative value that the pattern rounds to zero prints no sign, as `-0` and `formatNumber` print none: `(-0.001) as String {format: "0.00"}` is `"0.00"`, and so is the negative subpattern of `"0.00;(0.00)"`.
- `dynamic-mod-pow`: `a mod b` has the sign of the dividend: `-7 mod 3` is `-1`, `7 mod -3` is `1`, `7.5 mod 2` is `1.5`. … `a pow b` with a non-negative integer exponent is exact (`1.5 pow 2` is `2.25`, `0 pow 0` is `1`).
- `dynamic-mod-zero`: `a mod 0` fails with `LR003`.
- `dynamic-pow-negative`: A negative integer exponent fails ("cannot raise 2 to the negative integer power -2"); write `1 / (2 pow 2)` instead.

## 4.7.1 No implicit conversions (`dyn.coercion.implicit`)

- `dynamic-builtin-checks-unused-args`: `onNull("a", (x) -> x)`, `then(null, null)`, `maxBy([], (a, b, c) -> a)` and `null replace "b" with 1` fail although the function or the replacement would never be called.
- `dynamic-conversion-defaulted`: write the conversion, `"abc" as Number default 0`, to get a value `default` catches.
- `dynamic-date-kinds-not-mixed`: a date or time is not brought to another kind of date or time by an operator (`|2024-01-01| - |2024-01-01T10:00:00Z|` fails)
- `dynamic-date-time-composition`: `++` joining a Date and a Time (or a LocalTime, or a TimeZone) builds a date-time; that is composition, not conversion.
- `dynamic-explicit-text-forms`: Three forms write a value as text explicitly: `x as String` (with the format options of [4.7.3](../../docs/spec/dynamic.md#dyn.coercion.explicit)), `toString(x)`, and interpolation, `"$(x)"` or `` `${x}` ``: a template is a request to format its parts, so it formats any scalar
- `dynamic-interpolation-null-object`: `null` is never converted: `"$(null)"` fails. Objects and arrays are not text (`"o=$({a: 1})"` fails).
- `dynamic-join-same-type`: `join`, `leftJoin`, `outerJoin` | criteria values that are equal, of the same type | `1` does not match `"1"`
- `dynamic-match-literal-same-type`: `match` literal cases, `--` on arrays | equal values of the same type, as `==` compares | `"1"` does not match `case 1`; `[42] -- ["42"]` removes nothing
- `dynamic-no-implicit-and`: `"TRUE" && true`
- `dynamic-no-implicit-arithmetic`: `+`, `-`, `*`, `/`, unary `-` | … | `"1" + 1`, `"3" * "4"`, `-"3"`, `"2024-03-07" + \|P1D\|`
- `dynamic-no-implicit-condition`: `if`, `&&`, `\|\|`, `!`, filter selectors `[?( )]` and criteria results (`filter`, `every`, `some`, …) | a Boolean | `if ("true") 1 else 2`, `!"FALSE"`, `"TRUE" && true`, `[1] filter (x) -> "true"`
- `dynamic-no-implicit-filter-selector`: filter selectors `[?( )]`
- `dynamic-no-implicit-not`: `!"FALSE"`
- `dynamic-no-implicit-param-help`: When the value is a String that spells what was needed, the help shows the `as` that converts it.
- `dynamic-no-implicit-params`: declared parameter types, builtin parameters | … | `abs("-3")`, `sqrt("16")`, `(x: Number) -> x` called with `"21"`, `isLeapYear(1)`, `toBase64(2)`, `daysBetween("2024-01-01", "2024-02-01")`, `dateTime({…, timeZone: "Europe/Berlin"})`, `onNull(null, 0)`
- `dynamic-no-implicit-times`: `"3" * "4"`
- `dynamic-nothing-becomes-text`: `upper(3)` fails with "`upper` cannot take Number `3`" and the help ``only a String is text: write `3 as String` or `"$(3)"` ``
- `dynamic-nothing-becomes-text-list`: `"a" ++ 1`, `sizeOf(123)`, `42[0]`, `[1, 2] joinBy "-"`, `{(1): "a"}`, `[1, 2] groupBy ($ mod 2)` and a Namespace used as its URI fail the same way.
- `dynamic-number-not-date`: Nothing is read as another type either: a Number is not an epoch date-time (`isLeapYear(1)`, `5.year`) or a byte (`toBase64(2)`)
- `dynamic-param-accepted-forms`: a value of the type; a Range for an Array; text (a String or a Key) for a String, a Key or a Regex; a String for a Binary, as its UTF-8 bytes; for a function type, a function that can be called with its parameters
- `dynamic-regex-case-not-text`: A regex case does not match a value that is not text.
- `dynamic-sum-numbers-only`: `sum`, `avg` and `sumBy` take numbers only (`sum(["1"])` fails).
- `dynamic-text-as-date-year`: `("2024-02-29" as Date).year` is `2024`
- `dynamic-text-not-date`: text is not a date for a selector (`"2024-02-29".year` fails; `("2024-02-29" as Date).year` is `2024`)
- `dynamic-type-error-not-defaulted`: A failed operator or call on a non-null value is a type error, which `default` does not replace ([4.11.3](../../docs/spec/dynamic.md#dyn.errors.catching)): write the conversion, `"abc" as Number default 0`, to get a value `default` catches.

## 4.7.2 Coercion table for `as` (`dyn.coercion.table`)

- `dynamic-array-to-string`: Array, Object | String | fails
- `dynamic-array-type-items`: the items are not converted (`[1, "a"] as Array<Number>` fails with `LR002`)
- `dynamic-as-binary-encoding`: String | Binary | UTF-8 bytes (or `encoding`); a character the encoding cannot represent fails, it is never replaced
- `dynamic-as-boolean`: String | Boolean | `"true"` or `"false"` in any letter case, not trimmed … Number | Boolean | always fails
- `dynamic-as-datetime-default-z`: String | Date, Time, LocalTime, DateTime, LocalDateTime | ISO-8601 text; a DateTime or Time without an offset gets `Z`
- `dynamic-as-misc-targets`: String | Regex, Key, Uri, TimeZone | the text as pattern, key name, URI or zone … DateTime, Time | TimeZone | its zone, as `.timezone` gives it
- `dynamic-as-number-rejects`: The text needs a digit before or after the point: `"."`, `"-."` and `".e5"` fail. Padding (`" 15 "`), hex (`"0x1F"`) and `Infinity` fail.
- `dynamic-as-number-text`: decimal text, with optional sign and exponent: `"12"`, `"+5"`, `".5"`, `"5."` (is `5`), `"007"`, `"1e3"` (prints `1E+3`).
- `dynamic-as-period`: String | Period | ISO-8601 periods (`"P1D"`, `"P2W"` is `P14D`, `"P1DT12H"` is `PT36H`) … Period | Number | durations in seconds, date periods in months, periods of days only in days (or `unit`); truncated toward zero (`\|PT-1.5S\| as Number` is `-1`).
- `dynamic-as-string-canonical`: Number, Boolean, Key, temporal, Type | String | their canonical text: `1.50 as String` is `"1.5"`, `true as String` is `"true"`
- `dynamic-as-union-first`: A value that already has type `T` is returned unchanged. For a union target, the first member type that the value already has wins, then the first one it coerces to: `"12" as Number | String` stays `"12"`.
- `dynamic-binary-as-number`: Binary | Number | the byte of a one-byte Binary, 0 to 255 (`b[0] as Number`); a longer or empty Binary fails
- `dynamic-date-not-number`: (only DateTime converts to Number)
- `dynamic-epoch-conversions`: Number | DateTime | seconds since the epoch, or the `unit` given … fractional seconds are dropped … DateTime | Number | seconds since the epoch, or the `unit` given (only DateTime converts to Number); a fraction rounds toward negative infinity, so before 1970 `\|1969-12-31T23:59:59.5Z\| as Number` is `-1`
- `dynamic-intersection-coercion`: any | `A & B` | keep a value that satisfies every member. Otherwise convert it to the first member it fails to satisfy. The result must satisfy all members or the conversion fails with `LR002`
- `dynamic-null-to-type`: Null | anything but `Null`, `Any` | fails
- `dynamic-object-to-array`: Object | Array | fails
- `dynamic-object-type-extra-fields`: Extra fields are kept unless the type is closed.
- `dynamic-object-type-not-converted`: `{city: 5} as {city: String}` fails with "cannot convert Object `{city: 5}` to {city: String}" and `{city: "5"} as {city: Number}` fails too. Extra fields are kept unless the type is closed.
- `dynamic-object-type-text-not-converted`: `{city: "5"} as {city: Number}` fails too.
- `dynamic-period-mixed-not-number`: A period with both months and days, or both date and time parts, fails without a unit that fits it
- `dynamic-to-number-same-rule`: `Coercions::toNumber` without a format reads text by the same rule.

## 4.7.3 Coercion options (`dyn.coercion.explicit`)

- `dynamic-as-binary-unrepresentable`: Encoding text with a character the encoding cannot represent (`"€" as Binary {encoding: "ISO-8859-1"}`) and decoding bytes that are not valid in it (the byte `FF` as UTF-8) fail with `LR002`; nothing is replaced by `?` or U+FFFD.
- `dynamic-as-string-ignores-format-metadata`: `x as String` of a temporal value ignores any `format` metadata the value already carries: `("5/3/2024" as Date {format: "d/M/yyyy"}) as String` is `"2024-03-05"`, while the JSON writer prints that date as `"5/3/2024"`.
- `dynamic-decode-invalid-utf8`: and decoding bytes that are not valid in it (the byte `FF` as UTF-8) fail with `LR002`
- `dynamic-encoding-option-decode`: `encoding`: for String to Binary and Binary to String.
- `dynamic-format-hour-24`: and the hour 24 under `HH` fail
- `dynamic-format-kk-yy`: `kk` counts hours 1 to 24, where 24 is midnight. A two-digit year (`yy`) reads as 2000 to 2099.
- `dynamic-format-patterns`: a decimal pattern for Number to and from String (`#` an optional digit, `0` a required one, `,` the grouping separator, `.` the decimal separator, `%` per cent, `E` an exponent, `;` before a pattern for negative numbers, `'…'` literal text), or a date and time pattern for temporal types (`yyyy` year, `MM` month, `dd` day, `HH` hour, `mm` minutes, `ss` seconds, `SSS` fraction, `XXX` offset (`Z` for a zero offset, else `+02:00`), `VV` zone, `ww` week of the year, `YYYY` its week-based year, `'…'` literal text)
- `dynamic-format-strict-date`: a day the month does not have (`"31.02.2024" as Date {format: "dd.MM.yyyy"}`) and the hour 24 under `HH` fail, as they do in literals.
- `dynamic-format-strict-number`: Parsing with a format is strict: the whole text must fit the pattern (`"12abc" as Number {format: "#"}` and `"1.5.5" as Number {format: "#.#"}` fail with `LR002`)
- `dynamic-locale-and-unit`: `locale`: a language tag for formatting and parsing (`1234.5 as String {format: "#,##0.00", locale: "de"}` is `"1.234,50"`). Without it, English data is used. … `unit`: `"seconds"` or `"milliseconds"` for epoch and duration conversions.
- `dynamic-option-not-string`: The options below are Strings; another value, such as `locale: 5`, fails with `LR001`
- `dynamic-week-format`: Weeks follow the `locale`: without a region, as by default, they start on Sunday and week 1 is the one holding 1 January, which is not ISO 8601 (`|2025-12-28| as String {format: "YYYY-ww"}` is `"2026-01"`); a region that uses ISO weeks gives them (`locale: "de-DE"` gives `"2025-52"`).

## 4.8 Strings (`dyn.strings`)

- `dynamic-combining-marks`: so the decomposed `"cafe\u0301Bar"` splits like `"caféBar"`: `underscore` gives `"cafe\u0301_bar"`
- `dynamic-full-case-mapping`: Case mapping is full Unicode (`upper("straße")` is `"STRASSE"`).
- `dynamic-interpolation-array-default`: Null, Arrays, Objects and Functions have no text form and fail as `as String` does, with the coercion error `LR002` (kind `CoercionFailed`), which `default` catches: `"x$([1])" default "c"` is `"c"`
- `dynamic-interpolation-formats`: `"a$(x)b"` formats `x` as text, as `x as String` does: numbers print canonically (`"$(1.50)"` is `"1.5"`), Booleans as `true`/`false`, temporal values in ISO form, Keys as their name.
- `dynamic-lone-surrogate`: `"\uD83D"` in a script becomes U+FFFD, so `charCode("\uD83D")` is `65533` and its length is still 1.
- `dynamic-string-boolean-index`: An index is a Number, a String or Key (a field name) or a range; a Boolean or a date fails (`"abc"[true]` fails with `LR001`)
- `dynamic-string-fractional-count`: as are fractional indexes, counts and sizes passed to functions.
- `dynamic-string-fractional-index`: a fractional index is an error (`"abc"[1.5]` fails with `LR001` "the index must be a whole number, got 1.5")
- `dynamic-string-indexing`: Indexing out of range gives `null`; negative indices count from the end (`"hello"[-1]` is `"o"`); a reversed range reverses (`"hello"[3 to 1]` is `"lle"`)
- `dynamic-string-positions`: All positions and lengths that scripts observe are counted in characters: `sizeOf`, indexing, range selectors, `substring`, `first`, `last`, `reverse`, `indexOf`, `lastIndexOf`, `find`, `charCodeAt`, `toArray` and character callbacks.
- `dynamic-string-range-characters`: Range selectors count characters too: `"😀abc"[0 to 1]` is `"😀a"`, and `"a😀b"[1 to 2]` is `"😀b"`
- `dynamic-whitespace-set`: Other control characters (U+0001, U+001B) and zero-width characters (U+200B, U+FEFF) are not whitespace, so `trim("\u0001a ")` is `"\u0001a"`

## 4.9.1 Types and offsets (`dyn.temporal.types`)

- `dynamic-temporal-fields`: Selectors read fields: `.year`, `.month`, `.day`, `.hour`, `.minutes`, `.seconds`, `.nanoseconds`, `.timezone`, `.dayOfWeek` (Monday is 1), `.dayOfYear`, `.quarter`; a field the value lacks gives `null` (`|2024-03-05|.hour`).
- `dynamic-temporal-literal-types`: `\|10:00:00\|` | `LocalTime` … `\|2024-01-01T10:00:00\|` | `LocalDateTime` … `\|+01:00\|` | `TimeZone` … `\|P1D\|`, `\|PT1H\|` | `Period`
- `dynamic-temporal-now-fixed`: `now()` is a DateTime fixed for the whole run
- `dynamic-timezone-field`: the region for a region zone (`(|2024-06-01T08:00:00Z| >> "Europe/Berlin").timezone` is `|Europe/Berlin|`), else the offset (`|2024-06-01T08:00:00+05:30|.timezone` is `|+05:30|`). A Time's `.timezone` is its offset; `.offsetSeconds` is always the offset in seconds.

## 4.9.2 Arithmetic (`dyn.temporal.arith`)

- `dynamic-date-plus-zero-time`: even when the period is zero (`|2024-01-01| + |PT0S|`).
- `dynamic-datetime-as-date-minus`: write `dt as Date - d` for a period of days.
- `dynamic-datetime-minus-date`: Values of different kinds do not subtract: `dt - d` with a DateTime and a Date fails with `LR001`; write `dt as Date - d` for a period of days.
- `dynamic-dst-gap`: A local time that falls into a DST gap moves forward by the gap. One that falls into a DST overlap, where the wall-clock time occurs twice, takes the earlier offset, as building it with `++` or `Dates::dateTime` does; a zero period leaves the value unchanged.
- `dynamic-mixed-period-adds-date-first`: A period with both date and time parts (`|P1MT2H|`) adds its date part, then its time part.
- `dynamic-period-arith`: `|P1M| + |PT2H|` is `|P1MT2H|`, `|P1Y| - |P2M|` is `|P1Y-2M|`, and `|P1D| + |PT1H|` is `|PT25H|` … (`-|P1D|` is `|P-1D|`, `-|PT0S|` is `|PT0S|`). … `|P1M2D| * 3` is `|P3M6D|`, `|PT1H| * 2` is `|PT2H|`.
- `dynamic-period-divide`: and a period cannot be divided.
- `dynamic-period-fractional-factor`: A fractional factor fails with `LR001` (half a month has no single meaning), and a period cannot be divided.
- `dynamic-temporal-arith-months`: Calendar periods respect month lengths (`|2024-01-31| + |P1M|` is `2024-02-29`). A LocalTime plus a date period, or a Date plus a time period, fails ("cannot add a period of days to LocalTime `|10:00:00|`"), even when the period is zero (`|2024-01-01| + |PT0S|`).
- `dynamic-temporal-differences`: `d1 - d2` of two Dates is a period of days (`|2024-01-10| - |2024-01-01|` is `P9D`, `tomorrow() - today()` is `P1D`). Two DateTimes, two LocalDateTimes, two Times or two LocalTimes give a duration (`PT26H`).

## 4.9.3 `>>` (`dyn.temporal.shift`)

- `dynamic-shift`: `dt >> zone` converts a DateTime to the same instant in another zone, given as a TimeZone (`|+05:30|`) or a region name (`"Europe/Berlin"`). A LocalDateTime is treated as UTC first.
- `dynamic-shift-other-types`: Other operand types fail (`1 >> 2`, `LR001`).

## 4.9.4 Printing (`dyn.temporal.printing`)

- `dynamic-temporal-printing`: Fractional seconds are trimmed (`.120` prints `.12`); offsets `+00:00` and `-00:00` print as `Z`; a value in a region zone prints its offset. Periods are normalized: `|PT90M|` prints `PT1H30M`, `|P1DT2H|` prints `PT26H`.

## 4.10 Execution limits (`dyn.limits`)

- `dynamic-deep-value-written`: the writers, `write` and the output fail with `LR007` past 1000 levels, as [5.1.8](../../docs/spec/formats.md#formats.common.limits) says
- `dynamic-deep-values`: No limit bounds how deeply a script nests the values it builds: `(1 to 200000) reduce (i, acc = [1]) -> [acc]` is an array 200,000 levels deep. … equality and order (`==`, `!=`, `~=`, `contains`, `indexOf`), hashing (`distinctBy`), type tests (`is`, also with a recursive type such as `type T = Array<T> | Number`), `flatten`, `deepMerge`, `with`, `try` … work at any depth
- `dynamic-limit-depth-flag`: Exceeding a size, depth or step limit ends the run with `LR010` … Neither can be caught by `try`, `orElse` or `default`
- `dynamic-limit-items-as-they-grow`: A builtin whose result size is not known in advance checks the size limits as the result grows, not once it is complete: `sizeOf((1 to 1e12) filter ($ > 0))` with `--max-items 1000` fails at the 1,001st item.
- `dynamic-limit-json-streams`: The JSON writer passes the output on as it writes it, so only the output size limit bounds the output.
- `dynamic-limit-memory`: When it is exceeded the message names it: "the run exceeded its memory limit of 16777216 bytes (`max_memory_bytes`)".
- `dynamic-limit-not-caught-by-try`: Neither can be caught by `try`, `orElse` or `default`
- `dynamic-limit-other-writer-string`: Every other writer (XML, YAML, CSV, `application/lina`, …) builds its whole output as one string before it is written, so the string size limit bounds that output too
- `dynamic-limit-output`: When the output size limit is the smaller one, it stops the run, and the message names it: "the output exceeds the limit of 1024 bytes (`max_output_bytes`)".
- `dynamic-limit-steps`: Evaluation steps | unlimited | `--max-steps N` | one step per function call and per item a builtin processes
- `dynamic-limit-write-string`: `write` returns a string, so its writer stops at the string size limit (`LR010`, "a string would exceed the limit of … bytes").
- skipped: A host MAY change them; the CLI flags of `lina run` map onto them (`crates/lina-cli/src/cli.rs`), and `lina serve` accepts the same limits per run request. (host options; crates/lina-cli/tests/serve.rs checks `lina serve`)
- skipped: | String size | 256 MiB | (a case would need a 256 MiB string; the limit itself has cases with `--max-string-size`)
- skipped: `log` and the `log*` functions write the logged value in the `application/lina` format, as a string, when the host shows it (`lina run` does) (the log goes to standard error, which the corpus does not compare)
- skipped: An error message shows a value by a preview of at most 60 characters ([4.11.1](../../docs/spec/dynamic.md#dyn.errors.model)), and writes no more of the value than the preview needs (a cost, which the perf gate checks)
- skipped: `lina::Runtime::wait` sleeps at most the remaining timeout. (a timing, which the runtime's tests check)
- skipped: A run stops promptly at its deadline and on cancellation: in a release build, with inputs of up to 64 MiB and arrays of up to 2 million items, it ends with `LR011` within 50 ms of its deadline or of the cancellation, besides one copy of the longest string the run makes, and a debug build within 250 ms. (a timing, which crates/lina/tests/concurrency.rs checks for every path the section lists)
- skipped: `lina repl`'s `:type` describes the first 100 levels and shows deeper parts as `Any`, and values printed for diagnostics show `…` past a fixed depth. (about `lina repl`, which the corpus does not run)
- skipped: An implementation walks values with an explicit stack, or grows its stack, rather than recursing on the host's stack once per level. (describes the implementation; the deep-value cases check the result)

## 4.11.1 Runtime errors (`dyn.errors.model`)

- skipped: Kinds and codes are stable; messages MAY change between releases (a promise about releases)

## 4.11.3 Catching errors (`dyn.errors.catching`)

- `dynamic-builtin-error-kinds`: An error raised inside a builtin has the same shape, with the builtin's own kind: `sqrt(-4)` is `ArithmeticFailed` ("cannot take the square root of the negative number -4"), `fromRadixNumber("zz", 2)` and `toUri("a b")` are `InvalidArgument`
- `dynamic-default-catches-coercion`: a coercion error (`LR002`): `"abc" as Number default 0` is `0`, `"a$(payload.missing)b" default "x"` is `"x"`; … an error caused by a `null` operand or argument: `(payload.missing + 1) default "c"`, and calls such as `f(payload.missing) default "c"` where `f` fails on the null.
- `dynamic-default-not-division`: It does not catch division by zero (`(payload.n / 0) default 5` fails)
- `dynamic-default-not-fail`: `fail`, or the fatal kinds. `??` behaves like `default`.
- `dynamic-default-not-null-compare`: An ordering comparison with a null operand is not replaced by `default`: `(payload.missing < 1) default "x"` fails
- `dynamic-default-not-type-compare`: A comparison of two values of different types is a type error, which `default` does not replace either: `"a" < 1 default "x"` fails with `LR001`
- `dynamic-default-not-type-error`: type errors on non-null values (`(payload.s + 1) default "c"` fails when `payload.s` is `"x"`)
- `dynamic-orelse-keeps-null`: `try(f) orElse () -> v` gives the result or `v` (a successful `null` is kept); `orElseTry` chains another `try`. `try` catches every catchable kind.
- `dynamic-try-result`: `error.kind` is the error's kind name, `error.message` the message. … `error.stack` lists frames as `name (source:line:column)`, innermost first, ending with `main`. `location` points at the call of `fail`.

## 4.11.4 `fail` and `failIf` (`dyn.errors.fail`)

- `dynamic-fail-empty`: `lina::Runtime::fail(message)` raises `LR006` with that message (`fail()` has an empty message).
- `dynamic-failif`: `value failIf ((v) -> cond)` returns `value` when the condition is false and otherwise raises `LR006` with the message given as third argument, by default `"the check failed"`.
- `dynamic-failif-implicit`: The condition MAY be an implicit lambda: `5 failIf ($ > 1)` fails with `the check failed`.

## 4.11.5 Errors on the command line (`dyn.errors.cli`)

- skipped: An uncaught error ends the run. `lina run` prints it on standard error as `error[CODE]: message` with a source excerpt, or as one JSON object per line with `--diagnostics json`, and exits with the codes below. (command-line output and exit codes, which crates/lina-cli/tests/cli.rs checks)

## 5 Formats (`formats`)

- skipped: The codecs live in the `lina-formats` crate (describes the implementation)

## 5.1.1 Registry (`formats.common.registry`)

- skipped: Excel, Avro and Protobuf are cargo features of `lina-formats` and of the `lina` crate (`xlsx`, `avro`, `protobuf`), off by default in those crates. The command line and the browser playground enable all three. (build configuration)

## 5.1.2 MIME type resolution (`formats.common.mime`)

- `formats-any-type-subtype`: For a format marked "any type", a type with the same subtype and any type part selects it: `text/json`, `foo/csv` and the misspelled `applicaton/json` all select their formats. `foo/yaml`, `foo/plain` and `foo/octet-stream` do not.
- `formats-directive-no-parameters`: In `input` and `output` directives the MIME type is a bare token: a `;` parameter is a syntax error there. The `read` and `write` functions accept parameters in the string (`"application/json; charset=UTF-8"`), which are ignored for selection.
- `formats-foo-yaml-unknown`: `foo/yaml`, `foo/plain` and `foo/octet-stream` do not.
- `formats-id-only-names`: A name without `/` MUST be one of the ids in the table; nothing else matches (`yml` is unknown).
- `formats-mime-aliases`: The format name is case-insensitive and ends at the first `;`. … The canonical type or an alias selects its format. … Any `multipart/*` type selects multipart.
- `formats-multipart-subtype-kept`: For multipart output the given subtype (`multipart/mixed`, …) is kept for the body.
- `formats-suffix`: A subtype ending in a structured-syntax suffix selects that format: `application/hal+json` is JSON, `application/soap+xml` is XML.
- `formats-unknown-type`: Otherwise the type is unknown, which is an `LR007` error ("unknown content type `foo/bar`; supported content types are …").
- `formats-write-with-parameters`: The `read` and `write` functions accept parameters in the string (`"application/json; charset=UTF-8"`), which are ignored for selection.
- `formats-yml-unknown`: (`yml` is unknown)

## 5.1.3 Selecting the input format (`formats.common.inputs`)

- `formats-declared-input-empty`: To read a declared input as empty, give it empty content (on the command line an empty file, such as `-i payload=/dev/null`).
- `formats-declared-input-missing-message`: A run that does not give it fails before the script runs, with `LI007` ("the input `payload` is declared as CSV (`application/csv`), but the run does not give it")
- `formats-directive-reader-properties`: The reader properties of an `input` directive apply to that input.
- `formats-directive-wins`: The media type of the script's `input` directive for that name (`input payload application/json`). It wins over everything the host says.
- `formats-extension-types`: The `lina run` and `lina eval` commands derive it from the file extension using the "Extensions" column of [5.1.1](../../docs/spec/formats.md#formats.common.registry), ignoring case (`.yml` is YAML, `.lina` is Lina literals, `.jsonl` is NDJSON).
- `formats-read-default-lina`: The `read` function reads a String or Binary in the MIME type of its second argument (default `application/lina`), with reader properties from an optional third argument.
- `formats-unknown-extension`: Otherwise reading fails with `LR007`: "the input `NAME` has no media type; declare it with an `input` directive". An unknown file extension therefore requires an `input` directive.
- `formats-unknown-extension-directive`: An unknown file extension therefore requires an `input` directive.

## 5.1.4 Selecting the output format (`formats.common.outputs`)

- `formats-default-output-json`: The script result is written in the format of the `output` directive. Without one the output is `application/json` with default properties.
- `formats-lina-output-header`: When an `application/lina` output is written for a script that declares namespaces, the output starts with a header (`%lina 0.1`, one `ns prefix uri` line per declared namespace, `---`, each on its own line)
- `formats-write-default-lina`: The `write` function takes the MIME type as its second argument (default `application/lina`, so `write({a: 1})` is `"{\n  a: 1\n}"`) and writer properties as an optional third argument, an object.

## 5.1.5 Properties (`formats.common.properties`)

- `formats-deferred-property`: `deferred` | Boolean | Writer property of JSON, NDJSON, CSV and XML, the writers that can write record by record. It never changes the bytes written … Other writers do not have it.
- `formats-fixed-values-case`: Some String properties take one of a fixed set of values, matched ignoring ASCII case … Another value MUST be an error, in a directive as well
- `formats-fixed-values-invalid`: Another value MUST be an error, in a directive as well: ``` `blanks` is not a valid value for the reader property `missingValues`: expected one of `none`, `spaces`, `zeroes`, `nulls` ```.
- `formats-properties-directive`: In directives they follow the MIME type as a comma-separated list of `name=value` pairs
- `formats-properties-spaces`: Pairs are separated by commas or spaces: `indent=false skipNullOn="arrays"` is `indent=false, skipNullOn="arrays"`.
- `formats-property-bare-word`: any other text up to the next comma or space is a String (`separator=|`)
- `formats-property-bare-word-checked`: any other text up to the next comma or space is a String (`separator=|`)
- `formats-property-last-wins`: When a name is given more than once, the last value wins.
- `formats-property-literals`: A directive value is `true`, `false`, a number (optionally negated), a double-quoted string with the escapes of [2.1](../../docs/spec/syntax.md#syntax.header)
- `formats-property-null`: a property whose value is `null` has the wrong type for all of them.
- `formats-property-quoted-literal`: A quoted value is literal text: `$` does not interpolate there, so `defaultNamespace="$(x)"` is the text `$(x)`
- `formats-property-wrong-kind`: A value of the wrong kind for its property is `LC002` (below).
- `formats-property-wrong-type`: A value of the wrong type MUST be an error: ``` `1` is not a valid value for the writer property `indent`: expected a Boolean```.
- `formats-read-names-text`: and `read` of a String names the text and the format first: ``cannot read `<text>` as JSON: …``.
- `formats-reader-writer-lists-differ`: Reader and writer lists differ: `encoding` is a writer property of JSON, but `input payload json encoding="UTF-8"` is an error.
- `formats-unknown-property-message`: An unknown name MUST be an error: ``unknown writer property `bogus` for JSON; known properties are `writeAttributes`, `indent`, …`` listing the codec's properties in order.
- `formats-write-computed-properties`: The `read` and `write` functions take the properties as an object whose values may be computed (`write(x, "json", {indent: 1 == 2})`).

## 5.1.6 Character encodings and byte order marks (`formats.common.encodings`)

- `formats-csv-unrepresentable`: in CSV, plain text, URL-encoded forms and flat files it MUST be an error ("cannot write the character `€` (U+20AC) in ISO-8859-1")
- `formats-encoding-aliases`: `ISO-8859-1` (and aliases such as `latin1`, `cp819` and `ISO8859_1`), `US-ASCII`, `windows-1252`/`cp1252`, and any WHATWG label.
- `formats-invalid-input-encoding`: Input that is not valid in its encoding MUST be an error, never replaced with U+FFFD or dropped
- `formats-json-escapes-unrepresentable`: No writer loses a character the charset cannot represent: JSON, NDJSON and properties write it as `\uXXXX` escapes (a surrogate pair above U+FFFF)
- `formats-json-skips-bom`: JSON, NDJSON, properties and URL-encoded forms skip one leading UTF-8 BOM
- `formats-unknown-encoding`: An unknown name is an error ("unknown character encoding `NAME`").
- `formats-utf16-bom`: `UTF-16` (reads a BOM, big endian without one; writes a big-endian BOM before the first character, so an empty document is no bytes)
- `formats-utf16-empty`: so an empty document is no bytes

## 5.1.7 Input metadata (`formats.common.metadata`)

- `formats-input-metadata`: With a `.txt` input holding `{"a":1}`: `"{\"a\":1}" as String {encoding: "UTF-8", mediaType: "text/plain"}`.
- `formats-input-metadata-canonical`: `mediaType` the type as declared (the canonical type when an id was used)

## 5.1.8 Limits (`formats.common.limits`)

- `formats-nesting-limit`: Nesting of arrays, objects or elements deeper than 1000 levels is an `LR007` error ("the data is nested more than 1000 levels deep"), at every depth past the limit
- `formats-number-digits-limit`: A number of more than 100,000 significant digits, or beyond the other bounds of [4.6.3](../../docs/spec/dynamic.md#dyn.numbers.overflow), is an `LR007` error when the JSON, YAML or Lina reader reads it

## 5.1.9 Streaming (`formats.common.streaming`)

- `formats-streaming-same-bytes`: The bytes written MUST equal those of writing the whole array at once.

## 5.1.10 External resources (`formats.common.resources`)

- `formats-readurl-classpath-dotdot`: `readUrl` reads `classpath://` URLs from the host's classpath; a path with `..`, or one that leads out of the classpath through a link, is `LR009`.
- `formats-readurl-file-no-root`: A `file:` URL is read only when the host grants a file root (`StandardHost::file_root`, `lina run --file-root DIR`) … or no root at all is `LR009`
- skipped: The codec does not open files itself; the host supplies a resource loader (`lina_formats::ResourceLoader`), and without one the property is an `LR007` error ("the host gives no access to resources"). (the command line always has a loader; lina-formats' tests check the error)
- skipped: The file is opened inside its directory one component at a time. (the corpus holds no symbolic links or special files; the host's tests check them)

## 5.1.11 Declared input types (`formats.common.declared`)

- `formats-declared-empty-not-null`: For any other type it is `LI006` ("the value is empty, and Number does not take null").
- `formats-declared-empty-text`: **Empty text** stays empty where the declared type accepts a String. Otherwise it becomes `null` if the type takes `null` (`Number | Null`) or the field is optional (`qty?: Number`).
- `formats-declared-literal-union`: A **literal type** is met by text that reads as the literal (`"2"` for `1 | 2`, which gives the Number `2`). A **union** first looks for a member the value already belongs to, as `as` does, so a union with `String` keeps the text; otherwise the first member the text reads as wins.
- `formats-declared-not-readable`: Text that does not read as the type is `LI006` ("cannot convert String `"two"` to Number"), with a help line on how the type reads text.
- `formats-declared-open-positions`: Positions the declared type leaves open (`Any`, fields an open object type does not name) keep their text, and an input without a declared type is read as it is: Lina does not guess types.
- `formats-declared-path-in-message`: a value that does not meet it is `LI006` ([errors](../../docs/spec/errors.md#errors.catalogue)), whose message names the input, the path into the value (`payload[2].qty` for row 2, column `qty`
- `formats-declared-properties-form`: Java properties, URL-encoded forms and plain text
- `formats-declared-text-metadata`: with `type DeDate = Date {format: "dd.MM.yyyy"}` the text `24.12.2024` reads as that date, and with `Number {format: "#,##0.00"}` the text `1,250.50` reads as `1250.5`.
- `formats-declared-text-trailing-newline`: so a file holding `42` and a newline meets `Number`. A `String` keeps the line break, and a second line break is not dropped.
- `formats-declared-typed-format`: Text where a Number is declared is data typed wrongly at its source, so it stays `LI006` ("expected Number, got "3""), and the help says that the format has typed values.
- `formats-declared-xml-attribute`: **Formats that have only text** give Strings for every scalar: CSV, XML (element text and attribute values), Java properties, URL-encoded forms and plain text.

## 5.2.1 Properties (`formats.json.properties`)

- `formats-json-skipnullon`: `skipNullOn` | String | none | `"arrays"` drops null array items, `"objects"` drops entries with a null value, `"everywhere"` both.
- `formats-json-write-attributes`: `writeAttributes` | Boolean | `false` | Writes key attributes as `"@name"` members, the value as `"__text"`.

## 5.2.2 Reader (`formats.json.reader`)

- `formats-json-duplicate-selectors`: Duplicate keys are kept as repeated entries; a single-value selector (`payload.a`) gives the first, the multi-value selector (`payload.*a`) all of them
- `formats-json-empty`: An empty input is an error ("unexpected end of the input, expected a value").
- `formats-json-ffff-kept`: Every character JSON allows in a string is kept, U+FFFF included.
- `formats-json-huge-number`: A number too large for Lina's numbers (`1e999999999`) is an error that says so.
- `formats-json-reader-values`: Objects become objects (entry order and duplicate keys kept), arrays become arrays, strings strings, `true`/`false` booleans, `null` null, and numbers exact decimal numbers with their scale (`1e30` is `1E+30`, `12345678901234567890123` stays exact).
- `formats-json-strict-trailing-comma`: Commas between items and entries are required; a trailing comma, an unclosed container, a number with a leading zero (`01`) and any text after the value are errors
- `formats-json-unpaired-surrogate`: An unpaired surrogate escape (`"\ud83d"`) is an error, as is malformed UTF-8 ("the string ending here is not valid UTF-8").

## 5.2.3 Number text (`formats.json.numbers`)

- `formats-json-number-text`: With the input `[1.50, 1e30, -0]` this writes `[[1.50,1e30,-0],[1.50,1e30,-0]]`, and the script `payload` alone writes `[1.50,1e30,-0]`
- `formats-json-number-text-computed`: any computation (arithmetic, comparison, `as String`, `sum`, …) produces a number without text, even of one number (`sum([1.50])` writes `1.5`), printed canonically. … `read` keeps no text.

## 5.2.4 Writer (`formats.json.writer`)

- `formats-json-encoding-escape`: except characters the output `encoding` cannot represent, which are written as `\uXXXX` escapes of their UTF-16 units (`{a: "é€"}` in ISO-8859-1 is `{"a": "é\u20ac"}`).
- `formats-json-scalars`: Dates, times, periods, regexes (their source), keys, types (their name) and other scalars write as JSON strings of their Lina text, in their `format` metadata when they have one. Ranges write as arrays. Binaries write as Base64 text (`"aGk="`), or as upper-case hexadecimal when their metadata has `base: "16"`, so no bytes are lost. Empty arrays and objects write as `[]` and `{}`.
- `formats-json-string-escapes`: Strings escape `"`, `\`, the short escapes `\b \t \n \f \r`, and as `\uXXXX` (lower-case hex) the other C0 controls, U+007F to U+009F, U+00AD, U+0600 to U+0604, U+070F, U+17B4, U+17B5, U+200C to U+200F, U+2060 to U+206F, U+FEFF and U+FFF0 to U+FFFF. `/` and all other characters are written as they are
- `formats-json-writer-compact`: Compact output (`indent=false`) has no spaces between tokens: `{"a":1,"b":[1,2]}`.
- `formats-json-writer-keys`: Objects write `"key": value`, keys being the local name (namespaces and attributes are dropped unless `writeAttributes=true`). Duplicate keys are written repeatedly.
- `formats-json-writer-pretty`: Pretty output indents by two spaces per level. There is never a trailing newline.

## 5.3.1 Properties (`formats.xml.properties`)

- `formats-xml-double-quote-declaration`: `doubleQuoteInDeclaration` | Boolean | `false` | Use double quotes in the declaration.
- `formats-xml-nullvalueon`: `nullValueOn` | String | `"blank"` | `"blank"`: blank text is null; `"empty"`: only empty text is null and all whitespace is kept; `"none"`: nothing is null.

## 5.3.2 Reader (`formats.xml.reader`)

- `formats-xml-doctype-metadata`: A document type declaration is always checked for well-formedness and reported as the `docType` metadata of the document (`rootName`, `publicId`, `systemId`, and `internalSubset` when not blank).
- `formats-xml-encoding-name`: Malformed input in the chosen encoding is an error, and so is an encoding name that is not a letter followed by letters, digits, `.`, `_` and `-` (XML 1.0 §4.3.3).
- `formats-xml-entity-not-declared`: Without `supportDtd`, the message says whether the internal subset declares the entity ("the entity `&foo;` is declared in the DTD, but the DTD is not applied: set `supportDtd=true` to use it") or not ("the entity `&foo;` is not declared").
- `formats-xml-entity-undeclared`: or not ("the entity `&foo;` is not declared")
- `formats-xml-errors`: Malformed XML, an empty document, a second root, duplicate attributes, more than 1000 nested elements, more than 1000 attributes on an element, and an attribute longer than `maxAttributeSize` are errors.
- `formats-xml-indentation-dropped`: Under `nullValueOn="blank"`, a whitespace-only run between markup is kept only next to non-blank character data, so indentation between child elements is dropped; under `"empty"` it is kept as `__text` entries.
- `formats-xml-reader-model`: The document becomes an object with exactly one key, the root element. Every element becomes a key with the element's namespace and its attributes (in document order, values as strings; `xmlns` declarations are not attributes).
- `formats-xml-support-dtd`: Only with `supportDtd=true` are internal general entities (the first declaration wins), internal parameter entities holding complete declarations, and `ATTLIST` defaults and `#FIXED` values applied.
- `formats-xml-text-never-number`: otherwise its text, always a String, never a number; … null, under the default `nullValueOn="blank"`, when that text is empty or whitespace only (`<b/>`, `<b>  </b>`).
- `formats-xml-utf16-bom`: A UTF-8, UTF-16 or UTF-32 byte order mark decides the encoding and wins over the declaration
- `formats-xml-version`: The reader accepts `version="1.0"` and any other `1.x`, such as `1.1`, which it reads as XML 1.0, as XML 1.0 Fifth Edition requires (§2.8). Other versions are errors.
- `formats-xml-xsi-nil`: An `xsi:nil` attribute (XML Schema instance namespace) is removed from the attributes; when its value is `true` in any case, the element is null

## 5.3.3 Writing values as XML (`formats.xml.mapping`)

- `formats-xml-attribute-values`: An attribute value that is a Binary is written as Base64 text, like element content. A null attribute value is written as `"null"` unless `skipNullOn` is `"attributes"` or `"everywhere"`.
- `formats-xml-binary`: binary | base64 text with `xsi:type="xsd:base64Binary"` (declaring `xsd` and `xsi`)
- `formats-xml-nested-array`: an array item that is an array is an error ("cannot write an Array as XML text")
- `formats-xml-nil-on-null`: with `writeNilOnNull=true` null gets `xsi:nil="true"` and the `xsi` namespace declaration
- `formats-xml-second-root`: a second key is an error ("cannot write a second root element `<b>`: an XML document has one root"), a non-object root an error.
- `formats-xml-text-entry`: An entry named `__text` (without namespace) writes its value as content of the enclosing element: text for scalars, children for objects, each item for arrays; an empty `__text` value is written as an element named `__text`. Under `defaultNamespace`, `__text` is an ordinary element.
- `formats-xml-values`: array | one element per item, each with the key's attributes; `[]` is one empty element … null, `""` | an empty element … binary | base64 text with `xsi:type="xsd:base64Binary"` (declaring `xsd` and `xsi`) … other scalar | its Lina text (`1E+30`, `2020-01-02`)

## 5.3.4 Writer layout and escaping (`formats.xml.writer`)

- `formats-xml-bound-by-attribute`: An attribute `xmlns:p` (without namespace) is written as given and binds `p` for its element and the descendants.
- `formats-xml-cr-default`: Text escapes `\r` too, since a reader turns a raw `\r` (or `\r\n`) in text into a line feed
- `formats-xml-cr-raw`: `escapeCR=false` writes it raw
- `formats-xml-declaration`: The declaration is `<?xml version='1.0' encoding='UTF-8'?>` with single quotes, followed by a newline, with `indent=false` too (`<?xml version='1.0' encoding='UTF-8'?>\n<a><b>1</b></a>`). There is no trailing newline after the root.
- `formats-xml-escape-gt-cr`: `>` everywhere with `escapeGT=true` … Text escapes `\r` too
- `formats-xml-escaping`: Text and attribute values escape by one rule, whatever the encoding: `&` and `<` always; `>` everywhere with `escapeGT=true`, and otherwise in text at its start or after `]` (so `]]>` never appears); U+007F to U+009F and every character the output encoding cannot represent as character references (`&#x85;`, `&#x141;`). … Attribute values also escape `"`, tab, newline and `\r`
- `formats-xml-invalid-name`: Names that are not XML names … are errors that give the data path of the key (`.user."a b"`, `.r.@"a b"`).
- `formats-xml-mixed-no-indent`: An element with mixed content (a `__text` entry next to child elements) is written without any indentation inside it, since indentation would add text to it: `<p>a <b>x</b> z</p>`.
- `formats-xml-namespaces`: Namespaces are declared on the first element that needs them, reusing the most recent prefix bound to the URI; unprefixed keys in a default namespace declare `xmlns`, and a key without namespace inside a default namespace gets `xmlns=""`.
- `formats-xml-unbound-prefix`: A `prefix:local` name without a namespace MUST use a bound prefix … otherwise it is an error ("cannot write `soap:Envelope` as an XML element: the prefix `soap` is not bound to a namespace; …").

## 5.4.1 Properties (`formats.csv.properties`)

- `formats-csv-ignore-empty-line`: `ignoreEmptyLine` | Boolean | `true` | Skip lines made only of characters up to U+0020 (an empty line, or one of spaces and control characters).
- `formats-csv-neutralize`: A String value or header name that starts with `=`, `+`, `-`, `@`, a tab or a carriage return is written with a leading `'`, so spreadsheets show it as text instead of running it as a formula (CSV injection). Numbers are written as they are.
- `formats-csv-reject-duplicate-headers`: A header that names a column twice is an `LR007` error ("the header `id` appears in both column 1 and column 3, and `rejectDuplicateHeaders` is true", data path `payload[0].id`) instead of objects with the key twice.

## 5.4.2 Reader (`formats.csv.reader`)

- `formats-csv-escape`: By default there is no escape character (RFC 4180), so a backslash is an ordinary character. With an `escape` character, it makes the next character literal when that is the separator, the quote, the escape itself, `\n` or `\r`; before anything else it stays.
- `formats-csv-filled-fields-missing-last`: real files fill far fewer, so a file whose rows all lack their last field reads at any length
- `formats-csv-filled-fields-wide-header`: while a wide header over many short rows, which fills hundreds of fields per byte, fails early instead of reading in time and memory quadratic in the input ("short records are filled with more than 1000000 empty fields, the most 6230 bytes of input allow (1000000, or 4 per byte); set `maxFilledFields` to a higher limit, or to -1 for no limit", at the row that passes the limit)
- `formats-csv-header-false`: With `header=false` every field is named `column_<index>`, and the first row's fields are the columns that shorter rows are filled up to.
- `formats-csv-invalid-utf8`: Input that is not valid in the encoding is an error at its byte offset ("the input is not valid UTF-8 (offset 4)").
- `formats-csv-line-numbers`: `headerLineNumber=n` skips `n - 1` lines before the header; records then start on line `bodyStartLineNumber=m`, or right after the header when the header ends past line `m - 1`
- `formats-csv-max-filled-fields`: `maxFilledFields=n` sets the limit to n instead ("short records are filled with more than 2 empty fields, the limit set by `maxFilledFields`; set it higher, or to -1 for no limit")
- `formats-csv-padding`: Characters up to U+0020 before an opening quote are dropped.
- `formats-csv-quote-rules`: Text after the closing quote, up to the next separator or line break, is kept after the quoted text (`"a"b` is `ab`). The end of the input inside a quoted field is an error ("the quoted field that starts on line 3 is not closed: the input ends inside it").
- `formats-csv-reader-example`: Keys come from the header record; duplicate and empty names are kept. Every row has a key for every column of the header: a shorter row gets the missing fields as empty strings … Fields beyond the header are named `column_<index>` (0-based).
- `formats-csv-record-ends`: A record ends at `\n`, `\r` or `\r\n` outside quotes, or at the end of the input. A line break at the very end starts no further record.
- `formats-csv-separator-checks`: The quote, escape and separator characters MUST differ, and none may be a line break; otherwise reading and writing fail.
- `formats-csv-unclosed-quote`: The end of the input inside a quoted field is an error ("the quoted field that starts on line 3 is not closed: the input ends inside it").
- `formats-csv-utf16-bom`: A leading BOM that fits `encoding` … is dropped and chooses the encoding, so a UTF-16 file reads without a property.

## 5.4.3 Writer (`formats.csv.writer`)

- `formats-csv-bom-field`: The first field of the output (the first header name, or with `header=false` the first record's first value) is quoted when it starts with U+FEFF, since the reader drops a leading U+FEFF as a BOM
- `formats-csv-escape-writer`: With an `escape` character (other than the quote), values are not quoted for their content: the escape is put before every separator, quote, escape character, `\n` and `\r`
- `formats-csv-field-errors`: Null is an empty field; other scalars use their `as String` text (numbers canonically, temporal values in their `format` metadata), and a Binary its Base64 text (hexadecimal with `base: "16"`), as in JSON. Arrays, objects, ranges and functions are errors ("cannot write an Array as a CSV field").
- `formats-csv-field-scalars`: Null is an empty field; other scalars use their `as String` text (numbers canonically, temporal values in their `format` metadata), and a Binary its Base64 text (hexadecimal with `base: "16"`), as in JSON.
- `formats-csv-no-quote-error`: Without a quote and an escape character, a value holding the separator or a line break is an error.
- `formats-csv-quote-values`: With `quoteValues=true` every value, empty and null included, is quoted.
- `formats-csv-writer-bad-root`: Other roots are errors ("cannot write a Number as CSV: expected an Array of Objects or an Object").
- `formats-csv-writer-columns`: The columns are the keys (local names) of the first record, in order; a key the record has twice is two columns. … the n-th occurrence of a key goes in the n-th column of that name, a column the record has no key for is an empty field (`""` with `quoteValues`)
- `formats-csv-writer-not-a-column`: a key that is not a column MUST be an error ("the record has the key `c`, which is not a column; the columns come from the first record: `a`, `b`", data path `[1].c`).
- `formats-csv-writer-roots`: The root MUST be an array of objects, or one object (a single record); an empty array writes nothing, and an empty object writes an empty line for its header and one for its record (one line with `header=false`).

## 5.5.2 Reader (`formats.yaml.reader`)

- `formats-yaml-alias-bomb`: so alias bombs fail early ("aliases expand to more than 1000000 nodes, the limit set by `maxEntityCount`")
- `formats-yaml-documents`: A stream with one document reads as that document; with several, as an array of them with the metadata `documents: true`.
- `formats-yaml-empty-null`: An empty stream, or one with only comments and `...` document end markers, is null.
- `formats-yaml-inf-nan`: `[-+]?(.inf\|.Inf\|.INF)`, `.nan`, `.NaN`, `.NAN` | an `LR007` error: Lina numbers have no infinity or NaN, and the value is never replaced by null
- `formats-yaml-keys`: Mapping keys are the scalar's text (`1: x` has key `"1"`) … duplicate keys are an error ("duplicate key `a`").
- `formats-yaml-merge-key`: A plain, untagged `<<` key is a merge key: … except keys the mapping has itself or an earlier merged mapping gave (`x: {<<: *base, b: 9}` keeps its own `b`). … A quoted `"<<"` is an ordinary key.
- `formats-yaml-reader-scalars`: Untagged plain scalars are typed
- `formats-yaml-tags`: Quoted and block scalars are strings; `'it''s'` reads as `it's`. The tags `!!str`, `!!int` and `!!float` … `!!bool`, `!!null`, `!!timestamp` (validated, kept as a string) and `!` are interpreted; every other tag is ignored.

## 5.5.3 Writer (`formats.yaml.writer`)

- `formats-yaml-escapes`: Only control characters (but tab and line feed), DEL, U+0080 to U+009F, U+2028, U+2029, U+FEFF, U+FFFE and U+FFFF, and characters the output `encoding` cannot represent, are escaped, as `\xXX`, `\uXXXX` or `\UXXXXXXXX` in a double-quoted string.
- `formats-yaml-long-key`: A key whose written form is longer than 1024 characters, the limit YAML sets for implicit keys, is an explicit key: `? key` on one line and `: value` on the next, at the same indentation.
- `formats-yaml-writer-block`: literal block scalars (`|-`, or `|` when the string ends with a line break) when they contain line breaks and nothing that needs escaping
- `formats-yaml-writer-nested`: A non-empty collection under a key starts on the next line, two spaces deeper; one in an array starts on the dash's line (`- a: 1`, `- - 1`), with its other entries two spaces deeper.
- `formats-yaml-writer-quoting`: A single-line string is double-quoted when it … is empty, or reads as null, a boolean or a number in plain form … is `<<` … starts with an indicator … starts or ends with a space, or holds a tab

## 5.6.2 Reader (`formats.text.reader`)

- `formats-text-reader`: The input becomes one String: the bytes decoded in `encoding` (default UTF-8). … Input that is not valid in the encoding is an error at its byte offset ("the input is not valid UTF-8 (offset 3)"); nothing is dropped or replaced.

## 5.6.3 Writer (`formats.text.writer`)

- `formats-text-writer`: Scalars are written as their `as String` text (temporal values in their `format` metadata; a zone with offset zero as `Z`), regexes as their source, null as nothing (zero bytes). A binary is written as its bytes, which MUST be valid UTF-8 text ([5.1.6](../../docs/spec/formats.md#formats.common.encodings)), or as base64 or upper-case hex when its metadata has `base: "64"` or `base: "16"`.
- `formats-text-writer-array`: Arrays, objects, ranges and functions are errors ("cannot write an Array as text").

## 5.7.2 Reader and writer (`formats.binary.mapping`)

- `formats-binary-mapping`: The reader returns the input bytes unchanged as one Binary. The writer writes a Binary as its bytes and a String as its UTF-8 bytes.
- `formats-binary-number`: Every other value, a Number included, is an error ("cannot convert Number `300` to Binary").
- `formats-binary-reader`: The reader returns the input bytes unchanged as one Binary.

## 5.8.1 Properties (`formats.urlencoded.properties`)

- `formats-urlencoded-encodings`: `encoding` never changes the form text, which is ASCII on output: the escapes of `é` are `%C3%A9` in UTF-8, `%E9` in ISO-8859-1 and `%00%E9` in UTF-16.

## 5.8.2 Reader (`formats.urlencoded.reader`)

- `formats-urlencoded-bad-escape`: A `%` without two hexadecimal digits after it, and escaped bytes that are not valid in the charset (`%e9` in UTF-8), are errors that give their byte offset ("invalid escape: the escaped bytes are not UTF-8 (offset 6)").
- `formats-urlencoded-reader`: `a=1&b=x+y%20z&a=2&flag&&e=` reads as `{"a":"1","b":"x y z","a":"2","flag":null,"e":""}`: the empty piece between `&&` is skipped.

## 5.8.3 Writer (`formats.urlencoded.writer`)

- `formats-urlencoded-nested`: objects and nested arrays are errors
- `formats-urlencoded-writer`: In keys and values ASCII letters, digits and `.-*_` stay, a space becomes `+`, and every other character becomes `%XX` escapes (upper-case hex) of its bytes in `encoding`

## 5.9.2 Reader (`formats.properties.reader`)

- `formats-properties-reader`: `#` and `!` start comment lines; a key ends at the first unescaped `=`, `:` or whitespace; a backslash at the end of a line continues it on the next, whose leading whitespace is dropped; `\uXXXX`, `\t`, `\n`, `\r` and `\f` are escapes … All values are strings; a repeated key keeps its last value. … Keys come out in the order of the file; a repeated key keeps the place of its first occurrence.

## 5.9.3 Writer (`formats.properties.writer`)

- `formats-properties-nested`: The value MUST be an object of scalars (nested objects are errors).
- `formats-properties-writer`: The output is one `key=value` line per key, in the object's order, the last value winning for repeated keys, each ended by `\n`, and nothing else … `=`, `:`, `#`, `!`, `\`, tab, line breaks, form feed and space in keys, and a leading space in values, are escaped with a backslash

## 5.10.1 Properties (`formats.multipart.properties`)

- skipped: Without it one is generated that occurs in no part. (a generated boundary is random)

## 5.10.2 Reader (`formats.multipart.reader`)

- `formats-multipart-no-closing`: A body without a closing boundary line, or that ends inside a part's headers, is an error ("the multipart body has no closing boundary: part 1 runs to the end of the input without a line `--B--`").
- `formats-multipart-quoted-parameters`: a `;` inside quotes is part of the value
- `formats-multipart-reader`: A part is named by the `name` parameter of its Content-Disposition header (header names match in any case), or `part<index>`. … A header named exactly `Content-Disposition` becomes an object of its non-empty parameters followed by `subtype` (`form-data`).

## 5.10.3 Writer (`formats.multipart.writer`)

- `formats-multipart-boundary-in-body`: when a part's headers or content hold a line that starts with `--` and the `boundary` property, writing fails ("the boundary `B` occurs in the part `t`, so the body would not read back; …")
- `formats-multipart-no-parts`: Parts without `content` are skipped; no remaining part is an error.
- `formats-multipart-writer`: For `form-data`, a `Content-Disposition: form-data; name="<part key>"` header is added when the part has none

## 5.11.2 Writer (`formats.lina.writer`)

- `formats-lina-max-collection-size`: With `maxCollectionSize`, a cut range is written as the array of its first items.
- `formats-lina-writer`: Keys are bare when they are ASCII identifiers starting with a letter and not reserved words (`"if"` is quoted). Strings use double quotes and escape `"`, `\`, `$`, the usual control escapes
- `formats-lina-writer-function`: A Function has no literal form: writing one is an error ("cannot write a Function as Lina: a function has no literal form").
- `formats-lina-writer-metadata`: Metadata follows a value as `as Type {key: value, …}` unless `ignoreSchema=true`. Binaries are written as `"<base64>" as Binary {base: "64"}`, or in upper-case hexadecimal with `base: "16"` when their metadata says so
- `formats-lina-writer-type-error`: a type that is not one of the built-in types a bare name denotes (`Array<Number>`, a union, a declared type) has no literal form and is an error ("cannot write the type `Array` as Lina: …").

## 5.11.3 Reader (`formats.lina.reader`)

- `formats-lina-reader`: Lina reads only the literal subset its writer produces … strings (an unknown escape such as `\q` keeps its backslash; an unescaped `$` interpolation is an error) … Any other expression (`{a: 1 + 2}`) is an error.
- `formats-lina-reader-bom`: The input MUST be UTF-8 without a BOM.
- `formats-lina-reader-forms`: an optional header (`%lina 0.1`, `ns` lines, `---`); objects (bare, quoted and `prefix#name` keys, attributes `@(…)`, repeated keys); arrays; … exact numbers; `true`, `false`, `null`; integer ranges `1 to 5`; regexes; type names; temporal literals between bars, including zone names such as `|Europe/Paris|`; `value as Type` with an optional schema object, which becomes the value's metadata; `value <~ {…}`; comments and parentheses.

## 5.12.2 Reader (`formats.ndjson.reader`)

- `formats-ndjson-bad-line`: An error reports the line number of the failing line.
- `formats-ndjson-reader`: It is split at `\n`; a trailing `\r` is removed from each line; blank lines are skipped. Every other line is read as one JSON document in strict mode ([5.2.2](../../docs/spec/formats.md#formats.json.reader)), and the result is an array of these values. An error reports the line number of the failing line. Numbers keep no source text.

## 5.12.3 Writer (`formats.ndjson.writer`)

- `formats-ndjson-writer`: Each item of an array is written as compact JSON, exactly as `output application/json indent=false` writes it, followed by `\n`; an empty array writes nothing. Any other value is written as a single line.

## 5.13 Flat files (`formats.flatfile`)

- `formats-flatfile-no-schema`: reading or writing without one is an error ("the property `schemaPath` is required").

## 5.13.2 Schemas (`formats.flatfile.schema`)

- `formats-flatfile-example`: With this schema, `00042Ann       00001250` reads as `{id: 42, customer: "Ann", total: 12.5}`.

## 5.13.3 COBOL copybooks (`formats.flatfile.copybook`)

- `formats-flatfile-copybook-form`: A copybook is UTF-8 text, read as a schema of form `COPYBOOK`.

## 5.13.4 Reader (`formats.flatfile.reader`)

- `formats-flatfile-binary-never-missing`: A `Binary` or `Bytes` field is never missing, since every byte pattern is a value (all NUL is the number 0)
- `formats-flatfile-measured-in-bytes`: Records are measured in bytes when the encoding is a single-byte charset

## 5.13.5 Writer (`formats.flatfile.writer`)

- `formats-flatfile-writer-shapes`: The writer takes the shapes the reader produces

## 5.13.6 Streaming (`formats.flatfile.streaming`)

- skipped: Without a structure, [`read_records`](../../docs/spec/formats.md#formats.common.streaming) yields the records one at a time (a host API; the flat file codec is checked by tests/formats)

## 5.14 Excel (`formats.excel`)

- `formats-excel-xls-not-supported`: the older binary `.xls` format is not supported

## 5.14.2 Reader (`formats.excel.reader`)

- `formats-excel-every-row-every-column`: Every row has an entry for every column of the table, so all rows have the same keys

## 5.15 Avro (`formats.avro`)

- `formats-avro-mime-names`: MIME type `application/avro`, aliases `avro/binary`, `application/x-avro-binary`, id `avro`, extension `avro`

## 5.15.3 Writer (`formats.avro.writer`)

- `formats-avro-time-unit`: a time or timestamp finer than its type's unit (`10:00:00.0001` for a `time-millis`)

## 5.16 Protobuf (`formats.protobuf`)

- `formats-protobuf-one-message`: The input or output is one message in the Protobuf binary wire format.

## 6 Errors (`errors`)

- skipped: Codes are defined in `crates/lina-runtime/src/error.rs` (runtime kinds) (describes the implementation)

## 6.1 Code families (`errors.families`)

- `errors-first-error-per-file`: Compilation reports the first error of each file, and MAY report several warnings.
- `errors-warnings-do-not-change-result`: Warnings never change the result or the exit code. In particular, `LC017` is a warning in untyped code and an error in typed code or under `--strict`
- skipped: A code MUST keep its meaning across releases ([stability](../../docs/stability.md)). Message texts MAY change in any release; hosts and tests SHOULD match on codes, not on messages. (a promise about releases)

## 6.2 Runtime error kinds (`errors.kinds`)

- `errors-default-not-division`: `default` replaces a failed coercion or a failure on a `null` value, but not, for example, a division by zero (`(1/0) default 5` fails with `LR003`).
- `errors-default-not-user`: `LR006` | user (`fail`, `failIf`) | yes | no
- `errors-default-replaces-null-caused`: `LR001` | type | yes | only when a `null` operand caused it
- `errors-limit-ends-run`: `LR010`, `LR011` and `LR099` MUST end the run whatever the script does.
- `errors-timeout`: `LR011` | cancelled | no | no
- `errors-try-catches-catchable`: `LR001` | type | yes … `LR002` | coercion | yes | yes … `LR003` | arithmetic | yes … `LR004` | unresolved reference | yes … `LR005` | missing value | yes … `LR006` | user (`fail`, `failIf`) | yes

## 6.3 Diagnostics (`errors.diagnostics`)

- skipped: A diagnostic carries the code, the severity, a message, and, when known, the source file, line and column (1-based, in characters), an optional help text and a data path. (command-line output, which crates/lina-cli/tests/cli.rs checks; the corpus records the code and the first line of the message)
- skipped: A host that catches a panic reports `LI099` and MUST stay usable. (a host's behaviour, which the hosts' tests check)

## 6.4 Exit codes (`errors.exit`)

- skipped: `lina run`, `lina eval` and `lina check` map the most severe diagnostic to an exit code (exit codes, which crates/lina-cli/tests/cli.rs checks)

## 6.5 Catalogue (`errors.catalogue`)

- skipped: The catalogue of all codes is [docs/error-codes.md](../../docs/error-codes.md). It is normative and part of this specification. (`xtask error-codes` checks the catalogue against the sources and the corpus)
