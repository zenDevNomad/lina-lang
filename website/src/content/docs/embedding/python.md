---
title: Python
description: Compile and run Lina scripts from Python with the ralsr-lina package.
sidebar:
  order: 8
---

Use CPython 3.9 or newer in a virtual environment. For a prebuilt extension, download the `.whl` file for your platform from the [0.1.0 release](https://github.com/zenDevNomad/lina-lang/releases/tag/v0.1.0) and run `python -m pip install` with the path to the file. pip installs `tzdata` for named time zones.

To build from source instead, install Git and Rust 1.95 or newer, and run:

```sh
python -m pip install 'git+https://github.com/zenDevNomad/lina-lang.git@v0.1.0#subdirectory=bindings/python'
```

Check the installation. This command prints `42`:

```sh
python -c "import lina; print(lina.compile('6 * 7').run({}).text)"
```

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
| `timedelta` | Period in hours, minutes and seconds, such as `PT28H` | `timedelta` |
| `lina.Period` | Period in years, months and days, such as `P1M3D` | `lina.Period` |

Whole numbers come back as `int`, other exact numbers as `Decimal`. A period that has months or years as well as a time, such as `P1MT4H`, comes back as text.

## Errors

Every error is a `lina.LinaError` with `code`, `kind`, `line`, `column`, `module`, `help`, `data_path`, `message` and `rendered`. Subclasses let you catch by kind: `LinaSyntaxError`, `LinaCompileError`, `LinaRuntimeError`, `LinaLimitError` (`LR010`), `LinaTimeoutError` (`LR011`) and `LinaFormatError`.

```python
try:
    script.run({"payload": ("{ not json", "application/json")})
except lina.LinaFormatError as error:
    print(error.code, error.data_path)
```

## Options

`run` and `evaluate` take these keyword-only options:

| Option | Meaning |
| --- | --- |
| `timeout` | Wall-clock limit in seconds. No limit by default. |
| `max_call_depth`, `max_steps`, `max_string_bytes`, `max_collection_len`, `max_output_bytes`, `max_json_depth`, `max_memory_bytes` | The other limits; see [Limits](/lina/reference/configuration/#limits) for their defaults. |
| `untrusted` | `True` denies access to resources, nested scripts, properties and the environment. |
| `properties` | A `dict` of strings that `prop(name)` returns. |
| `time_zone` | An IANA name, an offset, `UTC` (the default) or `system`. |
| `now` | A fixed `datetime` for `now()`. |
| `random_seed` | A seed for `random` and `uuid`. |
| `log` | A callable that takes `level`, `prefix` and `text`. By default, `log` output goes to the logger `lina.script` of the `logging` module. |
| `cancel` | A `lina.Cancellation`. |

```python
result = script.run(inputs, timeout=2.0, max_call_depth=500, time_zone="Europe/Berlin")
```

The `timeout` and `max_memory_bytes` of `lina.compile` limit the compilation only.

## Next steps

- [Configuration](/lina/reference/configuration/): the same options on every host.
- [Data formats](/lina/formats/): the media types inputs can use.
