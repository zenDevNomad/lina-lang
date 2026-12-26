# Performance

This page records how the `lina` CLI performs on realistic workloads (wall time and peak memory), the super-linear cliffs and memory amplification that measuring found, and what was fixed.

## Methodology

The workload measurements below were taken with a benchmark harness that has since been removed from the repository; `cargo run -p xtask -- perf-check` keeps the gates (see [Materialized memory](#materialized-memory) and [Streaming](#streaming)).

- **Inputs are generated** deterministically from a fixed seed: an orders document (customer id, status, region, timestamp, total and one to three line items with decimal prices), as a JSON array, as one XML document, as CSV, and with a separate `customers` array for the lookup case.
- **Wall time** is the whole process, start-up included: fastest and median of N runs (default 5).
- **Peak RSS** is the child's `ru_maxrss` from `wait4`, the highest over the runs. On Linux that figure also counts the memory of the process that started the child, so `perf-check` writes each payload to disk as it generates it and runs in a process of its own, also under `xtask ci`.
- **Start-up.** The start-up case runs `payload` on a one-line JSON input. Subtract it to see the work alone.
- **Scaling.** Some cases also run at a quarter and half of their row count. `ms/MiB` that rises with the input size is a super-linear cliff.

Machine for the numbers below: Apple M3 Pro (11 cores), 36 GB RAM, macOS 27.0.1, Rust 1.99.0 release build. The machine was shared with other builds while measuring, so medians move by 10 to 30 percent between runs; fastest times are steadier.

## Results

Measured before the 0.1.0 release with 5 runs per case, and the input at full size.

| Case | Input MiB | ms (median) | RSS MiB |
| --- | ---: | ---: | ---: |
| Start-up (trivial script) | 0.0 | 4 (4) | 5.3 |
| JSON: filter + projection | 20.7 | 245 (247) | 178.9 |
| JSON: groupBy region + aggregates | 20.7 | 264 (267) | 156.7 |
| JSON: groupBy customer, 9,000 groups | 20.7 | 194 (246) | 161.6 |
| JSON: orderBy total + projection | 20.7 | 267 (275) | 185.0 |
| XML to JSON | 20.2 | 600 (624) | 314.0 |
| CSV to JSON, 100k rows | 5.4 | 248 (262) | 144.9 |
| Orders enriched with customers | 21.4 | 255 (267) | 194.0 |
| reduce into an object (`acc ++ {(k): v}`) | 20.7 | 172 (184) | 157.7 |
| reduce into an array (`acc + x`) | 20.7 | 153 (156) | 152.6 |
| reduce into a string (`acc ++ s`) | 20.7 | 157 (177) | 152.8 |

Values that pass through `orderBy`, `groupBy` or `distinctBy` keep the input's number text (`1.50`) (cases `formats/json-number-text-after-orderby` and `formats/json-number-text-after-groupby`), and a prefix call such as `distinctBy(payload, (item) -> …)` with a one-parameter callback compiles when the collection's type depends on an input (`language/prefix-callback-one-param-dynamic`).

### Scaling

Fastest wall time per MiB of input at 5, 10 and 20 MiB (CSV: 1.3, 2.7 and 5.4 MiB).

| Case | ms/MiB |
| --- | --- |
| JSON: filter + projection | 12.2, 11.9, 11.8 |
| JSON: groupBy region | 12.8, 12.7, 12.7 |
| JSON: groupBy customer | 10.6, 9.6, 9.4 |
| JSON: orderBy total | 13.0, 12.2, 12.9 |
| XML to JSON | 29.2, 29.2, 29.7 |
| CSV to JSON | 46.0, 43.6, 45.7 |
| Enrichment | 12.2, 12.2, 11.9 |
| reduce into an object | 8.9, 8.3, 8.3 |
| reduce into an array | 8.1, 7.8, 7.4 |
| reduce into a string | 11.6, 9.5, 7.6 |

Time and memory grow linearly on every case; its peak RSS is 7.5 to 9 times the JSON input.

## Findings and fixes

Before and after the fixes below, on the full-size inputs (fastest time, peak RSS):

| Case | Before | After |
| --- | --- | --- |
| JSON: filter + projection | 354 ms, 260.0 MiB | 245 ms, 178.9 MiB |
| JSON: groupBy region | 383 ms, 223.6 MiB | 264 ms, 156.7 MiB |
| JSON: groupBy customer | 313 ms, 230.7 MiB | 194 ms, 161.6 MiB |
| JSON: orderBy total | 395 ms, 257.5 MiB | 267 ms, 185.0 MiB |
| XML to JSON | 740 ms, 367.6 MiB | 600 ms, 314.0 MiB |
| CSV to JSON | 331 ms, 175.1 MiB | 248 ms, 144.9 MiB |
| Enrichment | 384 ms, 283.1 MiB | 255 ms, 194.0 MiB |
| reduce into an object | 32,536 ms, 534.4 MiB | 172 ms, 157.7 MiB |
| reduce into an array | 1,211 ms, 225.7 MiB | 153 ms, 152.6 MiB |
| reduce into a string | 2,524 ms, 234.4 MiB | 157 ms, 152.8 MiB |

1. **Quadratic `reduce` accumulation.** Values are immutable, so `acc ++ {(k): v}`, `acc + x` and `acc ++ "text"` copied the whole accumulator on every step. Before the fix, building an object from 22,500, 45,000 and 90,000 records took 1.5, 7.0 and 32.5 seconds. `reduce` now recognizes a reducer whose body only appends to its accumulator (also through `if` branches, `do` blocks and chains like `acc ++ a ++ b`) where the appended part never reads the accumulator. It then keeps the accumulator in a growable buffer. Any other operand goes through the ordinary operator, so results and errors do not change (`crates/lina-runtime/src/accumulate.rs`). A perf gate (`customer_reduce_index_large`) guards the memory of this pattern.
2. **Decimals on the heap.** Every decimal such as `12.50` was an `Arc<BigDecimal>` with its own digit vector: two allocations, and a slow parse. Decimals with up to 18 digits and a scale of 1 to 18 are now stored inline in the number. Parsing 20 MiB of orders fell from 0.26 to 0.19 seconds and from 173 to 152 MiB.
3. **Per-key allocations in the JSON reader.** Every object key was a new string allocation, although records repeat the same keys. The reader now shares the text of repeated keys (`lina_value::Interner`, bounded to 4,096 names of up to 64 bytes). It also trims the spare capacity that pushing leaves in each array and object. Each object also carried an empty lazy name index of 56 bytes; the index is now boxed. Together these took parsing the 20 MiB input from 219 to 173 MiB.
4. **An allocation per field lookup.** `Object::get` collected the matching positions into a `Vec` on every `.field` selection. Lookups now iterate without allocating.
5. **String and number parsing byte by byte.** The JSON reader built each string in a fresh buffer, copied it into a `String` and again into the value. It reads an unescaped string directly from the input buffer when the whole string fits. Escapes and strings split across buffers use a shared scratch buffer. The reader also parses integers of up to 18 digits in place when it can see the delimiter.
6. **Whole output buffered.** `lina run` built the complete output text in memory and then wrote it, which added about 1.5 times the output size to peak RSS: 38 MiB for a 20 MiB result. JSON output in UTF-8 now goes to stdout or the `-o` file in 64 KiB chunks (`lina_formats::write_to`, `Script::run_to`). The first MiB is held back, so a run that fails while writing a small output still writes nothing, as before. The JSON writer shares each key name and takes the next field, array item or range value as it writes. Only `duplicateKeyAsArray=true` needs to group fields before writing an object. The input values are dropped before writing starts, so whatever the result does not reference is freed.
7. **Short calls in loops.** Each call to `contains(item.tags, "vip")` used to allocate a vector for the arguments. Builtins now borrow one or two arguments directly. A callback can also borrow the arguments for its local variables when the caller supplies every parameter and the body needs no extra slots.
8. **Nested equality filters.** `users flatMap (user) -> products filter (product) -> product.ownerId == user.id` compared every product with every user. When a condition compares a field of the item with an outer value, a hash index of the array answers it (`crates/lina-runtime/src/lookup.rs`). It is built once the condition has tested as many items as the array has, in scans of at least 16 items on average. `filter`, the selector `[?(…)]`, `firstWith`, `some`, `indexWhere`, `countBy` and `splitWhere` use it. Of several conditions joined by `&&`, the index answers those the condition starts with: comparisons with outer values or constants, and Boolean fields. The conditions after them run for the matching items only. Any other condition, item or key takes the ordinary path, and results, errors, step counts and call depth do not change. See [Joins written as nested filters](#joins-written-as-nested-filters).
9. **Copies of whole records to read a field.** `item.meta.score` took a counted reference to `item`, then to `meta`, and dropped both after reading `score`. A chain of plain field names on a parameter or local variable is now followed where the values are, and only the last one is copied (`field_place` in `crates/lina-runtime/src/eval.rs`). The 100 MB rollup takes about 7 % less time (890 to 833 ms).
10. **Freeing the input before exiting.** `lina run` freed every record of the input and the result one by one, then ended. It now leaves them to the system (`Inputs::leak`), which takes another 16 % off that rollup (833 to 703 ms) and 10 to 15 % off runs on 4 to 9 MiB. The input is still freed before writing under `--max-memory` and for output formats that are built in memory (see finding 6), so peak memory does not change; `--watch` and hosts, whose process goes on, free everything.

## What remains

- **Other quadratic lookups.** Only the comparisons a condition starts with use the index: `$.price > 50 && $.ownerId == user.id` tests every item, `$.ownerId == user.id && $.price > 50` does not. `every`, `partition`, `find`, `contains` and a function in a selector (`[? (p) -> …]`) still visit every item on each call.
- **Memory per record.** Lina's peak RSS is about 4.5 times a materialized 100 MB JSON input (8.8 before the layout work below, 11.5 before that), 4.6 times an NDJSON input, 9.7 times an XML input and 12.8 times a CSV input. A target of 3× is not reachable with this layout; see [where the bytes go](#where-the-bytes-go).
- **Single-use inputs are materialized unless the script streams.** Lina streams scripts the streaming planner recognizes (`lina stream-plan`; see [cli.md](cli.md#streaming)): `lina run` does so when the script declares `streaming=true` or `deferred=true` or with `--stream`, and hosts do so for stream inputs. Other scripts hold the whole input, even one they read only once.
- **Materialized output.** A materialized run streams JSON output; XML, CSV and the other writers still build their whole output before writing it. Streamed runs write JSON, NDJSON, CSV and XML records as they go.

## Materialized memory

`perf-check` gates the peak RSS of materialized runs above the peak of the same run on an empty payload, as a multiple of the payload (`tests/perf/gates.json`). The empty-payload run holds what does not grow with the input: the process, the compiled module and the reader, about 6.6 MiB on macOS and 9.7 MiB on Linux. Taking it out makes the factor the memory per payload byte, which is close across platforms and payload sizes; the 64 MiB streaming limit still bounds the fixed part. Each gate has about 20 % headroom over the higher of these measurements (release build, 2026-10-29):

| Case | Payload | Peak RSS, macOS | Factor, macOS | Peak RSS, Linux | Factor, Linux | Gate |
| --- | ---: | ---: | ---: | ---: | ---: | ---: |
| `customer_rollup_medium`: filter, `orderBy`, map (10,000 rows) | 0.8 MiB | 11.1 MiB | 5.3× | 14.0 MiB | 5.2× | 6.5× |
| `customer_reduce_index_large`: `reduce` with `acc ++ {…}` (50,000 rows) | 4.3 MiB | 27.7 MiB | 4.9× | 32.2 MiB | 5.2× | 6.5× |
| `materialized_json_rollup_100mb`: the rollup on 1.1 million rows, which cannot stream (`orderBy`) | 97 MiB | 437 MiB | 4.4× | 472 MiB | 4.8× | 5.7× |
| `materialized_csv_read`: `payload[-1]` on 800,000 CSV rows, which cannot stream | 24 MiB | 265 MiB | 10.8× | 278 MiB | 11.2× | 13.5× |
| `materialized_xml_read`: `payload.customers.*customer[-1]` on 225,000 XML elements | 25 MiB | 208 MiB | 8.0× | 171 MiB | 6.4× | 9.7× |

Linux was measured on a 4-vCPU x86_64 machine running Ubuntu 24.04. Before the layout work of 2026-10-21 the three cases peaked at 15.1, 42.4 and 853 MiB on macOS (gates of 21×, 12× and 10.5× the whole peak, start-up included); their run times did not change or fell (1,253 to 1,147 ms for the 100 MB case). The streaming gates got faster (JSON by 17 to 24 %, NDJSON to XML by 19 %) or stayed within 4 % (CSV, XML).

### Where the bytes go

Measured on the 100 MB rollup with a counting allocator around the facade (live heap bytes as requested, before the allocator's rounding) and with `perf-check`'s peak RSS. A record such as `{"id":7,"active":true,"region":"eu","tags":["vip","eu"],"meta":{"score":9}}` is about 93 bytes of JSON.

| | Before | Now |
| --- | ---: | ---: |
| Peak RSS | 853 MiB (8.8×) | 437 MiB (4.5×) |
| The input's bytes, resident while it is parsed | 97 MiB | none: a JSON file is parsed from the file |
| Copy of the top-level array's buffer at the end of the document | 25 MiB | none: it is shrunk in place |
| Parsed value, per record | about 600 bytes in 6 blocks | 344 bytes in 3 blocks |
| The script's own values (filter, `orderBy`, map) | about 35 MiB | about 35 MiB |

Per record the value now takes: a 24-byte slot in the top-level array; the object, one block of a 32-byte header and five 32-byte entries (an 8-byte key and a 24-byte value); the `tags` array, one block of a 16-byte header and two 24-byte values; the `meta` object, one block of 64 bytes. Keys and short strings are shared, numbers are inline. The steps:

1. The JSON reader shrinks a large finished buffer in place instead of copying it (853 to 827 MiB).
2. A `Key` is one pointer to shared `KeyData` (name, namespace, attributes), so an entry is 32 bytes instead of 56, and readers and object literals share one key per name (to 611 MiB).
3. An object is one allocation, its entries after a small header (a `triomphe` `ThinArc`), instead of a shared handle and a buffer (to 540 MiB).
4. `lina run` and `lina eval` pass input files as open files (`Inputs::file`); a JSON input that the script does not read `.^raw` from is parsed from the file (to 455 MiB).
5. An array is one allocation, `Arc<[Value]>` instead of `Arc<Vec<Value>>` (to 437 MiB).
6. NDJSON lines share keys and short strings between them, XML elements without attributes share their keys, and CSV rows share values of up to 16 bytes (materialized NDJSON 10.1× to 4.6×, XML 12.4× to 9.7×, CSV 20.9× to 12.8×).

The floor of this layout is about 4×. The value alone is 3.7 times the JSON text of these records, because each value slot is 24 bytes, each container a separate block with a header, and the allocator rounds each block to 16 bytes. The next step would be a 16-byte `Value`: strings behind a thin pointer, the larger number, date-time and range variants boxed. That would save about 56 bytes per record (about 60 MiB here), down to about 3.9×, and changes every crate that builds or matches values. Reaching 3× would also need inline small objects and strings, or reading inputs lazily.

## Streaming

`perf-check` gates constant memory on 100 MB payloads through `lina run --stream` (limit 64 MiB). On the same machine:

| Case | Payload | Time | Peak RSS |
| --- | ---: | ---: | ---: |
| JSON array, filter + map with `$$` | 97 MiB | 1.7 s | 7.8 MiB |
| JSON object, `avg(payload.customers filter … map …)` | 97 MiB | 1.0 s | 7.7 MiB |
| NDJSON to XML records | 102 MiB | 1.9 s | 7.7 MiB |
| CSV filter + map to CSV | 100 MiB | 1.9 s | 8.3 MiB |
| CSV read only (`map (customer) -> 0`) | 100 MiB | 1.4 s | 8.1 MiB |
| XML `payload.customers.*customer map …` to JSON | 102 MiB | 1.8 s | 9.2 MiB |
| XML read only (`map (customer) -> 0`) | 102 MiB | 1.1 s | 9.1 MiB |

Memory does not grow with the payload: the 4 and 9 MB streaming gates use 7 MiB too. Times are the baselines recorded on 2026-10-29 (`tests/perf/baselines.json`), after the changes in [CSV and XML readers](#csv-and-xml-readers).

### The NDJSON to XML regression

Until 2026-10-29 `stream_ndjson_to_xml_100mb` ran at 1.26 to 1.29 times its baseline of 2,320 ms, close to the gate's 1.3. The baseline was right: the commit it was recorded on (`c295d4bd`) still runs in 2,325 ms, and the layout work of 2026-10-22 had taken the case to 1.9 s. Release builds of the commits between them, each timed as the fastest of 3 runs on the same payload, put the regression on `743331fb` (2026-10-27, "Remove no-op format options and silent conversions"): 1,907 ms on its parent, 2,908 ms on it.

That commit made the XML writer check that every prefixed name is bound, and the check took the data path of its error as an argument: every start tag built that path (`key_segment` and `format!` for the element and its ancestors) and threw it away. It also made every encoded chunk test each character for the output charset, which the Unicode charsets never need. The writer now builds the path only for an error, and `Charset::first_unencodable` skips Unicode charsets and ASCII text. The case went from 2,971 to 1,965 ms with byte-identical output (fastest of 5, two interleaved rounds against the unchanged build, within 3 %), back below the 1.9 s it had reached; the gates were re-recorded afterwards, so the baselines name today's times.

## Joins written as nested filters

Measured on 2026-12-23 on the same machine, release build, fastest of 3 runs of `lina run`, start-up (about 9 ms) included. The payload holds as many users as the row count and nearly as many products; each case joins them on `product.ownerId == user.id` with nested `filter` calls. Every output is byte-identical to the earlier build's.

| Case | Rows | Before | After |
| --- | ---: | ---: | ---: |
| Inner join | 500 | 44 ms | 13 ms |
| Inner join | 2,000 | 480 ms | 17 ms |
| Inner join | 4,000 | 1,883 ms | 18 ms |
| Left join | 500 | 96 ms | 12 ms |
| Left join | 2,000 | 1,304 ms | 20 ms |
| Left join | 4,000 | 5,148 ms | 25 ms |
| Outer join | 500 | 124 ms | 13 ms |
| Outer join | 2,000 | 1,787 ms | 19 ms |
| Outer join | 4,000 | 7,224 ms | 28 ms |

With several conditions, on a payload of as many users as products (`p` is the product, `u` the user):

| Criteria | Rows | Before | After |
| --- | ---: | ---: | ---: |
| `p.region == u.region && p.ownerId == u.id` | 1,000 | 167 ms | 15 ms |
| `p.region == u.region && p.ownerId == u.id` | 4,000 | 2,452 ms | 19 ms |
| `p.active && p.ownerId == u.id` | 4,000 | 2,315 ms | 16 ms |
| `p.ownerId == u.id && p.price > 50` | 4,000 | 2,110 ms | 16 ms |
| `p.region == u.region && p.price > u.min` (4 regions) | 4,000 | 3,229 ms | 1,673 ms |
| `p.price > 50 && p.ownerId == u.id` (no index) | 4,000 | 2,550 ms | 2,557 ms |

The other forms, with `p.ownerId == u.id` for each of 4,000 users over 4,000 products:

| Form | Before | After |
| --- | ---: | ---: |
| `products[?($.ownerId == u.id)]` | 1,689 ms | 15 ms |
| `products[?($.ownerId == u.id && $.price > 50)]` | 1,799 ms | 19 ms |
| `firstWith` | 1,238 ms | 17 ms |
| `some` | 1,215 ms | 18 ms |
| `countBy` | 1,920 ms | 17 ms |

Searches that stop at the first item build no index: 200,000 calls of `firstWith` that match at once took 98 ms before and 102 ms after.

An array that is filtered twice takes as long as before, and one that is filtered once builds no index. The index takes up to about 129 bytes per item with a distinct key: filtering 300,000 items twice peaked at 96 instead of 59 MiB. Each criteria keeps one index, until it filters another array or the run ends. Under a memory limit, `filter` builds an index only when it fits in half of the memory left.

## CSV and XML readers

Measured on 2026-10-29 on the same machine, release build, against the build before these changes, fastest of 5 runs in two interleaved rounds. The runs of a case stayed within 4 % of each other, the streamed XML read within 7 %. Every output is byte-identical to the earlier build's.

The payloads: the perf gates' customers (`id`, `active`, `region`, `tier`, `score`; in XML `id` is an attribute and the rest child elements), cut to about 25 MiB for the materialized runs, and an orders file generated with a fixed seed, with quoted CSV notes that hold commas and quotes, and XML orders with attributes, a note and one to three line items with prices. "Read" runs `sizeOf(payload)` (XML: of the records) through `lina run`, which holds the whole input.

| Case | Input | Before | After | Change |
| --- | ---: | ---: | ---: | ---: |
| CSV customers, read | 24.8 MiB | 365 ms (14.7 ms/MiB) | 191 ms (7.7 ms/MiB) | −48 % |
| CSV orders, read | 14.6 MiB | 167 ms (11.4 ms/MiB) | 84 ms (5.8 ms/MiB) | −50 % |
| CSV customers to JSON | 24.8 MiB | 653 ms | 486 ms | −26 % |
| CSV orders to JSON | 14.6 MiB | 277 ms | 196 ms | −29 % |
| CSV, streamed read (`stream_csv_read_100mb`) | 100.4 MiB | 2,307 ms (23.0 ms/MiB) | 1,364 ms (13.6 ms/MiB) | −41 % |
| CSV, streamed filter + map to CSV (`stream_csv_filter_100mb`) | 100.4 MiB | 2,756 ms | 1,817 ms | −34 % |
| XML customers, read | 25.3 MiB | 349 ms (13.8 ms/MiB) | 221 ms (8.7 ms/MiB) | −37 % |
| XML orders, read | 32.7 MiB | 453 ms (13.9 ms/MiB) | 260 ms (8.0 ms/MiB) | −43 % |
| XML orders to JSON | 32.7 MiB | 512 ms | 312 ms | −39 % |
| XML, streamed read (`stream_xml_read_100mb`) | 101.6 MiB | 1,674 ms (16.5 ms/MiB) | 1,220 ms (12.0 ms/MiB) | −27 % |
| XML, streamed to JSON (`stream_xml_to_json_100mb`) | 101.6 MiB | 2,375 ms | 1,763 ms | −26 % |

The gate cases `materialized_csv_read` and `materialized_xml_read` (`payload[-1]` through `lina eval`) fell from 364 to 195 ms and from 352 to 224 ms. Peak RSS of the materialized XML read fell from 235 to 208 MiB; CSV stayed at 265 MiB.

Profiles (macOS `sample`) showed the time in allocation and per-character work rather than in parsing. What changed, in the order it was done, with the share of the win measured at each step:

1. **CSV fields in runs.** The reader looked at every character through `peek` and `bump`, built each field in a new `String` and each record in a new `Vec`, and collected the entries into a `Vec` before copying them into the object. It now copies a run of ordinary text at once, up to the next byte that can matter in the current state (separator, quote, escape, line break; a table of their first UTF-8 bytes), writes all fields of a record into one reused buffer, and builds the object from the fields directly. Customers read: 365 to 216 ms; streamed filter: 2,766 to 1,952 ms.
2. **XML text and element buffers.** Each text event carried a new `String`, which the element's text buffer copied again; each element started with empty buffers. Text now stays in the lexer's buffer until the next event, and finished elements leave their entry and text buffers for the next element at that depth (buffers above 64 KiB are dropped, so a streamed document does not keep its largest element's memory). Names are scanned byte by byte while they are ASCII, the open-element stack shares element names, attribute names are borrowed from the input until they are kept, and duplicate attributes are found without a hash set for up to 16 attributes. Orders read: 459 to 306 ms.
3. **`foldhash` in `lina_value::Interner`.** Readers look up every short value and every key in the interner, which hashed with SipHash. It now uses `foldhash`, seeded per process; the interner's bound of 4,096 names caps what colliding input can cost. CSV read: 218 to 193 ms; XML orders read: 318 to 297 ms. The JSON and NDJSON readers use the same interner.
4. **XML values and per-element maps.** Text and attribute values of up to 16 bytes are shared like CSV values; an attribute value without references or white space to normalize is borrowed from the input; the namespace scope and the element key cache hash with `foldhash`; the check of the streamed reader for a complete piece of markup searches with `memchr`; and the `maxAttributeSize` check counts UTF-16 units only for a value with more bytes than the limit. Orders read: 297 to 262 ms; streamed to JSON: 1,982 to 1,760 ms.

Old and new builds were also run side by side on random inputs after each step, 3,800 CSV inputs and 6,200 XML documents in all (800 and 2,300 of them on the final build): CSV inputs with random separators, quotes, escapes, header and line-number options, encodings, byte order marks and malformed UTF-8, and XML documents with namespaces, DTD defaults and entities, CDATA, `xsi:nil`, duplicate attributes, non-ASCII names, `nullValueOn` and `maxAttributeSize`, some larger than a streamed piece of 64 KiB. Each was read whole and streamed; standard output, standard error and the exit status matched for every one, errors included.

`perf-check` gates the four read cases: `materialized_csv_read` and `materialized_xml_read` for time and memory per payload byte, `stream_csv_read_100mb` and `stream_xml_read_100mb` for time and constant memory.
