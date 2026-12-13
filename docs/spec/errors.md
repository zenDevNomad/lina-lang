# 6 Errors <a id="errors"></a>

This chapter defines how Lina reports problems: the code families, the shape of a diagnostic, how codes map to exit codes, and the catalogue of codes. The runtime side of the error model (which errors a script can catch, and the error objects `try` returns) is in [4.11](dynamic.md#dyn.errors). Codes are defined in `crates/lina-runtime/src/error.rs` (runtime kinds), `crates/lina-runtime/src/compile.rs` and the checker (compile codes), the parsers (`LP001`) and the hosts (`crates/lina-cli`, `crates/lina-capi`, `crates/lina`).

## 6.1 Code families <a id="errors.families"></a>

Every error and warning Lina reports MUST carry a code of the form `L` + family letter + three digits. The family names the stage that found the problem:

| Family | Stage | Found | `lina run` exit code |
| --- | --- | --- | --- |
| `LP` | Parsing | before the script runs; the source is not valid syntax | 4 |
| `LC` | Compiling | before the script runs; names, imports, literals, directives, static checks ([3.4](static.md#static.check)) | 4 |
| `LR` | Running | while the script runs, or while an input or the output is read or written | 1 (3 for `LR007` on inputs and outputs) |
| `LI` | Host | the command line, files, host APIs, options | 2 or 3 |

Rules:

- A code MUST keep its meaning across releases ([stability](../stability.md)). Message texts MAY change in any release; hosts and tests SHOULD match on codes, not on messages.
- A code that is retired MUST NOT be reused for a different meaning.
- Only the first syntax error of a file is reported (`LP001`). Compilation reports the first error of each file, and MAY report several warnings.
- A diagnostic has a severity, `error` or `warning`. Warnings never change the result or the exit code. In particular, `LC017` is a warning in untyped code and an error in typed code or under `--strict` ([3.5](static.md#static.gating)).

## 6.2 Runtime error kinds <a id="errors.kinds"></a>

Each `LR` code names one class of runtime error. The class decides whether a script can handle the error:

| Code | Class | Catchable by `try` / `orElse` | Replaced by `default` |
| --- | --- | --- | --- |
| `LR001` | type | yes | only when a `null` operand caused it |
| `LR002` | coercion | yes | yes |
| `LR003` | arithmetic | yes | only when a `null` operand caused it |
| `LR004` | unresolved reference | yes | only when a `null` operand caused it |
| `LR005` | missing value | yes | only when a `null` operand caused it |
| `LR006` | user (`fail`, `failIf`) | yes | no |
| `LR007` | format | yes | only when a `null` operand caused it |
| `LR008` | resource | yes | only when a `null` operand caused it |
| `LR009` | permission | yes | only when a `null` operand caused it |
| `LR010` | limit | no | no |
| `LR011` | cancelled | no | no |
| `LR012` | backtracking (a regex search gave up) | yes | no |
| `LR099` | internal | no | no |

`LR010`, `LR011` and `LR099` MUST end the run whatever the script does. In the `default` column: `default` replaces a failed coercion or a failure on a `null` value, but not, for example, a division by zero (`(1/0) default 5` fails with `LR003`). See [4.11](dynamic.md#dyn.errors) for the full rules and for the kind names (`TypeMismatch`, `DivisionByZero`, ...) that error objects carry.

## 6.3 Diagnostics <a id="errors.diagnostics"></a>

A diagnostic carries the code, the severity, a message, and, when known, the source file, line and column (1-based, in characters), an optional help text and a data path. The data path tells where in the data the error happened: the name of the input, or `output` for the written result, followed by selectors into the value (`payload.items[2].price`, `output.rows[0]`, `payload."two words"`). Readers, writers and the validation of declared input types MUST set it when they know the position; errors raised by expressions carry none. On the command line it is printed in one of two forms, chosen with `--diagnostics`:

```text
error[LR003]: division by zero
 --> orders.lina:3:24
  |
3 | {a: 1, b: (1/0) default 5}
  |           ^^^^^
```

```json
{"severity":"error","code":"LR004","message":"`x` is not defined","file":"main","line":1,"column":1,"help":"declare it with `var`, import it, or pass an input named `x`","data_path":null}
```

The JSON form is one object per line on standard error. A script given on the command line instead of a file is named `main`. The fields of the JSON form are part of the stability promise; new fields MAY be added.

Embedding hosts receive the same code, message, location and data path through their API (`lina::Error` in Rust, the error out-parameter of the C ABI, `LinaException` in Java). A host that catches a panic reports `LI099` and MUST stay usable.

## 6.4 Exit codes <a id="errors.exit"></a>

`lina run`, `lina eval` and `lina check` map the most severe diagnostic to an exit code:

| Exit code | Meaning | Codes |
| --- | --- | --- |
| 0 | Success | (warnings only) |
| 1 | The script failed while it ran, including exceeded limits | `LR…` |
| 2 | The command line is invalid | `LI002`, `LI091` |
| 3 | An input, output or properties file could not be read, written or parsed in its format | `LI001`, `LI003`, `LI004`, `LI005`, `LI006`, `LR007` on an input or the output |
| 4 | The script or a module it imports has a syntax or compile error | `LP…`, `LC…` |

See [docs/cli.md](../cli.md) for the command line.

## 6.5 Catalogue <a id="errors.catalogue"></a>

The catalogue of all codes is [docs/error-codes.md](../error-codes.md). It is normative and part of this specification. It is kept in step with the sources by `cargo run -p xtask -- error-codes`, which fails when a code literal in `crates/*/src` is not listed there, or when a listed code is no longer defined. A code is listed when a table row of that file starts with it in backticks.

The catalogue is organised by family:

- **Syntax** (`LP001`): the only parse error code; the message names what the parser expected and found.
- **Compile errors** (`LC000`–`LC022`): duplicate declarations, non-literal directive properties, unresolved names, unrepresentable number, temporal and regex literals, undeclared namespace prefixes, invalid `update` paths and literal types, module loading and import errors (`LC010`–`LC014`), static checks (`LC015`–`LC019`), schemas (`LC020`), language levels (`LC021`) and deprecations (`LC022`, a warning).
- **Runtime errors** (`LR001`–`LR012`, `LR099`): one code per runtime error class, see [6.2](#errors.kinds).
- **Host and command-line errors** (`LI001`–`LI099`): unreadable scripts, inputs and outputs, invalid flags, input contracts (`LI006`), the C ABI, `lina serve`, compiled-program loading and panics.

The full catalogue is in [error-codes.md](../error-codes.md).
