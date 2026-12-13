---
title: C
description: Embed Lina in C, or any language with a C foreign function interface, through the lina_capi library and lina.h.
sidebar:
  order: 8
---

`crates/lina-capi` exposes the engine as a C library with a stable ABI. The Java binding is built on it, and so can bindings for Go, C#, Swift or any other language with a C FFI.

## Building

```sh
cargo build -p lina-capi --release
```

This writes `target/release/liblina_capi.so` (`.dylib` on macOS, `lina_capi.dll` on Windows) and a static library. The header is `crates/lina-capi/include/lina.h`; it is the reference for every type and function.

## Example

```c
#include <stdio.h>
#include <string.h>
#include "lina.h"

int main(void) {
    LinaError *err = NULL;
    LinaEngine *engine = lina_engine_new(NULL, 0, &err);
    const char *src = "output application/json\n---\n{ n: sizeOf(payload) }";
    LinaScript *script = lina_engine_compile(engine, (const uint8_t *)src, strlen(src), "count.lina", NULL, &err);
    if (!script) {
        fprintf(stderr, "%s", lina_error_rendered(err));
        lina_error_free(err);
        return 1;
    }

    const char *json = "[1, 2, 3]";
    LinaInput input = {"payload", (const uint8_t *)json, strlen(json), "application/json"};
    LinaRunOptions options;
    lina_run_options_init(&options);
    options.max_call_depth = 500;
    options.timeout_ms = 2000;

    LinaResult *result = lina_script_run(script, &input, 1, &options, &err);
    if (result) {
        fwrite(lina_result_bytes(result), 1, lina_result_len(result), stdout);
        lina_result_free(result);
    } else {
        fprintf(stderr, "%s: %s\n", lina_error_code(err), lina_error_message(err));
        lina_error_free(err);
    }
    lina_script_free(script);
    lina_engine_free(engine);
    return 0;
}
```

The name `count.lina` makes the source Lina; a `%lina 0.1` header does the same whatever the name. The script and input are the same as in this command-line run, so the program prints the same output:

```lina title="count.lina" test="c"
output application/json
---
{ n: sizeOf(payload) }
```

```json title="payload.json" test="c" input
[1, 2, 3]
```

```json title="Output" test="c" output
{
  "n": 3
}
```

## Handles

| Handle | Created by | Freed by |
| --- | --- | --- |
| `LinaEngine` | `lina_engine_new(roots, count, &err)`: the module directories imports may read | `lina_engine_free` |
| `LinaScript` | `lina_engine_compile(engine, src, len, name, options, &err)`, or `lina_engine_load` from a compiled program | `lina_script_free` |
| `LinaResult` | `lina_script_run(script, inputs, n, options, &err)`: the output bytes and media type | `lina_result_free` |
| `LinaError` | any call that can fail | `lina_error_free` |
| `LinaCancel` | `lina_cancel_new()`; `lina_cancel_cancel` from any thread stops a run | `lina_cancel_free` |

Accessors read each handle: `lina_result_bytes`, `lina_result_len`, `lina_result_media_type`; `lina_error_code`, `lina_error_kind`, `lina_error_message`, `lina_error_module`, `lina_error_help`, `lina_error_data_path`, `lina_error_rendered`, `lina_error_line`, `lina_error_column`; `lina_script_output_media_type` and the `lina_script_input_*` functions. `lina_script_serialize` returns a compiled program that `lina_engine_load` reads back.

## Ownership

- Every handle returned to you is yours. Free it exactly once with its `lina_*_free` function. Every free function accepts `NULL`.
- Strings and buffers returned by accessors belong to their handle and stay valid until it is freed.
- Everything you pass in is only read during the call; Lina copies what it keeps.
- Strings are NUL-terminated UTF-8 in both directions.
- Functions that can fail take a trailing `LinaError **error`. On success they store `NULL` there; on failure they return `NULL` (or -1) and store an error you must free. Pass `NULL` to ignore the details.
- `NULL` handles and out-of-range indexes are reported as errors (`LI090`), never dereferenced.
- Using a handle after it was freed, freeing it twice, or passing a pointer that is not a live handle of the expected type is undefined behaviour, as `free` twice is in C: Lina cannot tell such a pointer from a live handle. Neither can it check that a buffer holds the length passed with it. AddressSanitizer finds these mistakes in a host's tests.

## Threading

- A `LinaScript` may run on any number of threads at once; scripts hold no global or thread-local state. An engine may compile from many threads at once.
- Do not free a handle while another call is still using it.
- A run executes on the calling thread. Lina grows its own stack when it runs low in deep recursion, so small host thread stacks are fine.
- Compiling stays on the calling thread's own stack too, so that module resolvers run there. A script nested too deeply for the stack that is left fails to compile with `LR010`; give the thread a larger stack for such scripts.
- Callbacks (logging, properties, stream readers and writers) run synchronously on the calling thread, before the call returns.

## Run options

Use a matching header and library (ABI version 2). Call `lina_run_options_init(&options)` before setting any fields. The library checks `options.size` and returns `LI091` if the layout differs. Zero keeps the default for a limit.

Pass `&options` before `&err` in `lina_engine_compile` to set `timeout_ms`, `max_memory_bytes` or `cancel` for compilation. Pass `NULL` for the defaults. Each compile and run starts its own budget. Set `options.flags |= LINA_RUN_UNTRUSTED` to deny host privileges when running the script.

| Field | Meaning | Default |
| --- | --- | --- |
| `max_call_depth` | Nested function calls, recursion included | 10 000 |
| `max_steps` | Evaluation steps | unlimited |
| `max_string_bytes` | Longest string a run may build | 256 MiB |
| `max_collection_len` | Most items in an array or object | 10^8 |
| `max_output_bytes` | Most bytes the output may have | unlimited |
| `max_json_depth` | Deepest nesting the JSON reader accepts | 1 000 |
| `max_memory_bytes` | Most heap memory a run may hold, in bytes | unlimited |
| `timeout_ms` | Wall-clock limit | none |
| `time_zone` | IANA name, offset, `UTC` or `system` | UTC |
| `flags`, `fixed_clock_ms`, `random_seed` | `LINA_RUN_FIXED_CLOCK` fixes `now()`; `LINA_RUN_RANDOM_SEED` seeds `random` and `uuid` | system clock and entropy |
| `log`, `log_user_data` | `void (*)(int32_t level, const char *prefix, const char *text, void *user)` | discard |
| `cancel` | A `LinaCancel` | not cancellable |

Exceeding a limit ends the run with `LR010`, a timeout or cancellation with `LR011`. A panic inside Lina never unwinds into your program: it becomes an error with code `LI099`.

## Streaming

`lina_script_run_stream` reads inputs through callbacks (`LinaReader`) and writes the output through a `LinaWriteFn`. A reader named `payload` is read record by record when the script streams (see [Streaming large inputs](/lina/guide/streaming/)), so memory stays flat for inputs of any size.

## Next steps

- [Java](/lina/embedding/java/): a complete binding built on this ABI.
- [Error codes](/lina/reference/error-codes/): the codes `lina_error_code` returns.
