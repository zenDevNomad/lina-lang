# Command line

`lina` runs Lina scripts. This page covers `lina run`, `lina check`, `lina repl`, `lina dap` and `lina unit` (see [testing.md](testing.md)). `lina serve`, a long-lived worker for hosts, is described in [serve.md](serve.md). The other commands (`eval`, `stream-plan`, `analyze`, `fmt`, `test`, `parse`, …) keep their own options; `lina help COMMAND` or `lina COMMAND --help` shows their usage. `lina eval` and `lina test` run on the same engine as `lina run`.

`lina eval <script> [--payload '<json>' | --payload-file <file>] [--input name=<json>]... [--input-file name=<file>]...` runs a script and writes its output to standard output. `--payload` and `--input` take JSON text, read as JSON whatever format the script declares (text that is not JSON fails with exit code 3); file inputs are read in the format the script declares, else in that of their extension. When the script streams (see [Streaming](#streaming)) and the payload is a file in a format that streams, the payload is read and the output written one record at a time; `lina stream-plan <script> [--json]` shows whether that applies. Exit codes are those of `lina run`.

```text
lina --help              list the commands
lina <command> --help    options of one command
lina --version           version and git commit
```

`--version` prints a line such as `lina 0.1.0 (commit 0123456789ab)`. The commit comes from `git` at build time, or from the `LINA_GIT_COMMIT` environment variable when the build has no `.git` directory; without either, it is left out.

Every command rejects unknown flags with exit code 2.

## `lina run`

```text
lina run [-f script.lina | SCRIPT] [-i name=file|-]... [-li name=json]... [-p name=value]...
         [-o file] [--path dir[:dir]...] [--properties file]... [--stdin-format format] [--time-zone zone]
         [--timeout duration] [--max-steps n] [--max-depth n] [--max-string-size size] [--max-items n] [--max-output-size size] [--max-json-depth n] [--max-memory size]
         [--file-root dir] [--privileges list | --untrusted] [--stream] [-w]
         [--diagnostics text|json|sarif] [--trace] [--log-format text|json]
```

Script, inputs, output and privileges:

| Flag | Meaning |
| --- | --- |
| `-f`, `--file FILE` | The script file. Without it, the first positional argument is the script text. |
| `-i`, `--input NAME=FILE` | An input read from a file. The format comes from the extension (`.json`, `.xml`, `.csv`, `.yaml`, `.txt`, `.bin`, …) unless the script declares it with an `input` directive. `NAME=-` reads standard input. An input the script declares with an `input` directive must be given: without it the run fails with `LI007` and exit code 3, naming the input and its format, and never reads it as empty. Give an empty file (`-i payload=/dev/null`) to read a declared input as empty. A name given twice, with `-i` or `-li`, and the name `params`, which `-p` fills, are usage errors. |
| `-li`, `--literal-input NAME=JSON` | An input given as JSON text on the command line. It is always read as JSON, also when the script declares another format for the input; text that is not JSON fails with exit code 3. Give data in other formats as a file or on standard input. |
| `-p`, `--param NAME=VALUE` | A string parameter, visible to the script as `params.NAME`. |
| `-o`, `--output FILE` | Write the output to a file instead of standard output. `-o -` is standard output. |
| `--file-root DIR` | Lets `readUrl("file:…")` read files under `DIR` and nowhere else: `file:data/rates.json` is relative to `DIR`; `file:///abs/path` and `file://localhost/abs/path` must be inside it, and symbolic links are followed only when they are relative and stay inside it (see [Files scripts read](hosts.md#files-scripts-read)). Without the flag every `file:` URL is refused (`LR009`). |
| `--path DIR[:DIR...]` | Directories that `import` may load modules from, and that `readUrl("classpath://…")` reads files from. Repeatable. Several directories in one value are separated as in `PATH`: by `:` on Linux and macOS, by `;` on Windows. Windows also accepts `:`, except after a drive letter, so `C:\lib;D:\mods` and `C:\lib:D:\mods` both name two directories (a one-letter relative directory such as `a:b` reads as the drive-relative path `a:b` there). The directories in the `LINA_PATH` environment variable, written the same way, come after those given with `--path` (in `lina run`, `lina check`, `lina repl` and `lina serve`). Flat file schemas, Avro schemas and Protobuf descriptors named in `input` and `output` directives are found in the script's directory and these directories; those named in `read` and `write` calls in these directories only (see [External resources](spec/formats.md#formats.common.resources)). |
| `--properties FILE` | Values for `prop()` and `props()`, from a Java `.properties` file or YAML (flattened to dotted keys). Repeatable; later files win. |
| `--privileges NAME[,NAME...]` | Grants the script exactly these privileges: `Environment` (`envVar`, `envVars`), `Resource` (`readUrl`, `evalUrl`, `runUrl`), `Execution` (`eval`, `run`, `evalUrl`, `runUrl`) and `Properties` (`prop`, `props`). Names match ignoring case; other names grant nothing. A call that needs a privilege not granted fails with `LR009`, naming the privilege. Without the flag Lina grants `Resource`, `Execution` and `Properties`; it grants `Environment` only when asked. `Resource` still reads only what `--path` and `--file-root` allow. |
| `--untrusted` | Grants no runtime privileges and skips project dependencies and `LINA_PATH`. Imports can use the script directory, the standard library and explicit `--path` roots. |

Execution, limits and diagnostics:

| Flag | Meaning |
| --- | --- |
| `--stream` | Read the payload (a file or standard input) record by record when the script streams; see [Streaming](#streaming). Also on when the script declares `streaming=true` on its `payload` input or `deferred=true` on its output. |
| `--stdin-format FORMAT` | The format of standard input when the script declares none: a media type (`application/xml`) or an extension (`xml`). Default: JSON. |
| `--time-zone ZONE` | The zone of `now()` and of conversions that need one: an IANA name (`Europe/Berlin`) or an offset (`+02:00`). Default: the system zone. |
| `--timeout DURATION` | Wall-clock limit for the run, compiling the script included: `500ms`, `10s`, `2m`, `1h`, or a number of seconds. No timeout by default. |
| `--max-steps N` | Most evaluation steps (function calls and items processed by builtins). Default unlimited. |
| `--max-depth N` | Deepest nesting of function calls, counting recursion. Default 10 000. |
| `--max-string-size SIZE` | Longest string a function may build, in bytes or with a `K`, `M` or `G` suffix. Default 256M. It also bounds an output in a format other than JSON, which is built as one string before it is written. |
| `--max-items N` | Most items an array or object may hold. Default 100 000 000. |
| `--max-json-depth N` | Deepest nesting of arrays and objects the JSON reader accepts in inputs and `read`. Default 1 000. |
| `--max-output-size SIZE` | Most bytes the output may have, in bytes or with a `K`, `M` or `G` suffix. Default unlimited. A streamed run has written the output up to the limit when it stops. |
| `--max-memory SIZE` | Most heap memory the run may hold, in bytes or with a `K`, `M` or `G` suffix: what it allocates while it runs and has not freed, its parsed inputs included ([The memory limit](hosts.md#the-memory-limit)). Default unlimited. |
| `--diagnostics text\|json\|sarif` | How errors are printed on standard error (see below). |
| `--trace` | Print phase timings and run metrics on standard error, one JSON object per line; see [Tracing](#tracing). |
| `--log-format text\|json` | How `log` prints on standard error: `text` (default) is `prefix - value`, the value as Lina prints it; `json` is one object per call, see [Tracing](#tracing). |

A run that reaches a resource limit reports `LR010`. A timeout reports `LR011`. Scripts cannot catch either error. Compilation also counts toward the timeout and has the same heap budget as execution.

The following commands read an order file, a JSON stream and an XML document.

```sh
lina run -f orders.lina -i payload=orders.json -o out.json
curl -s https://example.test/orders | lina run -i payload=- 'output application/csv --- payload.items'
lina run --stdin-format xml -i payload=- -f invoice.lina < invoice.xml
```

### Running untrusted scripts

Use `--untrusted` to revoke runtime privileges and skip project dependencies and `LINA_PATH`. Keep the script in a dedicated directory and pass only the module directories it needs with `--path`. Set limits separately. By default the engine has no deadline or cap on steps, output bytes or heap memory.

This example prints `16`. Adjust the limits to your workload and allow [memory headroom](hosts.md#the-memory-limit) for host buffers and concurrent runs.

```sh
lina run --untrusted --timeout 5s --max-steps 1000000 \
  --max-memory 128M --max-output-size 8M --max-string-size 4M \
  --max-items 100000 --max-depth 500 --max-json-depth 100 \
  --literal-input 'payload=[3,5,8]' 'output application/json --- sum(payload)'
```

### Streaming

A script streams when its body is a pipeline over `payload`:

- a head that selects an array: `payload` (a JSON array, NDJSON, CSV, a flat file without a structure, or an Avro container file), `payload.a.b` (the JSON array at that path of objects) or `payload.a.*b` (the XML elements `b` inside the first `a`);
- any number of `map`, `filter` and `flatMap` stages, whose functions may use the index (`$$`);
- optionally one function that reduces the items: `sizeOf`, `sum`, `avg`, `isEmpty`, `[0]`, `reduce`, `contains`, `joinBy`, `find`, `maxBy`, `minBy`, and from `lina::core::Arrays` `sumBy`, `countBy`, `firstWith`, `some` and `every`;
- for XML output, the body `{root: {record: pipeline}}`; otherwise records are written as JSON, NDJSON or CSV.

Nothing else in the script may refer to `payload`. A declared type of `payload` must describe the records alone: an array type for the head `payload`, or object types along the head's path whose other fields are optional; each record is then checked and read as its type as it arrives ([declared input types](spec/formats.md#formats.common.declared)). Such a script reads one record at a time and writes its output as it goes, so memory stays flat for payloads of any size (the CI perf gate runs 100 MB JSON, NDJSON, CSV and XML payloads in under 64 MiB). The output is byte for byte that of a materialized run: a document without records at the head's path (an object where an array was expected, a missing name) is run whole. Two things differ: an error in a later record leaves the output of the earlier records written, and `log` or `random` calls in different stages interleave per record. `lina stream-plan <script> [--json]` shows the plan or why there is none.

```sh
lina stream-plan orders.lina
lina run --stream -f orders.lina -i payload=orders-100mb.json -o out.json
```

### Tracing

`--trace` prints one JSON object per line on standard error: a `phase` line for each phase, in order, then one `stats` line.

```text
{"event":"phase","phase":"parse","ms":0.194}
{"event":"phase","phase":"check","ms":0.423}
{"event":"phase","phase":"compile","ms":1.671}
{"event":"phase","phase":"read","ms":0.646}
{"event":"phase","phase":"eval","ms":0.311}
{"event":"phase","phase":"write","ms":0.053}
{"event":"stats","ok":true,"streamed":false,"steps":9,"peak_depth":2,"allocations":64,"allocated_bytes":71160,"run_ms":0.852,"elapsed_ms":4.623}
```

| Phase | Covers |
| --- | --- |
| `parse` | Reading the script file, parsing it, and reading the external schemas it names |
| `check` | The type checker, over the script and the modules it imports |
| `compile` | Everything else in compilation: lowering, and loading and parsing imported modules |
| `read` | Reading the input files and parsing them in their formats |
| `eval` | Evaluating the script |
| `write` | Writing the output in its format, to standard output or the `-o` file |

In the `stats` line, `steps` counts evaluation steps (what `--max-steps` bounds), `peak_depth` is the deepest nesting of function calls reached (what `--max-depth` bounds), `allocations` and `allocated_bytes` count the heap allocations of the run (reading, evaluating and writing) and the bytes they asked for, a reallocation counting as one allocation of its new size (memory freed again is not subtracted, so this is allocation traffic, not peak memory), `run_ms` is the run from reading the inputs to writing the output, and `elapsed_ms` is the whole command. `ok` is `false` when the command failed; a compile error ends the trace after the compile phases, before the diagnostic. A run whose payload is streamed (see [Streaming](#streaming)) prints `read` (the other inputs) and one `stream` phase, in which reading the payload, evaluating and writing are interleaved; its `steps` and `peak_depth` are 0. Times are wall-clock milliseconds, to the microsecond. `--trace` has no effect with `--watch`.

`--log-format json` prints each `log` call (and the rest of the `log` family) as one line:

```text
{"event":"log","level":"info","prefix":"seen","value":[2,4,6]}
```

`value` is the logged value as JSON; a value without a JSON form, such as a function, is given as the string the text format would print. `level` is `debug`, `info`, `warn` or `error`. The lines share standard error with `--trace` and `--diagnostics json`, so a log collector can read all three from one stream.

### Watching

`lina run --watch -f script.lina …` (or `-w`) runs the script, then runs it again each time a file it depends on changes: the script, every `-i` input file, the `--properties` files, and the `.lina` files under the script's directory and the `--path` roots. It polls every 250 ms, so it needs no file-event support and works on network drives, and starts the next run once the files have stopped changing for 100 ms, so that it does not read a file an editor is still writing. Each run prints its output (followed by a newline) or its error, and a `[watch] run N finished (exit C)` line on standard error. Ctrl-C stops. `--watch` needs `-f` and cannot be combined with an input from standard input (`-i name=-`).

## `lina repl`

```text
lina repl [--path dir[:dir]...] [FILE]
```

An interactive session. Type an expression to run it; type a directive (`var`, `type`, `import`, `ns`, `input`, `output` or `schema`) to keep it for later entries. A directive that declares a name already declared replaces the earlier one; a directive that does not compile is reported and dropped. Results are printed in `application/lina` until an `output` directive or `:output` says otherwise.

An entry continues on the next line while a bracket or string is open, or when the line ends with `\`, `->`, `=` or `,`; an empty line ends it early. With a terminal, lines can be edited and recalled; the history is kept in `~/.lina_history` (`LINA_HISTORY=path` picks another file, `LINA_HISTORY=` turns it off). Without a terminal, the session reads entries from standard input and prints no prompts, which makes it scriptable; it then exits with 1 when any entry failed, with 3 at a line that is not UTF-8 (the rest is not run), and 0 otherwise. In a project with a `lina.toml`, `:load` (and a FILE given on the command line) also makes the project's dependencies importable, as in `lina run`.

| Command | What it does |
| --- | --- |
| `:load FILE` | Keep the file's header, and run its body if it has one. The file's directory becomes a module root. |
| `:input NAME FILE [MIME]` | Bind an input. The media type defaults from the extension. You can also give an extension such as `csv`. Quote a path with spaces, as in `:input payload "daily orders.csv" csv`. |
| `:inputs` | List the bound inputs. |
| `:type EXPR` | Run `EXPR` and print the type of its value, such as `Array<{id: Number, tag: String \| Null}>`. |
| `:output MIME` | Set the output format of results (`json`, `application/xml`, …). |
| `:show` | Print the script entries run in. |
| `:reset` | Clear the header and the inputs. |
| `:help`, `:quit` | Show the commands; leave (Ctrl-D also leaves). |

```text
$ lina repl
lina> :input payload orders.json
lina> var total = (o) ->
....>   o.items reduce ((i, s = 0) -> s + i.price)
lina> payload map total($)
[
  10,
  4.5
]
lina> :type payload[0]
{id: Number, items: Array<{price: Number}>}
```

## `lina check`

```text
lina check [--path dir[:dir]...] [--diagnostics text|json|sarif] [-q] [--cost] FILE...
```

Compiles each file and its imports without running the script. It reports the first error in each file that fails and any warnings for files that compile. In text mode, `-q` hides the `ok: FILE` lines. Warnings appear in text, JSON and SARIF and leave the exit code unchanged. The command returns the most severe exit code among the files.

`--cost` also prints, for each file that compiles, how its work grows with the size of its inputs, estimated from the compiled program without running it:

```text
$ lina check -q --cost join.lina
cost: join.lina: O(n^2), worst at join.lina:3:1
```

The estimate is a degree in `n`, the size of the collections the script iterates. A builtin that takes a function (`map`, `filter`, `reduce`, `groupBy`, …) or iterates by itself (`sum`, `joinBy`, `..`, filter selectors, `update` with `[*]`) adds one level around the function it calls; a call of a user function counts its body; a function that calls itself, directly or through others, makes the estimate `unbounded`, since its depth depends on the data. The site is the outermost iteration (or the recursive function) that sets the estimate. It is meant to spot quadratic mappings, such as a `filter` over one input inside a `map` over another, before they meet large data; it is not a bound: a function value stored in a variable and called later counts only where its lambda is written, and a loop over a constant-size array counts as `n`. In Rust, `Script::estimate_cost` returns the estimate.

With `--diagnostics sarif`, `lina check` prints one [SARIF 2.1.0](https://docs.oasis-open.org/sarif/sarif/v2.1.0/sarif-v2.1.0.html) log on standard output instead, for code scanning tools (GitHub code scanning reads it with `github/codeql-action/upload-sarif`): every error as a result at level `error`, every warning (`LC…` type warnings of untyped code) at level `warning`, each with its code as `ruleId`, the file as `artifactLocation.uri`, and `startLine` and `startColumn` (columns count Unicode code points, `columnKind: unicodeCodePoints`). `help` and `data_path` go into the result's `properties`. Each code that occurs is listed as a rule whose `helpUri` points to the [error code reference](error-codes.md). The other commands print a SARIF log with their one error on standard error.

## `lina dap`

```text
lina dap
```

A debugger: a [Debug Adapter Protocol](https://microsoft.github.io/debug-adapter-protocol/) server on standard input and output, for editors (the VS Code extension's `lina` debug type starts it; nvim-dap and other DAP clients can too). One session debugs one run of a script:

- `launch` takes `program` (the script), optionally `inputs` (an object from input name to file; the media type comes from the file's extension), `path` (module directories, as `--path`, which `readUrl("classpath://…")` reads from too) and `stopOnEntry`. The script gets the privileges and limits of `lina run` without flags, and the system's time zone. A script that does not compile fails the `launch` request with its diagnostic. The run starts at `configurationDone`.
- Line breakpoints in the script and in the modules it imports (`setBreakpoints`). A breakpoint is verified when an expression the debugger can stop at starts on its line: a call, an operator, a condition, a selector, `match`, `update` and the like, not a line holding only a literal or a name.
- `continue`, `next` (step over), `stepIn`, `stepOut` and `pause`. Stepping moves from line to line; `stepOut` stops at the caller's next expression.
- `stackTrace`: one frame per function call in progress, named after the function (`main` for the script's body), each with the line of its latest expression.
- `scopes` and `variables`: the named values of the innermost frame, its parameters and the `var`s bound so far, in the Lina format on one line; objects and arrays expand. Outer frames show no values.
- The script's output, or its error, arrives as an `output` event, followed by `exited` and `terminated`. `disconnect` or `terminate` cancels a run that is still going.

A VS Code `launch.json` entry:

```json
{
  "type": "lina",
  "request": "launch",
  "name": "Debug the order mapping",
  "program": "${workspaceFolder}/src/order.lina",
  "inputs": { "payload": "${workspaceFolder}/samples/order.json" }
}
```

Not supported yet: conditional breakpoints and hit counts, evaluating expressions while stopped, values of outer frames, and debugging streamed runs or `lina serve`.

## `lina fmt`

```text
lina fmt FILE [--check]
```

Formats a script in place; with `--check` it changes nothing and exits 1 when the file is not formatted. The script is printed from its syntax tree, with every comment kept. A script with a syntax error is left alone: its first error is printed as `lina check` prints it, with the file, line and column, and the exit code is 4, so `--check` tells a broken file (4) from an unformatted one (1). `lina parse` and `lina lower` report syntax errors the same way.

## `lina fetch`

```text
lina fetch [DIR] [--locked] [--update]
```

Fetches the dependencies named in the project's `lina.toml` (in DIR or above it) into `.lina/deps/` and writes `lina.lock`. A script file inside a project imports modules from these dependencies in `lina run`, `lina check`, `lina analyze`, `lina unit` and the REPL's `:load`, in addition to `--path`. See [packages.md](packages.md).

## Diagnostics

By default errors are printed in a `rustc`-like form, with the file, line and column and the source line:

```text
error[LP001]: expected expression, found `}`
 --> orders.lina:3:5
  |
3 | {a: }
  |     ^
  = help: check the token at this location and the expression just before it
```

With `--diagnostics=json`, each diagnostic is one JSON object on its own line of standard error.

```json
{"severity":"error","code":"LP001","message":"expected expression, found `}`","file":"orders.lina","line":3,"column":5,"help":"check the token at this location and the expression just before it","data_path":null}
```

| Field | Meaning |
| --- | --- |
| `severity` | `error` or, for a warning from `lina check`, `warning`. |
| `code` | The stable error code; see the [error code reference](error-codes.md). |
| `message` | The message. Its wording may improve between releases; match on `code`. |
| `file` | The script file, `main` for script text given on the command line, the module name for errors inside an imported module, or `null`. |
| `line`, `column` | 1-based position in `file`, in characters, or `null` when the error has no position. |
| `help` | A hint for fixing the error, or `null`. |
| `data_path` | Where in the input or output data the error happened, or `null`: the input's name, or `output` for the written result, followed by the path into the value, such as `payload.items[2].price` or `output.rows[0]`. Readers, writers and input validation set it; errors raised by expressions have none. A key that is not an identifier is quoted (`payload."two words"`). |

Usage errors are reported in the same format when `--diagnostics=json` (or `sarif`) is on the command line, with the code `LI002`.

## Exit codes

The exit codes are part of Lina's stability promise ([stability.md](stability.md)):

| Code | Meaning | Typical error codes |
| --- | --- | --- |
| 0 | Success. | |
| 1 | The script failed at run time (including exceeded limits), or a test case failed, or `lina fetch` could not read the project, resolve a dependency or update the lockfile. | `LR…` |
| 2 | The command line is invalid: an unknown flag, a missing value, an unknown time zone or format. Also returned when `lina fetch` finds no `lina.toml`. | `LI002`, `LI091` |
| 3 | An input, output or properties file could not be read, written or parsed in its data format. | `LI001`, `LI003`, `LI004`, `LI005`, `LR007` |
| 4 | The script, or a module it imports, has a syntax or compile error. | `LP…`, `LC…` |

`LR007` is reported with exit code 3 when the input or output document is malformed and with exit code 1 when a script calls `read` or `write` on bad data itself.
