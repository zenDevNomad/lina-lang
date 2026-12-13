---
module: lina::Runtime
---

The module raises and catches failures, reads the properties the host
provides, runs other scripts, and reports where a value was written in the
script. `try`, `orElse` and `orElseTry` work together: `try` turns a failure
into a value, and the other two pick a fallback when that value reports a
failure.

`eval`, `run`, `evalUrl`, `runUrl`, `prop` and `props` need privileges the
host grants. The `lina` command grants them by default; `--untrusted` and
`--privileges` take them away.

# Functions

## `dataFormatsDescriptor`

Returns one descriptor for each data format the host reads and writes, as a
`DataFormatDescriptor` (see Types): the format's name, whether it is binary,
its default encoding, file extensions and MIME types, and the reader and
writer properties it accepts. Each property is described by its name,
whether it is optional, its default value, a description and its possible
values; the last two may be empty.

The list is the host's: another host may list other formats. The `lina`
command lists JSON first.

### Examples

The descriptor of the CSV format, without its lists of properties.

```lina
import Runtime from "lina::Runtime"
---
(Runtime.dataFormatsDescriptor() filter (format) -> format.name == "csv")[0]
  - "readerProperties" - "writerProperties"
```

```json output
{
  "name": "csv",
  "binary": false,
  "defaultEncoding": "UTF-8",
  "extensions": [
    ".csv"
  ],
  "defaultMimeType": "application/csv",
  "acceptedMimeTypes": [
    "*/csv"
  ]
}
```

The names of the properties the CSV reader accepts.

```lina
import Runtime from "lina::Runtime"
---
(Runtime.dataFormatsDescriptor() filter (format) -> format.name == "csv")[0]
  .readerProperties map (property) -> property.name
```

```json output
[
  "streaming",
  "separator",
  "quote",
  "escape",
  "encoding",
  "bodyStartLineNumber",
  "ignoreEmptyLine",
  "header",
  "headerLineNumber",
  "rejectDuplicateHeaders",
  "maxFilledFields"
]
```

## `eval`

Compiles and runs another script and returns its value, without writing it
in an output format. The script and the modules it imports are given as
texts in `fs`, an object from file name to source; `fileToExecute` names the
file to run. The files use the same syntax as any Lina script: optional
header lines, `---`, then the body. A file whose name ends in `.lina` and
has no header is read as a Lina script.

The result is a `TryResult`. On success it is `{ success: true, result: {
value, logs } }`, where `logs` lists what the script logged, each entry as
`{ level, timestamp, message }`. When the script does not compile or fails,
it is `{ success: false, error: { kind, message, location, logs } }`; a
failure at run time also has `stack`. `kind` is `"CompileFailed"`
for a script that does not compile. Unlike in `try`, `location` is a
`Location` object.

Some problems are not caught in the result: when `fileToExecute` is not in
`fs`, when the host does not grant the `Execution` privilege, and when the
script exceeds a limit, such as `configuration.timeOut`, the calling script
fails. The evaluated script uses the caller's limits, clock and time zone
and has the same privileges.

### Parameters

| Name | Description |
| --- | --- |
| `fileToExecute` | The name of the file in `fs` to run, such as `"main.lina"`. |
| `fs` | The files, as an object from file name to source text. A module that the script imports by its path, as in `import pricing from "acme::pricing"`, is the entry `"acme/pricing.lina"`; a leading `/` is optional. |
| `readerInputs` | Inputs given as bytes to be read: an object from input name to `{ value: Binary, mimeType: String, properties?: Object }`. Defaults to `{}`, which `null` also stands for. |
| `inputValues` | Inputs given as values: an object from input name, such as `payload` or `params`, to the value. Defaults to `{}`, which `null` also stands for. |
| `configuration` | Options. `timeOut` limits the run to that many milliseconds; it cannot raise the caller's own limit. Defaults to `{}`, which `null` also stands for. |

### Examples

A one-line script gives its value and an empty list of logs.

```lina cli
import Runtime from "lina::Runtime"
---
Runtime.eval("main.lina", { "main.lina": "6 * 7" })
```

```json output
{
  "success": true,
  "result": {
    "value": 42,
    "logs": []
  }
}
```

The order lines become the script's `payload` through `inputValues`, and
the script imports a module that is another entry of `fs`.

