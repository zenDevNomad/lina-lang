---
title: Command line
description: Run, check, format and inspect Lina scripts with the lina command.
---

To install the command, see [Download](/lina/download/). `lina <command> --help` lists every option of a command.

| Command | What it does |
| --- | --- |
| `lina run` | Runs a script on its inputs and writes the output. |
| `lina check` | Compiles scripts without running them and prints their diagnostics. |
| `lina analyze` | Type-checks one script, optionally in strict mode. |
| `lina fmt` | Formats a script in place. |
| `lina stream-plan` | Tells whether a script streams its payload, and how. |
| `lina repl` | Starts an interactive session. `:help` lists its commands. |
| `lina test` | Runs test cases that compare a script's result with a file, as in the [quickstart](/lina/getting-started/quickstart/#test-a-script). |
| `lina unit` | Runs tests of single functions, written with [`lina::Test`](/lina/reference/stdlib/lina-test/). |
| `lina dap` | Connects the debugger of an editor, over the Debug Adapter Protocol. |
| `lina fetch` | Downloads the dependencies of a project. |
| `lina serve` | Runs scripts for another program, over JSON-RPC. |

## `lina run`

```text
lina run -f SCRIPT [-i NAME=FILE]... [-li NAME=JSON]... [-p NAME=VALUE]... [-o FILE] [options]
```

`-f` names the script file. Each `-i` binds an input to a file; the format comes from the file's extension (`.json`, `.xml`, `.csv`, `.yaml`, `.txt`, …) unless the script declares it in an `input` directive. `NAME=-` reads standard input. The output goes to standard output, or to the file given with `-o`.

With this script:

```lina title="summary.lina" test="run" args="-li limit=1 -p region=EU"
output application/json
---
{
  region: params.region,
  orders: sizeOf(payload.orders),
  shown: payload.orders[0 to limit - 1] map (order) -> order.id
}
```

```json title="orders.json" test="run" input
{ "orders": [{ "id": "A-17" }, { "id": "A-18" }] }
```

the command

```sh
lina run -f summary.lina -i payload=orders.json -li limit=1 -p region=EU
```

prints:

```json title="Output" test="run" output
{
  "region": "EU",
  "orders": 2,
  "shown": [
    "A-17"
  ]
}
```

`-li` (`--literal-input`) gives an input as JSON text on the command line, and `-p` (`--param`) a string parameter that the script reads as `params.NAME`.

### Inputs and outputs

| Flag | Meaning |
| --- | --- |
| `-f`, `--file FILE` | The script. Without `-f`, the first positional argument is the script text itself. |
| `-i`, `--input NAME=FILE` | An input read from a file, or from standard input with `NAME=-`. |
| `-li`, `--literal-input NAME=JSON` | An input given as JSON on the command line. It is always read as JSON, also when the script declares another format for the input; text that is not JSON fails with exit code 3. |
| `-p`, `--param NAME=VALUE` | A string parameter, visible as `params.NAME`. |
| `-o`, `--output FILE` | Write the output to a file. `-o -` is standard output. |
| `--stdin-format FORMAT` | The format of standard input when the script declares none: a media type such as `application/xml` or an extension such as `xml`. Default: JSON. |
| `--path DIR[:DIR...]` | Directories that `import` loads modules from. Repeatable. Separate several directories as in `PATH`. The directories in the `LINA_PATH` environment variable come after these. |
| `--properties FILE` | Values for the property lookup functions, from a `.properties` or YAML file. Repeatable; later files win. |

```sh
curl -s https://example.test/orders | lina run -f totals.lina -i payload=-
lina run --stdin-format xml -f invoice.lina -i payload=- < invoice.xml
lina run -f report.lina -i payload=orders.json -i rates=rates.csv -o report.csv
```

### Streaming

`--stream` reads the payload record by record when the script's body is a pipeline over `payload` (`map`, `filter` and `flatMap` stages, optionally ending in an aggregate such as `sum` or `sizeOf`). Memory use then stays the same however large the input is. A script can also ask for it in its header with `streaming=true` on its `payload` input.

JSON arrays, NDJSON, CSV, flat files, Avro files and repeated XML elements can stream. A script that sorts, or that uses `payload` in a second place, needs the whole input in memory.

