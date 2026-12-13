# Lina corpus

The suite covers more than 48,000 cases. Each specifies a script, its inputs and the
expected output or diagnostic. Run `cargo run -p xtask -- corpus` from the repository
root to check them all with the Lina CLI. The runner reports the exact case count.

## Layout

```
tests/corpus/<area>/<case>/
  script.lina     the script, formatted with `lina fmt`
  <name>.<ext>    zero or more inputs (payload.json, vars.json, lookup.csv, ...)
  expected.out    the exact output bytes, when the script succeeds
  expected.err    the error code, when the script fails
  expected.warn   optional: the warnings of the static checker
  case.json       optional: {"tags": [...], "notes": "...", "params": {"k": "v"}, "flags": [...],
                            "spec": "dyn.null.bang", "claim": "..."}
  modules/        optional: the case's own modules, passed as `--path modules`
tests/corpus/matrix-<area>/<function>/matrix.json
```

- Every file other than `script.lina`, `expected.out`, `expected.err`, `expected.warn` and
  `case.json` is an input. Its name is the file name up to the first dot (`vars.json` becomes `vars`), and the
  extension gives its format (`json`, `xml`, `csv`, `yaml`/`yml`, `txt`, `bin`,
  `urlencoded`, `properties`, ...). Inputs are passed in file-name order.
- `params` in `case.json` become `-p k=v` arguments, visible to the script as `params.k`.
- `flags` in `case.json` are limit flags passed to `lina run` as they are: `--max-items=1000`,
  `--max-string-size=1K`, `--max-output-size=100`, `--max-memory=16M`, `--timeout=500ms`, any other `--max-…=N`, and
  `--stream`. Cases in `errors/` use them to show a limit stopping a run. `xtask hosts` passes them
  through each host's run options.
- A case has exactly one of `expected.out` and `expected.err`. `expected.out` holds the
  output bytes exactly as `lina run` writes them; no newline is added at the end.
- `expected.err` has two lines. The first is the error code Lina reports
  (`error[LR001]: ...` gives `LR001`), or `*` when any error will do. The second is the first
  line of Lina's message. The runner compares both; `--no-messages` compares the code alone.
- `expected.warn` lists the warnings `lina check` gives for the script, one per line in the
  order it prints them: the code, a space and the first line of the message
  (`LC023 this match does not cover every value: …`). A case without the file must give no
  warnings. The runner compiles every case with `lina check [--path modules] script.lina`
  besides running it, so a case checks its warnings as well as its `expected.out` or
  `expected.err`; `--no-messages` compares the codes alone. Warnings never change the result,
  and `lina run` does not print them.
- Case names are lowercase kebab-case and usually start with the function or feature they
  exercise (`splitby-null`, `sel-descendants-attribute`). Tags name the functions and
  features involved and add markers such as `null`, `edge`, `error`, `xml` or `csv`.