```lina cli
import Runtime from "lina::Runtime"
var script = "import pricing from \"acme::pricing\"\n---\npricing.withTax(sum(payload map (line) -> line.qty * line.price))"
var module = "export var withTax = (net) -> net * 1.2\n---\n{}"
---
Runtime.eval(
  "main.lina",
  { "main.lina": script, "/acme/pricing.lina": module },
  {},
  { payload: [{ sku: "A1", qty: 2, price: 9.5 }, { sku: "B7", qty: 1, price: 5 }] }
).result.value
```

```json output
28.8
```

An input given as JSON text goes through `readerInputs`, with its MIME
type.

```lina cli
import Runtime from "lina::Runtime"
var order = "{ \"id\": 1042, \"qty\": 3 }" as Binary
---
Runtime.eval(
  "main.lina",
  { "main.lina": "---\npayload.qty * 2" },
  { payload: { value: order, mimeType: "application/json" } }
).result.value
```

```json output
6
```

A failure in the script is reported in the result, with a `Location`
object; the calling script goes on.

```lina cli
import Runtime from "lina::Runtime"
---
Runtime.eval("main.lina", { "main.lina": "---\n\"12a\" as Number" }).error - "logs"
```

```json output
{
  "kind": "InvalidNumber",
  "message": "cannot convert String `\"12a\"` to Number",
  "location": {
    "start": {
      "index": 4,
      "line": 2,
      "column": 1
    },
    "end": {
      "index": 19,
      "line": 2,
      "column": 16
    },
    "locationString": "\n2| \"12a\" as Number\n   ^^^^^^^^^^^^^^^",
    "text": "\"12a\" as Number",
    "sourceIdentifier": "main"
  },
  "stack": [
    "main (main:2:1)"
  ]
}
```

## `evalUrl`

Reads the script at `url`, as `readUrl` reads a resource, and evaluates it
as `eval` does: the result is the same `TryResult`, with the value
unwritten. The script is a file of its own named after the URL's last
segment, so it cannot import other files given as text.

The host must grant both the `Resource` and the `Execution` privilege, and
must allow the URL. The `lina` command reads `classpath://` URLs from the
directories given with `--path`, and `file:` URLs under the directory given
with `--file-root`; it refuses other URLs. A URL it cannot read fails the
calling script instead of giving a failed `TryResult`.

### Parameters

| Name | Description |
| --- | --- |
| `url` | Where the script is, such as `"classpath://scripts/total.lina"` or `"file:total.lina"`. |
| `readerInputs` | Inputs given as bytes, as for `eval`. Defaults to `{}`, which `null` also stands for. |
| `inputValues` | Inputs given as values, as for `eval`. Defaults to `{}`, which `null` also stands for. |
| `configuration` | Options, as for `eval`. Defaults to `{}`, which `null` also stands for. |

### Examples

The file `total.lina` next to the script sums the lines it gets as
`payload`. The script runs with `--path .`, which makes the directory a
`classpath://` root.

```text file="total.lina"
---
sum(payload map (line) -> line.qty * line.price)
```

```lina cli args="--path ."
import Runtime from "lina::Runtime"
---
Runtime.evalUrl("classpath://total.lina", {}, {
  payload: [{ qty: 2, price: 9.5 }, { qty: 1, price: 5 }]
})
```

```json output
{
  "success": true,
  "result": {
    "value": 24,
    "logs": []
  }
}
```

A URL that names no file fails the calling script.

```lina cli args="--path ."
import Runtime from "lina::Runtime"
---
Runtime.evalUrl("classpath://missing.lina")
```

```text error
error[LR008]: cannot find the resource `missing.lina`
```

## `fail`

Fails with `message`; it never returns a value. The run ends with error
`LR006` and the message, unless the failure happens inside `try`, which
returns `{ success: false, error }` with `error.kind` set to
`"UserFailure"`. Without an argument the message is empty.

### Parameters

| Name | Description |
| --- | --- |
| `message` | The text of the error. Defaults to `""`. |

### Examples

An order that is not found ends the run.

```lina
import Runtime from "lina::Runtime"
---
Runtime.fail("order 1042 not found")
```

```text error
error[LR006]: order 1042 not found
```

Inside `try`, the failure becomes a value.

```lina
import Runtime from "lina::Runtime"
---
Runtime.try(() -> Runtime.fail("order 1042 not found")).error.kind
```