`lina stream-plan SCRIPT [--json]` shows whether a script streams, without running it:

```text
$ lina stream-plan totals.lina
streamable: yes
head: payload.orders
stages: map
terminal: records
output: application/json
```

### Limits and time

| Flag | Meaning |
| --- | --- |
| `--timeout DURATION` | Time for a run: `500ms`, `10s`, `2m`, `1h` or a number of seconds. Default: unlimited. |
| `--max-steps N` | Evaluation steps: function calls and items processed by built-in functions. Default: unlimited. |
| `--max-depth N` | Nested function calls, recursion included. Default: 10,000. |
| `--max-string-size SIZE` | Length of a string that a function builds, in bytes or with a `K`, `M` or `G` suffix. Default: 256M. |
| `--max-items N` | Items in one array or object. Default: 100,000,000. |
| `--max-json-depth N` | Nesting depth of JSON input. Default: 1,000. |
| `--max-output-size SIZE` | Size of the output. Default: unlimited. |
| `--max-memory SIZE` | Memory of a run, including its parsed inputs. Default: unlimited. |
| `--time-zone ZONE` | The zone of `now()` and of conversions that need one: an IANA name such as `Europe/Berlin` or an offset such as `+02:00`. Default: the system zone. |

A run that exceeds a limit ends with error `LR010`, or `LR011` for the timeout. Scripts cannot catch either.

### What a script may reach

By default a script cannot read environment variables, `file:` URLs or the network. `readUrl("classpath:…")` reads any file under the `--path` directories, so keep files that a script must not see out of them. No option allows `http:` or `https:` URLs.

