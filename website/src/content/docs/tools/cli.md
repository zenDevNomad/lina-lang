---
title: Command line
description: Run, check, format and inspect Lina scripts with the lina command.
sidebar:
  order: 1
---

Everything Lina does on your machine goes through one executable, `lina`. This page covers the commands you use day to day. Every command rejects unknown flags with exit code 2, and `lina <command> --help` lists the options of one command.

| Command | What it does |
| --- | --- |
| `lina run` | Runs a script on its inputs and writes the output. |
| `lina check` | Compiles scripts without running them and prints their diagnostics. |
| `lina analyze` | Type-checks one script, optionally in strict mode. |
| `lina fmt` | Formats a script in place. |
| `lina stream-plan` | Tells whether a script streams its payload, and how. |
| `lina repl` | An interactive session; see [REPL](/lina/tools/repl/). |
| `lina unit` | Runs tests written with `lina::Test`; see [Testing](/lina/tools/testing/). |
| `lina dap` | A debugger for editors; see [Debugger](/lina/tools/debugger/). |
| `lina fetch` | Downloads the dependencies of a project. |
| `lina serve` | A long-lived worker that hosts talk to over JSON-RPC. |

`lina --version` prints the version and the git commit it was built from.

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

### Read from standard input

Pass `-i payload=-` to pipe JSON into `greet.lina`.

```lina title="greet.lina" test="stdin"
output application/json
---
{ greeting: `Hello, ${payload.name}!`, languages: sizeOf(payload.languages) }
```

```json test="stdin" input
{ "name": "Ada", "languages": ["Rust", "OCaml"] }
```

```sh
echo '{"name": "Ada", "languages": ["Rust", "OCaml"]}' | lina run -f greet.lina -i payload=-
```

```json title="Output" test="stdin" output
{
  "greeting": "Hello, Ada!",
  "languages": 2
}
```

### Streaming

`--stream` reads the payload record by record when the script's body is a pipeline over `payload` (`map`, `filter` and `flatMap` stages, optionally ending in an aggregate such as `sum` or `sizeOf`). Memory then stays flat however large the input is. A script can also ask for it in its header with `streaming=true` on its `payload` input. See [Streaming large inputs](/lina/guide/streaming/).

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
| `--timeout DURATION` | Wall-clock limit: `500ms`, `10s`, `2m`, `1h`, or a number of seconds. No timeout by default. |
| `--max-steps N` | Most evaluation steps (function calls and items processed by built-in functions). Default unlimited. |
| `--max-depth N` | Deepest nesting of function calls, recursion included. Default 10 000. |
| `--max-string-size SIZE` | Longest string a function may build, in bytes or with a `K`, `M` or `G` suffix. Default 256M. |
| `--max-items N` | Most items an array or object may hold. Default 100 000 000. |
| `--max-json-depth N` | Deepest nesting the JSON reader accepts. Default 1 000. |
| `--max-output-size SIZE` | Most bytes the output may have. Default unlimited. |
| `--max-memory SIZE` | Most heap memory a run may hold, its parsed inputs included. Default unlimited. |
| `--time-zone ZONE` | The zone of `now()` and of conversions that need one: an IANA name such as `Europe/Berlin` or an offset such as `+02:00`. Default: the system zone. |

A run that exceeds a limit ends with error `LR010`, or `LR011` for the timeout. Scripts cannot catch either.

### What a script may reach

By default the CLI denies access to environment variables and `file:` URLs. Module roots also provide classpath resources. Use a dedicated script directory and grant only the roots you need.

| Flag | Meaning |
| --- | --- |
| `--privileges NAME[,NAME...]` | Grants exactly these privileges: `Environment` (environment variables), `Resource` (reading URLs), `Execution` (running other scripts) and `Properties` (property lookups). Without the flag, everything except `Environment` is granted. |
| `--untrusted` | Denies all runtime privileges and skips project dependencies and `LINA_PATH`. Explicit `--path` directories still apply. Set resource limits separately. |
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

Type-checks one script and prints its errors and warnings. Problems in code without declared types are warnings; `--strict` turns every warning into an error, which suits CI. See [Types and schemas](/lina/guide/types-and-schemas/).

## `lina fmt`

```text
lina fmt FILE [--check]
```

Formats a script in place, keeping its comments. With `--check` it changes nothing and exits 1 when the file is not formatted. A script with a syntax error is left alone and reported as `lina check` reports it, with exit code 4. See [Formatter](/lina/tools/formatter/).

## `lina fetch`

```text
lina fetch [DIR] [--locked] [--update]
```

Downloads the dependencies listed in the project's `lina.toml` (in `DIR` or a directory above it) into `.lina/deps/` and writes `lina.lock`. Scripts inside the project can then import modules from those dependencies. `--locked` fails instead of changing `lina.lock`; `--update` picks the newest versions the requirements allow.

## `lina serve`

`lina serve` is a long-lived worker. It reads length-prefixed JSON-RPC requests on standard input and answers on standard output. Use a matching [Java client](/lina/embedding/java/#worker-processes) and executable. The [0.1.0-rc4 CLI](/lina/download/) uses [protocol 2](https://github.com/zenDevNomad/lina-lang/blob/cli-0.1.0-rc4/docs/serve.md) and accepts chunked payloads with `run_stream`. Upgrade the worker and Java client together.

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
| `severity` | `error`. |
| `code` | The stable error code; see [Error codes](/lina/reference/error-codes/). |
| `message` | The message. Its wording may improve between releases, so match on `code`. |
| `file` | The script file, `main` for script text given on the command line, the module for errors inside an imported module, or `null`. |
| `line`, `column` | The 1-based position in `file`, counted in characters, or `null`. |
| `help` | A hint for fixing the error, or `null`. |
| `data_path` | Where in the data the error happened, such as `payload.items[2].price` or `output.rows[0]`, or `null`. |

### Syntax and runtime errors

Errors name a stable code, the file, the line and the column. A script that does not parse is rejected before it runs, with exit code 4:

```lina title="broken.lina" test="parse"
output application/json
---
{
  id: payload.id,
  total: payload.qty *
}
```

```text title="Output" test="parse" error
error[LP001]: expected expression, found `}`
 --> broken.lina:6:1
```

Problems that only show up with real data stop the run with exit code 1 and point at the expression that failed:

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

Use the [error code reference](/lina/reference/error-codes/) to look up a diagnostic by its code.

## Exit codes

Exit codes are covered by the [stability promise](/lina/reference/stability/):

| Code | Meaning | Typical error codes |
| --- | --- | --- |
| 0 | Success. | |
| 1 | The script failed at run time (limits included), or a test failed. | `LR…` |
| 2 | The command line is invalid: an unknown flag, a missing value, an unknown time zone or format. | `LI002`, `LI091` |
| 3 | An input, output or properties file could not be read, written or parsed. | `LI001`, `LI003`, `LI004`, `LI005`, `LR007` |
| 4 | The script or a module it imports does not compile. | `LP…`, `LC…` |

## Next steps

- [Testing](/lina/tools/testing/): unit tests for your mappings.
- [Editor support](/lina/tools/editors/): run scripts from VS Code.
- [Error codes](/lina/reference/error-codes/): what each code means.