```json output
"UserFailure"
```

## `failIf`

Calls `evaluator` with `value` and returns `value` unchanged when the
evaluator returns `false`. When it returns `true`, fails with `message`, as
`fail` does. The evaluator must return a Boolean; any other result is an
error. `value` may be `null`.

### Parameters

| Name | Description |
| --- | --- |
| `value` | The value to check and return. |
| `evaluator` | A function of the value that returns `true` when the run should fail. |
| `message` | The text of the error. Defaults to `"the check failed"`. |

### Examples

A valid quantity passes through.

```lina
import Runtime from "lina::Runtime"
---
Runtime.failIf(3, (qty) -> qty < 0, "negative quantity")
```

```json output
3
```

A negative quantity stops the run with the message.

```lina
import Runtime from "lina::Runtime"
---
Runtime.failIf(-2, (qty) -> qty < 0, "negative quantity")
```

```text error
error[LR006]: negative quantity
```

Without a message, the error says `the check failed`.

```lina
import Runtime from "lina::Runtime"
---
Runtime.failIf(null, (sku) -> sku == null)
```

```text error
error[LR006]: the check failed
```

## `location`

Returns where in the script the argument's value is written, as a
`Location`: `start` and `end` give the position of the expression (`index`
counts characters from 0, `line` and `column` count from 1, and `end` points
just past the expression), `locationString` shows the line with the
expression marked, `text` is the source line, and `sourceIdentifier` names
the script, here `script` for `script.lina`.

The location is found from the argument as written. A literal, a lambda or
an operator expression is located where it stands; a variable is followed to
the expression that defines it. The name of an input, such as `payload`,
gives only `{ locationString: "payload" }`. Any other expression, such as a
function call or a selector like `payload.sku`, gives a location with every
position 0, `locationString` set to `"unknown location"` and an empty
`text`.

### Parameters

| Name | Description |
| --- | --- |
| `value` | The expression to locate. It may be `null`. |

### Examples

A literal is located where it is written.

```lina
import Runtime from "lina::Runtime"
---
Runtime.location("A1")
```

```json output
{
  "start": {
    "index": 57,
    "line": 3,
    "column": 18
  },
  "end": {
    "index": 61,
    "line": 3,
    "column": 22
  },
  "locationString": "\n3| Runtime.location(\"A1\")\n                    ^^^^",
  "text": "Runtime.location(\"A1\")",
  "sourceIdentifier": "script"
}
```

A variable is followed to the expression that defines it.

```lina
import Runtime from "lina::Runtime"
var total = 19.99 + 5
---
Runtime.location(total).start
```

```json output
{
  "index": 48,
  "line": 2,
  "column": 13
}
```

An input gives only its name.

```json input
{ "sku": "A1" }
```

```lina
import Runtime from "lina::Runtime"
---
Runtime.location(payload)
```

```json output
{
  "locationString": "payload"
}
```

## `locationString`

Returns the source text where the argument's value is written: the source
line that holds the expression, without its indentation. An expression that
spans several lines gives its first and last line with `...` between them.
The argument is located as `location` locates it: a variable gives the line
of its definition and an input gives its name. Any other expression, such as
a function call, gives `""`.

### Parameters

| Name | Description |
| --- | --- |
| `value` | The expression to locate. It may be `null`. |

### Examples

A literal gives the line it is written on.

```lina
import Runtime from "lina::Runtime"
---
Runtime.locationString([19.99, 5])
```

```json output
"Runtime.locationString([19.99, 5])"
```

A variable gives the line of its definition, an input its name, and a
function call nothing.

```json input
{ "sku": "A1" }
```

```lina
import Runtime from "lina::Runtime"
var lines = [{ sku: "A1", qty: 2 }]
---
{
  lines: Runtime.locationString(lines),
  input: Runtime.locationString(payload),
  call: Runtime.locationString(sum([1, 2]))
}
```

```json output
{
  "lines": "var lines = [{ sku: \"A1\", qty: 2 }]",
  "input": "payload",
  "call": ""
}
```

## `orElse`

Returns the `result` of `previous` when it reports success, and otherwise
calls `orElse` and returns its value. `previous` is what `try` returns. The
fallback is called only on failure, and a failure inside it is not caught.
The fallback must be a function without parameters, also when `previous`
succeeded: `Runtime.orElse(r, 0)` fails with `TypeMismatch`, and a constant
after infix `orElse`, as in `try(f) orElse 0`, is a compile error
(`LC024`). Write `try(f) orElse () -> 0`.

