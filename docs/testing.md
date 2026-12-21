# Testing Lina scripts

This page covers how to test Lina scripts with `lina unit`, the suites that test Lina itself, and fuzzing.

## Tests written in Lina: `lina unit`

To test single functions, write a test script with the `lina::Test` module and run it with `lina unit`. A module under test, `tests/acme/Fees.lina`:

```lina
%lina 0.1
import { fail } from "lina::Runtime"
export var fee = (amount) ->
  if (amount < 0)
    fail("negative amount: $(amount)")
  else if (amount > 100)
    amount * 2 / 100
  else
    0
```

and its tests, `tests/fees.test.lina`, one of them wrong:

```lina
%lina 0.1
import t from "lina::Test"
import fees from "./acme/Fees.lina"
---
[
  t.test("small orders pay no fee", () -> t.assertEquals(fees.fee(80), 0)),
  t.test("big orders pay 2%", () -> t.assertEquals(fees.fee(500), 12)),
  t.test("negative amounts fail", () -> t.assertFails(() -> fees.fee(-1), "negative"))
]
```

```text
$ lina unit --coverage tests/
FAIL tests/fees.test.lina > big orders pay 2%: assertion failed: expected 12 but got 10
3 tests in 1 file: 2 passed, 1 failed (0.06s)
coverage: 100.0% of 4 lines
  ./acme/Fees.lina  4/4
```

`lina::Test` has these functions; an assertion returns `true` or fails with a catchable error whose message starts with `assertion failed`:

| Function | Meaning |
| --- | --- |
| `assert(condition, message?)` | The condition is `true`. |
| `assertEquals(actual, expected, message?)` | The values are equal as `==` compares them; the failure shows both in the Lina format. |
| `assertNotEquals(actual, unexpected, message?)` | The values differ. |
| `assertFails(() -> …, contains?)` | The function fails with a message containing the text; returns the message. |
| `test(name, () -> …)` | Runs the body and returns `{name, passed, message}`: `passed` is `false`, with the failure's message, when the body fails. Limits and timeouts still end the run. |

A test script's result is one test record, an array of them, or an object whose values are records, arrays or objects (a way to group tests). `lina unit PATH...` runs every file named on the command line and every `*.test.lina` under the directories named, without inputs. Directory searches skip `.git`, `node_modules` and `.lina`. Tests use the system time zone, as `lina run` does. A script that does not compile, fails outside `test`, or holds no records is reported as one failed test named after the file.

| Option | Meaning |
| --- | --- |
| `--path DIR[:DIR...]` | Module directories, as for `lina run`. |
| `--coverage` | Print the line coverage of the modules the tests import (the test scripts themselves are left out), with the lines that did not run. |
| `--lcov FILE` | Write the coverage as an LCOV tracefile, for editors and CI coverage tools; implies `--coverage`. |
| `--junit FILE` | Write a JUnit XML report: one `testsuite` per test script. |
| `-v` | Print passing tests too. |

The exit code is 0 when every test passed, 1 when a test failed or a test file did not compile, 2 for a usage error, and 3 when a path does not exist or no `*.test.lina` file was found. Coverage counts lines on which an expression starts that `lina` can stop at: calls, operators, conditions, selectors, `match`, `update` and the like. A line that holds only a literal, such as an `else` branch `0`, is not counted. The bundled standard library is never counted. Hosts measure coverage the same way with `lina::coverage::Coverage`, a probe for `RunOptions::probe`.

## Lina's own suites

The conformance suite that `lina test` runs (`tests/conformance/cli`) also runs through the C ABI: `crates/lina-capi/tests/conformance.rs` compiles every `eval` case from its text with `lina_engine_compile`, passes its inputs as byte buffers and compares the results as `lina test` does, so a host sees what the command line sees.

Lina's corpus under `tests/corpus` holds one directory per case: a `script.lina`, its inputs, and the output it must give in `expected.out` or the error code in `expected.err`, and the warnings of the static checker in `expected.warn`. `cargo run -p xtask -- corpus` runs it through `lina run`, compiles each script with `lina check` for its warnings, and every case must pass (see `tests/corpus/README.md`).

### Every claim of the specification is tested

The specification (`docs/spec/*.md`) states results inline: "`1 / 0.01` prints `1E+2`", "`a ?? b map f` is `(a ?? b) map f`". Each such claim has a check. A value or an error code is a corpus case in `tests/corpus/spec/`, named `<chapter>-<slug>`, whose `case.json` names the section by key (`"spec": "dyn.null.bang"`) and quotes the claim (`"claim": "…"`). A claim that one form means another is a line of `tests/spec/equivalences.txt`, `<key> <A> ≡ <B>`, and both forms must lower to the same tree. A claim that cannot run, such as a sentence about the implementation or an exit code that the corpus does not compare, is listed in `tests/spec/skipped.txt` with the reason.

`cargo run -p xtask -- spec-claims` checks the equivalences, checks that every case and skipped claim quotes its section word for word (parts may be joined by ` … `), so a claim reworded in the specification fails until its case follows, and checks that `tests/spec/coverage.md`, the list of claims per section, is up to date; `--write` rewrites the list. The corpus runs the cases. When the specification and Lina disagree, one of them is wrong: fix it and record the decision in the commit message. `xtask ci` and CI's `docs` job run the command.

### Every error code is tested

`cargo run -p xtask -- error-codes` checks [the error code reference](error-codes.md) against the sources, and checks that a test produces every code it documents. A code is covered when a corpus case produces it: in an `expected.err`, the `err` of a matrix sub-case, or an `expected.warn`. The codes that no corpus script can produce, such as an output that cannot be written (`LI004`) or a `NULL` argument of the C ABI (`LI090`), are listed in `tests/error-codes.txt` with the test that produces them and a reason:

```text
LI004 crates/lina-cli/tests/cli.rs::host_errors_carry_their_codes the output is written to standard output
LR099 never a bug in the evaluator
```

The command fails when a documented code is neither produced by a corpus case nor listed, when a listed test does not exist or does not mention its code, and when a listed code is produced by a corpus case too, so the list holds only what the corpus cannot show. `never` marks the codes that only a bug in Lina produces (`LC000`, `LI094`, `LI099`, `LR099`). Add a corpus case for a new code where a script can produce it, and otherwise a test and a line. `xtask ci` runs the command.

`cargo run -p xtask -- hosts` runs the same corpus through the embedding hosts, so a script gives the same bytes and the same error codes wherever Lina is embedded:

| Host | Runs through | Runner |
|---|---|---|
| `node` | the Node binding, `lina.compile(…).run(…)` | `tests/hosts/runners/node.js` |
| `python` | the Python binding, `lina.Engine(…).compile(…).run(…)` | `tests/hosts/runners/python.py` |
| `wasm` | the playground's WebAssembly engine (`crates/lina-wasm`) through `playground/lina.js`, in Node | `tests/hosts/runners/wasm.mjs` |
| `java` | lina-java on its FFM backend | `tests/hosts/runners/Runner.java` |
| `java-wasm` | lina-java on its WebAssembly backend (Chicory) | `tests/hosts/runners/Runner.java` |

The command builds each binding first (the Node addon, the Python extension with cargo, `lina-wasm` for `wasm32-unknown-unknown`, and lina-java and lina-java-wasm with Maven), then starts one runner per host and feeds it every case, one JSON line at a time; `xtask/src/hosts.rs` describes the protocol. A runner passes each case the inputs the CLI passes (the same files, with the media type of their extension), its params as the `params` input, and the name `script.lina`. A script given as text has no directory, so the runner gives the host the case's directory as the first module root, where `lina run` reads quoted imports and schemas from the script's directory, and the case's `modules` directory as the second, as `--path modules` gives it to the CLI. Module roots are also the classpath, which the CLI gets only from `--path`, so a case that reads `classpath:` URLs has a `modules` directory, empty if need be. The runner returns the output bytes or the error's code and rendering. Each case is judged by the rules of `xtask corpus`: byte-identical output, or the recorded error code and first message line. A runner that crashes or runs past the time limit fails the case and starts again.

Runners pass the limits in each case’s `flags` to the host and capture logs as `lina run` does. The playground runner supplies the files under each case’s roots through `options.files`. Its engine has no clock, so `--timeout` cases do not apply. Only the Java hosts expose a streaming API for `--stream` cases.

