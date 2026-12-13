# Changelog

All notable changes are listed here. The format follows [Keep a Changelog](https://keepachangelog.com/en/1.1.0/); versions follow the policy in [docs/stability.md](docs/stability.md).

## Unreleased

### Language

- A conversion to an intersection must satisfy every member. Converting a range to an array inside a union or intersection checks the item type and respects the same limits as a direct conversion.
- Number patterns read negative suffixes and quoted digits. A pattern with explicit fraction places checks their count on input, so `"1.999" as Number {format: "0.00"}` returns `LR002`.
- A function returned by `lina::Runtime::eval` retains its script, inputs, globals and named types when called from the parent script.
- Native builds check for cancellation during a backtracking regex search. All starting positions share the same limit of one million backtracking steps, with or without a timeout. Long searches with large counted repetitions also check progress when the linear engine supports it.
- Regex flags stay within their group, and a successful lookahead keeps its first match when the pattern backtracks.
- JSON Schema and OpenAPI contracts check constraints beside references and compositions. They enforce exactly one matching `oneOf` branch, closed fields, required names, typed additional properties, property counts, `multipleOf` and `uniqueItems`. Invalid constraints fail during compilation.
- XSD contracts keep inherited restrictions, integer bounds and occurrence counts. Unknown types and unsupported restrictions produce `LC020`.
- Generic aliases keep their type arguments in other declarations, imported modules, recursive types and saved programs. `type Text = Box<String>` now checks the field as a String. The checker diagnoses missing or extra arguments, violated bounds and expansions above 10,000 parts.
- A typed callback checks its arguments on every call. A known mismatch is `LC017` and a mismatch discovered while running is `LR001`. The checker also compares known function signatures and checks optional fields that are present.
- Ranges work in head and tail patterns, indexed updates and declarations of arrays that take numbers. An update returns an array. A type test still identifies a range as `Range`.
- Only a key without a namespace or attributes equals its local name as a String. This makes `==` transitive and keeps `distinct` independent of input order. Use `as String` to compare local names alone.
- Input contracts check every level of recursive data. For XML and URL-encoded fields with repeated keys, the checker distinguishes the first value (`.tag`) from the collection (`.*tag`).
- `lina check` suggests the intended conversion option for likely spelling mistakes such as `as String {fromat: "0.00"}`. Other custom keys still carry metadata.
- Equality, order, hashing and type tests stop at the run's deadline and on cancellation: `a == b`, `[a] contains b`, `[a, b] distinctBy $` or `a is T` on two values whose parts are shared (`(1 to 60) reduce (i, acc = [1]) -> [acc, acc]`) ran for good, past `--timeout`, and a host could not cancel them. They now end the run with `LR011`.
- Operators, conversions and interpolations count the size of their operands as work, and check the deadline and cancellation every 65,536 bytes of it, as builtins do with their arguments. A script of operators on long numbers or texts (1,000 lines of `(s as Number) == n` with a 100,000-digit `s`) never checked its deadline: it ran 7 s past `--timeout 1s`.
- A script that `eval` or `run` starts is compiled within the run's deadline, cancellation and memory limit; its compilation ran past `--timeout`, and a few lines whose types grow (`var a1 = {l: a0, r: a0}` and so on) aborted the process at 6 GB under `--max-memory 64M`.
- Lexing a line takes time linear in its length. Telling a regex from a division, and a temporal literal from a union, read the whole line before each `/` and `|`, so a script of one long line, or such a source passed to `lina::Runtime.eval`, took minutes to compile.
- A line of the body that starts with `input`, `output`, `schema` or `ns`, such as the object field `input: text splitBy /,/`, reads its regex and date literals as literals; only header lines, and those of a `do` block before its `---`, hold a format or a namespace URI. A function with a parameter named `format` in an exported `var`, and a guard such as `n if (n + 1) / 2 > 3`, divide as written. All of these were syntax errors.
- A backslash before a line break in a backtick string is a syntax error (`LP001`), as the specification says for an unknown escape; it was dropped.
- A name after `.*`, `.@` or `.*@` must follow it directly, as after `.^`. `p.codes.* default [0]` read `default` as the selected name and gave `null`, and `o.* map $ + 1` was a syntax error.
- A `/` after a word that follows `.*`, `.@`, `.^` or `.#` and a space starts a regex, as after any function called infix: `x.* matching /^y/` read the word as the selected name and the `/` as a division, and was a syntax error.
- The text of a `$(…)` or `${…}` interpolation must be one expression. A declaration or `---` in it, as in `"$(var y = 2)"`, is a syntax error (`LP001`) before the run; it passed `lina check` and failed only when the string was evaluated, and `"a$(--- 1)b"` gave `"a1b"`.
- Text on an `output` or `input` line that is no `name=value` pair, such as `output application/csv header false` or `indent = false`, is `LC002`. It was dropped without a word, so the CSV header was still written.
- A local binding (a parameter, a pattern binding, an `update` binding or a `do`-block `var`) and a header `var` shadow an import alias of their name in `name.field`. With `import order from "./order.lina"`, `xs map (order) -> order.total` gave the module's `total` for every item.
- The checker widens an inferred type of more than 10,000 parts to its kind (`Object`, `Array` or `Any`). A type that doubles with each declaration, such as 22 lines of `var aN = { l: aN-1, r: aN-1 }`, made `lina check` and `lina run` exhaust memory and abort on a script of 600 bytes.
- A declared input field of type `Array<T>` in a format with typed values (JSON, YAML, …) must hold an array. `{"tags": "abc"}` met `{ tags: Array<String> }`, and the script then saw a String where the checker trusted an array (`sizeOf(payload.tags)` was 3).
- A declared input field that is not `name*: T` must appear once, as `is` requires: `{"n": 1, "n": 2}` met `{ n: Number }`, then failed `is` and a parameter of that type.
- A declared input field that is not optional must be present, also when its type takes `null`: `{}` met `{ a: Number | Null }`, then failed `is` and a parameter of that type with `LR001`.
- A Range passes for a parameter declared `Array<T>` only when `T` takes any Number. `f(1 to 3)` for `var f = (xs: Array<String>) -> xs` gave `[1, 2, 3]`, a parameter declared `Array<String>` holding Numbers.
- Narrowing ends at a binding that shadows the narrowed name. `xs map (if ($ != null) (ys map ($ + 1)) else [])` was rejected because the inner `$` kept the outer `$`'s type, and `if (x == null) do { var x = 5 --- x + 1 }` because the `var` was taken for `null`.
- `x is null` is a syntax error (`LP001`, "`null` is not a type; use `Null`"), as `x as null` is. It called a function named `is`, so `lina check` passed and the run failed with `LR004` on the branch that held it.
- A line break in the body is whitespace, as `lexical.md` 1.1 says, also before the `->` of a lambda, a `match` arm or an `update` case, after `if`, `match`, `with` and `update`, after the `.` of a selector and before the attributes `@(…)` of a key. `xs map ((item)⏎ -> item * 2)` and `if⏎(c) 1 else 2` were syntax errors.
- A second `%lina` line is `LC001`, as a second `output` is; the last one won without a word, so `%lina 9.9` followed by `%lina 0.1` ran.

### Standard library

- `Diff::diff` propagates cancellation and output limits when it formats a difference.
- Functions passed into or returned by `Runtime.eval` keep their defining script’s variables, inputs and types, including on callbacks. Inputs passed as values to `eval` or `run` must meet their declarations.
- `deepMerge` pairs repeated entries by namespace, name and occurrence, keeping unmatched entries. Array `--` uses a set of excluded values. Searching or hashing a range uses its endpoints.
- The one-argument forms of `log` and its level-specific variants appear in the function registry. `substringBeforeLast(text, "")` returns all of `text`.
- Base64 decoding rejects non-zero unused bits in the last group, with or without padding.
- `as Number {format: …}` and the typed columns that use a number pattern accept grouping separators only where the pattern puts them: `"12,50"` under `#,##0.00` read as `1250`, and `"1234.5"` under the `de` locale as `12345`. Both now fail with `LR002`; digits without separators still fit.
- A `locale` that Lina has no data for (`"pl"`, `"da"`, `"zh"`) or that is not well-formed (`"de_DE"`) fails with `LR001`, as an option of `as` and as an argument of `lina::util::Coercions`. It used English separators and root names, so `"1.234"` read as `1.234` under a Polish locale and `"de_DE"` printed `Mar` for March.
- Reading text with a date pattern fails with `LR002` when two fields disagree, instead of keeping one of them: `"2024-03-15"` under `yyyy-MM-DD` gave 15 January, `"10:00 PM"` under `HH:mm a` gave 10:00, and a second month, a quarter, a day of the year, a week or an hour of AM/PM that contradicted the date or time was ignored. An offset beside a zone (`XXX VV`) now fixes the instant, as in ISO text; the offset was dropped.
- `uuid()` has 122 random bits: its first byte was always `00` and its ninth `80`, and the next UUID of a run could be computed from the previous one. `random`, `randomInt`, `uuid` and multipart boundaries now come from SHA-256 in counter mode, keyed from the operating system's entropy or from the host's `random_seed`; a seed still repeats a run, with other values than before.
- `distinct`, `distinctBy`, `contains`, `indexOf`, `lastIndexOf`, `find`, `--` between objects and the joins of `lina::core::Arrays` compare as `==` does. They compared keys without their attributes, so `distinctBy $` dropped `<item id="2">x</item>` beside `<item id="1">x</item>`; they took a Range for the Array of its numbers and a Regex for any Regex with its pattern; and the joins matched DateTimes and Times by their printed text, so equal instants at different offsets did not join. `distinct` takes a Range, as other collection functions do, and runs in linear time.
- `indexBy` takes a Range, as a builtin parameter for an Array does; it failed with "cannot take Range".
- A Date or LocalDateTime near the end of the year range compares with a DateTime: `|9999-12-31| > |2024-01-01T00:00:00Z|`, `max` and `orderBy` over such values failed with "they have different types", because the comparison went through an instant that a DateTime cannot hold.
- The error of a `do`-block function called before its declaration (`LR004`) points at the call; it had no source location, and `try` gave "unknown location".
- In verbose regular expressions (`(?x)`), `\s`, `\S`, `\h`, `\p{Space}` and `\Q…\E` keep the space they stand for: `" " matches /(?x)\s/` was `false`, and `\S` matched a space.
- The `MimeType` type of `lina::module::Mime` lets `parameters` be left out, as `Mime::toString` and `Mime::isHandledBy` take it; `lina check` warned (`LC017`) on such a call.
- `Mime::toString` fails with `LR001` on a type, subtype or parameter name that is not a token and on a parameter value with a control character; it wrote them as they were, so a line break in a subtype started another header.
- `default` no longer replaces a type error on non-null values raised in a callback of a builtin that got a `null` argument: `(null onNull () -> "a" + 1) default "masked"` gave `"masked"`, and `null failIf ((v) -> "a" > 1)` was caught the same way.
- `randomInt` draws every integer below its bound with the same chance: above 2^53 it gave only even numbers, and a bound beyond the floating-point range, such as `10 pow 400`, failed with `LR099`.
- `deepMerge`, `try` and the functions of `lina::util::Tree` and `lina::util::Values` (`mask`, `mapLeaves`, …) count the values they walk as work: on objects whose parts are shared they ran past `--timeout`, and `deepMerge` built its exponentially large result past `--max-memory` until the process aborted. They now stop with `LR011` or `LR010`.
- `read` and `readUrl` parse within the run's memory limit, deadline and cancellation, as inputs are parsed: `read` of a 24 MB YAML text under `--max-memory 64M` grew to 6 GB and aborted the process, and the text `readUrl` read ignored the run's JSON nesting limit too.
- A script that `eval` or `run` starts counts its steps and calls on from the run that starts it, as documented: each started with fresh counters, so `eval` multiplied the step limit, let recursion go twice as deep as `--max-depth`, and a script that evaluated itself nested until memory ran out.
- `readUrl` reads a file in pieces, checking the run's memory limit, deadline and cancellation between them: a 1 GB file under `--file-root` reached 2 GB under `--max-memory 64M` before the reader's first check.

### Formats

- NDJSON, Avro, Protobuf, Excel, flat file and Lina literal writers handle ranges without allocating an array up front. Sparse Excel sheets keep one row of populated cells in memory as the writer builds the sheet XML.
- Writing duplicate keys to Avro records or maps and Protobuf maps fails with `LR007`. Protobuf rejects out-of-range field numbers and ambiguous field declarations.
- Protobuf combines fragments of a singular embedded message or group before converting it. A timestamp split across two records retains both seconds and nanoseconds. Duplicate `Struct` keys follow the same rules as other map keys.
- `read` and `write` honor the MIME `charset`, with an explicit `encoding` property taking precedence. A String is already text. A text writer returns a Binary for encodings other than UTF-8 and US-ASCII, except for URL-encoded forms.
- Empty XML elements can supply empty Strings for a declared input type. An explicit `xsi:nil` still supplies null. XML readers inherit `xml:space`, including on streamed records.
- CSV rejects multi-character separators, quote and escape settings, and line endings other than LF, CRLF or CR. The YAML reader checks each document's version and accepts 1.1 and later 1.x directives under the 1.2 rules.
- A lone surrogate escape in a property or a Lina literal is an error. Protobuf rejects an incompatible wire type for a known field.
- Excel and Avro readers check the memory limit before reserving space for decompressed data and check cancellation between chunks.

- The flat file writer refuses a key that is not a field of the record's layout, a key twice, a structure key without an item, and text with a line break in records that end with one. A misspelled key wrote a blank field, and a line break split the record.
- The flat file reader refuses a negative sign in an unsigned packed field (`PIC 9(3) COMP-3` ending in `D`), which it read as a negative number that the writer then refused.
- The Excel writer refuses a LocalDateTime or LocalTime finer than a millisecond, which a cell holds and the reader reads to the millisecond; `10:30:15.123456789` read back as `10:30:15.123`.
- The multipart writer checks the `preamble` for the boundary, as it checks the parts: a preamble line `--B` ended the preamble early when the body was read back.
- The Protobuf reader keeps only the last member of a `oneof` on the wire, as the encoding specifies; it kept every member. The writer refuses two members of one `oneof` with values, and a key given twice, whose second value it dropped.
- The Avro reader refuses a container block that holds bytes but no values; they were ignored.
- The Avro and Protobuf readers read a `float` as its shortest text: `0.1` read as `0.10000000149011612`, the double the `float` widens to.
- The YAML writer quotes strings that a YAML 1.1 reader (PyYAML, SnakeYAML 1.x, go-yaml v2) reads as something else: `NO`, `on`, `y`, `1_000`, `0b101`, `12:30`, `=` and `2024-01-01`, so `{country: "NO"}` no longer reads back there as `false`. Dates and date-times stay plain.
- The XML reader adds no `__text` entry for an empty or blank CDATA section between child elements, as specified: `<a><b>x</b><![CDATA[]]></a>` read as `{b: "x", __text: null}` and was written back with a new `<__text/>` element.
- A streamed run (`--stream`) checks an optional field beside the records, as a run of the whole document does: with `input payload: {orders: Array<{id: Number}>, n?: String}`, `{"orders": [], "n": 2}` failed with `LI006` only without `--stream`.
- The YAML writer refuses an object with a repeated key, such as repeated XML elements: it wrote the key twice, which its own reader and other YAML readers refuse, and which some keep only the last value of.
- Text that is not valid in its encoding is an error everywhere, as 0.1.0-rc1 promised: flat file fields, Avro and Protobuf strings and map keys, multipart headers and `charset` parts, copybooks, Avro schemas and workbook parts had invalid bytes replaced with U+FFFD. A Binary written by the plain text, Excel, flat file and multipart writers must be UTF-8 text in the same way; its bad bytes were written as U+FFFD.
- A one-column CSV keeps its empty records. The writer quotes a lone empty or blank field (`""`, null too), and the reader reads a quoted `""` line as a record; both were taken for an empty line, so `[{email: "a"}, {email: null}, {email: ""}]` read back as one record.
- The JSON writer visits array items, range values and object fields one at a time. An output limit can stop a range such as `1 to 1e12` or a wide object before Lina copies all its members. With `duplicateKeyAsArray=true`, the writer groups an object's fields first.
- The XML reader checks the run's memory limit, deadline and cancellation as entities expand. A DTD whose entities each expand to ten short references, read with `maxEntityCount=-1` and `maxEntitySize=-1`, built a gigabyte of text under `--max-memory 64M`, because no single replacement text was long enough to reach a check.
- The Excel reader checks the run's memory limit, deadline and cancellation as it reads a sheet, and the Avro reader for every value it decodes: a workbook of 9 million cells reached 549 MB under `--max-memory 64M` and the run succeeded, and one Avro record of 20 million booleans reached 981 MB under `--max-memory 16M` before the run stopped. They checked once per sheet and once per record.

### Tools

- Tree-sitter keeps nested interpolations and templates in one string node. The editor configurations for Neovim, Helix and Zed pin the same grammar. Neovim now uses a single `lina.lua` file with the main branch of `nvim-treesitter`.
- `lina-lsp --version` reports the same source revision as `lina --version`. Preview archives include notices for the Rust standard library and native runtimes.
- `lina check --diagnostics json` reports warnings with `"severity":"warning"` and leaves the exit code unchanged.
- `xtask ci` audits the npm lockfiles, checks all five embedding hosts against the corpus, builds the website, runs the playground tests and verifies the packaged VS Code extension. `xtask java native` builds and tests GraalVM images for FFM, WebAssembly, Quarkus and Camel Quarkus.
- Release builds check native dependency metadata and paths on Windows, macOS and Linux. A full workflow rerun skips publishing a tag that already has a release. Both container architectures run a smoke test before the push. Maven bundles require generated Javadoc for each library.
- `lina serve` accepts time and memory limits for compilation. `--max-message-bytes` also limits responses. An oversized response returns an error and the worker continues. Unix sockets belong to the owner, accept up to 64 connections and close stalled connections after 60 seconds.
- With `--untrusted`, `lina run` (including `--watch`) and `lina serve` ignore `LINA_PATH`. Use `--path` to grant access to specific module directories. Untrusted runs also skip project dependencies.
- `lina serve` takes `--privileges` and `--untrusted`. These grants apply to all requests.
- All CLI commands now use the same argument parser. The help and usage messages have changed. The exit codes and diagnostic codes are unchanged.
- Concurrent `lina fetch` calls in a project wait for each other. Downloads have size limits and a complete lockfile replaces the old one in a single rename. `lina fmt` and `lina test --update` also write atomically. Invalid UTF-8 or JSON cannot replace a fixture.
- `lina unit` uses the system time zone and skips `.git`, `node_modules` and `.lina` during discovery. REPL input paths may contain spaces.
- The debugger acknowledges a command before running on to the next breakpoint. The language server discards a whole invalid edit batch and checks each module file on its open handle.
- The editor grammar follows the parser for wildcard selectors before an infix function, conditional operands, updates, type tests, regex arms and local declarations.

- `lina fmt` keeps a comment after `else` on the line of `else`; a line break before `else` made the second run move it to a line of its own, so formatting twice gave another result.
- The tree-sitter grammar reads a word after `.*` or `.@` and a space as the next operator, as Lina now does (`x.* filter $ > 1`).
- The tree-sitter grammar rejects U+200B and U+2060 outside strings and comments, as Lina does; it skipped them as whitespace, so an editor showed no error for a script that does not compile.
- `lina fmt` keeps the parentheses around a lambda, an `if` or a `match` on the left of a transform, `with { … }` or `update { … }`. It wrote `((x) -> x + 1) groupBy $` as `(x) -> x + 1 groupBy $`, which puts the `groupBy` into the lambda's body.
- The language server no longer reads a device, a FIFO or a file over 4 MiB that an `import` names: `import z from "/dev/zero"` took all its memory, and a FIFO blocked a thread for good.
- The language server imports modules from the dependencies of a project's `lina.toml`, as `lina check` does, instead of reporting their imports as not found.
- A command whose standard output is closed (`lina check … | head -1`) ends with exit code 3 and `LI004`, as `lina run` does, instead of panicking.
- `lina run --watch` runs again when a file changes while a run is going; it used to wait for the next change.
- `--trace` has no effect with `lina run --watch`, as documented; it printed a trace for every run.
- `lina dap` no longer aborts on a message whose `Content-Length` is far larger than what follows; it allocated the claimed length up front.
- `lina dap` runs a script as `lina run` does: in the system's time zone instead of UTC, and with `readUrl("classpath://…")` reading from the launch's `path`.
- `lina repl` reading from a pipe stops with exit code 3 at a line that is not UTF-8; it ended the session there with exit code 0, without running the rest.
- `lina unit` runs a test script once when it is named twice or found under two of the paths, and searches a directory reached again through a link only once; it counted such tests twice, and a link to a directory above looped.
- The JUnit report of `lina unit` stays well-formed XML when a test's name or message holds a control character, and keeps the line breaks of failure messages.
- `lina run` and `lina eval` refuse an input given twice, which replaced the first, and an input named `params`, which the `-p` parameters silently replaced.
- `lina serve` answers a `run` that gives an input twice with invalid params (-32602); the last one silently replaced the others.
- `lina eval` refuses a second `--payload` or `--payload-file`; the last one won without a message.
- `lina fmt` exits with 3 (`LI004`) when it cannot write the formatted file, not with 1, which means that a file is not formatted.
- `lina unit --lcov` leaves out, with a warning, a module whose path is not UTF-8 or holds a line break, which LCOV cannot hold; it wrote a damaged path.
- `lina fetch` no longer follows a redirect from an `https://` Maven repository to plain `http://`.
- `lina run --timeout` and `--max-memory` bound compiling the script too: a script whose type checking takes long (one call between two deep chains of object types took 12 s) ran past `--timeout`, and one whose inferred types grow aborted the process. The run gets the time that is left.

### Embedding

- **Breaking change in Java integrations.** Camel property lookup now requires `resolveProperties=true`. Quarkus and Camel Quarkus share only the settings named under `quarkus.lina.properties` by default. Share a setting with `quarkus.lina.properties."app.host"=${app.host}`.
- Camel, Quarkus and Spring Boot apply the configured time and memory limits to runtime compilation. Use `de.ralsr.lina.LinaPrograms.loadOrCompile(engine, source, name, limits)`. The forwarding class `de.ralsr.lina.camel.CompiledScripts` is gone.
- The browser engine supports Excel, Avro and Protobuf. Pass `options.files` to the JavaScript loader to supply modules and resources for one run.
- In-memory roots, including the Java WebAssembly backend and `Runtime.eval`, support quoted imports and external schemas. A quoted import in a `do` block uses the directory of the file that contains the block.
- **Breaking change in C ABI 2.** Rebuild C clients with the new header. `lina_engine_compile` takes a `const LinaRunOptions *` before the error pointer. Pass `NULL` for defaults. It honors the timeout, memory limit and cancellation token. The library now requires the exact options layout. Set `LINA_RUN_UNTRUSTED` to deny host privileges during a run.
- Java, Node and Python accept time and memory limits when compiling and an `untrusted` option when running. A zero timeout in `LinaLimits` means no deadline.
- Java's WebAssembly backend checks the host cancellation token on the instance thread. `LinaServeClient` disarms each watchdog before another request can use that worker.
- A Rust host that calls a script-defined function in an independent run gets `LR001`. The function could previously read an unrelated variable in the new run.
- Rust hosts can supply a `Cancellation` implementation or keep using `Arc<AtomicBool>`. Ranges have their own ordering and hash, based on their endpoints.

- The minimum supported Rust version is 1.95, as `rust-version` now says. 0.1.0-rc1 declared 1.91, which cannot build it: `lina-runtime` uses an `if let` guard and the `rustyline` dependency uses `cfg_select`.
- Quarkus native images build again: `FfmBackend` created a `Cleaner` in a static initializer, which a native image refuses at build time; it now initializes at run time, as the other FFM classes do.
- lina-java removes the temporary directory it extracts its native library to when the JVM exits, not only the library: the directory was registered for deletion before the file in it, so it was still full when its turn came.
- A native image built with `-Dlina.backend=wasm` runs on the WebAssembly backend by default. It left the native library out, but build-time system properties do not reach the image, so it chose FFM at run time and failed to find the library.
- Native images of Quarkus applications contain `META-INF/lina/scripts.list`, the list of the scripts the build compiled; it was generated but not added to the image.
- The Quarkus extensions compile scripts that import modules in packaged builds too. Such a build presents the application's resources as an archive, whose root the native library took for the machine's `/`: it found no module there, and could have read other files under `/`.
- lina-java on FFM keeps an engine or script reachable until its native call returns. The JIT may treat an object whose method is still running as unreachable, so a script or engine used without a reference of its own (`engine.compile(source).run(input)`) could be freed by its `Cleaner` in the middle of the run.
- lina-java streams scripts that import modules from a module resolver (`LinaModuleResolver`, and so Camel's and Spring Boot's `classpath:` module roots), also after their engine is closed. Planning a streamed run compiles the pipeline again, which asked the resolvers outside a compilation: the plan failed and the payload was read whole.
- The WebAssembly backend of lina-java catches an `Error` thrown by a logger, property resolver, module resolver or stream, as the FFM backend does. It caught only exceptions, so an `Error` left the instance in the middle of a call, with its stack and state as they were, and later runs used it.
- In the Python binding a limit of 0 means Lina's default, as on every other host. `max_steps=0`, `max_memory_bytes=0`, `timeout=0` and the other limits set a limit of zero, which failed every run.
- In the playground engine (`crates/lina-wasm`, `playground/lina.js`) a limit of 0 means the default too; `maxSteps: 0` is the playground's 50,000,000 steps.
- `LinaScripts.evict` in the Spring Boot starter and the Quarkus extension no longer closes the script it drops: a run in progress on another thread, or a caller holding the script from `script(location)`, failed with `IllegalStateException`. The script is freed once unreachable; closing `LinaScripts` still closes every cached script.
- Scripts that `lina::Runtime::eval` and `run` start get the calling run's host, as documented: in the C ABI, and so in lina-java, Camel, Quarkus and Spring Boot, they now ask the property callback (`LinaRunOptions.property`, `propertyResolver`, Camel's properties component, the Quarkus configuration) too. They answered `prop(name)` from the `properties` list only.
- The Camel component no longer takes `application/vnd.lina.value` from the `Content-Type` header, as it does not take `application/java`: a message sender could make the body be decoded as native values instead of in the format the script declares.
- `Host::read` and `Host::read_url` take the run's `Limits` and `Watch`, and `Host::read_limited` is gone: a host that implemented only `read` ignored the run's limits, and `readUrl` had no way to see them.
- `ScriptRequest` carries the calling run's counters (`counted`) and `ScriptOutcome` returns them, and `lina_runtime::run_counting_from` runs a nested script from them, so that a host's `run_script` keeps the step and call depth limits.
- A run without the `Resource` privilege (`lina run --untrusted`, or a host that withholds it) no longer reads classpath files through the schema properties of `read` and `write` (`schemaPath`, `schemaUrl`, …): `read("abc", "application/flatfile", {schemaPath: "secret.txt"})` returned the file's text in its error message, while `readUrl` of the same file was refused. The property now fails with `LR007` ("the host gives no access to resources").
- `Engine::load` (and `lina_engine_load`, `LinaEngine.load`, `load` of `lina serve`) refuses with `LI093` a program whose function frame is larger than its body could fill. A program with such a frame size, its checksum recomputed, loaded and then aborted the process at the first call, allocating up to 48 GB.
- `lina::coverage::to_lcov` leaves out a module whose file name holds a line break, as `lina unit --lcov` does; it wrote the name into the `SF:` line, where the break started a record line of its own (`DA:…`).
- `Engine::within_limits` compiles within a time and memory limit (`LR011`, `LR010`), through `CompileOptions::watch`.