`previous` must be an object with a Boolean `success`; anything else, even
`null`, is an error.

### Parameters

| Name | Description |
| --- | --- |
| `previous` | The result of `try`. |
| `orElse` | A function without parameters that gives the fallback value. |

### Examples

A price that is not a number falls back to 0.

```lina
import Runtime from "lina::Runtime"
---
Runtime.orElse(Runtime.try(() -> "12a" as Number), () -> 0)
```

```json output
0
```

A successful conversion keeps its result, so the fallback is not used.

```lina
import Runtime from "lina::Runtime"
---
Runtime.orElse(Runtime.try(() -> "12" as Number), () -> 0)
```

```json output
12
```

Applied to each item, the fallback replaces only the values that fail.

```lina
import Runtime from "lina::Runtime"
---
["19.90", "n/a", "7"] map (text) -> Runtime.orElse(Runtime.try(() -> text as Number), () -> null)
```

```json output
[
  19.9,
  null,
  7
]
```

## `orElseTry`

Returns `previous` unchanged when it reports success, and otherwise calls
`orElse` inside `try` and returns that `TryResult`. Unlike `orElse`, the
result is again a `TryResult`, so calls can be chained, and a failure in the
fallback is caught. The fallback must be a function without parameters,
as for `orElse`.

### Parameters

| Name | Description |
| --- | --- |
| `previous` | The result of `try`. |
| `orElse` | A function without parameters to try when `previous` failed. |

### Examples

The fallback runs because the first conversion fails.

```lina
import Runtime from "lina::Runtime"
---
Runtime.orElseTry(Runtime.try(() -> "x" as Number), () -> 7)
```

```json output
{
  "success": true,
  "result": 7
}
```

A successful result is returned as it is.

```lina
import Runtime from "lina::Runtime"
---
Runtime.orElseTry(Runtime.try(() -> "5" as Number), () -> 7)
```

```json output
{
  "success": true,
  "result": 5
}
```

When the fallback fails too, the result reports its failure.

```lina
import Runtime from "lina::Runtime"
---
Runtime.orElseTry(Runtime.try(() -> "x" as Number), () -> "y" as Number).error.message
```

```json output
"cannot convert String `\"y\"` to Number"
```

## `prop`

Returns the property `propertyName` that the host provides, as a string, or
`null` when there is no such property. The `lina` command reads properties
from the files given with `--properties`, in `.properties` or YAML format;
every value is a string, numbers too. The host must grant the `Properties`
privilege; without it the call fails.

### Parameters

| Name | Description |
| --- | --- |
| `propertyName` | The name of the property, such as `"app.region"`. |

### Examples

The file `app.properties` is given with `--properties`. A property that is
missing gives `null`.

```properties file="app.properties"
app.region=emea
app.retries=3
```

```lina args="--properties app.properties"
import Runtime from "lina::Runtime"
---
{
  region: Runtime.prop("app.region"),
  retries: Runtime.prop("app.retries"),
  timeout: Runtime.prop("app.timeout")
}
```

```json output
{
  "region": "emea",
  "retries": "3",
  "timeout": null
}
```

With `--untrusted`, the host grants no privileges.

```lina args="--untrusted"
import Runtime from "lina::Runtime"
---
Runtime.prop("app.region")
```

```text error
error[LR009]: this run does not have the privilege `Properties`
```

## `props`

Returns all properties the host provides, as an object from name to string
value. The `lina` command lists them sorted by name; without `--properties`
the object is empty. The host must grant the `Properties` privilege.

### Examples

The properties of the file `app.properties`.

```properties file="app.properties"
app.retries=3
app.region=emea
```

```lina args="--properties app.properties"
import Runtime from "lina::Runtime"
---
Runtime.props()
```

```json output
{
  "app.region": "emea",
  "app.retries": "3"
}
```

## `run`

Compiles and runs another script, as `eval` does, and writes its value in
the script's output format. `fs`, the inputs and the configuration work as
for `eval`, and so do failures.

On success the result is `{ success: true, result: { value, mimeType,
encoding, logs } }`: `value` is the written output as a Binary, `mimeType`
the format from the script's `output` directive, and `encoding` the
encoding, `"UTF-8"` unless the directive sets another. Give the script an
`output` directive: without one, the output format is not JSON.

### Parameters

| Name | Description |
| --- | --- |
| `fileToExecute` | The name of the file in `fs` to run. |
| `fs` | The files, as an object from file name to source text, as for `eval`. |
| `readerInputs` | Inputs given as bytes, as for `eval`. Defaults to `{}`, which `null` also stands for. |
| `inputValues` | Inputs given as values, as for `eval`. Defaults to `{}`, which `null` also stands for. |
| `configuration` | Options, as for `eval`. Defaults to `{}`, which `null` also stands for. |

### Examples

The script writes JSON. The written bytes are a Binary, which the JSON
writer of the calling script shows as Base64; `as String` gives the text.

```lina cli
import Runtime from "lina::Runtime"
---
Runtime.run("main.lina", { "main.lina": "output application/json\n---\n{ total: 6 * 7 }" })
```

```json output
{
  "success": true,
  "result": {
    "value": "ewogICJ0b3RhbCI6IDQyCn0=",
    "mimeType": "application/json",
    "encoding": "UTF-8",
    "logs": []
  }
}
```

The order lines become CSV text.

```lina cli
import Runtime from "lina::Runtime"
var lines = [{ sku: "A1", qty: 2 }, { sku: "B7", qty: 1 }]
---
Runtime.run("main.lina", { "main.lina": "output application/csv\n---\npayload" }, {}, { payload: lines })
  .result.value as String
