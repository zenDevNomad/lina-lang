# Lina for Python

Run Lina transformation scripts in-process from Python. This package is a native extension built with [PyO3](https://pyo3.rs) on the Lina facade (`crates/lina`). It is built for the stable ABI (`abi3`), so one wheel serves CPython 3.9 and newer.

```python
import lina

script = lina.compile("""%lina 0.1
output application/json
---
{ total: sum(payload.items.price) }""")

result = script.run({"payload": ('{"items": [{"price": 1}, {"price": 2.5}]}', "application/json")})
result.mime   # "application/json"
result.text   # '{\n  "total": 3.5\n}'
result.bytes  # the same as bytes
```

## Install from source

With Git, Rust and Python 3.9 or newer, run this command in a virtual environment. pip builds the native module from the public Git tag. It also installs `tzdata` so named time zones work on Windows and other systems without a time zone database.

```sh
python -m pip install 'git+https://github.com/zenDevNomad/lina-lang.git@v0.1.0#subdirectory=bindings/python'
python -c "import lina; print(lina.compile('6 * 7').run({}).text)"
```

The second command prints `42`.

## API

| Name | Purpose |
| --- | --- |
| `lina.compile(source, *, name=None, module_roots=None, timeout=None, max_memory_bytes=None)` | Compiles a Lina script; `name` names it in errors. |
| `lina.Engine(module_roots=None)` | Holds the module roots that imports may read; they are also the classpath that `readUrl("classpath://data/x.json")` reads from, as `lina run` reads it from `--path`. `engine.compile(...)` and `engine.load(bytes)`. |
| `lina.load(bytes)` | Loads a script written by `Script.to_bytes()` without compiling it again. Bytes from another Lina build fail with `LI093`. |
| `Script.run(inputs=None, **options)` | Runs the script and returns a `lina.Result`. |
| `Script.evaluate(inputs=None, **options)` | Runs the script and returns its result as a Python value, whatever its `output` directive says. |
| `Script.to_bytes()` | The compiled script in binary form. |
| `Script.output_media_type`, `Script.writes_value`, `Script.inputs`, `Script.source` | The output media type (`application/json` without a directive), whether `run` returns a value (`output application/java`), the inputs with their declared media types, and the source text. |
| `Result.mime`, `.bytes`, `.text`, `.value`, `.is_binary`, `.is_value` | See [Results](#results). |
| `lina.Period(years, months, days)` | A date-based period such as `\|P1Y2M\|`. |
| `lina.Cancellation()` | `cancel()` from any thread stops the runs it was passed to. |

Compiled scripts are immutable and thread-safe. Run one script from any number of threads at once. Compilation and runs release the GIL, so other Python threads keep running.

### Inputs

`inputs` maps input names (`payload`, `vars`, `attributes`, ...) to inputs. A tuple input is data in a format. Any other object is passed as a native value:

```python
script.run({
    "payload": (b"<order id='1'/>", "application/xml"),  # bytes in a data format
    "lookup": ("a,b\n1,2\n", "application/csv"),          # str is passed as UTF-8
    "raw": (b"a\n1\n", None),                              # the script's `input` directive names the format
    "vars": {"limit": Decimal("10.50"), "since": date(2026, 1, 1)},  # native value
})
```

To pass an array, use a list. A tuple at the top level is always `(data, mime)`.

### Native values

| Python | Lina | Back to Python |
| --- | --- | --- |
| `None` | Null | `None` |
| `bool` | Boolean | `bool` |
| `int` (any size) | Number | `int` |
| `float` (NaN and the infinities become the Strings `NaN`, `Infinity`, `-Infinity`) | Number | `float` |
| `decimal.Decimal` | Number, with its scale | `Decimal` |
| `str` | String | `str` |
| `bytes`, `bytearray`, `memoryview` | Binary | `bytes` |
| `dict` and other `Mapping`s (keys that are not `str` become `str(key)`) | Object | `dict`; of repeated keys the last value wins |
| `list`, `tuple`, `set`, `frozenset`, `range` | Array | `list` |
| `datetime.date` | Date | `date` |
| `datetime.time`, naive or with a fixed offset | LocalTime, Time | `time` |
| `datetime.datetime`, naive or aware | LocalDateTime, DateTime | `datetime` (a `zoneinfo.ZoneInfo` for named zones, else `datetime.timezone`) |
| `datetime.timedelta` | Period (duration) | `timedelta` |
| `zoneinfo.ZoneInfo`, `datetime.timezone` | TimeZone | the same types |
| `lina.Period` | Period (years, months, days) | `lina.Period` |

Ranges become lists of integers. Uri, Regex (its source), Key (its name) and Namespace (its URI) values become `str`. Metadata and XML attributes are dropped. Integral numbers become `int` and other numbers `Decimal`. Numbers stored as floating point become `float`. Times keep microseconds, as Python's types do. A function or type result raises `LinaFormatError` (`LR007`). Other Python objects raise `TypeError`. Values may nest 1,000 levels deep; deeper values, and containers that contain themselves, raise `ValueError`.

### Results

`run` returns a `lina.Result`:

- `mime`: the output media type, such as `application/json`.
- `bytes`: the output as written.
- `text`: the output decoded with the `encoding` writer property, else the `charset` of the media type, else UTF-8. Binary formats (Excel, Avro, Protobuf, `application/octet-stream`, multipart) raise `ValueError`; use `bytes` instead. `str(result)` is the text of a text output.
- `value`: for a script whose output is `application/java`, the result as a Python value. `bytes` and `text` then raise `ValueError`. For other outputs, `value` is `None`.

### Run options

`lina.compile` and `engine.compile` take `timeout` in seconds and `max_memory_bytes` for compilation. Each run has its own limits. Set `untrusted=True` on `run` or `evaluate` to deny the script access to host resources, nested scripts, properties and the environment.

`run` and `evaluate` take the same keyword-only options. A missing option, or a limit of 0, means Lina's default.

| Option | Meaning | Default |
| --- | --- | --- |
| `max_call_depth` | Nested function calls, counting recursion | 10,000 |
| `max_steps` | Evaluation steps (calls and items processed by builtins) | unlimited |
| `max_string_bytes` | The longest string a builtin may build | 256 MiB |
| `max_collection_len` | The most items an array or object may hold | 10^8 |
| `max_output_bytes` | The most bytes the output may have | unlimited |
| `max_json_depth` | The deepest nesting of arrays and objects the JSON reader accepts, for inputs and `read` | 1,000 |
| `max_memory_bytes` | The most heap memory the run may hold, in bytes: what Lina allocates on the run's thread while it runs. Inputs passed as Python objects do not count; inputs passed as bytes count once parsed. | unlimited |
| `timeout` | Wall-clock limit for the run, in seconds (`float`) | none |
| `time_zone` | An IANA name, an offset (`+02:00`), `"UTC"`, `"system"`, or a `tzinfo` | UTC |
| `now` | A fixed `datetime` for `now()`. A naive one is read in `time_zone`. | the system clock, read once per run |
| `random_seed` | Seed for `random`, `randomInt` and `uuid` | system entropy |
| `properties` | A mapping for `lina::Runtime::prop(name)` and `props()`. Values that are not `str` become `str(value)`. | none |
| `log` | `callable(level, prefix, text)` for `log()`. `level` is `"debug"`, `"info"`, `"warn"` or `"error"`, and `text` is the value in the Lina format. | the `logging` logger `lina.script` |
| `cancel` | A `lina.Cancellation` | not cancellable |

The log callable runs on the thread running the script. An exception it raises is reported through `sys.unraisablehook` and does not stop the run.

### Errors

Every error Lina raises is a `lina.LinaError` with these attributes:

- `code`: the stable error code, such as `LP001` or `LR010`; see `docs/error-codes.md`.
- `kind`: the stage: `io`, `syntax`, `compile`, `runtime` or `format`.
- `line`, `column`: the 1-based location in the script, or `None`.
- `module`: the module the error is in.
- `help`: a hint, or `None`.
- `data_path`: where in the data the error happened, such as `payload.items[2].price`, or `None`.
- `message`: the message.
- `rendered`: the diagnostic with a source excerpt, as the `lina` command line prints it.

The class follows the kind and the code:

| Class | Raised for |
| --- | --- |
| `LinaSyntaxError` | Source that does not parse (`LP001`) |
| `LinaCompileError` | Unknown names, missing modules, type errors (`LC…`) |
| `LinaRuntimeError` | Errors while the script runs (`LR…`) |
| `LinaLimitError` (a `LinaRuntimeError`) | A limit was exceeded (`LR010`) |
| `LinaTimeoutError` (a `LinaRuntimeError`) | The timeout passed or the run was cancelled (`LR011`) |
| `LinaFormatError` | An input that cannot be read, an output that cannot be written, or a result with no Python form (`LR007`, `LI006`) |
| `LinaError` | Everything else, such as an unknown time zone (`LI091`) or bytes that do not load (`LI093`) |

Invalid arguments raise the usual `TypeError` and `ValueError`.

## Building

The package needs Rust (the toolchain in `rust-toolchain.toml`) and [maturin](https://www.maturin.rs). It is its own Cargo workspace, outside the repository's workspace, with its own `Cargo.lock`.

```sh
python3 -m venv /tmp/lina-py-venv
/tmp/lina-py-venv/bin/pip install maturin pytest
VIRTUAL_ENV=/tmp/lina-py-venv /tmp/lina-py-venv/bin/maturin develop -m bindings/python/Cargo.toml          # debug build, installed in the venv
VIRTUAL_ENV=/tmp/lina-py-venv /tmp/lina-py-venv/bin/maturin develop --release -m bindings/python/Cargo.toml
/tmp/lina-py-venv/bin/maturin build --release -m bindings/python/Cargo.toml                                # wheel in bindings/python/target/wheels
```

## Testing

```sh
/tmp/lina-py-venv/bin/python -m pytest bindings/python/tests
cargo fmt --manifest-path bindings/python/Cargo.toml --check
cargo clippy --manifest-path bindings/python/Cargo.toml --all-targets -- -D warnings
cargo deny --manifest-path bindings/python/Cargo.toml --config deny.toml check
```
