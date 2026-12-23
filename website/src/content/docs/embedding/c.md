---
title: C
description: Embed Lina in C, or any language with a C foreign function interface, through the lina_capi library and lina.h.
sidebar:
  order: 9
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

The program prints `{"n": 3}`, indented over three lines. Error messages show the name given to `lina_engine_compile`, here `count.lina`; it may be `NULL`.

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
- Using a handle after it was freed, freeing it twice, or passing a wrong pointer or buffer length is undefined behavior. Test your host with AddressSanitizer to find such mistakes.

## Errors

Functions that can fail take a trailing `LinaError **error`. On success they store `NULL` there. On failure they return `NULL` (or -1) and store an error, which you must free. Pass `NULL` to ignore the details.

Match on `lina_error_code`, which returns a stable [error code](/lina/reference/error-codes/):

| Code | Meaning |
| --- | --- |
| `LR010` | The run exceeded a limit. |
| `LR011` | The run timed out or was cancelled. |
| `LI090` | An argument is invalid, such as a `NULL` handle or an index out of range. |
| `LI091` | An option is invalid, or `lina.h` does not match the library. |
| `LI099` | Lina failed internally. A panic never unwinds into your program. |

## Threading

- A `LinaScript` may run on any number of threads at once; scripts hold no global or thread-local state. An engine may compile from many threads at once.
- Do not free a handle while another call is still using it.
- A run executes on the calling thread. Lina grows its own stack when it runs low in deep recursion, so small host thread stacks are fine.
- Compiling stays on the calling thread's own stack too, so that module resolvers run there. A script nested too deeply for the stack that is left fails to compile with `LR010`; give the thread a larger stack for such scripts.
- Callbacks (logging, properties, stream readers and writers) run synchronously on the calling thread, before the call returns.

## Run options

Call `lina_run_options_init(&options)` before you set any field. It fills in the defaults and the size of the struct, which the library checks (`LI091` if it differs). For every limit, 0 means the default.

| Field | Meaning | Default |
| --- | --- | --- |
| `timeout_ms` | Wall-clock limit | none |
| `max_call_depth`, `max_steps`, `max_string_bytes`, `max_collection_len`, `max_output_bytes`, `max_json_depth`, `max_memory_bytes` | The other limits | see [Limits](/lina/reference/configuration/#limits) |
| `time_zone` | IANA name, offset, `UTC` or `system` | UTC |
| `flags` | `LINA_RUN_UNTRUSTED` denies access to resources, nested scripts, properties and the environment. `LINA_RUN_FIXED_CLOCK` and `LINA_RUN_RANDOM_SEED` turn on the next two fields. | 0 |
| `fixed_clock_ms` | A fixed time for `now()`, in milliseconds since the epoch | system clock |
| `random_seed` | A seed for `random` and `uuid` | system entropy |
| `properties`, `property_count` | The values that `prop(name)` returns | none |
| `property`, `property_user_data` | A callback for properties that are not in the list | none |
| `log`, `log_user_data` | `void (*)(int32_t level, const char *prefix, const char *text, void *user)` | discard |
| `cancel` | A `LinaCancel` | not cancellable |

To limit compilation, pass options with `timeout_ms`, `max_memory_bytes` or `cancel` to `lina_engine_compile`.

## Streaming

`lina_script_run_stream` reads inputs through callbacks (`LinaReader`) and writes the output through a `LinaWriteFn`. A reader named `payload` is read record by record when the script streams (see [Streaming large inputs](/lina/guide/streaming/)), so memory stays flat for inputs of any size.

## Next steps

- [Java](/lina/embedding/java/): a complete binding built on this ABI.
- [Configuration](/lina/reference/configuration/): the same options on every host.