| Flag | Meaning |
| --- | --- |
| `--privileges NAME[,NAME...]` | Grants exactly these privileges: `Environment` (environment variables), `Resource` (reading URLs), `Execution` (running other scripts) and `Properties` (property lookups). Without the flag, everything except `Environment` is granted. |
| `--untrusted` | Denies all runtime privileges and skips project dependencies and `LINA_PATH`. Explicit `--path` directories still apply. It sets no limits, so add those from [Limits and time](#limits-and-time). |
| `--file-root DIR` | Lets `readUrl("file:…")` read files under `DIR`, and nowhere else. Without it every `file:` URL is refused with `LR009`. |

### Diagnostics, tracing and logging

| Flag | Meaning |
| --- | --- |
| `--diagnostics text\|json\|sarif` | How errors are printed on standard error. |
| `--trace` | Print phase timings and run metrics on standard error, one JSON object per line. |
| `--log-format text\|json` | How `log` prints on standard error. |
| `-w`, `--watch` | Run again each time the script, an input or an imported module changes. Needs `-f`. |

`--trace` prints one line per phase (`parse`, `check`, `compile`, `read`, `eval`, `write`) and a final `stats` line with the number of evaluation steps, the deepest call nesting, allocations and the run time (shortened here):

```text
{"event":"phase","phase":"parse","ms":0.194}
{"event":"phase","phase":"eval","ms":0.311}
{"event":"stats","ok":true,"streamed":false,"steps":9,"peak_depth":2,"allocations":64,"allocated_bytes":71160,"run_ms":0.852,"elapsed_ms":4.623}
```

`--watch` polls every 250 ms, so it works on network drives too. Each run prints its output or its error, followed by a `[watch] run N finished (exit C)` line on standard error. Press Ctrl-C to stop.

## `lina check`

```text
lina check [--path DIR[:DIR...]] [--diagnostics text|json|sarif] [-q] [--cost] FILE...
```

Compiles every file and the modules it imports, without running anything. Files that compile print `ok: FILE` unless `-q` is given; the others print their diagnostics. A script that declares its input type gets its operations checked against it:

```lina title="typed.lina" test="check" cmd="check"
input payload: { items: Array<{ price: Number, qty?: Number }> }
output application/json
---
payload.items map (item) -> item.price * item.qty
```

```text title="lina check typed.lina" test="check" error
error[LC017]: `*` cannot be applied to `Number` and `Number | Null`: it fails for `Number` and `Null`
--> typed.lina:4:29
```

`--cost` also estimates how the work of each script grows with the size of its inputs, from the compiled program:

```text
$ lina check -q --cost totals.lina
cost: totals.lina: O(n^2), worst at totals.lina:3:1
```

The estimate is a degree in `n`, the size of the collections the script iterates: a `map` inside a `map` is `O(n^2)`, and recursion is `unbounded`. It is a hint for finding accidentally quadratic mappings before they meet large data, not a bound.

`--diagnostics sarif` prints one SARIF 2.1.0 log on standard output, which code scanning tools such as GitHub code scanning read.

## `lina analyze`

```text
lina analyze FILE [--strict]
```

Type-checks one script and prints its errors and warnings. Problems in code without declared types are warnings; `--strict` turns them into errors, except `LC023` and `LC025`, which suits CI.

## `lina fmt`

```text
lina fmt FILE [--check]
```

Formats a script in place, keeping its comments. With `--check` it changes nothing and exits 1 when the file is not formatted. A script with a syntax error is left alone and reported as `lina check` reports it, with exit code 4.

## `lina fetch`

```text
lina fetch [DIR] [--locked] [--update]
```

Downloads the dependencies listed in the project's `lina.toml` (in `DIR` or a directory above it) into `.lina/deps/` and writes `lina.lock`. Scripts inside the project can then import modules from those dependencies. `--locked` fails instead of changing `lina.lock`; `--update` picks the newest versions the requirements allow.

## `lina serve`

`lina serve` keeps running and executes scripts for another program. It reads length-prefixed JSON-RPC requests on standard input and answers on standard output, as the [protocol description](https://github.com/zenDevNomad/lina-lang/blob/v0.1.0/docs/serve.md) explains.

## Error output

By default errors are printed with the file, line, column and the source line:

```text
error[LP001]: expected expression, found `}`
 --> orders.lina:3:5
  |
3 | {a: }
  |     ^
  = help: check the token at this location and the expression just before it
```

An error that depends on the data stops the run and points at the expression that failed:

```json title="bad.json" test="runtime" input
{ "lines": [{ "qty": "2" }, { "qty": "two" }] }
```

```lina title="quantities.lina" test="runtime"
output application/json
---
payload.lines map (line) -> line.qty as Number
```

```text title="Output" test="runtime" error
error[LR002]: cannot convert String `"two"` to Number
 --> quantities.lina:3:29
```

With `--diagnostics json`, each error is one JSON object on its own line of standard error:

```lina title="typed.lina" test="json" args="--diagnostics json"
input payload: { items: Array<{ price: Number, qty?: Number }> }
---
payload.items map (item) -> item.price * item.qty
```

```text title="Standard error" test="json" error
{"severity":"error","code":"LC017","message":"`*` cannot be applied to `Number` and `Number | Null`: it fails for `Number` and `Null`","file":"typed.lina","line":3,"column":29,"help":null,"data_path":null}
```

| Field | Meaning |
| --- | --- |
| `severity` | `error`, or `warning` for the warnings of `lina check`. |
| `code` | The error code, listed in the [error reference](https://github.com/zenDevNomad/lina-lang/blob/v0.1.0/docs/error-codes.md). A code keeps its meaning in later releases. |
| `message` | The message. Its wording may improve between releases, so match on `code`. |
| `file` | The script file, `main` for script text given on the command line, the module for errors inside an imported module, or `null`. |
| `line`, `column` | The 1-based position in `file`, counted in characters, or `null`. |
| `help` | A hint for fixing the error, or `null`. |
| `data_path` | Where in the data the error happened, such as `payload.items[2].price` or `output.rows[0]`, or `null`. |

## Exit codes

| Code | Meaning | Typical error codes |
| --- | --- | --- |
| 0 | Success. | |
| 1 | The script failed at run time (limits included), or a test failed. | `LR…` |
| 2 | The command line is invalid: an unknown flag, a missing value, an unknown time zone or format. | `LI002`, `LI091` |
| 3 | An input, output or properties file could not be read, written or parsed, or an input is missing or does not match its declared type. | `LI001`, `LI003` to `LI007`, `LR007` |
| 4 | The script or a module it imports does not compile. | `LP…`, `LC…` |
