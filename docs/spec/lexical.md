# 1 Lexical structure <a id="lex"></a>

This chapter defines how source text is split into tokens: whitespace and comments, names, keywords, literals and punctuation. Lina source (`.lina`, `%lina 0.1`) is tokenized by `crates/lina-lexer/src/lib.rs`, which produces the whole token stream up front, including whitespace, newline and comment tokens, so that the concrete syntax tree is lossless. The lexer reports problems as syntax errors, `LP001` ([errors](errors.md#errors.catalogue)); literals that are well formed but cannot be represented are reported by the compiler (`LC004`, `LC005`, `LC006`).

Source text is UTF-8. Outside string literals and comments, only ASCII is allowed: any other character outside a string or comment MUST be reported as an error ("unexpected character").

## 1.1 Whitespace and line breaks <a id="lex.whitespace"></a>

Space and horizontal tab are whitespace. A line feed, a carriage return, or a carriage return followed by a line feed is one newline token. A byte order mark (U+FEFF) at the very start of a file is ignored; anywhere else it is an error. Form feed and other control characters are errors, which name the character by its code point (`unexpected character U+000C`).

Newlines are significant only in the header ([2.1](syntax.md#syntax.header)):

- The format text after `output`, after the name or `format` in `input` declarations, and after `format` in `schema` declarations, runs to the end of the line.
- The value of a `var` declaration ends at a line break only when the next non-blank line starts another declaration (`export`, `%lina`, `output`, `input`, `type`, `schema`, `import`, `var`, `annotation`, or an annotation `@`) or the `---` separator. Any other line continues the value.

Everywhere else a newline is whitespace. Note that this also lets a postfix form continue on the next line: in a `var` value, `f` followed by a line `(2)` is the call `f(2)`.

<!-- test -->
```lina
var total = 1 +
  2
---
[total, total * 2]
```

```json
[3, 6]
```

## 1.2 Comments <a id="lex.comments"></a>

There are two comment forms:

- A line comment starts with `//` and runs to the end of the line.
- A block comment starts with `/*` and ends at the first following `*/`. Block comments do not nest: in `/* a /* b */ c */` the comment ends after `b`, and `c */` is source text.

A block comment without a closing `*/` MUST be reported as an error. Comments are not recognized inside string literals. `//` always starts a comment, so the empty regex cannot be written.

Comments are kept as trivia tokens, and `lina fmt` preserves them.

<!-- test -->
```lina
%lina 0.1
// a line comment
---
1 /* a block comment */ + 2
```

```json
3
```

## 1.3 Identifiers <a id="lex.identifiers"></a>

An identifier starts with an ASCII letter or `_` and continues with ASCII letters, digits and `_`:

```ebnf
identifier = ( letter | "_" ) { letter | digit | "_" } ;
letter     = "A" … "Z" | "a" … "z" ;
digit      = "0" … "9" ;
```

Identifiers are case-sensitive. Letters outside ASCII are not identifier characters; a key such as `über` MUST be quoted (`"über": 1`).

- An identifier MAY start with `_`. The identifier `_` alone is the wildcard in a pattern ([2.5](syntax.md#syntax.patterns)).
- `$`, `$$` and `$$$` are tokens: the parameters of an implicit lambda ([2.2.1](syntax.md#syntax.lina.grammar)), and the value a filter selector, a `match` arm or an `update` case binds. The lexer takes at most three `$` at a time.
- Qualified type and schema names join identifiers with `.`: `Lib.Item`. A name of a module joins identifiers with `::`: `Strings::camelize`, `lina::core::Strings::camelize`, `Strings::Pair`.
- Selectors accept `ns#name` and `#name` (the default namespace), and `.@name` for attributes ([2.4](syntax.md#syntax.selectors)). Object keys have no attribute or namespace syntax.

## 1.4 Keywords <a id="lex.keywords"></a>

These 21 words are keyword tokens:

```text
as       default  else     export   false    filter   flatMap
from     groupBy  if       import   input    map      match
null     orderBy  output   true     type     var      with
```

A keyword is reserved only where an expression or declaration can start. Any keyword MAY be used as an object key, a selector name, an object type field, an object pattern field or an update path segment: `{ if: 1, map: 2 }`, `payload.type` and `x with { type: 1 }` are valid. Where an expression starts, `map`, `flatMap`, `filter`, `groupBy` and `orderBy` followed by `(` call the function of that name: `map(xs, (x) -> x + 1)` is `xs map (x) -> x + 1`.

These identifiers have a meaning in a certain position and are otherwise ordinary names:

| Word | Meaning when |
| --- | --- |
| `schema`, `format` | in the header ([2.1](syntax.md#syntax.header)) |
| `annotation` | at the start of a header line, followed by a name and `(` or a line break: an annotation declaration ([2.1](syntax.md#syntax.header)) |
| `some`, `every`, `find`, `takeWhile`, `dropWhile`, `distinctBy`, `mapObject`, `filterObject` | after an operand: a transform operator, like the keywords `map`, `flatMap`, `filter`, `groupBy`, `orderBy` |
| `to` | after an operand: the range operator, `1 to 3` ([4.2.4](dynamic.md#dyn.values.range)) |
| `_` | as a pattern: the wildcard |
| `do` | where an operand starts and `{` follows: a block with local declarations ([2.2.1](syntax.md#syntax.lina.grammar)) |
| `is` | after an operand and before a type (an upper-case name, `module.Type` or `module::Type`, a literal, `null`, `{` or `(`): the type test |
| `matches` | in a `match` arm, followed by a regex |

The keywords `with` and `match` also name functions: after an operand and before anything but `{`, they call the function of that name infix (`text replace /a/ with "b"`, `"abc" match /b/`). A `match` at the start of a line still starts a match expression, and `match (x) {` after an operand is not a call.

`and`, `or`, `not`, `case`, `fun`, `unless`, `using` and `update` are not keywords. A parse error next to one of the first seven used as a keyword, and an unresolved reference to one, comes with help that names the Lina spelling, such as `a && b` for `a and b`.

<!-- test -->
```lina
output application/json
---
{ if: 1, map: 2, type: 3 }.map
```

```json
2
```

## 1.5 String literals <a id="lex.literals.string"></a>

A string is delimited by `"`, `'` or `` ` ``. Double- and single-quoted strings MUST NOT contain a raw line break; a line break before the closing quote makes the string unterminated. Backtick strings MAY span lines.

Escapes are `\n`, `\r`, `\t`, `\b`, `\f`, `\\`, `\"`, `\'`, `` \` ``, `\$`, `\/` and `\uXXXX` with exactly four hex digits. Each of the quote escapes works in every style. A `\uXXXX` high surrogate followed by a `\uXXXX` low surrogate is joined into one character. Any other escape, a backslash before a line break in a backtick string, and `\u` without four hex digits, MUST be reported as an error.

Interpolation works the same in every quote style: an unescaped `$` starts `$(expr)`, `$name` (a name that starts with an ASCII letter) or `$`, `$$`, `$$$`; `$$(` and `$$$(` are errors. The expression of `$(…)` is a Lina expression; its closing `)` is found by bracket matching, skipping nested strings. A string key that interpolates is a computed key: `{ "k$(i)": 1 }`.

Backtick strings are also templates: `${expr}` inserts the value of a Lina expression. The expression ends at the `}` that matches the opening brace, skipping braces inside nested quoted strings and nested templates. Templates MAY be nested: a backtick inside `${…}` starts an inner template. `$(expr)` and `$name` work in backtick strings too. In a double- or single-quoted string, `${` is not a template: it is `$` followed by the text `{`.

A literal dollar sign MUST be escaped in every quote style: `"cost \$5"` is the text `cost $5`, and `` `\${x}` `` the text `${x}`. An unescaped `$` that is not part of `$(…)`, `${…}` or `$name` is the implicit parameter; outside an implicit lambda it is a compile error (`LC003`, whose help names `\$`).

<!-- test -->
```lina
%lina 0.1
var name = "Ada"
---
["Hi $name, $(sizeOf(name)) letters, cost \$5", `Hi ${name}`]
```

```json
["Hi Ada, 3 letters, cost $5", "Hi Ada"]
```

<!-- test -->
```lina
var n = 2
---
["A", 'single', `outer ${`inner ${1 + 1}`}`, `\${x}`, "\$(x)", "n=$n", "$(n + 1)!", `$n and ${n}`, [1] map "#$$:$"]
```

```json
["A", "single", "outer inner 2", "${x}", "$(x)", "n=2", "3!", "2 and 2", ["#0:1"]]
```

## 1.6 Number literals <a id="lex.literals.number"></a>

A number literal is a decimal written in base 10. There are no hex, octal or binary forms, no digit separators, and no leading `.`. The value of a literal is the exact decimal it spells, of any size ([4](dynamic.md#dyn)); a literal whose value cannot be represented (an exponent that is too large) MUST be reported as `LC004`.

```ebnf
number   = digit { digit } [ "." digit { digit } ] [ exponent ] ;
exponent = ( "e" | "E" ) [ "+" | "-" ] digit { digit } ;
```

An exponent is taken only when digits follow: `1.5e3` is one literal, `1e` is `1` followed by the name `e`. A literal with an exponent prints in scientific notation, so `1e3` prints as `1E+3`, until arithmetic gives a new value. Leading zeros are allowed (`007` is `7`). A minus sign is always the prefix operator ([2.3](syntax.md#syntax.prec)).

<!-- test -->
```lina
---
[007, 1.50, 123456789012345678901234567890 + 1]
```

```json
[7, 1.5, 123456789012345678901234567891]
```

<!-- test -->
```lina
---
[1.5e3, 1e3 + 1, 2.5E-1]
```

```json
[1.5E+3, 1001, 0.25]
```

## 1.7 Regex literals <a id="lex.literals.regex"></a>

Where an operand can start, a `/` starts a regex literal; after an operand it is the division operator, so `4 / 2` divides and `xs splitBy /,/` passes a regex.

The lexer decides from the tokens before the `/`: a `/` after a number, a string, a regex, a temporal literal, `$`, `)`, `]`, `}` or a selector's name divides (the name directly follows `.*`, `.@`, `.^` and `.#`, so in `x.* replace /a/` the word after the space is a function, not a name); a `/` at the start, after an operator, an opening bracket, `,`, `:`, `=`, `->`, `else`, `matches` or the condition of an `if` expression, `if (…)`, starts a regex. After the condition of a guard or of a conditional item, which follows an operand (`n if (n + 1) / 2 > 3`, `[(x) if (c) / 2]`), it divides. After a run of words, such as `a contains b / 2` or `text replace /a/`, the words alternate between operands and functions called infix, counted from the token before the run: a `/` after a function's name starts a regex, one after an operand divides. On an `output` or `input` line, in the format text of `schema … format`, and in an `ns` line, `/` is plain text. These are declaration lines, in the header and in a `do` block before its `---`; elsewhere a line that starts with `input`, `output`, `schema` or `ns` is an expression like any other, so `{ input: text splitBy /,/ }` passes a regex.

The literal runs to the next `/` that is not preceded by a backslash:

- `\/` stands for `/` and is the only escape the lexer interprets.
- Every other backslash is passed to the regex engine with the following character. Because of this, a pattern cannot end in a backslash: `/\\/` is unterminated.
- There are no flags after the closing `/`; `/abc/i` is the regex `abc` followed by the name `i`. Use inline flags such as `(?i)abc`.
- An unterminated regex MUST be reported as an error. A regex literal ends at the end of its line.

The pattern uses the common Perl-style regex syntax. Lina also accepts these constructs and translates them for the `regex` crate: the POSIX classes `\p{Alpha}`, `\p{Digit}`, `\p{Alnum}`, `\p{Upper}`, `\p{Lower}`, `\p{Punct}`, `\p{Space}`, `\p{XDigit}`, `\p{ASCII}`, `\p{javaLowerCase}`, `\p{javaUpperCase}`, the quoting `\Q…\E`, and `\h`.

Regex literals are compiled before the script runs. A pattern runs on the `regex` crate, whose matching time is linear in the input, whenever that crate accepts it. Patterns that need backtracking run on a backtracking engine (`fancy-regex`) instead: backreferences (`\1`, `\k<name>`), lookahead and lookbehind (`(?=…)`, `(?!…)`, `(?<=…)`, `(?<!…)`, lookbehind also of bounded variable width), `\G`, atomic groups (`(?>…)`) and possessive quantifiers (`a*+`, `a++`, `a?+`, `a{2,3}+`). One search of such a pattern may take at most 1,000,000 backtracking steps; a search that needs more fails at run time with `LR012`, which scripts can catch ([4.2.5](dynamic.md#dyn.values.other)). A pattern that neither engine accepts MUST be reported as `LC006`.

Successive matches are found from left to right, `\G` matches where the previous match ended, and `matches` needs the whole text to match ([4.2.5](dynamic.md#dyn.values.other)).

<!-- test -->
```lina
{ digits: "a1b22" scan /\d+/, repeated: "abab" matches /(ab)\1/, groups: "AT611904" splitBy /(?<=\G.{4})/ }
```

```json
{ "digits": [["1"], ["22"]], "repeated": true, "groups": ["AT61", "1904"] }
```

## 1.8 Temporal literals <a id="lex.literals.temporal"></a>

The lexer starts a temporal literal where an operand starts (decided as for regex literals, [1.7](#lex.literals.regex)) and a digit, `P`, `Z`, `+` or `-` directly follows the `|`, with another `|` later on the same line; elsewhere `|` separates the members of a union type (`Array<String> | Null`), and `||` is always the logical or. The text between the bars MUST have one of these forms, which determine the value's type:

| Form | Type | Example |
| --- | --- | --- |
| `yyyy-MM-dd` | `Date` | `\|2024-02-29\|` |
| `yyyy-MM-ddTHH:mm[:ss[.f…]]` | `LocalDateTime` | `\|2024-01-01T10:00\|` |
| `yyyy-MM-ddTHH:mm[:ss[.f…]]` + zone | `DateTime` | `\|2024-01-01T10:00:00Z\|` |
| `HH:mm[:ss[.f…]]` | `LocalTime` | `\|10:00\|` |
| `HH:mm[:ss[.f…]]` + zone | `Time` | `\|10:00:00+02:00\|` |
| zone | `TimeZone` | `\|Z\|`, `\|-05:00\|` |
| `P[nY][nM][nW][nD][T[nH][nM][n[.n]S]]` | `Period` | `\|P1Y2M3D\|`, `\|P2W\|`, `\|PT1H30M\|`, `\|PT1.5S\|`, `\|P1MT2H\|` |

A zone is `Z` or `+HH:mm` / `-HH:mm`. The fraction of seconds has one or more digits. In a period, each number MAY be negative (`|P-1Y|`, `|PT-45M|`), the whole period MAY be negated (`|-P1D|`), at least one component MUST be present, and the components MUST appear in the order `Y`, `M`, `W`, `D`, then `T` and `H`, `M`, `S`: every ISO 8601 period and duration in designator form is accepted, such as `|P1W|` (7 days), `|P1MT2H|` and `|P1Y2M3DT4H5M6S|`. Days next to a time part count as 24 hours when the period has no years or months (`|P1DT2H|` is `|PT26H|`). Years or months with a time part make a period with both parts, whose days stay calendar days: `|P1M1DT2H|` keeps its day and is not `|P1MT26H|`.

Field values MUST be valid: the month is 1 to 12, the day exists in that month (leap years count, so `|2024-02-29|` is valid and `|2023-02-29|` is not), the hour is 0 to 23 (`|24:00|` is rejected), minutes and seconds are 0 to 59, and an offset is at most 18:00. Region-based zones are not literal forms: `|Europe/Berlin|` and `|2020-01-01T00:00:00Z[Europe/Berlin]|` are rejected; use a string with a coercion instead.

An invalid temporal literal MUST be rejected before the script runs. The parser checks the forms and field ranges above (`lina_tree::temporal`) and report `LP001`; a literal that passes those checks but still cannot be built is reported as `LC005`.

A date with an offset and no time, `|2024-01-01+01:00|` or `|2024-01-01Z|`, is the Date `2024-01-01`; the offset is dropped (`dates/date-literal-with-offset`).

<!-- test -->
```lina
[typeOf(|2024-01-01|), typeOf(|10:00Z|), typeOf(|P1DT2H|)]
```

```json
["Date", "Time", "Period"]
```

<!-- test -->
```lina
---
[typeOf(|2024-01-01|), typeOf(|10:00:00Z|), typeOf(|P1DT2H|), typeOf(|+02:00|), |2024-01-31| + |P1M|]
```

```json
["Date", "Time", "Period", "TimeZone", "2024-02-29"]
```

## 1.9 Operators and punctuation <a id="lex.operators"></a>

The lexer takes the longest match: `---` is always the separator (never `--` followed by `-`), `==` is never two `=`, and `->` is never `-` followed by `>`.

| Tokens | Use |
| --- | --- |
| `(` `)` `[` `]` `{` `}` `,` `:` | grouping, calls, arrays, objects, selectors, annotations |
| `::` | module paths and names of modules (one token) |
| `$` `$$` `$$$` | implicit parameters |
| `.` `?.` `..` | selectors; `?.` is the optional member selector |
| `?` `!` | postfix presence test and required value; `!` is also prefix negation |
| `??` | null fallback |
| `&&` `\|\|` | logical and, or |
| `==` `!=` `<` `<=` `>` `>=` | comparison |
| `~=` | equality after coercion (one token) |
| `+` `-` `*` `/` `%` | arithmetic; `%` is the remainder; `-` also marks ordered object types `{- -}`; `/` also starts a regex literal ([1.7](#lex.literals.regex)) |
| `++` `--` | concatenation and removal |
| `=` | declarations |
| `->` | lambdas, match arms, function types |
| `\|` | type unions and closed object types `{\| \|}`; starts a temporal literal where an operand starts ([1.8](#lex.literals.temporal)) |
| `&` | type intersections, `.&` / `..&` / `[&(…)]` selectors |
| `@` `#` | attribute and namespace selectors, keys and field types; `@` also starts an annotation |
| `^` | the metadata selector `.^` |
| `<~` | metadata assignment (one token) |
| `...` | the rest in a head-tail pattern, `[h, ...t]` (one token) |
| `*` | also `.*` and `[*(…)]` selectors and repeated fields in types |
| `---` | header separator |
| `%lina` | version directive (one token) |

Lina has no `~`, `>>` or `<<` tokens; `~` alone is an error. The marks of closed and ordered object types are the separate tokens `{`, `|`, `-` and `}` written together (`{|`, `|-}`); `{||}` and `{--}` are `{`, `||` or `--`, and `}`. A `>=` that closes type parameters or arguments is split, so `type Box<T>={ value: T }` works. Type parameter bounds `<:` are `<` followed by `:`. `>>` and `<<` are two adjacent `>` or `<` tokens ([2.2.1](syntax.md#syntax.lina.grammar)). `<~` is one token, so `a < ~b` is not the operator.