Every other case must match the CLI, with the differences recorded in `tests/hosts/<host>.txt`. If a listed case passes, the command fails until the entry is removed. Node, Python and both Java backends can return `application/java` as a [native value](hosts.md#native-values). The [playground engine](hosts.md#the-playground-engine-crateslina-wasm) has a smaller stack and no clock. CI runs all five hosts on each build. The `corpus` job covers Node and Python, `java` covers both Java backends and `docs` covers the playground. The local `xtask ci` gate requires all five too.

`--host NAME` (repeatable) runs one host, `--area` and `--case` select cases as for `corpus`, `--no-messages` compares error codes alone, and `-v` prints diffs and the listed differences. When you run `xtask hosts` on its own without `--host`, it skips hosts whose tools are missing. See [Contributing](../CONTRIBUTING.md#building-and-testing) for the full setup.

The corpus records what Lina gives, so it catches changes but cannot show that a recorded result is wrong. Public conformance suites can: their expected results come from outside Lina. `cargo run -p xtask -- suites` runs the readers against these suites:

| Suite | Reader | Pinned to |
|---|---|---|
| [JSONTestSuite](https://github.com/nst/JSONTestSuite) | JSON | a commit |
| [yaml-test-suite](https://github.com/yaml/yaml-test-suite) | YAML | the `data-2022-01-17` release |
| [W3C XML Conformance Test Suite](https://www.w3.org/XML/Test/) (`xml-conformance`) | XML | the 2013-09-23 release |
| [csv-spectrum](https://github.com/max-mapper/csv-spectrum) | CSV | a commit |

Each suite is checked by SHA-256 and downloaded into `target/suites/` on first use with `curl` and `tar`. Each case reads one document as `payload` and writes it as JSON:

- a document the suite marks valid must be read, and give the value the suite records (numbers compare by value, objects regardless of key order; csv-spectrum's records compare exactly, keys in order);
- a document the suite marks invalid must fail with an error code;
- any other document, such as JSONTestSuite's `i_` cases or YAML with a collection as a mapping key, must be read or fail with an error code.

The XML suite runs the tests of XML 1.0 Fifth Edition and Namespaces in XML 1.0; tests of XML 1.1, Namespaces 1.1 or earlier editions only are left out. Each document is read with `supportDtd=true`, so its internal subset is applied and every internal entity expanded. A `not-wf` document must be refused. `valid` and `invalid` documents are both well-formed, and Lina does not validate, so both must be read; when the test gives a canonical `OUTPUT`, the value read is written back as XML and must have the same elements, attributes and text (Lina keeps no comments or processing instructions). Either outcome passes for `error` tests, tests that need an external entity or the external DTD subset (Lina reads neither), tests for processors without namespaces, and the few tests whose outcome a rule of Lina's decides, such as a byte order mark winning over the encoding declaration. `xml_cases` in `xtask/src/suites.rs` names the section of the XML or Namespaces recommendation behind each rule.

A panic, a signal or a run past the 30-second limit fails any case. The cases Lina fails today are listed with a reason in `tests/suites/<suite>.txt`. The command fails when a case that is not listed fails, and when a listed case passes; remove its line then, so the list only shrinks. `--suite yaml` runs one suite, `--lina PATH` uses another binary, and `-v` also prints the listed failures. The `corpus` CI job and `xtask ci` run it.

Most of Lina has no public conformance suite, so `cargo run -p xtask -- oracles` checks it against reference implementations instead: each area under `tests/oracles/` generates cases from a seed, runs them with Lina and computes the expected results with an independent implementation of the same rules, such as Python's `decimal` and `zoneinfo`. The default seed gives the same cases every run, and `tests/oracles/<area>/known-failures.txt` lists the cases Lina fails today, as a ratchet like the suites'. `--seed random` tests cases nobody has seen, which the nightly workflow does. `tests/oracles/README.md` explains how to write an oracle. The `corpus` CI job and `xtask ci` run them; they need Python 3.11 or newer.

The areas split Lina by subject: `numbers`, `text`, `dates`, `collections`, `formats`, `binary-formats`, `language` and `limits`, and `stdlib` for the standard library functions the others leave out, so that every function with a deterministic result has an independent check.

The language oracle (`tests/oracles/language/`) checks the language itself against a Python model of the specification, each rule naming its section. Most of its cases are expressions evaluated in batches, one `try` each:

- selectors, construction, `match`, `update`, `with`, equality, ordering, `default`, `orElse` and metadata, over documents up to six levels deep with repeated, quoted, keyword and non-ASCII keys and numbers of any size and scale (`model.py`);
- random programs of `do` blocks, lambdas with defaults, calls, `if`, `&&`, `||`, `default` and `orElse` with failures placed where evaluation order and laziness decide whether they run, computed by a small interpreter of scoping and closures (`scopes.py`);
- tail calls far past the depth limit, recursion below it, overload resolution on argument types, implicit lambdas, each runtime error kind with `try`, `orElse`, `default`, `fail` and `failIf`, and values JSON has no type for: dates, times, periods, binaries, ranges, regexes, types, functions, URIs and keys with namespaces and attributes, under `==`, `~=`, `is`, `typeOf` and the JSON writer (`semantics.py`, `rich.py`).

`programs.py` adds the kinds that need a process each: an uncaught error of every kind with its code and exit code, modules and imports under generated module roots (every import form, root order, quoted paths and each module error code), what `lina check` reports for typed and untyped problems and narrowing, and strict mode (`lina analyze --strict`). With the default `--count` of 4,500 the area runs about 4,700 cases in a few seconds; `--count 20000 --seed random` is a deeper run.

The `formats` oracle checks the text readers and writers against Python's parsers (`json`, `csv`, `xml.etree`, `urllib.parse`) and against expected results it computes from [chapter 5](spec/formats.md) itself, so that no check compares Lina only with Lina. Every reader and writer property the chapter defines has a kind of its own: the JSON writer's `duplicateKeyAsArray` and `writeAttributes`; the XML reader's `maxEntityCount`, `maxEntitySize`, `maxAttributeSize` and encoding names, and the writer's declaration properties, `inlineCloseOn`, `onInvalidChar`, `writeNilOnNull`, `skipNullOn` and `defaultNamespace`, read back with ElementTree; the CSV reader's `headerLineNumber`, `bodyStartLineNumber`, `ignoreEmptyLine`, `encoding`, `rejectDuplicateHeaders` and `maxFilledFields`, and the writer's `neutralizeFormulas`; the YAML reader's `maxEntityCount`; and the `application/lina` writer's `indent`, `ignoreSchema` and `maxCollectionSize`, byte for byte. The round trips and the `skipNullOn` checks of JSON, NDJSON and YAML compare with such a model too. The YAML writer's output is read by PyYAML (`yaml-to-pyyaml`, `writer-yaml-skipnull-pyyaml`), the oracles' one dependency outside the standard library: without it these two kinds are skipped with a notice, and CI installs it. The oracle runs 200 cases per kind by default, about 15,500 in all, in 3 seconds on 4 vCPUs; the nightly workflow's random seeds add new ones every night.

The binary formats have no Python parser to compare with, so `tests/oracles/binary-formats/` writes its own encoders and decoders from the public format specifications, with the standard library only, and checks every format both ways: it encodes random values and checks what Lina reads, and decodes what Lina writes from random values. For Avro it covers the binary encoding of every type and of unions, named types and references, the logical types (decimals on `bytes` and `fixed`, `uuid`, dates, times and timestamps), object container files with the `null`, `deflate` (zlib) and `snappy` codecs (a snappy encoder with literals and all three kinds of copies), blocks with byte counts, and the writer's container, compact schema, determinism, record defaults, union branches and the values it must refuse. For Protobuf it builds a `FileDescriptorSet` by hand from `descriptor.proto` and covers proto2 and proto3 messages with every scalar type, enums (unknown numbers too), nested messages, groups, maps with every key type, oneofs and proto3 `optional`, packed and unpacked repeated fields, fields in any wire order, repeated scalars and unknown fields; on the writer, field-number order, packing, proto3 defaults and nulls; and the well-known types (`Timestamp`, `Duration`, the wrappers, `Struct`, `Value`, `ListValue`, `Empty`). For Excel it builds workbooks with `zipfile` and SpreadsheetML by hand (shared, rich and inline strings, numbers, booleans, errors, formula results, cells without references, built-in and custom number formats that make dates, times, date-times and elapsed times in both date systems, `_xHHHH_` escapes, table offsets, headers and empty rows) and reads back the workbooks Lina writes: cells, types, number formats, serials, shared strings and sheet order. For multipart it builds bodies by RFC 2046 and RFC 2045 (boundaries with trailing whitespace, look-alike lines, preambles, epilogues, CRLF, LF and CR header lines, quoted parameters, repeated headers, charsets) and splits what Lina writes, checking headers, generated `Content-Disposition` and boundaries. For flat files it lays out fixed-width records (every field type with its justification, fill, sign rule and implied decimals, in UTF-8, ISO-8859-1 and EBCDIC), tagged segments, lenient records, and COBOL copybook records with zoned, packed, binary and separately signed numbers, `OCCURS` groups and `FILLER` in IBM037, IBM500, IBM01140, ISO-8859-1 and UTF-8, and compares Lina's output byte for byte. Binary input and output must keep their bytes.

`stdlib` models the Prelude's object helpers (`fromEntries`, `indexBy`, `mapValues`, `omit`, `pick`, `deepMerge`), `minBy` and `maxBy`, regex matching with `match`, `matches`, `scan` and `toRegex` (Python's `re` on generated patterns whose meaning both engines share), the joins, the `Objects` sets, the string predicates and helpers, type reflection on generated type declarations, `parseURI` and `compose`, media types, multipart parts, binaries in several charsets, `localDateTime`, the coercions with formatters, `Diff::diff`, the trigonometric functions and constants, trees and paths, `Values`, `Runtime` and `Test`. `xsiType` is checked twice: by the value it gives, and by what the XML writer makes of it, which a namespace-aware parser must resolve to the instance namespace's `type` attribute naming the type in its namespace. `Runtime::run` runs generated scripts that write JSON in several charsets and indents, CSV with several separators, plain text and the default `application/lina`, and its output is read back with Python's `json` and `csv` and the oracle's own Lina reader; failing scripts, reader inputs and input values are covered too. `evalUrl`, `runUrl` and `Multipart::file` read files the oracle lays out under two module roots and a file root: classpath and file URLs in all their forms, percent escapes, the first root that has a file, and the refusals of [hosts.md](hosts.md#files-scripts-read) (paths that leave a granted directory, `..` in classpath paths, other schemes, other hosts, missing files), and the same reads again under hosts that lack the `Resource` or `Execution` privilege or have no roots. Functions whose result changes from run to run get property checks in runs of their own: `uuid()` is a version-4 UUID, `random()` lies in [0, 1), `randomInt(n)` is a whole number below `n`, `now()` gives one value for the whole run and lies near the clock, `today()`, `tomorrow()` and `yesterday()` are a day apart, `Timer` measures, `generateBoundary` keeps its length and alphabet, the log functions return their value and print `prefix - value`, `envVar` reads a variable the run sets only with `--privileges Environment`, `prop` and `props` read a `--properties` file, and `locationString` gives the source line of a value. `Oracle.run` passes such arguments, files and environment variables (`args`, `files`, `env`).

### Concurrency

Hosts compile a script once and run it from many threads at once, and cancel runs from other threads ([Concurrency guarantees](hosts.md#concurrency-guarantees)). `cargo run -p xtask -- concurrency` checks that against the whole corpus: it runs in one process, through the `lina` facade, compiles every case once (cases without modules on one shared engine, compiled from many threads), and runs each case 8 times at once from a pool of threads (twice the processor count). The runs are dealt out in groups of four cases, shuffled within each group, so the runs of one case overlap on different threads while every thread mixes runs of different cases. Each run must give the case's `expected.out` or `expected.err` exactly, judged as `xtask corpus` judges the CLI: a race, a cache shared between runs or an order that depends on timing shows as a run that differs from the others. A case runs as `lina run` runs it: its inputs as bytes with the media type of their extension, `params` as an input, `modules/` as module root and classpath, the limits of its flags, and `payload` from a stream for `--stream` or a script that asks to stream. `--runs N` runs each case more often, `--threads N` sets the pool, `--seed N` another order, and `--area` and `--case` select cases. A run that gives no result in two minutes fails the command, naming the case. It builds xtask in release mode first (from a debug build it starts `cargo run --release`), and once built runs the 372,000 runs in about 5 seconds on 4 threads (an Apple M-series laptop); the `corpus` CI job and `xtask ci` run it after the corpus. On a shared machine pass `--threads 4`.

Targeted tests run in `cargo test`:

- `crates/lina/tests/concurrency.rs`: one script run from 16 threads with different inputs and limits, every result and step count compared with the run alone; one engine compiling on 16 threads, with module texts kept per compilation; cancellation from another thread at random moments while a run reads a large input, evaluates, writes a large output or streams records, each stopping within a third of a run's time (at most 750 ms) with `LR011`, the script then running as before; deadlines and the step, collection, string and output limits under contention; panicking log callbacks and module resolvers on half the threads; the streaming plan made by threads that first stream a script together; seeds and clocks per run; and nested scripts that end with their caller's deadline. `LINA_STRESS_SEED` repeats the random moments of a failed run.
- `crates/lina/tests/cancellation_memory.rs`: runs cancelled at random moments from many threads release every byte they allocated (a test binary of its own, with a counting allocator).
- `crates/lina/tests/memory_limit.rs`: the memory limit stops runs that build many objects, deep arrays and long strings, accumulate in a `reduce`, parse a large input or stream one, while the input bytes a host passes do not count, and a run under the limit gives the same bytes as one without it (a test binary of its own, with `lina::CountingAllocator`).
- `crates/lina-capi/tests/concurrency.rs`: the same through the C ABI from native threads, with per-run log callbacks and properties, a module callback called on every compiling thread, `LinaCancel` tokens raised from other threads during runs and streamed runs, and time limits.
- `bindings/node/test/concurrency.test.js` and `test_threads_run_cancel_and_time_out_one_script_at_once` in `bindings/python/tests/test_lina.py`: one script run, cancelled and timed out from worker threads and the libuv pool, and from Python threads (the binding releases the GIL while it runs).

The deadline and cancellation tests in `crates/lina/tests/concurrency.rs` size each phase to run for about a second when it is not stopped, with inputs of at most 64 MiB, and compare outputs by length and hash instead of keeping them, so that 16 threads at once stay within a few gigabytes on a 4-vCPU, 8 GB machine such as a CI runner, in debug and release builds.

The Rust tests also run under ThreadSanitizer, on Linux with the nightly toolchain:

```sh
TSAN_OPTIONS=halt_on_error=1 LINA_TEST_SLACK=10 RUST_TEST_THREADS=4 RUSTFLAGS=-Zsanitizer=thread \
  cargo +nightly test -Zbuild-std --target x86_64-unknown-linux-gnu --target-dir target/tsan -p ralsr-lina --test concurrency
```

`LINA_TEST_SLACK` multiplies the 750 ms a stopped run may go on, as instrumented code runs many times slower. A stopped run may also go on for at most a third of a whole run, which the phases' sizing keeps in step with the build's speed.

`stopped_runs_end_within_the_bound_on_every_path` in the same file holds runs to the bound of [4.10](spec/dynamic.md#dyn.limits): a run stopped by its deadline or cancelled, alone on the machine, gives `LR011` within 50 ms in a release build and 250 ms in a debug build (`LINA_TEST_SLACK` multiplies both). It has one phase per path where a run used to go on past its stop: one long scalar in every reader (a JSON, NDJSON and streamed NDJSON string, a YAML plain, quoted and block scalar, an XML text, a CSV field, an `application/lina` string, a multipart part), one call of a builtin on a large argument (`upper`, `lower`, `capitalize`, `replace` with a regex, with one that does not match and with text, `scan`, `find`, `words`, `reverse`, `toBase64`, `splitBy`, `orderBy`, `joinBy`, `flatten`, `groupBy`, `distinctBy`, `++`), and the freeing of millions of values. Each is sized to run for half a second when it is not stopped, with inputs of at most 64 MiB and arrays of at most 2 million items, its time the faster of two runs, and is stopped four times by a deadline and four times by a cancellation at random moments; outputs are compared by length and hash. A phase with a long text may also go on for one copy of a 64 MiB string, which the test times on the machine first, and a YAML plain or block scalar for the parser's last pass over it: half a run in a release build, a whole run in a debug build, where the parser's generic code is compiled unoptimised as part of Lina. A phase past its bound is measured once more and fails only when it is past it again, as a shared machine can hold up a thread at any time. The tests with large phases take turns, holding one lock, so that together they stay within about 2 GB, and the stop test and `cancellation_at_random_moments_ends_runs_promptly` run while no other test of its file does: their threads would hold the measured runs up for hundreds of milliseconds (a debug build on 4 vCPUs, a release build reading 64 MiB on 8). In `lina-capi`, the two tests that time how soon runs stop take the same kind of turn. `xtask ci` and the ci workflow run the tests in debug builds; the nightly workflow runs `cargo test --release -p ralsr-lina --test concurrency`, which takes about four minutes on a 4-vCPU Linux runner, for the release bound.

### Editor tooling

The editors read Lina with two other tools: the tree-sitter grammar in `tree-sitter-lina/` and the language server in `crates/lina-lsp`. Two checks hold them to Lina's own parser and to the CLI.

`cargo run -p xtask -- npm-audit` checks the website, playground, VS Code extension and tree-sitter lockfiles against the npm registry. CI and `xtask ci` fail on an advisory of moderate severity or higher, including build tools.

`cargo run -p xtask -- vscode` checks the extension, runs the editor tests and builds a VSIX in a temporary directory. It compares both bundled executables with the release builds of `lina` and `lina-lsp`. The check leaves the developer's `editors/vscode/server` directory alone. `xtask ci` runs this check too.

`cargo run -p xtask -- grammar-parity` parses scripts with `lina-parser` and with the tree-sitter grammar, and the two must agree on whether each one is valid syntax. Lina accepts a script when its parser reports no error but `LC001` (a name declared twice, which the grammar cannot see); tree-sitter accepts it when its tree has no `ERROR` or `MISSING` node. The scripts are:

- every `.lina` file in the repository, but the `application/lina` reader's test inputs, which are data;
- every sub-case of the corpus's matrix files;
- scripts generated from a seed: a subtree of one repository script replaced by a subtree of another, or a token deleted, repeated, swapped with the next or inserted from another script;
- the formatter's output of every script Lina accepts, which both must accept too.

The generator chooses files by a stable hash of their paths and uses a separate random stream for each generated script. Adding an unrelated case leaves every splice that does not select it unchanged. Generated case ids are hashes of the scripts, so the same id always points to the same source.

A mismatch is `rejects` (Lina accepts the script and tree-sitter does not: a grammar bug, to fix), `accepts:<message>@<token>` (tree-sitter accepts what Lina rejects with that message at that kind of token) or `formatter` (Lina rejects the formatter's output). `tree-sitter-lina/test/expected-failures.txt` lists the mismatches known today with a reason, by case id or by kind, and is a ratchet: with the default seed and case count, the command fails on a mismatch that is not listed and on a listed case id that matches none. A listed kind may match none: the generated scripts splice the repository's scripts, so a new script changes which kinds they hit. The listed ones come from rules of Lina's parser that a tree-sitter grammar does not express: header lines and selector names that depend on line breaks, and a lexer that reads a format after an unbalanced `)` as an expression. `--seed N` or `--seed random` and `--cases N` generate other scripts; an unlisted mismatch still fails the run, but listed ids are not checked. `-v` prints the scripts of the listed mismatches too. It takes about a minute on 4 vCPUs. CI's `tree-sitter` job and `xtask ci` run it.

`cargo run -p xtask -- lsp-parity` compiles every corpus case as `lina check` does, with `--path modules` when the case has modules, and analyzes it as the language server analyzes an open document, in a workspace whose folder is that `modules` directory. The server must report no error for a script that compiles, and for one that does not, an error with the CLI's code at the same start (an error in an imported module at the import, as `LC012`). Errors that only a run finds are out of scope, and warnings are not compared. `tests/lsp-parity/known-mismatches.txt` lists the cases on which the two disagree, as a ratchet like the grammar's; it is empty today. `--case TEXT` selects cases, and `-v` prints the listed mismatches. It builds xtask in release mode first, as `xtask concurrency` does; `xtask ci` and CI's `corpus` job run it.

### Memory safety and leaks

Hosts embed Lina in long-running services, so the C ABI must not corrupt memory or leak it. Four checks cover this.

`crates/lina-capi/tests/contract.rs` passes every function of the C ABI the input `lina.h` documents as checked, and checks that it is refused with an error and never dereferenced: null handles, null buffers with a length, invalid UTF-8, a `LinaRunOptions.size` that is no version's size, every truncation and many single-byte changes of a saved program, read, write and module callbacks that break their contract, and a `LinaRunStats` smaller than this version's. A freed handle, a handle freed twice, a pointer that is no handle and a buffer shorter than its length cannot be detected; `lina.h` documents them as undefined behaviour. `crates/lina-capi/tests/handles.rs` checks that the C ABI's live handle counts (`lina_capi::live_handles`) return to zero.

`cargo run -p xtask -- soak` embeds Lina as a service does. One process compiles and runs the whole corpus round after round, through the `lina` facade and through the C ABI, on 4 threads: about 138,000 runs a round, with runs cancelled before and during the run, runs that hit a deadline, streamed runs, failing runs, invalid C arguments and programs saved and loaded again mixed in. Each round compiles every case again on new engines and drops everything at its end. After each round it reads the heap still allocated (a counting allocator), the resident set (after `malloc_trim` on glibc) and the live C handles. It fails when a handle is still live, when the live heap after the last round exceeds the one after the 6 warm-up rounds by more than 1 MiB (over 4 rounds, a leak of 2 bytes a run), when the resident set of the last rounds exceeds that of the warm-up by more than 64 MiB, or when a run gives another result than the corpus expects (the facade) or than the facade gave (the C ABI). The warm-up is long because regexes in process-wide `OnceLock`s keep a bounded cache per thread that used them, and every round brings new threads. `--rounds`, `--warmup` and `--threads` change the run. The default is 10 rounds. The `corpus` CI job and `xtask ci` run it.

`cargo run -p xtask -- memcheck` runs the checks that need the nightly toolchain (with the `miri` and `rust-src` components). The nightly workflow runs it.

- `--miri`: Miri, with Stacked Borrows and strict provenance, over the tests of `lina-capi` and the unit tests of `lina-syntax` and `lina-wasm`, the other crates with `unsafe` code. Runs read the clock and module roots, so isolation is off. Tests Miri cannot run are ignored under `cfg(miri)` with the reason: those that open directories (the file sandbox uses `O_PATH`) or the time zone database, those with time bounds, recursion to the default depth limit, the native-thread tests of `concurrency.rs` (ThreadSanitizer covers them), the conformance suite and the C host. The rest, 56 tests, take about 8 minutes on an 8-vCPU machine.
- `--asan`: AddressSanitizer with LeakSanitizer, on x86_64 Linux, over the tests of `lina-capi` and `ralsr-lina`, the C host of `tests/c_smoke.rs` (built with clang and `-fsanitize=address` against the instrumented library), and the Python binding's test suite in CPython with the AddressSanitizer runtime preloaded. Every report fails the check. CPython frees little at exit, so for the Python suite the check fails on the leaks whose allocation has a frame in the extension or a Lina crate. It takes about 4 minutes.

With neither flag both run.

## Binding test suites

Each embedding binding has a test suite of its own, which tests its API beyond what the corpus shows through `xtask hosts`: native values, options, errors, threads, cancellation and the integrations' configuration. Every suite runs in CI on each push to `main`, so a change that breaks a binding fails there and not only when a release is built:

| Suite | Command | CI (`ci.yml`) | `xtask ci` | Release (`release.yml`) |
|---|---|---|---|---|
| Node (`bindings/node/test`, `node --test`) | `cargo run -p xtask -- bindings` | `bindings` job | yes; fails without `node` | `node-native`, on each platform whose runner loads the module |
| Python (`bindings/python/tests`, pytest) | `cargo run -p xtask -- bindings` | `bindings` job | yes; fails without `python3` and pytest | `python-wheels`, on each wheel the runner loads |
| lina-java, lina-java-wasm (JUnit) | `cargo run -p xtask -- java test` | `java` job | yes; fails without Maven and a JDK 25+ | `java`, with every platform's natives |
| camel-lina, both Quarkus extensions with their JVM integration tests, the Spring Boot starter | `cargo run -p xtask -- java test` | `java` job | yes; fails without Maven and a JDK 25+ | `java` |
| [GraalVM native images](hosts.md#running-native-integration-tests) for FFM, WebAssembly and both Quarkus extensions | `cargo run -p xtask -- java native` | — | no | — |
| The npm packages and the container image, smoke tests | — | — | — | `node-package`, `container` |

`xtask bindings` first checks the Node and Python bindings, which are Cargo workspaces of their own, with rustfmt, clippy and cargo-deny, and the `wasm32-wasip1` build of `lina-capi` with clippy. It then builds the Node addon and runs `node --test`, and builds the Python extension with cargo, as `xtask hosts` does, and runs pytest with that package on `PYTHONPATH`. Run on its own, the command skips a suite whose tools are missing with a note (`pip install pytest` for the Python one). In `xtask ci`, and on a CI runner (where `CI` is set), a missing tool fails the command instead, as it does for every other check, so the gate never passes a check it did not run; CI installs them all. The native image of the Quarkus integration tests is not built anywhere yet ([hosts.md](hosts.md)).

## Fuzzing

The fuzz targets live in the `fuzz/` workspace. Run `(cd fuzz && rustup toolchain install)` to install its pinned nightly toolchain. Check all targets with `cargo run -p xtask -- fuzz-check` and run each for ten seconds with `cargo run -p xtask -- fuzz-smoke 10`. Each one feeds libFuzzer's input to a part of Lina. A panic, stack overflow, timeout or out-of-memory error is a bug.

| Target | Input | What it checks |
|---|---|---|
| `parser` | bytes as Lina source | the Lina parser never panics |
| `formatter` | bytes as Lina source | formatting a valid source gives a source that parses |
| `check` | bytes as Lina source | compiling, which runs the static checker, never panics |
| `runtime` | Lina scripts | compiling and running under step, depth, size and time limits |
| `formats` | a selector byte and a document | every text reader, and writing back what it read |
| `roundtrip` | a selector byte and a document | what a text writer writes reads back, and a second read and write gives the same bytes (plain text checks the exact bytes after consuming one leading byte order mark per read), with default properties or one of three other sets per format (CSV separators, quotes and quoting, no header; XML and JSON without indentation; XML in ISO-8859-1 and UTF-16) |
| `streaming` | a selector byte and a document | reading JSON, NDJSON and CSV record by record, in reads of 1 to 4,096 bytes, gives the items of a whole read, and writing record by record gives the bytes of writing the array. For XML, selecting the root in pieces gives the same tree as a whole read |
| `flatfile` | a selector byte and a record, or a schema and data | the flat file reader and writer |
| `binary_formats` | a selector byte and a document | the Excel, Avro and Protobuf readers |

`cargo run -p xtask -- fuzz-seed` fills `fuzz/corpus/` (not checked in) from the repository: `.lina` files for the source targets, format fixtures for the format targets, and the minimized inputs of fixed crashes in `fuzz/seeds/<target>/`, which are checked in. Add the minimized input of every fixed crash there, next to the regression test of the fix.

Long runs use fork mode, which keeps going after a crash and collects every artifact:

```
(cd fuzz && cargo fuzz build)
fuzz/target/<triple>/release/runtime fuzz/corpus/runtime -artifact_prefix=fuzz/artifacts/runtime/ \
  -max_total_time=3600 -fork=1 -ignore_crashes=1 -ignore_timeouts=1 -ignore_ooms=1 -timeout=10 -rss_limit_mb=4096
```

### Recorded runs

2026-10-20, on an 11-core macOS laptop, four targets at a time, 16.6 hours in total:

| Target | Hours | Result |
|---|---:|---|
| `grammar`\* | 4.0 | 273 crashes, all one bug: `!(do { … })` and `!(if …)` were rejected because the tree kept no parentheses (fixed). One timeout: an output whose parts are shared (`{a: acc, b: acc}` in a `reduce`) is exponentially large as text and was written past `--timeout` (fixed: writers stop at the deadline, cancellation and the size limit). Clean after the fixes. |
| `run`\* | 3.0 | clean |
| `formatter` | 2.0 | Two bugs: `- -u` printed as the `--` operator (seed `nested-negation`), and added parentheses taking a deep source past the parser's nesting limit (the formatter now refuses such a source, seed `paren-nesting-limit`). Clean for the last hour, after the fixes. |
| `check` | 1.5 | clean |
| `runtime` | 1.5 | clean |
| `formats` | 1.5 | clean |
| `parser` | 1.0 | clean |
| `flatfile` | 1.0 | clean |
| `binary_formats` | 1.0 | clean |

2026-10-20, later, on the same laptop, three targets at a time, 11.0 hours in three rounds. The first round's lanes stopped after two hours, when the job runner's time limit ended them; the second ended when the machine restarted. The hours below count only the time each run was fuzzing, from its start to that stop:

| Target | Hours | Result |
|---|---:|---|
| `grammar`\* | 2.1 | clean |
| `runtime` | 1.7 | One bug: `"3.2E-5334422" + 1` ran for seconds and past the run's timeout, using a gigabyte, because `BigDecimal::is_integer` divides by ten to the value's scale (fixed: a non-zero value with no more digits than its scale is not an integer, without dividing; seed `tiny-number-arithmetic`, test `tells_tiny_numbers_from_integers_quickly`). Clean for the last 0.6 hours, after the fix; the scripts include Lina's newer syntax (dynamic keys, conditional fields, spreads, `ns`, infix calls, `update` cases, guards, regex arms). |
| `check` | 1.5 | clean |
| `flatfile` | 1.3 | One bug: a copybook with `PIC S9(229)V9(92002)` made the decimal reader panic, because `format!` widths stop at 65,535 (fixed: the digits are padded by hand; seed `copybook-huge-scale`, test `reads_numbers_with_scales_past_format_widths`). Clean for the last 0.7 hours, after the fix. |
| `formatter` | 1.2 | clean. For the last 0.4 hours the target also checks that formatting keeps the program: both sources lower to the same tree, spans aside. That check was added after a bulk conversion of the corpus found two formatter bugs that the reparse check missed: `(-0) as String` lost its parentheses (`-x as T` is `-(x as T)`), and so did `"n" ++ (1 + 2)` (`++` and `+` share a level). Both are fixed, with tests in `lina-formatter`. |
| `run`\* | 1.1 | clean |
| `formats` | 0.9 | One timeout, just before the restart, while the machine's load average was about 24 on 11 cores: a 144 KB Java-properties input that reads in 60 ms on an idle machine and scales linearly when repeated. Not a bug; the input was not kept. Clean for the last 0.8 hours. |
| `binary_formats` | 0.65 | clean |
| `parser` | 0.6 | clean |

\* `grammar` (a structure-aware target that built scripts from the grammar) and `run` (whole scripts run end to end on a JSON payload) have since been removed.

With the first runs that is 27.6 hours, past the 24 the definition of done asks for; every target ran clean for its last run, after its fixes.

2026-10-29, on a cloud sandbox (4 vCPU x86_64, Ubuntu 24.04), after the fixes the oracles and conformance suites found. Four targets at a time at full speed, then three, in fork mode, 8.3 hours in total:

| Target | Hours | Executions | Result |
|---|---:|---:|---|
| `parser` | 1.5 | 12.2 million | clean |
| `check` | 1.5 | 6.7 million | clean |
| `runtime` | 1.5 | 5.3 million | clean |
| `formats` | 1.5 | 2.9 million | clean |
| `formatter` | 0.75 | 2.7 million | clean |
| `flatfile` | 0.75 | 1.7 million | clean |
| `binary_formats` | 0.75 | 8.5 million | clean |

2026-10-29, a 90-minute run of all seven targets on a cloud sandbox found no crash, but saved four inputs: an out-of-memory in `flatfile`, a slow unit in `formatter` and two timeouts in `formats`. All four are fixed:

- `flatfile`: a copybook picture such as `PIC S9(229)V9(92002) COMP` gave a scale of 92,002 places, which the writer took seconds and, under the fuzzer, gigabytes to handle. A number now has at most 38 digits, and a copybook record at most 16 MiB, as in schemas; pictures are measured without expanding their repeat counts (seeds `copybook-wide-binary` and `copybook-long-record`, tests `limits_numbers_to_38_digits` and `limits_records_to_16_mib`).
- `formatter`: lowering copied both operands of every binary operator, so a chain of n operators copied O(n²) nodes; `1 + 1 + …` at the parser's depth limit took 150 ms to lower in a release build (seed `long-sum-chain`, test `lowers_long_operator_chains_in_linear_time`).
- `formats`: the CSV writer searched a record's keys for every column, so a row of n keys took O(n²) steps (seed `csv-wide-records`, test `writes_wide_records_in_linear_time`).

2026-10-30, on a cloud sandbox (8 vCPU x86_64, Ubuntu 24.04), the three targets after those fixes, with `-timeout=10 -rss_limit_mb=2048`, 1.3 hours in total. The first round ran the three at a time with two jobs each; `formats` ran again with six jobs after the fix its first round led to:

| Target | Hours | Executions | Result |
|---|---:|---:|---|
| `formatter` | 0.33 | 1.4 million | clean |
| `flatfile` | 0.33 | 4.2 million | clean |
| `formats` | 0.33 | 0.8 million | One timeout: a 316 KB CSV input, a 594-column header over 20,000 one-field rows, read as 11.9 million fields, because every short row is filled with empty fields up to the header's width; 459 MB and 12 MB of output (fixed: the fields added may be at most 1,000,000 or 4 per byte read, whichever is more, or what the new reader property `maxFilledFields` sets; seed `csv-short-rows`, test `limits_the_fields_short_rows_get`). |
| `formats` | 0.33 | 1.7 million | clean, after the fix |

2026-10-30, the `formatter` target with `-timeout=10 -rss_limit_mb=2048`. An 80-minute run found ten inputs where formatting changed the program, all one bug: a line break after `is` made it a call of `is` instead of the type test, against the spec (line breaks in an expression are whitespace), and the formatter, joining the lines, turned the call into a type test. The parser now reads a type on the next line, and the formatter keeps a call of `is` whose operand it would print like a type (`a is - 1`, `(a is x -> x)`). Two confirming runs on a cloud sandbox (8 vCPU x86_64, Ubuntu 24.04), with eight jobs each:

| Target | Hours | Executions | Result |
|---|---:|---:|---|
| `formatter` | 0.5 | 10.9 million | Two inputs, one bug: a name `ns` on a line of its own, joined with the next line, declared a namespace, and the lexer read a `/` after it as division. The formatter now writes such a name (and `schema`, `annotation`) at the start of a line as `(ns)`. Seeds `is-*` and `ns-line-break-*`, test `keeps_the_meaning_of_line_breaks_after_is_and_ns`. |
| `formatter` | 0.5 | 5.5 million | clean, after the fix |

2026-10-30, the new `roundtrip` and `streaming` targets on cloud sandboxes (8 vCPU x86_64, Ubuntu 24.04), four jobs each, with `-timeout=10 -rss_limit_mb=2048`. Round by round:

| Target | Hours | Executions | Result |
|---|---:|---:|---|
| `roundtrip` | 0.33 | 1.6 million | Four inputs, one bug: the XML writer wrote a `\r` in text raw, which a reader turns into a line feed, so `a\r\nb` read back as `a\nb` (fixed: `escapeCR` now defaults to `true`; seed `xml-carriage-return`, spec cases `formats-xml-cr-default` and `formats-xml-cr-raw`). |
| `streaming` | 0.33 | 1.8 million | 38 timeouts, one bug: CSV in UTF-32 whose first read ended inside a character never finished when read record by record, as the decoder only read on once nothing was pending (fixed; seed `csv-utf32-split-unit`, test `streams_utf32_units_split_between_reads`). |
| `roundtrip` | 0.5 | 1.1 million | clean, apart from timeouts on CSV that fills short records out to the first one's columns: 157 KB written as 22 MB, in 0.2 s in a release build. The target now skips a second round on output 16 times the input and more. |
| `streaming` | 0.5 | 1.1 million | clean, after the fix |
| `streaming` | 1.0 | 3.4 million | 48 inputs, one bug: an input number with a long run of fraction zeros (`1.` and 40,000 zeros) took half a second to read, quadratic in the run, because each zero was divided off the whole number (fixed: a run of more than eight is divided off at once; test `strips_long_runs_of_fraction_zeros_quickly`, seed `json-long-fraction-zeros`). The others were CSV fill timeouts. |
| `roundtrip`, `streaming` | 0.5 each | 1.0 and 0.7 million | clean, with CSV read at `maxFilledFields=10000` in both targets; one timeout on a 223 KB CSV filled out to 3 MB |
| `roundtrip` | 0.5 | 3.3 million | clean, with the property sets (eight jobs) |
