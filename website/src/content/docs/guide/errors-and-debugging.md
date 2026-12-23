---
title: Errors and debugging
description: Read Lina's diagnostics, handle failures inside a script with try and orElse, raise your own errors, and find out what a script is doing.
sidebar:
  order: 14
---

## Reading a diagnostic

Every error has a stable **code**, a message, and the position in the script:

```lina title="totals.lina" test="syntax"
output application/json
---
{ id: payload.id, total: }
```

```text test="syntax" error
error[LP001]: expected expression, found `}`
```

The full report points at the spot and often adds a hint:

```text
error[LP001]: expected expression, found `}`
 --> totals.lina:3:26
  |
3 | { id: payload.id, total: }
  |                          ^
  = help: check the token at this location and the expression just before it
```

The first letters of the code say which stage failed:

| Prefix | Stage | Exit code of `lina run` |
| --- | --- | --- |
| `LP` | Parsing: the script is not valid syntax | 4 |
| `LC` | Compiling and type checking | 4 |
| `LI` | Inputs, outputs and the command line: a file that cannot be read, an input of the wrong type, a bad flag | 3 (2 for usage errors) |
| `LR` | Running: a failed conversion or function call, a malformed input, an exceeded limit | 1 (3 for malformed inputs and outputs) |

Messages may be reworded between releases, but codes keep their meaning, so match on the code in scripts and CI. The [error code reference](/lina/reference/error-codes/) explains each one.

## Checking without running

`lina check FILE…` compiles scripts and the modules they import and prints every error and warning. It reads no input, so it is fast enough for a pre-commit hook. `lina analyze FILE` checks one script and also rejects names that are not declared, except `payload`. With `--strict`, type warnings become errors.

## Errors for tools

With `--diagnostics json`, `lina check` and `lina run` print one JSON object per error on standard error:

```text
$ lina run --diagnostics json -f lines.lina -i payload=order.json
{"severity":"error","code":"LR006","message":"line P2: negative quantity","file":"lines.lina","line":5,"column":21,"help":null,"data_path":null}
```

With `--diagnostics sarif`, they print a SARIF log for code scanning tools: `lina check` on standard output, `lina run` on standard error.

For errors in the data, `data_path` names where in the input or output the problem is, such as `payload.items[2].price`.

## Recovering inside a script

`try` from [`lina::Runtime`](/lina/reference/stdlib/lina-runtime/) calls a function and catches its failure. It returns `{ success: true, result }` or `{ success: false, error }`; `orElse` takes such a result and a fallback:

```lina test="try"
import Runtime from "lina::Runtime"
output application/json
var parsePrice = (text) -> Runtime.orElse(Runtime.try(() -> text as Number), () -> null)
var attempt = Runtime.try(() -> "12a" as Number)
---
{
  prices: ["19.90", "n/a", "7"] map (text) -> parsePrice(text),
  failed: !attempt.success,
  kind: attempt.error.kind,
  message: attempt.error.message
}
```

```json title="Output" test="try" output
{
  "prices": [
    19.9,
    null,
    7
  ],
  "failed": true,
  "kind": "InvalidNumber",
  "message": "cannot convert String `\"12a\"` to Number"
}
```

`error.kind` names the kind of failure and stays the same across releases, so match on it rather than on the message; the [error code reference](/lina/reference/error-codes/#error-kinds) lists every kind. Use this for data you expect to be messy, such as free-text numbers. Limits (time, steps, sizes) cannot be caught: when one is exceeded the run ends.

## Raising your own errors

`fail(message)` stops the run with your message, and `failIf(value, test, message)` returns the value unless the test holds. Both are in `lina::Runtime`. A failure from `fail` has code `LR006`, so callers can tell it apart from Lina's own errors:

```json title="order.json" test="fail" input
{ "lines": [{ "sku": "P1", "qty": 2, "price": 5 }, { "sku": "P2", "qty": -1, "price": 3 }] }
```

```lina title="lines.lina" test="fail"
import Runtime from "lina::Runtime"
output application/json
---
payload.lines map (line) ->
  if (line.qty < 0) Runtime.fail(`line ${line.sku}: negative quantity`)
  else line.qty * line.price
```

```text test="fail" error
error[LR006]: line P2: negative quantity
```

## Seeing intermediate values

`log(prefix, value)` prints the value on standard error and returns it unchanged, so you can wrap any expression without changing the result:

```lina test="log"
output application/json
---
sum(log("quantities", payload.lines map (line) -> line.qty))
```

```json title="order.json" test="log" input
{ "lines": [{ "sku": "P1", "qty": 2 }, { "sku": "P2", "qty": -1 }] }
```

```json title="Output" test="log" output
1
```

With `lina run --log-format json`, each call becomes one JSON line on standard error, ready for a log collector:

```text
{"event": "log","level": "info","prefix": "quantities","value": [2,-1]}
```

`logDebug`, `logInfo`, `logWarn` and `logError` set the level.

## Other tools

- The [REPL](/lina/tools/repl/) (`lina repl`) evaluates expressions against a loaded input and shows the type of any value with `:type`.
- The [debugger](/lina/tools/debugger/) (`lina dap`) sets breakpoints and steps through a script from VS Code or any editor that speaks the Debug Adapter Protocol.
- `lina run --trace` prints how long parsing, checking, reading, evaluating and writing took.
- `lina check --cost` estimates how a script's work grows with its input, for example whether it is quadratic.

## Next steps

- [Error codes](/lina/reference/error-codes/): every code with its meaning.
- [Testing](/lina/tools/testing/): turn the cases you debugged into tests.
- [Streaming](/lina/guide/streaming/): process inputs larger than memory.
