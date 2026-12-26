//! The memory limit stops every kind of run that grows: deep and wide
//! values, long strings, parsed inputs, accumulations and streamed runs,
//! and a run under the limit gives the same bytes as one without it. A
//! test binary of its own, with Lina's counting allocator.

#![allow(clippy::result_large_err)]

use lina::{Engine, Inputs, Limits, RunOptions};

#[global_allocator]
static ALLOCATOR: lina::CountingAllocator = lina::CountingAllocator;

const MIB: u64 = 1 << 20;

fn limited(max_memory_bytes: u64) -> RunOptions {
    RunOptions {
        limits: Limits {
            max_memory_bytes,
            ..Limits::default()
        },
        ..RunOptions::default()
    }
}

/// A script that writes JSON: `script` is its body, or its header
/// declarations, `---` and its body.
fn compile(script: &str) -> lina::Script {
    let script = if script.contains("---") {
        script.to_owned()
    } else {
        format!("---\n{script}")
    };
    Engine::new()
        .compile(&format!("%lina 0.1\noutput application/json\n{script}"))
        .unwrap()
}

/// Runs `body` with a limit of `mib` MiB and checks that the memory limit
/// stopped it.
fn stops(body: &str, inputs: Inputs<'_>, mib: u64) {
    let error = compile(body).run(inputs, &limited(mib * MIB)).unwrap_err();
    assert_eq!(error.code, "LR010", "{body}: {}", error.message);
    assert_eq!(
        error.message,
        format!(
            "the run exceeded its memory limit of {} bytes (`max_memory_bytes`)",
            mib * MIB
        ),
        "{body}"
    );
}

/// A JSON array of `records` objects.
fn records(records: usize) -> Vec<u8> {
    let mut text = String::from("[");
    for i in 0..records {
        if i > 0 {
            text.push(',');
        }
        text.push_str(&format!(
            r#"{{"id":{i},"name":"record {i}","tags":["a","b"]}}"#
        ));
    }
    text.push(']');
    text.into_bytes()
}

#[test]
fn many_objects() {
    stops(
        "sizeOf((1 to 2000000) map ((i) -> { id: i, name: \"item $(i)\" }))",
        Inputs::new(),
        16,
    );
}

#[test]
fn nested_loops() {
    stops(
        "sizeOf((1 to 100) map ((i) -> (1 to 100000) map ((j) -> \"x$(j)\")))",
        Inputs::new(),
        16,
    );
}

#[test]
fn deep_arrays() {
    stops(
        "var nest = (n, acc) -> if (n == 0) acc else nest(n - 1, [acc, [n, n]])\n---\nsizeOf(nest(5000000, []))",
        Inputs::new(),
        16,
    );
}

#[test]
fn long_strings() {
    // Doubling a string stops at the memory limit long before the string
    // size limit of 256 MiB.
    stops(
        "sizeOf((1 to 30) reduce ((i, acc = \"ab\") -> acc ++ acc ++ \"c\"))",
        Inputs::new(),
        16,
    );
    // One builtin call that builds a long string from a short argument.
    stops(
        "import repeat from lina::core::Strings\n---\nsizeOf(repeat(\"abc\", 30000000))",
        Inputs::new(),
        16,
    );
}

#[test]
fn reduce_accumulating() {
    stops(
        "sizeOf((1 to 5000000) reduce ((i, acc = null) -> [i, acc]))",
        Inputs::new(),
        16,
    );
}

