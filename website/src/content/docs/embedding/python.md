---
title: Python
description: Compile and run Lina scripts from Python with the ralsr-lina package.
sidebar:
  order: 8
---

Use CPython 3.9 or newer in a virtual environment. For a prebuilt extension, download the `.whl` file for your platform from the [0.1.0 release](https://github.com/zenDevNomad/lina-lang/releases/tag/v0.1.0) and run `python -m pip install` with the path to the file. pip installs `tzdata` for named time zones.

To build from source, install Git and Rust 1.95 or newer. Then run these commands.

```sh
python -m pip install 'git+https://github.com/zenDevNomad/lina-lang.git@v0.1.0#subdirectory=bindings/python'
python -c "import lina; print(lina.compile('6 * 7').run({}).text)"
```

The second command prints `42`.

## A first run

```python
import lina

script = lina.compile("""output application/json indent=false
---
{ total: sum(payload.items map (item) -> item.price) }""")

result = script.run({"payload": ('{"items": [{"price": 1}, {"price": 2.5}]}', "application/json")})
result.mime   # "application/json"
result.text   # '{"total":3.5}'
```

## The API

| Name | Purpose |
| --- | --- |
| `lina.compile(source, *, name=None, module_roots=None, timeout=None, max_memory_bytes=None)` | Compiles a script. |
| `lina.Engine(module_roots=None)` | Compiles many scripts with the same module directories: `engine.compile(...)`, `engine.load(bytes)`. |
| `Script.run(inputs=None, **options)` | Runs the script; returns a `Result` with `mime`, `bytes` and `text`. |
| `Script.evaluate(inputs=None, **options)` | Runs the script and returns Python values, whatever its output format. |
| `Script.to_bytes()`, `lina.load(bytes)` | Store a compiled script and load it without compiling. |
| `lina.Cancellation()` | `cancel()` from any thread stops the runs it was given to. |

Compiled scripts are immutable and thread-safe, and compiling and running release the GIL, so several threads can run scripts at once.

## Inputs

`inputs` maps input names to inputs. A tuple `(data, mime)` is data in a format, as `bytes` or `str`; any other object is passed as a value:

```python
from datetime import date
from decimal import Decimal

script.evaluate({
    "payload": {"items": [{"price": Decimal("1.50")}, {"price": 2}]},
    "rates": ("currency,rate\nEUR,1\nUSD,1.08\n", "application/csv"),
    "since": date(2026, 1, 1),
})
```

| Python | Lina | Back to Python |
| --- | --- | --- |
| `None` | Null | `None` |
| `bool` | Boolean | `bool` |
| `int` | Number | `int` |
| `float` | Number | `float` |
| `decimal.Decimal` | Number, with its scale | `Decimal` |
| `str` | String | `str` |
| `bytes`, `bytearray` | Binary | `bytes` |
| `dict` | Object | `dict` |
| `list`, `tuple` (not at the top level), `set` | Array | `list` |
| `date`, `time`, `datetime` | Date, LocalTime or Time, LocalDateTime or DateTime | the same types |
| `timedelta` | Period | `timedelta` |

Whole numbers come back as `int`, other exact numbers as `Decimal`.

## Options

`lina.compile` and `engine.compile` take `timeout` in seconds and `max_memory_bytes` for compilation. Each run has its own limits. Set `untrusted=True` on `run` or `evaluate` to deny the script access to host resources, nested scripts, properties and the environment.

`run` and `evaluate` take keyword-only options: `max_call_depth`, `max_steps`, `max_string_bytes`, `max_collection_len`, `max_output_bytes`, `max_json_depth`, `max_memory_bytes`, `timeout` (seconds), `time_zone`, `now` (a fixed `datetime`), `random_seed`, `log` (a callable taking `level`, `prefix`, `text`) and `cancel`.

```python
result = script.run(inputs, timeout=2.0, max_call_depth=500, time_zone="Europe/Berlin")
```

## Errors

Every error is a `lina.LinaError` with `code`, `kind`, `line`, `column`, `module`, `help`, `data_path`, `message` and `rendered`. Subclasses let you catch by kind: `LinaSyntaxError`, `LinaCompileError`, `LinaRuntimeError`, `LinaLimitError` (`LR010`), `LinaTimeoutError` (`LR011`) and `LinaFormatError`.

```python
try:
    script.run({"payload": ("{ not json", "application/json")})
except lina.LinaFormatError as error:
    print(error.code, error.data_path)
```

## Next steps

- [Embedding overview](/lina/embedding/): limits and guarantees.
- [Data formats](/lina/formats/): the media types inputs can use.