```

```json output
"sku,qty\nA1,2\nB7,1\n"
```

## `runUrl`

Reads the script at `url`, as `readUrl` reads a resource, and runs it as
`run` does: the result is the same `TryResult`, with the written output.
The script is a file of its own named after the URL's last segment.

The host must grant both the `Resource` and the `Execution` privilege, and
must allow the URL; see `evalUrl` for the URLs the `lina` command reads. A
URL it cannot read fails the calling script.

### Parameters

| Name | Description |
| --- | --- |
| `url` | Where the script is, such as `"file:report.lina"`. |
| `readerInputs` | Inputs given as bytes, as for `eval`. Defaults to `{}`, which `null` also stands for. |
| `inputValues` | Inputs given as values, as for `eval`. Defaults to `{}`, which `null` also stands for. |
| `configuration` | Options, as for `eval`. Defaults to `{}`, which `null` also stands for. |

### Examples

The file `report.lina` next to the script writes the order lines as CSV.
The script runs with `--file-root .`, which lets it read `file:` URLs in its
directory.

```text file="report.lina"
output application/csv
---
payload map (line) -> { sku: line.sku, total: line.qty * line.price }
```

```lina cli args="--file-root ."
import Runtime from "lina::Runtime"
---
Runtime.runUrl("file:report.lina", {}, {
  payload: [{ sku: "A1", qty: 2, price: 9.5 }, { sku: "B7", qty: 1, price: 5 }]
})
```

```json output
{
  "success": true,
  "result": {
    "value": "c2t1LHRvdGFsCkExLDE5CkI3LDUK",
    "mimeType": "application/csv",
    "encoding": "UTF-8",
    "logs": []
  }
}
```

Without `--file-root`, the `lina` command reads no `file:` URLs.

```lina cli
import Runtime from "lina::Runtime"
---
Runtime.runUrl("file:report.lina")
```

```text error
reading `file:report.lina` is not allowed: the host grants no file access
```

## `try`

Calls `delegate` and returns a `TryResult` instead of failing. When the
call succeeds the result is `{ success: true, result }`, where `result` is
the value, `null` included. When it fails the result is `{ success: false,
error }`, where `error` has these fields:

- `kind`: the name of the kind of error, such as `"UserFailure"` for
  `fail`, `"InvalidNumber"` for a text that is not a number, or
  `"DivisionByZero"`. The [error codes](/lina/reference/error-codes/#error-kinds)
  list every kind.
- `message`: the error message.
- `location`: a string that shows the source line with the failing
  expression marked, as `locationString` in a `Location` does.
- `stack`: the calls that led to the failure, innermost first, each as text
  like `"main (script:3:19)"`.

Exceeding a limit, such as the run's time limit, is never caught: the run
ends. The argument must be a function without parameters; anything else is
an error.

### Parameters

| Name | Description |
| --- | --- |
| `delegate` | A function without parameters to call. |

### Examples

A successful conversion.

```lina
import Runtime from "lina::Runtime"
---
Runtime.try(() -> "42.50" as Number)
```

```json output
{
  "success": true,
  "result": 42.5
}
```

The full shape of a failure.

```lina
import Runtime from "lina::Runtime"
---
Runtime.try(() -> 1 / 0)
```

```json output
{
  "success": false,
  "error": {
    "kind": "DivisionByZero",
    "message": "division by zero",
    "location": "\n3| Runtime.try(() -> 1 / 0)\n                     ^^^^^",
    "stack": [
      "main (script:3:19)"
    ]
  }
}
```

Checking each line keeps the good ones and reports the others.

```json input
[{ "sku": "A1", "qty": "2" }, { "sku": "B7", "qty": "two" }]
```

```lina
import Runtime from "lina::Runtime"
var checked = (line, attempt) ->
  if (attempt.success) { sku: line.sku, qty: attempt.result }
  else { sku: line.sku, problem: attempt.error.message }