- `notes` explains a non-obvious result in one sentence.
- `spec` and `claim`, in the `spec` area, name the section of the specification by its key and
  quote the claim the case checks; `cargo run -p xtask -- spec-claims` checks the quote against the
  section ([docs/testing.md](../../docs/testing.md#every-claim-of-the-specification-is-tested)).

## Matrix areas

The `matrix-*` areas call every builtin overload with each kind of argument in turn, and
every reader and writer property. A matrix directory holds only `matrix.json`:

```json
{
  "module": "lina::core::Strings",
  "function": "upper",
  "cases": [
    {"id": "a0-str", "script": "%lina 0.1\n...", "out": "\"ABC\""},
    {"id": "a0-bin", "script": "...", "out_b64": "..."},
    {"id": "a0-null", "script": "...", "err": {"code": "LR001", "message": "..."}},
    {"id": "a0-match", "script": "...", "out": "...", "warn": [{"code": "LC023", "message": "..."}]}
  ]
}
```

The reader and writer files name a `"format"` instead of a module and function. Each
sub-case runs as a case of its own, with the id `<area>/<function>/<id>` and no
inputs. `out` holds UTF-8 output, `out_b64` output that is not UTF-8, and `err` the error
code (`"*"`: any) and the recorded first message line. `warn` lists the warnings, as
`expected.warn` does; without it a sub-case must give none. The matrix files are plain data:
edit them like any other case.

## Run the corpus

```
cargo run -p xtask -- corpus                      # every case
cargo run -p xtask -- corpus --area strings       # one area (repeatable)
cargo run -p xtask -- corpus --case splitby -v    # cases whose id contains the text, with diffs
cargo run -p xtask -- corpus --no-messages        # compare error codes, not messages
cargo run -p xtask -- corpus --record-messages    # re-record messages that changed
cargo run -p xtask -- corpus --record             # re-record every failing case, warnings included (review the failures first)
cargo run -p xtask -- corpus --lina target/debug/lina
```

Without `--lina` the command builds the release binary first. Each case runs as
`lina run -f script.lina [flags ...] -i name=file ... [-p k=v ...] [--path modules]` in its directory,
under `nice`, at most three at a time, with `LANG=en_US.UTF-8`, `LC_ALL=en_US.UTF-8` and
`TZ=UTC`, and a 30-second limit; `lina check --quiet [--path modules] script.lina` then gives
its warnings. Month names, decimal separators and the default time zone therefore do not
depend on the machine. The command prints a table per area and the
failures, and exits non-zero when a case fails. `xtask ci` and the `corpus` CI job run it.

## Decision rules

1. **The recorded result is the result Lina must give.** A change that gives another result
   changes Lina's behaviour. Decide it on its merits, by
   [docs/design-principles.md](../../docs/design-principles.md) and the specification
   (predictable, explicit, safe with nulls, deterministic), then re-record the case and
   describe the change in `CHANGELOG.md`.
2. **Errors are checked by code and message.** A case that must fail records Lina's error
   code and the first line of its message. A reworded message is re-recorded with
   `--record-messages`; a changed code is a change of behaviour and needs a reason.
3. **Strict where a result would be a guess.** An argument of the wrong kind, a junk format
   or an index that is not a whole number fails rather than giving a lenient result.
4. **Warnings are recorded too.** Every case records the warnings `lina check` gives for its
   script in `expected.warn` (a matrix sub-case in `warn`), and a case without them must give
   no warnings. A new or a missing warning is a change of the static checker: decide it as a
   changed result, check each warning by hand, then re-record with `--record`.
5. **No nondeterminism.** No case's output may change between runs: a writer never prints
   the current time, and a reader keeps the order of its input.

## Add a case

1. Create `tests/corpus/<area>/<case-name>/` with `script.lina` and any inputs. Write every
   script and input yourself, with your own names and data.
2. Format the script: `lina fmt tests/corpus/<area>/<case-name>/script.lina`.
3. Run it and read the result:
   `cd tests/corpus/<area>/<case-name> && lina run -f script.lina -i payload=payload.json`.
   If the result is right, save stdout as `expected.out` (byte for byte, for example with
   `> expected.out`). If the script must fail, write the code and the first message line to
   `expected.err`. If `lina check script.lina` prints warnings, check that each is right and
   write them to `expected.warn`.
4. Run `cargo run -p xtask -- corpus --case <case-name>`.

Keep cases deterministic: no `now()`, `random()` or `uuid()` values in outputs (check their
shape or range instead), no environment variables, no host paths, and explicit time zones
wherever behaviour depends on one.

## Areas

| Area | Contents |
|---|---|
| `core` | `lina::Core` functions, every overload with null, empty and edge inputs |
| `strings`, `arrays`, `objects`, `numbers`, `binaries`, `url`, `periods`, `dates`, `types`, `crypto`, `runtime`, `tree`, `values`, `diff`, `coercions`, `math`, `mime`, `multipart` | One area per standard library module (`lina::core::Strings`, `lina::util::Coercions`, `lina::Crypto`, ...); `dates` also covers temporal literals, arithmetic, zone shifts, formatting and parsing |
| `language` | Selectors, object and array construction, operators, coercion, `match`, functions, `update`, metadata, types, imports, strings and literals |
| `formats` | End-to-end conversions between JSON, XML, CSV, YAML, text, urlencoded, properties, multipart and Lina's own data format |
| `mappings` | Realistic integration mappings of 20 to 80 lines with their own input documents |
| `errors` | Scripts that fail, each with its error code |
| `spec` | One case per claim of the specification (`docs/spec`), named `<chapter>-<slug>`, with the section key and the quoted claim in `case.json` |
| `sandbox` | What a script may not reach: `..` and other schemes in `readUrl`, `evalUrl`, `runUrl` and `Multipart::file`, imports outside the roots, and the environment without its privilege ([docs/hosts.md](../../docs/hosts.md#files-scripts-read)) |
| `matrix-*` | Every builtin overload with each argument kind (one directory per function), and every reader and writer property (`matrix-readers`, `matrix-writers`) |