#[test]
fn parsed_inputs_count_and_their_bytes_do_not() {
    let payload = records(200_000);
    assert!(payload.len() > 8 * MIB as usize);
    stops(
        "sizeOf(payload)",
        Inputs::new().payload_bytes(&payload, "application/json"),
        8,
    );
    // The bytes the host passes are its own: a run that does not parse
    // them holds almost nothing.
    let unused = compile("payload.^mediaType")
        .run(
            Inputs::new().payload_bytes(&payload, "application/json"),
            &limited(MIB),
        )
        .unwrap();
    assert_eq!(unused.bytes, br#""application/json""#);
}

#[test]
fn diff_propagates_a_limit_from_its_value_writer() {
    let script = compile(
        r#"import { diff } from "lina::util::Diff"
---
diff((1 to 50000), 0).matches"#,
    );
    let mut options = RunOptions::default();
    options.limits.max_string_bytes = 8;
    let error = script.run(Inputs::new(), &options).unwrap_err();
    assert_eq!(error.code, "LR010", "{}", error.message);
}

#[test]
fn writers_check_limits_before_materializing_a_range() {
    let engine = Engine::with_modules([
        (
            "ints.avsc".into(),
            br#"{"type":"array","items":"int"}"#.to_vec(),
        ),
        ("int.avsc".into(), br#""int""#.to_vec()),
        (
            "union.avsc".into(),
            br#"["null",{"type":"array","items":"int"}]"#.to_vec(),
        ),
        (
            "row.cpy".into(),
            b"       01 RECORD-X.\n          03 COUNT-X PIC 9.\n".to_vec(),
        ),
        (
            "shop.desc".into(),
            include_bytes!("../../lina-formats/tests/data/protobuf/shop.desc").to_vec(),
        ),
    ]);
    let mut options = limited(MIB);
    options.limits.max_output_bytes = 128;
    for (output, body, message) in [
        (
            "lina maxCollectionSize=199999",
            "1 to 200000",
            "max_output_bytes",
        ),
        ("x-ndjson", "1 to 200000", "max_output_bytes"),
        (r#"flatfile schemaPath="row.cpy""#, "1 to 200000", "record"),
        #[cfg(feature = "xlsx")]
        ("xlsx", "1 to 200000", "Excel row"),
        #[cfg(feature = "avro")]
        (
            r#"avro schemaUrl="int.avsc""#,
            "1 to 200000",
            "max_output_bytes",
        ),
        #[cfg(feature = "avro")]
        (
            r#"avro schemaUrl="ints.avsc""#,
            "1 to 200000",
            "max_output_bytes",
        ),
        #[cfg(feature = "avro")]
        (
            r#"avro schemaUrl="union.avsc""#,
            "[1 to 200000]",
            "max_output_bytes",
        ),
        #[cfg(feature = "protobuf")]
        (
            r#"protobuf descriptorUrl="shop.desc", messageType="shop.Order""#,
            "{codes: 1 to 200000}",
            "max_output_bytes",
        ),
    ] {
        let source = format!("output application/{output}\n---\n{body}");
        let script = engine.compile(&source).unwrap();
        let start = lina::CountingAllocator::current().allocated_bytes;
        let error = script.run(Inputs::new(), &options).unwrap_err();
        let allocated = lina::CountingAllocator::current().allocated_bytes - start;
        assert!(allocated < 4 * MIB, "{output} allocated {allocated} bytes");
        assert!(
            error.message.contains(message),
            "{output}: {}",
            error.message
        );
    }
}

#[test]
fn json_checks_the_output_limit_before_copying_a_wide_object() {
    let key = lina::Key::new("x");
    let object = lina::Object::from_exact((0..50_000).map(|i| (key.clone(), lina::Value::from(i))));
    let inputs = Inputs::new().value("payload", lina::Value::object(object));
    let script = compile("payload");
    let mut options = limited(MIB);
    options.limits.max_output_bytes = 128;
    let start = lina::CountingAllocator::current().allocated_bytes;
    let error = script.run(inputs, &options).unwrap_err();
    let allocated = lina::CountingAllocator::current().allocated_bytes - start;
    assert_eq!(error.code, "LR010", "{}", error.message);
    assert!(
        error.message.contains("max_output_bytes"),
        "{}",
        error.message
    );
    assert!(allocated < MIB, "allocated {allocated} bytes");
}

#[cfg(feature = "xlsx")]
#[test]
fn writing_a_sparse_sheet_scales_with_the_populated_cells() {
    // One cell in each row, each in a different column. A dense grid
    // would need over two million cells to write these 1,500 numbers.
    let rows = (0..1500)
        .map(|n| format!(r#"{{"c{n}":{n}}}"#))
        .collect::<Vec<_>>()
        .join(",");
    let payload = format!("[{rows}]");
    let script = Engine::new()
        .compile("output application/xlsx\n---\npayload")
        .unwrap();
    let start = lina::CountingAllocator::current().allocated_bytes;
    let result = script
        .run(
            Inputs::new().payload_bytes(payload.as_bytes(), "application/json"),
            &limited(8 * MIB),
        )
        .unwrap();
    let allocated = lina::CountingAllocator::current().allocated_bytes - start;
    assert!(result.bytes.starts_with(b"PK"));
    assert!(allocated < 16 * MIB, "allocated {allocated} bytes");
}

#[cfg(feature = "avro")]
#[test]
fn avro_checks_memory_before_collecting_an_entire_block() {
    // One byte string in an uncompressed object container. Its encoded
    // length is part of the block. The input belongs to the host.
    fn long(output: &mut Vec<u8>, value: usize) {
        let mut encoded = value << 1;
        while encoded >= 128 {
            output.push((encoded as u8) | 128);
            encoded >>= 7;
        }
        output.push(encoded as u8);
    }
    let mut document = b"Obj\x01\x02\x16avro.schema\x0e\"bytes\"\x00".to_vec();
    document.extend([0; 16]);
    long(&mut document, 1);
    let len = 8 * MIB as usize;
    long(&mut document, len + 4);
    long(&mut document, len);
    document.resize(document.len() + len + 16, 0);
    let script = compile("sizeOf(payload)");
    let inputs = || Inputs::new().payload_bytes(&document, "application/avro");
    let start = lina::CountingAllocator::current().allocated_bytes;
    let error = script.run(inputs(), &limited(MIB)).unwrap_err();
    let allocated = lina::CountingAllocator::current().allocated_bytes - start;
    assert_eq!(error.code, "LR010", "{}", error.message);
    // Count even allocations released during the run, including every
    // intermediate buffer. Reserving the declared 8 MiB would exceed this.
    assert!(allocated < 4 * MIB, "allocated {allocated} bytes");
    assert_eq!(
        script.run(inputs(), &RunOptions::default()).unwrap().bytes,
        b"1"
    );
}

#[test]
fn streaming_small_json_projections_reuses_scratch_space() {
    let count = 10_000;
    let payload = format!("[{}]", vec![r#"{"id":42}"#; count].join(","));
    let script = compile("payload map { id: $.id, index: $$, copy: $.id, missing: $.other }");
    let start = lina::CountingAllocator::current().allocations;
    let info = script
        .run_to(
            Inputs::new().reader("payload", payload.as_bytes(), Some("application/json")),
            &mut std::io::sink(),
            &RunOptions::default(),
        )
        .unwrap();
    let allocations = lina::CountingAllocator::current().allocations - start;
    assert!(info.streamed);
    // One input and one output object per row, plus setup and buffer growth.
    assert!(allocations < 3 * count as u64, "{allocations} allocations");
}

#[test]
fn streamed_runs_hold_one_record_at_a_time() {
    let payload = records(400_000);
    let script = compile("payload map { id: $.id, name: upper($.name) }");
    // Held whole, the parsed payload takes far more than 16 MiB; streamed,
    // the run holds a few records.
    stops(
        "sizeOf(payload map { id: $.id, name: upper($.name) })",
        Inputs::new().payload_bytes(&payload, "application/json"),
        16,
    );
    let mut out = std::io::sink();
    let info = script
        .run_to(
            Inputs::new().reader("payload", &payload[..], Some("application/json")),
            &mut out,
            &limited(16 * MIB),
        )
        .unwrap();
    assert!(info.streamed);
    // A streamed run that grows as it goes stops too.
    let error = compile("payload reduce ((record, acc = null) -> [record, acc])")
        .run_to(
            Inputs::new().reader("payload", &payload[..], Some("application/json")),
            &mut out,
            &limited(16 * MIB),
        )
        .unwrap_err();
    assert_eq!(error.code, "LR010", "{}", error.message);
}

#[test]
fn runs_under_the_limit_give_the_same_bytes() {
    let payload = records(10_000);
    let script = compile(
        "payload filter ($.id % 3 == 0) map { id: $.id, name: upper($.name), tags: $.tags joinBy \",\" }",
    );
    let run = |options: &RunOptions| {
        script
            .run(
                Inputs::new().payload_bytes(&payload, "application/json"),
                options,
            )
            .unwrap()
            .bytes
    };
    assert_eq!(run(&limited(512 * MIB)), run(&RunOptions::default()));
}

#[test]
fn the_limit_counts_from_the_start_of_each_run() {
    // Memory the thread holds before a run does not count against it.
    let held = vec![1u8; 64 * MIB as usize];
    let output = compile("sizeOf((1 to 1000) map { i: $ })")
        .run(Inputs::new(), &limited(16 * MIB))
        .unwrap();
    assert_eq!(output.bytes, b"1000");
    drop(held);
}

#[test]
fn a_leaking_run_keeps_its_input_only_where_that_costs_no_memory() {
    let rows = r#"{"id":1,"name":"a longer name than fits inline"},"#.repeat(20_000);
    let payload = format!("[{}]", rows.trim_end_matches(','));
    let held = |output: &str, options: &RunOptions, leak: bool| {
        let script = Engine::new()
            .compile(&format!("output {output}\n---\n{{n: sizeOf(payload)}}"))
            .unwrap();
        let inputs = Inputs::new().payload_bytes(payload.as_bytes(), "application/json");
        let inputs = if leak { inputs.leak() } else { inputs };
        let before = lina::CountingAllocator::current();
        let mut out = Vec::new();
        script.run_to(inputs, &mut out, options).unwrap();
        assert!(String::from_utf8(out).unwrap().contains("20000"));
        let after = lina::CountingAllocator::current();
        (after.allocated_bytes - before.allocated_bytes)
            .saturating_sub(after.freed_bytes - before.freed_bytes)
    };
    let free = RunOptions::default();
    assert!(held("application/json", &free, true) > MIB);
    for (output, options, leak) in [
        ("application/json", &free, false),
        ("application/xml", &free, true),
        ("application/json", &limited(64 * MIB), true),
    ] {
        let held = held(output, options, leak);
        assert!(held < MIB / 4, "{output} kept {held} bytes");
    }
}
