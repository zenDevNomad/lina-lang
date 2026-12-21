# `lina serve`

`lina serve` is a long-lived worker process. A host compiles a script once, gets a handle back, and runs it as often as it needs, with inputs given as bytes and a media type. The host talks to the worker over JSON-RPC 2.0 messages on standard input and output, or on a Unix domain socket.

Running Lina in its own process keeps a crash or a runaway script away from the host: the host can kill a worker that stops answering and start a new one.

```text
lina serve [--path DIR[:DIR...]]... [--max-message-bytes SIZE] [--socket PATH]
           [--untrusted] [--privileges PRIVILEGES]
           [--properties FILE]... [--time-zone ZONE]
           [--timeout DURATION] [--max-steps N] [--max-depth N]
           [--max-string-size SIZE] [--max-items N] [--max-output-size SIZE] [--max-json-depth N]
           [--max-memory SIZE]
```

| Option | Meaning |
| --- | --- |
| `--path` | Grant module directories. Repeatable. With `--untrusted`, the worker ignores `LINA_PATH`. |
| `--max-message-bytes` | Largest request or response frame, including base64 and JSON. Default `256M`. The wire format caps each frame at 4 GiB minus one byte. |
| `--untrusted`, `--privileges` | Set runtime privileges as in [`lina run`](cli.md#running-untrusted-scripts). Requests cannot change these grants. Set resource limits separately. |
| `--socket` | Serve on this Unix domain socket instead of standard input and output. |
| `--properties` | `.properties` or YAML files whose values `prop()` and `props()` (from `lina::Runtime`) return in every run. Repeatable. |
| `--time-zone` | Default time zone of runs. Default: the system's. |
| `--timeout`, `--max-steps`, `--max-depth`, `--max-string-size`, `--max-items`, `--max-output-size`, `--max-json-depth`, `--max-memory` | Default limits of every run. Compilation also uses `--timeout` and `--max-memory`. Each request starts a new budget and can override its defaults with `options`. |

Scripts get the privileges `lina run` grants without `--privileges`: `Resource`, `Execution` and `Properties`, not `Environment`, so `envVar` and `envVars` fail with `LR009`. `readUrl("classpath://…")` reads from the `--path` directories, and `file:` URLs are refused. Use `--untrusted` to deny host privileges and ignore `LINA_PATH`. Grant module roots explicitly with `--path`.

## Framing

Each frame starts with a 4-byte unsigned big-endian length followed by exactly that many bytes. Requests and responses carry UTF-8 JSON. During `run_stream` the intervening frames carry raw input and output bytes. There are no delimiters between frames.

```text
00 00 00 2b  {"jsonrpc":"2.0","id":1,"method":"version"}
```

Requests follow JSON-RPC 2.0: an object with `id` (a string or a number), `method` and `params` (an object, or absent). `"jsonrpc": "2.0"` is recommended; any other value is rejected. A request without `id` is a notification: it is carried out but gets no response. Batches (JSON arrays) are not supported.

Every response carries the request's `id` and either `result` or `error`.

On standard input and output, requests are handled one at a time, in the order they arrive. Standard output carries nothing but response frames: the `log` output of scripts is returned in the `run` result, and the worker's own messages go to standard error.

## Methods

### `compile`

Compiles a script and keeps it until it is released.

| Param | Type | Meaning |
| --- | --- | --- |
| `source` | string | The script text. |
| `name` | string, optional | A name such as `orders.lina`, used in error locations. |
| `options` | object, optional | `timeout_ms` and `max_memory_bytes` bound this compilation. A timeout gives `LR011`. Exceeding memory gives `LR010`. |

```json
{"jsonrpc": "2.0", "id": 1, "method": "compile",
 "params": {"source": "%lina 0.1\ninput payload application/json\noutput application/xml\n---\n{total: payload.a + payload.b}", "name": "sum.lina"}}
```

```json
{"jsonrpc": "2.0", "id": 1, "result": {
  "handle": "h1",
  "inputs": [{"name": "payload", "mime": "application/json"}],
  "output": {"mime": "application/xml"},
  "requests_streaming": false}}
```

`handle` is an opaque string. `inputs` lists the declared inputs and the inputs the script uses without declaring them; `mime` is `null` for the latter. `output` is `null` when the script has no `output` directive; runs then write `application/json`.

`requests_streaming` is true when the payload declares `streaming=true` or the output declares `deferred=true`. The `streamed` result of `run_stream` tells the host whether this run actually processed records incrementally.

`compile` and `load` may return an optional `projection_plan`. Protocol 2 clients can ignore it. Plan version 2 contains `version`, `input`, `indent`, `output_mime`, `fields`, `filters` and `output`. Each field has a `name` and a `size_only` flag. Its position in `fields` is its zero-based slot. The output is a `Scalar` read or an `Object` list of `key` and `read` pairs.

- `Rows` takes an array of objects. A filter is an `And` or `Or` pair or a `Compare` with a field `slot`, an `op` and a string, boolean or exact decimal `value` (`unscaled` × 10 to the power of −`scale`). A read selects a `Field` or its `Size` by slot, or the `Index` after filtering.
- `Object` and `Number` take a single JSON value and have no filters. A flat object can select scalar fields, count array items with `sizeOf`, or calculate a value. Each calculation has an `op` (`+`, `-` or `*`) and two operands, `left` and `right`. Each operand is the numeric `Payload`, a `Field` slot or an `Integer` constant. Both operands must be signed 32-bit integers. The result is exact in 64 bits.

Use the plan only for a UTF-8 `application/json` payload. Check the request media type when the script leaves it undeclared. If the plan is missing or unfamiliar, or local execution cannot guarantee the same bytes and enforce the worker's limits, send the original request to the worker before writing any output.

### `run`

Runs a compiled script.

| Param | Type | Meaning |
| --- | --- | --- |
| `handle` | string | A handle from `compile`. |
| `inputs` | array, optional | Inputs as `{name, data, mime?}`, each name once. `data` is base64 (standard alphabet, padded). An `input` directive's media type wins over `mime`; an input with neither fails. |
| `options` | object, optional | See below. Unknown keys are rejected. |

| Option | Type | Meaning |
| --- | --- | --- |
| `timeout_ms` | integer | Wall-clock limit of the run. |
| `max_steps` | integer | Most evaluation steps. |
| `max_call_depth` | integer | Deepest nesting of function calls. |
| `max_string_bytes` | integer | Longest string a function may build. |
| `max_collection_len` | integer | Most items an array or object may hold. |
| `max_output_bytes` | integer | Most bytes the output may have. |
| `max_json_depth` | integer | Deepest nesting the JSON reader accepts (default 1000). |
| `max_memory_bytes` | integer | Most heap memory the run may hold, in bytes; see [the memory limit](hosts.md#the-memory-limit). |
| `time_zone` | string | IANA name, offset (`+02:00`), or `system`. |
| `fixed_clock_ms` | integer | Milliseconds since the Unix epoch; the value of `now()` for the run. |
| `random_seed` | integer | Seed for `random`, `randomInt` and `uuid`. |
| `properties` | object | Values for `prop()` and `props()`, merged over `--properties`. Values are strings, numbers or booleans. |

```json
{"jsonrpc": "2.0", "id": 2, "method": "run",
 "params": {"handle": "h1",
            "inputs": [{"name": "payload", "data": "eyJhIjogMSwgImIiOiAyfQ==", "mime": "application/json"}],
            "options": {"timeout_ms": 5000, "time_zone": "UTC"}}}
```

```json
{"jsonrpc": "2.0", "id": 2, "result": {
  "output": "PD94bWwgdmVyc2lvbj0nMS4wJyBlbmNvZGluZz0nVVRGLTgnPz4KPHRvdGFsPjM8L3RvdGFsPg==",
  "mime": "application/xml",
  "logs": []}}
```

`output` is the written result in base64; `mime` is its media type. `logs` lists what the script passed to `log`, in order, as `{level, prefix, text}`: `level` is `debug`, `info`, `warn` or `error`, and `text` is the value written as `application/lina`.

```json
"logs": [{"level": "info", "prefix": "seen", "text": "1"}]
```

A compiled script may be run any number of times. On a socket, runs on different connections proceed in parallel.

### `run_stream`

Use protocol 2 for a streamed payload. First send a JSON request with a handle and an optional `payload_mime`. The optional `inputs` array and `options` have the same format as `run`. Reserve the name `payload` for the stream.

```json
{"jsonrpc":"2.0","id":3,"method":"run_stream","params":{"handle":"h1","payload_mime":"application/json"}}
```

Send the payload in binary frames of at most `max_chunk_bytes` each, followed by a zero-length frame. Read output concurrently so neither pipe fills while the other waits. The worker sends raw output frames, a zero-length frame and then a JSON response.

```json
{"jsonrpc":"2.0","id":3,"result":{"mime":"application/xml","streamed":false,"logs":[]}}
```

For a small payload already in memory, a client can set `params.inline` to `true` when the worker advertises `max_inline_bytes` and the payload fits. The framing stays the same. The worker reads through the zero-length input frame before writing any output, so the client can send the entire request synchronously before reading. An inline payload above the advertised total returns an invalid-params error after draining the input. Keep reading concurrently for all other payloads.

Treat the output as provisional until the final response succeeds. A bad record can fail after earlier records were written. A script error still consumes the input through its zero-length frame. A notification consumes the input and sends no frames. An oversized or truncated binary frame ends the connection.

A plan that can read the input record by record returns `streamed: true`. Other plans read the whole input before transforming it. `max_output_bytes` limits the entire output across all frames. The frame limit applies to each chunk and to the final JSON response separately.

### `release`

Drops a compiled script.

```json
{"jsonrpc": "2.0", "id": 3, "method": "release", "params": {"handle": "h1"}}
```

```json
{"jsonrpc": "2.0", "id": 3, "result": {"released": true}}
```

A handle that is unknown or already released is an error (`LI092`).

### `serialize` and `load`

`serialize` returns a compiled script's program in base64, and `load` turns such a program into a new handle without compiling, so a client can compile once (for example at build time) and load the program into fresh workers. The program holds every module the script imports.

```json
{"jsonrpc": "2.0", "id": 5, "method": "serialize", "params": {"handle": "h1"}}
```

```json
{"jsonrpc": "2.0", "id": 5, "result": {"program": "TElOQVBST0cB..."}}
```

```json
{"jsonrpc": "2.0", "id": 6, "method": "load", "params": {"program": "TElOQVBST0cB..."}}
```

`load` returns the same fields as `compile`. A program written by another Lina version, or damaged, is a script error with `data.code` `LI093`; compile the source again then. `program` that is not base64 is invalid params (-32602). See [Compiled programs](hosts.md#compiled-programs) for the format.

The checksum of a program detects accidental damage, not tampering: a program modified on purpose can load and then fail with `LI099` or abort the worker when it runs. Load only programs that `serialize` produced and that the client kept where nobody else could change them.

### `version`

```json
{"jsonrpc": "2.0", "id": 4, "method": "version"}
```

```json
{"jsonrpc": "2.0", "id": 4, "result": {"lina": "0.1.0", "protocol": 2, "max_chunk_bytes": 65536, "max_inline_bytes": 8192}}
```

The Java client requires protocol 2. `max_chunk_bytes` is the smaller of 65,536 bytes and `--max-message-bytes`. The optional `max_inline_bytes` is the smaller of 8,192 bytes and `max_chunk_bytes`.

### `shutdown`

Answers with `"result": null`, then exits with code 0. On a socket, it stops the whole worker and removes the socket file.

## Errors

`error` is `{code, message, data}`; `data` is absent for plain protocol errors.

| `code` | Meaning | `data.code` |
| --- | --- | --- |
| `-32700` | The frame is not valid JSON, or the stream ended inside a frame. | |
| `-32600` | Not a request object, a missing `method`, a bad `id`, or a frame over `--max-message-bytes`. | |
| `-32601` | Unknown method. | |
| `-32602` | Invalid params: a missing or mistyped field, an unknown option, invalid base64, an unknown handle, an unusable option value. | `LI092` for an unknown handle, `LI091` for an unknown time zone or clock value |
| `-32603` | The encoded response exceeded the frame limit, or Lina panicked while handling the request. The worker keeps serving. | `LI099` for a panic |
| `1` | The script failed to compile or to run. | The diagnostic's code (`LP…`, `LC…`, `LR…`, …) |

For code `1`, `data` is the diagnostic:

```json
{"jsonrpc": "2.0", "id": 5, "error": {
  "code": 1,
  "message": "...",
  "data": {
    "code": "LP001",
    "kind": "syntax",
    "message": "...",
    "module": "main",
    "line": 3,
    "column": 5,
    "help": null,
    "data_path": null,
    "rendered": "error[LP001]: ...\n --> main:3:5\n..."}}}
```

`kind` is `syntax`, `compile`, `runtime`, `format` (an input could not be read or the output written in its format) or `io`. `module` is the module the error is in (`main` for the script itself), or `null` for an error outside any module, such as an input that cannot be read. `line` and `column` are 1-based and `null` when unknown. `data_path` says where in the data the error happened (`payload.items[2].price`), or is `null`. `rendered` is the text `lina run` prints, with a source excerpt. A failed `run` also carries `data.logs`, the log entries written before the failure. The codes are listed in [error-codes.md](error-codes.md).

## Limits and exits

- When an output alone would exceed the frame limit in base64, the writer stops with `LR010`. If the rest of the response, such as logs or a serialized program, puts the frame over the limit, the worker sends a short `-32603` error. These framing errors can exceed a very small configured limit.
- A request frame whose length is over `--max-message-bytes` is answered with a `-32600` error with `id: null`, and the worker exits with code 3: the rest of the stream cannot be trusted.
- If the stream ends inside a frame, the worker answers with `-32700` (`id: null`) if it can and exits with code 3.
- Invalid JSON inside a complete frame gets a `-32700` error with `id: null`; the worker keeps serving.
- End of input between frames exits with code 0. So does `shutdown`.
- If a response cannot be written (the host went away), the worker exits with code 3.
- Run limits come from `options`, else from the command line, else from the defaults of `lina run`.
- A stack overflow aborts the process. `max_call_depth` (default 10000) stops deep recursion before that; the worker runs requests on threads with 256 MiB stacks.

## Unix domain socket

With `--socket PATH`, the worker listens on `PATH` and serves each connection on its own thread with the same framing and methods. Handles are shared by all connections: a script compiled on one connection can be run or released on another. Requests on one connection are handled in order. A bad frame closes only its connection. The worker accepts up to 64 simultaneous connections. It closes additional connections and closes a connection if a read or write stalls for 60 seconds. This timeout does not limit script execution. The socket is created for the owner only (mode `0600`). A stale socket at `PATH` is replaced. A live socket or any other file there is an error. Standard input is not read.

## Client example (Python)

```python
import base64, json, struct, subprocess

worker = subprocess.Popen(["lina", "serve"], stdin=subprocess.PIPE, stdout=subprocess.PIPE)
next_id = 0

def call(method, params=None):
    global next_id
    next_id += 1
    body = json.dumps({"jsonrpc": "2.0", "id": next_id, "method": method, "params": params or {}}).encode()
    worker.stdin.write(struct.pack(">I", len(body)) + body)
    worker.stdin.flush()
    (length,) = struct.unpack(">I", worker.stdout.read(4))
    response = json.loads(worker.stdout.read(length))
    if "error" in response:
        raise RuntimeError(response["error"])
    return response["result"]

handle = call("compile", {"source": "%lina 0.1\noutput application/json\n---\npayload map $ * 2"})["handle"]
result = call("run", {"handle": handle, "inputs": [
    {"name": "payload", "data": base64.b64encode(b"[1, 2, 3]").decode(), "mime": "application/json"}]})
print(base64.b64decode(result["output"]).decode())  # [2, 4, 6] (pretty-printed)
call("release", {"handle": handle})
call("shutdown")
worker.wait()
```

## Java client pool

`lina-java` (`bindings/java`) contains `de.ralsr.lina.serve`, a client of this protocol in plain Java with no dependencies. It speaks the stdio transport and loads no native library; it needs only the `lina` executable.

```java
try (LinaServePool pool = LinaServePool.builder()
        .binary("/opt/lina/bin/lina")         // default: -Dlina.serve.binary, else $LINA_BINARY, else `lina` on PATH
        .args("--path", "modules", "--time-zone", "UTC")
        .size(4)
        .requestTimeout(Duration.ofSeconds(10))
        .build()) {

    ServeScript script = pool.compile(source, "orders.lina");
    ServeResult result = pool.run(script, Map.of("payload", LinaInput.json(body)),
            ServeRunOptions.builder().timeout(Duration.ofSeconds(2)).build());
    result.mediaType();   // "application/json"
    result.text();
}
```

| Type | Purpose |
| --- | --- |
| `LinaServeClient` | One worker started with `ProcessBuilder` (`<binary> serve <args>`). `compile`, `run(script, inputs, options)`, `run(source, inputs, options)` (compile, run, release), `linaVersion()`, `isAlive()`, `close()`. Calls from several threads are serialized. |
| `LinaServePool` | `size` workers shared by any number of threads: `compile`, `run(script, …)` and `run(source, …)`, which caches compiled scripts by source (`scriptCacheSize`, default 256). `restarts()` counts replaced workers. |
| `ServeScript` | A compiled script: `source()`, `name()`, `inputs()`, `requestsStreaming()`, `outputMediaType()`, `projectionPlan()`; `close()` releases it on every worker. |
| `ServeResult` | `bytes()`, `mediaType()`, `text()`, `logs()` (`ServeLog`: level, prefix, text). |
| `ServeStreamResult` | `runStream(script, otherInputs, payload, payloadMediaType, output, options)` on either the client or pool returns `mediaType()`, `streamed()` and `logs()`. The caller owns both streams. |
| `ServeRunOptions` | The `options` of `run`: `timeout`, `maxSteps`, `maxCallDepth`, `maxStringBytes`, `maxCollectionLen`, `maxOutputBytes`, `maxMemoryBytes`, `maxJsonDepth`, `timeZone`, `fixedClock`, `randomSeed`, `property`. |
| `LinaServeException` | The worker answered with an error. A `LinaException`: `code()` is `data.code` (`LP…`, `LR…`, `LI092`, …), or `LI090` for a protocol error without one; `rpcCode()` is the JSON-RPC code; `logs()` holds what a failed run logged. The worker stays usable. |
| `LinaServeWorkerException` | The worker could not answer: it could not start, exited, broke its pipes, sent a malformed response, or ran over the request timeout and was killed (`timedOut()`). |

`JsonProjectionExecutor.execute(plan, input, offset, length, limits)` returns a complete byte array or `null` to request worker execution. On success, `plan.outputMime()` and `plan.streamed()` give the corresponding worker metadata. `Rows` sets the streamed flag. Single values clear it. `JsonProjectionExecutor.Limits.defaults()` allows 8,192 bytes each for input and output and 1,000 levels of JSON nesting. Supply the effective limits if the worker or request overrides them.

For a finite timeout, the executor requires at least 50 ms and checks a monotonic deadline. A finite memory budget must be at least 8 MiB and restricts both input and output to 8 KiB each. For arrays the executor checks conservative bounds for steps, collection length and string size. For single values it defers to the worker when any of those three limits is set. If any check fails, send the original input to the worker with the same limits.

Both builders take `binary`, `args`, `env`, `directory`, `stderr` (inherited by default), `requestTimeout` (default 30 s; zero waits forever) and `maxResponseBytes` (default 256 MiB). The pool's builder adds `size` (default: the processor count, at most 4), `borrowTimeout` (default 30 s), `restartBackoff(initial, max)` (default 100 ms and 10 s), `retries` (default 1) and `closeTimeout` (default 10 s).

How the pool behaves:

- Each request borrows an idle worker, waiting up to `borrowTimeout`, and gives it back afterwards. A pool that has no free worker in time throws `LinaServeWorkerException` with `timedOut()` true.
- A client starts its worker and checks `version`; a worker that reports another `protocol` is refused. Request ids increase per worker, and a response with another id breaks the worker.
- The request timeout is a hard limit: when it passes, a watchdog thread kills the worker, and the request throws. The run option `timeout` is Lina's own limit: a run over it fails with `LR011` and the worker keeps serving. Set the option below the request timeout.
- A worker that exited, was killed or broke its pipes is replaced when its slot is next borrowed. The first replacement starts at once; further consecutive failures of the slot wait `initial`, doubling up to `max`. An answered request, error or not, resets the count.
- The pool keeps the source of every script it compiled. A new worker compiles them all when it starts, and a worker compiles a script it has not seen on first use, so a `ServeScript` stays valid across restarts. A worker that answers `LI092` (unknown handle) gets the script compiled again.
- After a worker dies, the pool retries buffered requests up to `retries` times. Timeouts and `runStream` calls always return the failure to the caller. A single-pass stream cannot be replayed safely.
- `close()` shuts idle workers down with `shutdown` at once and busy ones when their request ends. Workers still busy after `closeTimeout` are killed. Later calls throw `IllegalStateException`.

The worker's standard error is inherited by default; pass `stderr(ProcessBuilder.Redirect.DISCARD)` or a file to change that. An interrupted thread does not stop a request in progress: pipe reads cannot be interrupted, so rely on the request timeout.

### Tests

`mvn -f bindings/java/pom.xml test` runs `cargo build -p lina-cli --profile release` before the tests and passes `target/release/lina` to them as `-Dlina.serve.binary`. The tests are skipped when no executable is found there. `-Dlina.serve.build.skip=true` skips the cargo build, and `-Dlina.serve.binary=/path/to/lina` tests another executable. The tests compile and run transforms, check error codes, run from 8 threads across 4 workers, kill worker processes (between requests and during one) and check that the next run succeeds, and cover both timeouts, the borrow timeout and `close()`.
