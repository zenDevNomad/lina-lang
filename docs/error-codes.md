# Error codes

Every error Lina reports carries a stable code. Codes are covered by the stability promise ([stability.md](stability.md)): a code keeps its meaning across releases, while the wording of messages may improve. Match on codes, not on messages.

The prefix names the stage:

| Prefix | Stage | `lina run` exit code |
| --- | --- | --- |
| `LP` | Parsing: the script is not valid syntax | 4 |
| `LC` | Compiling: names, imports, literals, directives | 4 |
| `LR` | Running: the script failed while it ran | 1 (3 for malformed inputs and outputs) |
| `LI` | The host or the command line: files, options, arguments | 2 or 3 |

`cargo run -p xtask -- error-codes` checks that this page lists every code defined in the sources, and that a test produces every code it lists ([testing](testing.md#every-error-code-is-tested)).

## Syntax

| Code | Meaning |
| --- | --- |
| `LP001` | The script is not valid syntax. The message names what the parser expected and found, and the location points at the first offending token. Only the first syntax error is reported. Also a script nested deeper than the limits allow: more than 64 levels of brackets and other nested constructs, or an expression tree more than 2,000 levels deep, where every link of a chain of operators, selectors, calls or `else if` branches counts ([syntax](spec/syntax.md#syntax.lina.limits)). |

## Compile errors

| Code | Meaning |
| --- | --- |
| `LC000` | Compilation failed without a more specific error. This should not happen; please report it. |
| `LC001` | A top-level `var` is declared more than once, or a `do` block declares a `var` twice. Also a second `input` of the same name, a second `output`, or a type or namespace declared twice. A name declared several times is an overloaded function only when every declaration is a lambda without a declared type. |
| `LC002` | An `input` or `output` directive names a format that does not exist, a property its format does not have or a value of the wrong kind (`output application/json indent=7`), has a property that is not a literal value, or is a bare `output` without a format. Also an annotation with the wrong number of arguments, an argument it does not have, or on a declaration its `@AnnotationTarget` does not allow. |
| `LC003` | A reference cannot be resolved: the name is not declared, imported, a function of `lina::Core`, or an input (only the main script reads inputs; in an imported module such a name is this error). Also an annotation that is neither one of the language's nor declared. Also a type that cannot be resolved: an unknown type name, a qualified type (`Shop::Customer`, or `Shop.Customer` for an import alias) whose module is not imported (a module that is imported but does not declare or export the type is `LC014`), or a type selector (`User.address.zip`) naming a field the type does not have or applied to a type that is not an object type. |
| `LC004` | A number literal cannot be represented, such as `1e999999999`, in an expression or a literal type. |
| `LC005` | A date or time literal is well formed but cannot be built, such as a period too large to represent (`\|P99999999999999999999D\|`). A literal with a field out of range (`\|2024-02-30\|`, `\|25:00\|`) or an unknown zone is a syntax error, `LP001`. |
| `LC006` | A regular expression literal does not compile. |
| `LC007` | A namespace prefix is used without an `ns` declaration. |
| `LC008` | A descendant selector (`..`) is used in an `update` path, where it is not allowed: a path names its place from the top (`x update { .a..b -> 1 }`). |
| `LC009` | A literal type contains something other than a constant: a string that interpolates (`type Code = "$(prefix)-1"`). |
| `LC010` | Cyclic import: a module imports itself, directly or through other modules. |
| `LC011` | A module could not be loaded: the file is outside the module roots (`--path`) and the script's directory, or unreadable, or it has a syntax error, which is reported at its place in the module. A file that does not exist is `LC013`. |
| `LC012` | Analysis only (`lina analyze`, the language server): an imported module has errors. Analysis reports the error at the analyzed script's import that leads to the module, with the module's own error as the help (`error[LC003]: …`), since the error is in another file. Compiling and running report the error itself, with its own code at its place in the module. |
| `LC013` | The module named in an `import` does not exist in the standard library or the module roots. |
| `LC014` | An import or a qualified name (`import { name } from …`, `util.name`, `util::Type`) names something the module does not define, or declares without `export`. |
| `LC015` | A static check failed before the script ran: a selector that cannot apply to a literal, such as `null..x`, `1..x`, `null[?($ > 1)]` or the index `xs[null]`. |
| `LC016` | A function marked `@TailRec` calls itself outside a tail position, or does not call itself at all. |
| `LC017` | The type checker found a value that cannot have the type it is used with: an argument that fits no parameter type of the function (such as a result that may be `null` passed where `null` is not accepted), an operator applied to operands it does not take, a `var` or result that does not match its declared type. This is an error only in typed code (or with `--strict`); elsewhere it is a warning. |
| `LC018` | A function is called with a number of arguments none of its definitions takes. |
| `LC019` | A selector that cannot apply to the declared type, such as a field the type does not declare, `.*name` on a String or a range on a Number. |
| `LC020` | An external schema (`schema Name from "./file#pointer"`) cannot be read: the file is missing, outside the script's directory and the module roots, not valid JSON, YAML or XSD, its pointer selects nothing, its `$ref`s form a cycle with no schema in between, or it expands to more types than allowed. |
| `LC021` | The `%lina` language level is unknown, invalid, or newer than this release supports. See the language levels in [stability.md](stability.md). |
| `LC022` | A deprecated construct, such as a quoted level (`%lina "0.1"`). A warning: the script still runs. The help names the replacement. |
| `LC023` | A warning: a `match` on a value of a known type has no case for some of its values (no `_` or bare binding, and the literal and type cases leave values over), so such a value would fail the run with `LR005` ("no case of the `match` matches …"). Literal cases cover their value: `"open"` and `"closed"` cover `"open" \| "closed"`, `true` and `false` cover Boolean. Guards and regex cases cover nothing. Never an error, also with `--strict`. |
| `LC024` | A transform operator or an infix call of a function that takes a function, such as `map`, `filter`, `groupBy`, `orderBy`, `flatMap`, `reduce` or `pluck`, has a right operand that can never be a function and does not use `$`, `$$` or `$$$`: a literal, an array, an object or an operator's result (`xs map 0`, `xs filter true`). The help shows the function to write instead: `xs map (x) -> 0`, or an expression that uses `$`. A name whose value is not a function fails when the call runs (`LR001`) with the same help. |
| `LC025` | A warning: an `input` directive declares a type the input's format can never give, such as an object or array type for a CSV field (CSV fields are text), a CSV input not declared as an array, or an XML input not declared as an object. Text is read as scalar types only ([formats](spec/formats.md#formats.common.declared)). Never an error, also with `--strict`; the run reports the input with `LI006`. |

## Runtime errors

Scripts can catch runtime errors with `try`, `default` and `orElse`, except `LR010`, `LR011` and `LR099`, which always end the run.

| Code | Class | Meaning |
| --- | --- | --- |
| `LR001` | type | A value has the wrong type for an operator or function, such as `"a" + {}`, or a function gets the wrong number of arguments or an argument value it does not accept. |
| `LR002` | coercion | `as` or a conversion function cannot convert the value, such as `"x" as Number`, or would lose data doing so: text that fits a format only in part (`"1.5.5" as Number {format: "#.#"}`), a date the calendar does not have (`"31.02.2024" as Date {format: "dd.MM.yyyy"}`), a character the encoding cannot hold (`"€" as Binary {encoding: "ISO-8859-1"}`), bytes that are not valid in the encoding. |
| `LR003` | arithmetic | Division by zero, an overflow, or a result that is not a finite number. |
| `LR004` | unresolved reference | A name that is not declared, imported or provided as an input was evaluated. |
| `LR005` | missing value | A selector with `!` found nothing, no `match` case matched, or a value was required where there was none. |
| `LR006` | user | The script failed on purpose: `fail`, `failIf`, or a failed assertion. |
| `LR007` | format | Reading or writing a data format failed: malformed JSON, XML, CSV or YAML, an unknown writer property, or a value the output format cannot represent. |
| `LR008` | resource | A host resource, such as a URL read by `readUrl`, could not be loaded. |
| `LR009` | permission | The script used a capability the host does not grant, such as environment variables, or one the host does not have: in the playground's engine, which has no clock, `Timer` functions, `Runtime::wait`, `now()` without a time from the host and the log timestamps of `Runtime::eval` and `run` fail with this code, and the message names the clock. |
| `LR010` | limit | An execution limit was exceeded: call depth, evaluation steps, string size, collection size, output size or memory. See `--max-depth`, `--max-steps`, `--max-string-size`, `--max-items`, `--max-output-size` and `--max-memory`. An output in a format other than JSON is built as one string, so the string size limit bounds it too; the message names the limit that stopped the run. Also a script compiled through the C ABI that is nested too deeply for the stack left on the host's thread. |
| `LR011` | cancelled | The host cancelled the run, or its timeout (`--timeout`) passed. |
| `LR012` | backtracking | A regular expression that needs backtracking (lookaround, backreferences, `\G`, atomic groups, possessive quantifiers) took more than 1,000,000 backtracking steps in one search. Such a pattern is usually exponential on the input; rewrite it without nested repetition. Scripts can catch it with `try` and `orElse`. |
| `LR099` | internal | A bug in Lina's evaluator. Please report it with the script and inputs. |

### Error kinds

A caught error carries a kind as well as a message: `try` reports it as `error.kind`, as in `{success: false, error: {kind: "DivisionByZero", message: "division by zero", ...}}`. Kinds are stable like codes. Each kind belongs to one code, and a code has more than one kind only where telling them apart helps a script. Match on the kind to react to one kind of failure; match on nothing in the message.

| Kind | Code | Meaning |
| --- | --- | --- |
| `TypeMismatch` | `LR001` | A value of the wrong type for an operator, a function or a declared type. |
| `WrongArgumentCount` | `LR001` | A function was called with too few or too many arguments. |
| `InvalidArgument` | `LR001` | An argument of the right type whose value the function does not accept: a radix out of range, a text that is not a number in the given radix, an unknown rounding mode, an invalid URI, an unknown charset (`readLinesWith`, `writeLinesWith`, `toBinary`, …), an unknown hash or HMAC algorithm, an empty HMAC secret, a fractional index, count or size (`substring("abc", 1.5, 2)`, `xs[1.5]`), a size below 1 (`divideBy`, `substringEvery`, `generateBoundary`), a MIME type without a type or subtype. |
| `CoercionFailed` | `LR002` | `as`, or a conversion function, cannot convert the value. |
| `InvalidNumber` | `LR002` | A String that is not a number where a Number is needed, as in `"12x" as Number`. |
| `InvalidEncoding` | `LR002` | Text that is not valid hexadecimal, Base64 or URL encoding (`decodeURI("%G1")`). |
| `DivisionByZero` | `LR003` | Division or remainder by zero, or the average of an empty array. |
| `ArithmeticFailed` | `LR003` | Any other arithmetic failure: an overflow, a result that is not a finite number, a number that cannot be written in a radix. |
| `UnresolvedReference` | `LR004` | A name that is not defined. |
| `MissingValue` | `LR005` | A required value is missing. |
| `UserFailure` | `LR006` | The script failed on purpose. |
| `InvalidData` | `LR007` | Reading or writing a data format failed. |
| `InputReadFailed` | `LR007` | An input could not be read when the script first used it. |
| `ResourceUnavailable` | `LR008` | A host resource could not be loaded. |
| `PermissionDenied` | `LR009` | A capability the host does not grant. |
| `BacktrackLimit` | `LR012` | A regular expression gave up after too much backtracking. |
| `CompileFailed` | `LP`, `LC` | Only in the results of `eval` and `run`: the script they were given does not compile. |

`LimitExceeded` (`LR010`), `Cancelled` (`LR011`) and `Internal` (`LR099`) name the errors that are never caught, for hosts that report kinds.

### Messages

Messages follow one style, so they read alike whatever reported them: they start in lower case, have no closing period, name a value by its type and a short preview (``Number `5` ``, ``Object `{city: 5}` ``, `null`), and say what was expected. A value is cut after 60 characters, ending in `…`. A file is named as the script or the command line wrote it, or relative to the script's directory (`schemas/order.json`, `../shared/order.json`), never by an absolute path, so a message reads the same on every machine and in every host and does not show the host's directories. When there is an obvious fix, the diagnostic adds it as `help`:

```text
error[LR001]: `abs` cannot take Object `{a: 1}`
  = help: `abs` takes (Number)
```

## Host and command-line errors

| Code | Meaning |
| --- | --- |
| `LI001` | A script file could not be read. |
| `LI002` | The command line is invalid: an unknown flag, a missing or malformed value. Exit code 2. |
| `LI003` | An input file, or standard input, could not be read. Exit code 3. |
| `LI004` | The output, or a test report, could not be written. Exit code 3. |
| `LI005` | A `--properties` file could not be read or parsed. Exit code 3. |
| `LI006` | An input does not match the type its `input` directive declares (`input payload: Order`, or a Lina `schema`). Checked before the script runs, and for every record when the payload is streamed. The message names the input, where in the value (`[2].qty`, row 2 and column `qty`, also given as the data path `payload[2].qty`) and the value; a help line says how to fix it. In formats that have only text (CSV, XML, Java properties, URL-encoded forms, plain text, text parts of multipart, text fields of flat files) the text is first read as the declared scalar types, as `as` reads it, so the error means the text does not read as the type ("cannot convert String `"two"` to Number"), or it is empty where the type does not take null ("the value is empty, and Number does not take null"). In formats with typed values (JSON, YAML, Excel, Avro, Protobuf, Lina literals) and for values a host passes, text is not converted: `"3"` where a Number is declared is this error ("expected Number, got "3""). See [declared input types](spec/formats.md#formats.common.declared). Exit code 3. |
| `LI007` | An input that the script's `input` directive declares is not given ("the input `payload` is declared as CSV (`application/csv`), but the run does not give it"). Checked before the script runs, on the command line and in every embedding host; a declared input is never read as empty content unless the run gives empty content. See [selecting the input format](spec/formats.md#formats.common.inputs). Exit code 3. |
| `LI090` | C ABI: an argument was `NULL`, out of range or not valid UTF-8. |
| `LI091` | An option could not be used: an unknown time zone (`--time-zone`, `LinaRunOptions`, `lina serve` run options), a `LinaRunOptions.size` that is too small, or a memory limit in a Rust host that counts no allocations ([The memory limit](hosts.md#the-memory-limit)). Exit code 2 on the command line. |
| `LI092` | `lina serve`: a `run` or `release` request named a handle that is not compiled, or was released. |
| `LI093` | A compiled program (`Engine::load`) cannot be loaded: it was written by another Lina version, format version or set of builtins, or the bytes are truncated or modified. Compile the script again. |
| `LI094` | A script cannot be serialized (`Script::to_bytes`, `lina_script_serialize`): one of its constants has no binary form, such as a function that is not a builtin. This should not happen: every script Lina compiles has a binary form. Please report it. |
| `LI099` | Lina panicked. This is a bug in Lina; embedding hosts stay usable. Please report it. |