## 0.1.0-rc1

The first release candidate of 0.1.0, the first public release.

### Language

- Scripts are `.lina` files: an optional header (`%lina 0.1`, `input`, `output`, `type`, `schema`, `import`, `ns` and `var` declarations), `---`, and the body expression. A module without a body is a library.
- Exact decimal numbers, strings with interpolation (`"$(expr)"`, `` `${expr}` ``), temporal literals between bars (`|2024-01-15|`, `|10:30:00Z|`, `|P1D|`), regex literals, ranges, binaries, and objects that keep their key order and may repeat keys.
- Selectors for every shape of data: members, multi-value, descendants, attributes, namespaces, metadata, key-value pairs, indexes, ranges, filters and dynamic names, null-safe throughout, with `!` to require a value.
- Transform operators (`map`, `filter`, `flatMap`, `groupBy`, `orderBy`, `reduce`, …), implicit lambdas with `$`, `$$` and `$$$`, and infix calls of any two-argument function.
- `match` with literal, type, array, object, head-tail and regex patterns and guards; `update { … }` with path cases; `x with { … }`; `do { … }` blocks with local declarations.
- Explicit conversions: operators, comparisons, conditions and typed parameters take values of their own type, only a String (or a Key, standing for its name) counts as text, and `as`, `toString` and interpolation convert.
- A type system with unions, intersections, literal types, closed and ordered object types, function types and generics with bounds; `is` tests; a static checker with errors in typed code, warnings elsewhere and a strict mode; language levels and deprecation warnings.
- Typed inputs: text formats such as CSV and XML are converted to the declared types when they are read, and typed formats such as JSON must match them (`LI006`).
- Overloaded functions, parameter defaults, annotations (`@TailRec`, `@Deprecated`, `@Since`, `@Experimental` and declared ones) and tail calls in constant stack depth.
- Errors with stable codes ([docs/error-codes.md](docs/error-codes.md)), `try`/`orElse`, `fail` and `default`, and limits on depth, steps, sizes, output, memory, time and cancellation.

