---
title: Rust
description: Compile and run Lina scripts from Rust with the lina crate.
sidebar:
  order: 1
---

The `lina` crate is the engine. Its package name is `ralsr-lina` and its library name is `lina`. With Rust 1.95 or newer, pin the dependency to the release tag.

```toml title="Cargo.toml"
[dependencies]
lina = { package = "ralsr-lina", git = "https://github.com/zenDevNomad/lina-lang.git", tag = "v0.1.0" }
```

## Compile once, run many times

```rust title="src/main.rs"
use lina::{Engine, Inputs, Limits, RunOptions};
use std::time::Duration;

fn main() -> Result<(), lina::Error> {
    let engine = Engine::new();
    let script = engine.compile(
        "%lina 0.1\noutput application/json indent=false\n---\n{ name: upper(payload.name) }",
    )?;

    let options = RunOptions {
        limits: Limits {
            timeout: Some(Duration::from_secs(5)),
            ..Limits::default()
        },
        ..RunOptions::default()
    };
    let output = script.run(
        Inputs::new().payload_bytes(br#"{"name": "Ada"}"#, "application/json"),
        &options,
    )?;
    assert_eq!(output.bytes, br#"{"name":"ADA"}"#);
    assert_eq!(output.mime, "application/json");
    Ok(())
}
```

- **`Engine`** decides which modules scripts may import. `Engine::new()` allows only the standard library; `Engine::with_module_roots(vec![dir])` also allows modules under the given directories, and `engine.compile_file(path)` reads a `.lina` file and adds its directory.
- **`Script`**, the compiled script, is immutable, `Send` and `Sync`. Share it between threads and run it concurrently; each run gets its own options.
- **`Inputs`** binds inputs by name: as bytes with a media type (`bytes`, `payload_bytes`), as an open file (`file`), as a stream (`reader`), or as ready-made values (`value`).
- **`Output`** holds the output `bytes` and their media type, `mime`.

The `%lina 0.1` header line is optional. `compile_named(source, "orders.lina")` gives the script a name for error messages.

## Errors

Compiling and running return `lina::Error`, which has a stable `code` (see [Error codes](/lina/reference/error-codes/)), a `kind`, a `message`, the `module`, an optional `location` (line and column), `help`, and a `data_path` that says where in the data a reader, writer or input check failed, such as `payload.items[2].price`. `lina::render(&error, Some(source))` formats it as the command line does, with the source line underneath.

## Run options

`RunOptions` is a plain struct; start from `RunOptions::default()` and set what you need:

| Field | Meaning |
| --- | --- |
| `limits` | A `Limits` with fields such as `max_steps` and `timeout`; see [Limits](/lina/reference/configuration/#limits). |
| `cancel` | An `Arc<AtomicBool>`. Set it from any thread to stop the run with `LR011`. |
| `now`, `time_zone` | The clock and zone that `now()` uses. Fix them to make runs reproducible. |
| `random_seed` | A seed for `random` and `uuid`. |
| `host` | What the script may reach, as a `Host`. |

`RunOptions::default()` has the host `NoHost`, which gives the script nothing: `read`, `write` and `readUrl` fail, `log` output is dropped and `prop` finds no property. Use `StandardHost` instead when a script needs any of these:

```rust
use std::sync::Arc;
use lina::{RunOptions, StandardHost};

let options = RunOptions {
    host: Arc::new(StandardHost::default()),
    ..RunOptions::default()
};
```

`StandardHost` reads and writes every format, logs to standard error and answers `prop` from its `properties` map. By default it reads no files and no environment variables:

- `file_root` allows `file:` URLs under one directory, and `classpath` allows `classpath:` URLs under the directories it lists.
- `privileges` grants access to environment variables, or takes away what a script may do otherwise.

To send logging, property lookups and URL reads to your own application, implement the `Host` trait.

## Memory limit

`max_memory_bytes` bounds the heap memory a run holds: what its thread allocates while it runs and has not freed, its parsed inputs included. Lina counts allocations through the global allocator, so install its counting allocator in your binary:

```rust
#[global_allocator]
static ALLOCATOR: lina::CountingAllocator = lina::CountingAllocator;
```

It forwards every call to the system allocator and adds to a thread-local counter. With another allocator, report its per-thread counts with `lina::set_allocation_counter`. Without either, a run with a memory limit fails with `LI091`. A run past the limit ends with `LR010`.

## Streaming

For large payloads, pass the payload as a reader and let the script write to a writer:

```rust
use std::fs::File;
use std::io::BufWriter;

let input = File::open("orders.json")?;
let out = BufWriter::new(File::create("totals.json")?);
let info = script.run_to(
    Inputs::new().reader("payload", input, Some("application/json")),
    out,
    &RunOptions::default(),
)?;
```

When the script's body is a pipeline over `payload` (see [Streaming large inputs](/lina/guide/streaming/)), `run_to` reads the payload record by record and writes the output as it goes, in constant memory; otherwise it reads the whole payload first. `script.stream_plan()` tells which applies.

## Compiled scripts

A compiled script can be stored and loaded later without parsing or compiling it again, for example to compile at build time:

```rust
let bytes = Engine::new().compile_file(path)?.to_bytes()?;
// later, perhaps in another process:
let script = Engine::new().load(&bytes)?;
```

The bytes hold the whole program, imported modules included, so the loaded script needs no module files. They load only into the same Lina version; anything else fails with `LI093`, and you compile from source again.

## Next steps

- [Configuration](/lina/reference/configuration/): every option and its default.
- [C](/lina/embedding/c/): the same engine through a C ABI.
- [Types and schemas](/lina/guide/types-and-schemas/): declared input types are checked on every host.