---
payload map (line) -> checked(line, Runtime.try(() -> line.qty as Number))
```

```json output
[
  {
    "sku": "A1",
    "qty": 2
  },
  {
    "sku": "B7",
    "problem": "cannot convert String `\"two\"` to Number"
  }
]
```

## `version`

Returns the language level that the runtime implements, as a string. It
is `"0.1"`. It is not the version of the `lina` command, which
`lina --version` prints.

### Examples

The language level.

```lina
import Runtime from "lina::Runtime"
---
Runtime.version()
```

```json output
"0.1"
```

## `wait`

Waits `timeout` milliseconds and returns `value` unchanged. A negative or
zero timeout does not wait, and a fractional one is cut to whole
milliseconds. The wait counts toward the run's time limit: a wait that would
pass the limit ends when the limit is reached, and the run fails.

### Parameters

| Name | Description |
| --- | --- |
| `value` | The value to return. It may be `null`. |
| `timeout` | How long to wait, in milliseconds. |

### Examples

The value comes back after 10 milliseconds.

```lina cli
import Runtime from "lina::Runtime"
---
Runtime.wait("ready", 10)
```

```json output
"ready"
```

A wait longer than the time limit set with `--timeout` ends the run.

```lina cli args="--timeout 100ms"
import Runtime from "lina::Runtime"
---
Runtime.wait("ready", 5000)
```

```text error
error[LR011]: the run exceeded its time limit
```

# Types

## `TryResult`

```text
type TryResult<T> = { success: true, result: T } | { success: false, error: Object }
```

What `try` and `orElseTry` return, and what `orElse` and `orElseTry` take.
After `try`, `error` is `{ kind: String, message: String, location: String,
stack: Array<String> }`.

`eval`, `run`, `evalUrl` and `runUrl` return the same shape with other
contents: `result` is `{ value, logs }` (`run` and `runUrl` add `mimeType`
and `encoding`), and `error` is `{ kind, message, location: Location, stack?,
logs }`. Each entry of `logs` is `{ level: String, timestamp: String,
message: String }`.

## `Location`

Use `locationString` to show the line with carets under the expression.
For an input such as `payload`, this field contains the input name and is
the only field present.

For a span in a script, `sourceIdentifier` names the module and `text`
contains a short excerpt. An editor can use `start` and `end` to select the
span. Each position has three numeric fields.

| Field | How to count |
| --- | --- |
| `line` | The first line is 1. |
| `column` | The first character of the line is at column 1. |
| `index` | The number of characters before the position, starting at 0. |

## `DataFormatDescriptor`

Each entry from `dataFormatsDescriptor()` describes one format. To pick a
reader for a file, check `extensions` for the suffix including its dot. For
an HTTP request, compare its media type with `acceptedMimeTypes`.

| Field | Meaning |
| --- | --- |
| `name` | The identifier Lina uses for the format. |
| `binary` | Whether the format works with bytes. |
| `defaultMimeType` | The media type Lina chooses for this format. |
| `defaultEncoding` | The default character encoding. |
| `readerProperties` | Options for parsing input. |
| `writerProperties` | Options for encoding output. |

A property descriptor gives the option's `name`, `optional` flag,
`defaultValue`, `description` and `possibleValues`. A Boolean option lists
both `true` and `false`. An empty list means the descriptor has no
enumeration for that option.