### Standard library

- `lina::Core`, and the prelude `lina::Prelude`, available without an import.
- `lina::core::Arrays`, `lina::core::Binaries`, `lina::core::Dates`, `lina::core::Numbers`, `lina::core::Objects`, `lina::core::Periods`, `lina::core::Strings`, `lina::core::Types` and `lina::core::URL`.
- `lina::util::Coercions`, `lina::util::Diff`, `lina::util::Math`, `lina::util::Timer`, `lina::util::Tree` and `lina::util::Values`.
- `lina::module::Mime` and `lina::module::Multipart`.
- `lina::Crypto`, `lina::Runtime`, `lina::System` and `lina::Test`.
- Every builtin has a signature, documentation and a tested example.

### Formats

- Readers and writers for JSON, NDJSON, XML, CSV, YAML, plain text, binary, URL-encoded forms, multipart, Java properties, Lina literals (`application/lina`), fixed-width and COBOL copybook flat files, Excel, Avro and Protobuf, each with its reader and writer properties.
- Strict reading and writing: malformed input, characters an encoding cannot represent and values a format cannot hold are errors, not silent replacements.
- Record streaming in constant memory for JSON, NDJSON, CSV, XML, flat files and Avro.
- JSON Schema, OpenAPI and XSD documents as Lina types and input contracts.

### Tools

- The `lina` command: `run` (with `--watch`, `--trace`, `--stream` and limits), `check`, `analyze`, `fmt`, `eval`, `stream-plan`, `repl`, `unit` (tests written with `lina::Test`, with coverage, LCOV and JUnit output), `test`, `serve` (a JSON-RPC worker), `dap` (a debug adapter) and `fetch` (packages from paths, git and Maven, with `lina.toml` and `lina.lock`).
- A formatter that keeps every comment.
- A language server (`lina-lsp`) with diagnostics, formatting, hover, completion, signature help, go to definition, references, rename, quick fixes and inlay hints.
- A VS Code extension, a tree-sitter grammar with highlight, locals and fold queries, and configurations for Neovim, Helix and Zed.
- A browser playground and a documentation website.

### Embedding

- The `lina` Rust crate (package `ralsr-lina`): compile once, run many times from any thread, streaming, serializable programs, and a sandbox: every file a script reads (modules, schemas, `readUrl`) is read inside the directories the host grants, following only relative links that stay inside them.
- Limits for every run, set by the host: steps, depth, string and collection sizes, output, time, cancellation and heap memory (`--max-memory`, `max_memory_bytes`; `lina::CountingAllocator` counts the memory of a Rust host). Steps, output, time and memory are unlimited by default; depth, string size, collection size and JSON nesting have defaults (see `lina::Limits`).
- A C API (`lina-capi`) with native values, read callbacks and module resolvers.
- Bindings for Python (`ralsr-lina`), Node (`@ralsr/lina`) and Java (`de.ralsr.lina`, through the Foreign Function and Memory API or WebAssembly), with Apache Camel, Camel Quarkus, Quarkus and Spring Boot integrations.
- A WebAssembly build (`lina-wasm`) for JavaScript hosts.
