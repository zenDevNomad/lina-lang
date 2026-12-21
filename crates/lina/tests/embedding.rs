//! Embedding: compile once, run many times with different inputs. These
//! cases replace the tests of the removed `lina-embed` crate.

#![allow(clippy::result_large_err)]

use std::collections::HashMap;

use lina::{Engine, ErrorClass, Inputs, Key, Object, RunOptions, Value};

fn run_json(script: &lina::Script, payload: &str) -> Result<String, lina::Error> {
    let output = script.run(
        Inputs::new().payload_bytes(payload.as_bytes(), "application/json"),
        &RunOptions::default(),
    )?;
    Ok(String::from_utf8(output.bytes).unwrap())
}

#[test]
fn functions_do_not_access_slots_from_an_independent_run() {
    let engine = Engine::new();
    let options = RunOptions::default();
    let factory = engine
        .compile("var tag = 'source'\n---\n(x) -> tag ++ x")
        .unwrap();
    let callback = factory.evaluate(&HashMap::new(), &options).unwrap();
    let inputs = HashMap::from([("payload".to_owned(), callback)]);
    for source in ["var tag = 'other'\n---\npayload('!')", "['!'] map payload"] {
        let called = engine.compile(source).unwrap().evaluate(&inputs, &options);
        assert_eq!(called.unwrap_err().code, "LR001");
    }
}

#[test]
fn distinct_captureless_closures_still_use_call_depth() {
    // Both closures have the same body and no captures. Only a tail call
    // to the very same closure may reuse the current call frame.
    let script = Engine::new()
        .compile(
            "var make = () -> (next, again) -> if (again) next(next, false) else 42
             var first = make()
             var second = make()
             ---
             first(if (payload) first else second, true)",
        )
        .unwrap();
    let run = |same, depth| {
        let inputs = HashMap::from([("payload".to_owned(), Value::Bool(same))]);
        let mut options = RunOptions::default();
        options.limits.max_call_depth = depth;
        script.evaluate(&inputs, &options)
    };
    assert_eq!(run(true, 2).unwrap(), Value::from(42_i64));
    assert_eq!(run(false, 2).unwrap_err().code, "LR010");
    assert_eq!(run(false, 3).unwrap(), Value::from(42_i64));
}

#[test]
fn syntax_errors_fail_compilation() {
    let error = Engine::new()
        .compile("%lina 0.1\nvar x =\n--- x")
        .err()
        .expect("invalid source should not compile");
    assert_eq!(error.kind, ErrorClass::Syntax);
    assert!(error.location.is_some());
}

#[test]
fn unknown_names_fail_compilation_when_inputs_are_fixed() {
    let error = Engine::new()
        .with_inputs(vec!["payload".to_owned()])
        .compile("%lina 0.1\n---\nmissingName")
        .err()
        .expect("an unknown name should not compile");
    assert_eq!(error.kind, ErrorClass::Compile);
    assert!(error.message.contains("missingName"), "{}", error.message);
}

#[test]
fn large_and_exponent_numbers_keep_their_value() {
    let script = Engine::new()
        .compile("%lina 0.1\noutput application/json indent=false\n---\n[payload.x, payload.y]")
        .unwrap();
    // Inputs keep the text of their numbers however often they are
    // used; computed numbers print canonically.
    assert_eq!(
        run_json(&script, r#"{"x": 1e30, "y": 12345678901234567890123}"#).unwrap(),
        "[1e30,12345678901234567890123]"
    );
    let single = Engine::new()
        .compile("%lina 0.1\noutput application/json indent=false\n---\npayload.x")
        .unwrap();
    assert_eq!(run_json(&single, r#"{"x": 1e30}"#).unwrap(), "1e30");
}

#[test]
fn a_script_runs_on_many_payloads() {
    let script = Engine::new()
        .compile(
            "%lina 0.1\noutput application/json indent=false\n---\n{ id: payload.id, doubled: payload.id + payload.id }",
        )
        .unwrap();
    assert_eq!(
        run_json(&script, r#"{"id": 2}"#).unwrap(),
        r#"{"id":2,"doubled":4}"#
    );
    assert_eq!(
        run_json(&script, r#"{"id": 7}"#).unwrap(),
        r#"{"id":7,"doubled":14}"#
    );
}

#[test]
fn named_inputs_are_values_or_bytes() {
    let script = Engine::new()
        .compile(
            "%lina 0.1\noutput application/json indent=false\nvar marker = host.suffix ?? \"!\"\n---\n{ id: payload.id, suffix: marker }",
        )
        .unwrap();
    let host = Value::Object(Object::from_entries(vec![(
        Key::new("suffix"),
        Value::from("?"),
    )]));
    let output = script
        .run(
            Inputs::new()
                .payload_bytes(br#"{"id": 3}"#, "application/json")
                .value("host", host),
            &RunOptions::default(),
        )
        .unwrap();
    assert_eq!(output.bytes, br#"{"id":3,"suffix":"?"}"#);

    // An input the script uses must be given.
    let error = run_json(&script, r#"{"id": 4}"#).unwrap_err();
    assert!(error.message.contains("host"), "{}", error.message);
}

#[test]
fn scripts_expose_their_inputs_and_output() {
    let script = Engine::new()
        .compile("%lina 0.1\noutput application/x-ndjson\ninput payload: Any format application/json\n---\nconfig.label")
        .unwrap();
    assert_eq!(script.output().unwrap().mime, "application/x-ndjson");
    let inputs = script.inputs();
    let payload = inputs.iter().find(|input| input.name == "payload").unwrap();
    assert_eq!(payload.mime.as_deref(), Some("application/json"));
    assert!(inputs.iter().any(|input| input.name == "config"));
}

#[test]
fn evaluate_returns_values() {
    let script = Engine::new()
        .compile("%lina 0.1\n---\nsizeOf(payload filter ((item) -> item.active))")
        .unwrap();
    let items = Value::array(
        [true, false, true]
            .into_iter()
            .map(|active| {
                Value::Object(Object::from_entries(vec![(
                    Key::new("active"),
                    Value::Bool(active),
                )]))
            })
            .collect(),
    );
    let inputs = HashMap::from([("payload".to_owned(), items)]);
    let value = script.evaluate(&inputs, &RunOptions::default()).unwrap();
    assert_eq!(format!("{value:?}"), "2");
}

#[test]
fn terminal_pipelines_stream_and_others_run_materialized() {
    let payload = r#"[
        {"id": 1, "active": true, "score": 9},
        {"id": 2, "active": false, "score": 4},
        {"id": 3, "active": true, "score": 2}
    ]"#;
    let terminal = Engine::new()
        .compile(
            "%lina 0.1\n---\nsumBy(payload filter ((item) -> item.active), (item) -> item.score)",
        )
        .unwrap();
    let plan = terminal.stream_plan().unwrap();
    let mut out = Vec::new();
    plan.run(
        Some("application/json"),
        payload.as_bytes(),
        &HashMap::new(),
        &mut out,
        &RunOptions::default(),
    )
    .unwrap();
    assert_eq!(out, b"11");
    assert_eq!(run_json(&terminal, payload).unwrap(), "11");

    let ordered = Engine::new()
        .compile(
            "%lina 0.1\noutput application/json indent=false\n---\npayload filter ((item) -> item.active) orderBy ((item) -> item.score) map ((item) -> item.id)",
        )
        .unwrap();
    assert!(ordered.stream_plan().is_err());
    assert_eq!(run_json(&ordered, payload).unwrap(), "[3,1]");
}

#[test]
fn run_to_streams_reader_payloads() {
    let script = Engine::new()
        .compile("%lina 0.1\noutput application/json indent=false\n---\npayload map ($.n + vars.k)")
        .unwrap();
    let payload = br#"[{"n": 1}, {"n": 2}]"#;
    let mut out = Vec::new();
    let info = script
        .run_to(
            Inputs::new()
                .reader("payload", &payload[..], Some("application/json"))
                .bytes("vars", &br#"{"k": 10}"#[..], Some("application/json")),
            &mut out,
            &RunOptions::default(),
        )
        .unwrap();
    assert_eq!(out, b"[11,12]");
    assert_eq!(info.mime, "application/json");
    assert!(info.streamed);

    // A script that does not stream reads the whole reader.
    let ordered = Engine::new()
        .compile("%lina 0.1\noutput application/json indent=false\n---\npayload orderBy -$.n")
        .unwrap();
    let mut out = Vec::new();
    let info = ordered
        .run_to(
            Inputs::new().reader("payload", &payload[..], Some("application/json")),
            &mut out,
            &RunOptions::default(),
        )
        .unwrap();
    assert_eq!(out, br#"[{"n":2},{"n":1}]"#);
    assert!(!info.streamed);
}

#[test]
fn quoted_imports_resolve_against_the_importing_module() {
    let dir = std::env::temp_dir().join(format!("lina-nested-imports-{}", std::process::id()));
    let lib = dir.join("lib");
    std::fs::create_dir_all(&lib).unwrap();
    std::fs::write(
        dir.join("main.lina"),
        "%lina 0.1\noutput application/json\nimport shop from \"./lib/shop.lina\"\n---\nshop.label",
    )
    .unwrap();
    std::fs::write(
        lib.join("shop.lina"),
        "%lina 0.1\nimport names from \"./names.lina\"\nexport var label: String = names.prefix ++ \"-shop\"\n---\n{}\n",
    )
    .unwrap();
    std::fs::write(
        lib.join("names.lina"),
        "%lina 0.1\nexport var prefix: String = \"lib\"\n---\n{}\n",
    )
    .unwrap();
    // A file of the same name next to the main script must not be used.
    std::fs::write(
        dir.join("names.lina"),
        "%lina 0.1\nexport var prefix: String = \"main\"\n---\n{}\n",
    )
    .unwrap();
    let result = Engine::new()
        .compile_file(&dir.join("main.lina"))
        .and_then(|script| run_json(&script, "null"));
    std::fs::remove_dir_all(&dir).unwrap();
    assert_eq!(result.unwrap(), "\"lib-shop\"");
}

#[test]
fn messages_name_modules_outside_the_script_dir_relatively() {
    let dir = std::env::temp_dir().join(format!("lina-outside-imports-{}", std::process::id()));
    let (scripts, shared) = (dir.join("scripts"), dir.join("shared"));
    std::fs::create_dir_all(&scripts).unwrap();
    std::fs::create_dir_all(&shared).unwrap();
    std::fs::write(
        scripts.join("main.lina"),
        "%lina 0.1\nimport * from Rates\n---\nvat",
    )
    .unwrap();
    // A module root outside the script's directory, whose module imports
    // a file that is missing.
    std::fs::write(
        shared.join("Rates.lina"),
        "%lina 0.1\nimport * from \"./missing.lina\"\nexport var vat = 0.2",
    )
    .unwrap();
    let error = Engine::with_module_roots(vec![shared.clone()])
        .compile_file(&scripts.join("main.lina"))
        .err()
        .unwrap();
    std::fs::remove_dir_all(&dir).unwrap();
    assert_eq!(error.code, "LC013");
    assert_eq!(error.message, "there is no module `../shared/missing.lina`");
}

#[test]
fn modules_can_come_from_memory() {
    let engine = Engine::with_modules([
        (
            "lib/Fees.lina".to_owned(),
            "%lina 0.1\nexport var fee = (x) -> x * 2".to_owned(),
        ),
        (
            "/lib/Names.lina".to_owned(),
            "%lina 0.1\nexport var who = \"Ada\"".to_owned(),
        ),
    ]);
    let script = engine
        .compile(
            "%lina 0.1\nimport fee from lib::Fees\nimport * from lib::Names\noutput application/json indent=false\n---\n{ fee: fee(21), who: who }",
        )
        .unwrap();
    assert_eq!(
        run_json(&script, "null").unwrap(),
        r#"{"fee":42,"who":"Ada"}"#
    );
    let error = engine
        .compile("%lina 0.1\nimport * from lib::Missing\n---\n1")
        .err()
        .expect("a missing module should not compile");
    assert!(error.message.contains("Missing"), "{}", error.message);
}

#[test]
fn memory_imports_resolve_relative_to_each_importer() {
    let engine = Engine::with_modules([
        (
            "lib/Nested.lina".to_owned(),
            "import * from \"./Offset.lina\"\nimport * from \"../Base.lina\"\nexport var amount = base + offset".to_owned(),
        ),
        ("lib/Offset.lina".to_owned(), "export var offset = 2".to_owned()),
        ("Offset.lina".to_owned(), "export var offset = 0".to_owned()),
        ("Base.lina".to_owned(), "export var base = 40".to_owned()),
    ]);
    for import in [r#""./lib/Nested.lina""#, "lib::Nested"] {
        let source = format!("import * from {import}\noutput application/json\n---\namount");
        assert_eq!(
            run_json(&engine.compile(&source).unwrap(), "null").unwrap(),
            "42"
        );
    }
}

#[test]
fn local_imports_use_the_directory_of_their_module() {
    let source = "import * from lib::Model\noutput application/json\n---\nanswer";
    let files = [
        (
            "lib/Model.lina",
            "export var answer = do {\n  import * from \"./Offset.lina\"\n  ---\n  40 + offset\n}",
        ),
        ("lib/Offset.lina", "export var offset = 2"),
        ("Offset.lina", "export var offset = 0"),
    ];
    let engine = Engine::with_modules(files.map(|(name, data)| (name.to_owned(), data.to_owned())));
    let script = engine.compile(source).unwrap();
    assert_eq!(run_json(&script, "null").unwrap(), "42");

    let root = std::env::temp_dir().join(format!("lina-local-imports-{}", std::process::id()));
    std::fs::create_dir_all(root.join("lib")).unwrap();
    for (name, data) in files {
        std::fs::write(root.join(name), data).unwrap();
    }
    let script = Engine::with_module_roots(vec![root.clone()]).compile(source);
    std::fs::remove_dir_all(&root).unwrap();
    assert_eq!(run_json(&script.unwrap(), "null").unwrap(), "42");
}

#[test]
fn named_memory_script_resolves_schemas_and_imports_from_its_own_directory() {
    let source = "import * from \"./Offset.lina\"\nschema Cost from \"./cost.json\" format application/json\ninput payload schema Cost\noutput application/json\n---\npayload + offset";
    let engine = Engine::with_modules([
        ("lib/main.lina".to_owned(), source.to_owned()),
        (
            "lib/Offset.lina".to_owned(),
            "export var offset = 2".to_owned(),
        ),
        (
            "lib/cost.json".to_owned(),
            r#"{"type":"number"}"#.to_owned(),
        ),
        ("Offset.lina".to_owned(), "export var offset = 0".to_owned()),
    ]);
    let script = engine.compile_named(source, "/lib/main.lina").unwrap();
    assert_eq!(run_json(&script, "40").unwrap(), "42");
}

#[test]
fn memory_schemas_resolve_relative_references_and_check_inputs() {
    let engine = Engine::with_modules([
        ("lib/Model.lina".to_owned(), "schema Amount from \"schema.json\" format application/json\nexport var valid = (n) -> n is Amount".to_owned()),
        ("lib/schema.json".to_owned(), r#"{"$ref":"../types/amount.json"}"#.to_owned()),
        ("types/amount.json".to_owned(), r#"{"type":"number","minimum":2}"#.to_owned()),
    ]);
    let script = engine.compile("import valid from lib::Model\nschema Cost from \"types/amount.json\" format application/json\ninput payload schema Cost\noutput application/json indent=false\n---\n[valid('x'), valid(payload)]").unwrap();
    assert_eq!(run_json(&script, "2").unwrap(), "[false,true]");
    assert_eq!(run_json(&script, "1").unwrap_err().code, "LI006");
}

#[test]
fn memory_imports_and_schemas_cannot_climb_out_of_their_root() {
    let engine = Engine::with_modules([
        (
            "Secret.lina".to_owned(),
            "export var secret = 42".to_owned(),
        ),
        (
            "lib/Leak.lina".to_owned(),
            "import * from \"../../../Secret.lina\"\nexport var leaked = secret".to_owned(),
        ),
        ("schema.json".to_owned(), r#"{"type":"number"}"#.to_owned()),
    ]);
    for import in [
        r#""/Secret.lina""#,
        r#""../Secret.lina""#,
        r#""../../Secret.lina""#,
        "lib::Leak",
    ] {
        let source = format!("import * from {import}\n---\ntrue");
        let err = engine.compile(&source).err().unwrap();
        assert_eq!(err.code, "LC011", "{err:?}");
        assert!(err.message.contains("outside"), "{err:?}");
    }
    let err = engine
        .compile("schema N from \"../../schema.json\" format application/json\n---\n1 is N")
        .err()
        .unwrap();
    assert_eq!(err.code, "LC020");
    assert!(err.message.contains("outside"), "{err:?}");
    let engine = engine.with_allowed_modules(lina::ModuleAllowList::new(["Secret"]));
    let err = engine
        .compile("import * from \"./Secret.lina\"\n---\nsecret")
        .err()
        .unwrap();
    assert!(err.message.contains("only listed modules"), "{err:?}");
}

fn evaluate_with(script: &str, limits: lina::Limits) -> Result<Value, lina::Error> {
    let script = Engine::new()
        .compile(&format!(
            "%lina 0.1\nimport * from lina::core::Arrays\n---\n{script}"
        ))
        .unwrap();
    let options = RunOptions {
        limits,
        ..RunOptions::default()
    };
    script.evaluate(&HashMap::new(), &options)
}

/// Range sums use an arithmetic series. They can beat a short deadline,
/// but must still account for each item and respect an expired deadline.
#[test]
fn range_sums_finish_without_iteration_and_charge_the_full_range() {
    let source = "sum(to(1, 100000000))";
    let limits = |timeout, max_steps| lina::Limits {
        timeout: Some(timeout),
        max_steps,
        ..lina::Limits::default()
    };
    let deadline = std::time::Duration::from_millis(50);
    let sum = evaluate_with(source, limits(deadline, u64::MAX)).unwrap();
    assert_eq!(sum, Value::from(5_000_000_050_000_000_i64));
    let limited = evaluate_with(source, limits(deadline, 99_999_999)).unwrap_err();
    assert!(matches!(
        limited.kind,
        ErrorClass::Runtime(lina::ErrorKind::Limit)
    ));
    let expired = evaluate_with(source, limits(std::time::Duration::ZERO, u64::MAX)).unwrap_err();
    assert!(matches!(
        expired.kind,
        ErrorClass::Runtime(lina::ErrorKind::Cancelled)
    ));
}

#[test]
fn range_slices_and_extrema_skip_unneeded_items() {
    let limits = || lina::Limits {
        timeout: Some(std::time::Duration::from_millis(100)),
        ..lina::Limits::default()
    };
    for (script, expected) in [
        ("to(1, 100000000) take 3", "[1, 2, 3]"),
        ("to(100000000, 1) drop 99999997", "[3, 2, 1]"),
        (
            "slice(to(-99999999, 0), 99999997, 100000000)",
            "[-2, -1, 0]",
        ),
        ("takeWhile(to(1, 100000000), (x) -> x < 3)", "[1, 2]"),
        ("dropWhile(to(1, 3), (x) -> x < 3)", "[3]"),
        ("slice(to(1, 100000000), 3, 0)", "[]"),
        ("min(to(100000000, 1))", "1"),
        ("max(to(1, 100000000))", "100000000"),
    ] {
        let value = evaluate_with(script, limits()).unwrap();
        assert_eq!(format!("{value:?}"), expected, "{script}");
    }
    for script in ["min(to(10, 1))", "max(to(1, 10))"] {
        let error = evaluate_with(
            script,
            lina::Limits {
                max_steps: 9,
                ..limits()
            },
        )
        .unwrap_err();
        assert!(matches!(
            error.kind,
            ErrorClass::Runtime(lina::ErrorKind::Limit)
        ));
    }
}

/// Builtins iterate ranges without building them, and stop at the time
/// limit while they build one.
#[test]
fn ranges_stop_at_the_time_limit() {
    let timeout = std::time::Duration::from_millis(50);
    for script in [
        "to(1, 100000000) reduce ((n, acc = 0) -> acc + n)",
        "to(1, 100000000) reduce ($$ + $)",
        "sizeOf(to(1, 100000000) map $)",
        "sizeOf(to(1, 100000000) filter (n) -> true)",
        "maxBy(to(1, 100000000), (x) -> x)",
        "sizeOf(to(1, 99999990) ++ to(1, 10))",
        "sizeOf(to(1, 100000000) as Array)",
        "sizeOf(to(1, 100000000)[0 to -1])",
        "sizeOf(flatten([to(1, 100000000)]))",
        "sizeOf(to(1, 100000000) + 1)",
        "sizeOf(to(1, 100000000) take 99999999)",
        "sizeOf(to(1, -9223372036854775808) orderBy ((x, i) -> 1))",
    ] {
        let started = std::time::Instant::now();
        let error = evaluate_with(
            script,
            lina::Limits {
                timeout: Some(timeout),
                ..lina::Limits::default()
            },
        )
        .expect_err(script);
        let elapsed = started.elapsed();
        // A sort of a range beyond the collection limit fails at once.
        assert!(
            matches!(
                error.kind,
                ErrorClass::Runtime(lina::ErrorKind::Cancelled | lina::ErrorKind::Limit)
            ),
            "{script}: {error}"
        );
        // Release builds stop within a few milliseconds of the limit; the
        // bound leaves room for debug builds on a loaded machine.
        assert!(
            elapsed < timeout + std::time::Duration::from_millis(750),
            "{script} stopped after {elapsed:?}"
        );
    }
}

#[test]
fn ranges_are_built_only_within_the_collection_limit() {
    let limits = || lina::Limits {
        max_collection_len: 1000,
        ..lina::Limits::default()
    };
    for script in [
        "to(1, 2000) as Array",
        "to(1, 2000) ++ [1]",
        "to(1, 2000) + 1",
        "to(1, 2000)[0 to -1]",
        "to(1, 2000) map $",
        "flatten([to(1, 2000)])",
        "sum(to(1, 2000))",
        "to(1, 2000) take 1",
    ] {
        let error = evaluate_with(script, limits()).expect_err(script);
        assert!(
            matches!(error.kind, ErrorClass::Runtime(lina::ErrorKind::Limit)),
            "{script}: {error}"
        );
    }
    // Iterating a range builds nothing, so the limit does not apply.
    for (script, expected) in [
        ("to(1, 2000) reduce ($$ + $)", "2001000"),
        ("to(1, 2000) contains 1500", "true"),
        ("max(to(1, 2000))", "2000"),
        ("sizeOf(to(1, 2000) filter ($ > 1990))", "10"),
        ("to(1, 2000)[1 to 3]", "[2, 3, 4]"),
    ] {
        let value = evaluate_with(script, limits()).unwrap();
        assert_eq!(format!("{value:?}"), expected, "{script}");
    }
}

#[test]
fn the_output_byte_budget_ends_the_run() {
    let options = |max| RunOptions {
        limits: lina::Limits {
            max_output_bytes: max,
            ..lina::Limits::default()
        },
        ..RunOptions::default()
    };
    for (script, size) in [
        (
            "%lina 0.1\noutput application/json\n---\nto(1, 3000) map {n: $}",
            1_000_000,
        ),
        (
            "%lina 0.1\noutput application/csv\n---\nto(1, 3000) map {n: $}",
            1_000_000,
        ),
        (
            "%lina 0.1\noutput application/xml\n---\n{ root: {(to(1, 300) map {n: $})} }",
            1_000_000,
        ),
    ] {
        let script = Engine::new().compile(script).unwrap();
        let output = script.run(Inputs::new(), &options(size)).unwrap();
        let fits = u64::try_from(output.bytes.len()).unwrap();
        assert!(fits <= size, "{fits}");
        script.run(Inputs::new(), &options(fits)).unwrap();
        let error = script.run(Inputs::new(), &options(fits - 1)).unwrap_err();
        assert_eq!(error.code, "LR010", "{error:?}");
        assert!(error.message.contains("max_output_bytes"), "{error}");
    }

    // A streamed run stops writing at the limit.
    let script = Engine::new()
        .compile("%lina 0.1\ninput payload application/json\noutput application/json\n---\npayload map {n: $}")
        .unwrap();
    let payload = format!(
        "[{}]",
        (0..20_000)
            .map(|n| n.to_string())
            .collect::<Vec<_>>()
            .join(",")
    );
    let mut out = Vec::new();
    let error = script
        .run_to(
            Inputs::new().reader("payload", payload.as_bytes(), Some("application/json")),
            &mut out,
            &options(1000),
        )
        .unwrap_err();
    assert_eq!(error.code, "LR010", "{error:?}");
    assert!(out.len() <= 1000, "{}", out.len());
}

#[test]
fn file_urls_read_only_under_the_file_root() {
    let base = std::env::temp_dir().join(format!("lina-file-root-{}", std::process::id()));
    let root = base.join("root");
    std::fs::create_dir_all(root.join("data")).unwrap();
    std::fs::write(root.join("data/rates.json"), r#"{"eur": 1.1}"#).unwrap();
    std::fs::write(base.join("secret.json"), r#"{"key": "x"}"#).unwrap();
    #[cfg(unix)]
    std::os::unix::fs::symlink(base.join("secret.json"), root.join("link.json")).unwrap();

    let run = |url: &str, file_root: Option<&std::path::Path>| {
        let host = lina::StandardHost {
            file_root: file_root.map(std::path::Path::to_path_buf),
            ..lina::StandardHost::default()
        };
        let options = RunOptions {
            host: std::sync::Arc::new(host),
            ..RunOptions::default()
        };
        Engine::new()
            .compile(&format!(
                "%lina 0.1\noutput application/json indent=false\n---\nreadUrl(\"{url}\")"
            ))
            .unwrap()
            .run(Inputs::new(), &options)
            .map(|output| String::from_utf8(output.bytes).unwrap())
    };
    let absolute = root.join("data/rates.json").canonicalize().unwrap();
    for url in [
        "file:data/rates.json".to_owned(),
        format!("file://{}", absolute.display()),
        format!("file://localhost{}", absolute.display()),
        format!("file:{}", absolute.display()),
        "file:data/%72ates.json".to_owned(),
    ] {
        assert_eq!(run(&url, Some(&root)).unwrap(), r#"{"eur":1.1}"#, "{url}");
    }
    let denied = |url: &str, root: Option<&std::path::Path>| {
        let error = run(url, root).err().unwrap();
        assert_eq!(error.code, "LR009", "{url}: {error:?}");
    };
    denied("file:data/rates.json", None);
    denied("file:../secret.json", Some(&root));
    denied(
        &format!("file://{}", base.join("secret.json").display()),
        Some(&root),
    );
    denied("file://elsewhere/data/rates.json", Some(&root));
    #[cfg(unix)]
    denied("file:link.json", Some(&root));
    let missing = run("file:data/none.json", Some(&root)).err().unwrap();
    assert_eq!(missing.code, "LR008", "{missing:?}");
    std::fs::remove_dir_all(&base).unwrap();
}

#[test]
fn the_json_depth_limit_is_configurable() {
    let options = |depth| RunOptions {
        limits: lina::Limits {
            max_json_depth: depth,
            ..lina::Limits::default()
        },
        ..RunOptions::default()
    };
    let script = Engine::new()
        .compile("%lina 0.1\noutput application/json\n---\nsizeOf(payload)")
        .unwrap();
    let nested = |depth: usize| format!("{}{}", "[".repeat(depth), "]".repeat(depth));
    let run = |payload: &str, depth| {
        script.run(
            Inputs::new().payload_bytes(payload.as_bytes(), "application/json"),
            &options(depth),
        )
    };
    run(&nested(4), 4).unwrap();
    let error = run(&nested(5), 4).err().unwrap();
    assert!(
        error.message.contains("nested more than 4 levels deep"),
        "{error:?}"
    );
    // Deeper than the default 1,000 when the host allows it.
    assert!(run(&nested(1500), 1000).is_err());
    run(&nested(1500), 2000).unwrap();

    // `read` and streamed payloads follow the same limit.
    let read = Engine::new()
        .compile("%lina 0.1\noutput application/json\n---\nsizeOf(read(\"[[[1]]]\", \"application/json\"))")
        .unwrap();
    let host = RunOptions {
        host: std::sync::Arc::new(lina::StandardHost::default()),
        ..options(2)
    };
    let error = read.run(Inputs::new(), &host).err().unwrap();
    assert!(
        error.message.contains("nested more than 2 levels deep"),
        "{error:?}"
    );
    let streamed = Engine::new()
        .compile("%lina 0.1\ninput payload application/json\noutput application/json\n---\npayload map sizeOf($)")
        .unwrap();
    let mut out = Vec::new();
    let error = streamed
        .run_to(
            Inputs::new().reader("payload", &b"[[1], [[[2]]]]"[..], Some("application/json")),
            &mut out,
            &options(2),
        )
        .err()
        .unwrap();
    assert!(
        error.message.contains("nested more than 2 levels deep"),
        "{error:?}"
    );
}

#[test]
fn errors_name_the_data_path_of_a_malformed_input() {
    let script = Engine::new()
        .compile("%lina 0.1\noutput application/json\n---\npayload")
        .unwrap();
    let error = run_json(&script, r#"{"items": [1, 2, {"a": tru}]}"#).unwrap_err();
    assert_eq!(error.kind, ErrorClass::Format, "{error:?}");
    assert_eq!(error.data_path.as_deref(), Some("payload.items[2].a"));

    // A named input, and a key that is not an identifier.
    let script = Engine::new()
        .compile("%lina 0.1\ninput config application/json\noutput application/json\n---\nconfig")
        .unwrap();
    let error = script
        .run(
            Inputs::new().bytes("config", &br#"{"two words": [nul]}"#[..], None),
            &RunOptions::default(),
        )
        .unwrap_err();
    assert_eq!(error.data_path.as_deref(), Some(r#"config."two words"[0]"#));
}

#[test]
fn errors_name_the_data_path_of_the_output() {
    let script = Engine::new()
        .compile("%lina 0.1\noutput application/json\n---\n{a: [1, (x) -> x]}")
        .unwrap();
    let error = run_json(&script, "null").unwrap_err();
    assert_eq!(error.data_path.as_deref(), Some("output.a[1]"), "{error:?}");

    let script = Engine::new()
        .compile("%lina 0.1\noutput application/csv\n---\n[{a: 1}, {a: 2, b: {c: 1}}]")
        .unwrap();
    let error = run_json(&script, "null").unwrap_err();
    assert_eq!(error.data_path.as_deref(), Some("output[1].b"), "{error:?}");
}

#[test]
fn input_validation_names_the_data_path() {
    let script = Engine::new()
        .compile("%lina 0.1\ninput payload: { items: Array<{ n: Number }> }\n---\npayload")
        .unwrap();
    let error = run_json(&script, r#"{"items": [{"n": 1}, {"n": "x"}]}"#).unwrap_err();
    assert_eq!(error.code, "LI006");
    assert_eq!(error.data_path.as_deref(), Some("payload.items[1].n"));
}

#[test]
fn expression_errors_have_no_data_path() {
    let script = Engine::new()
        .compile("%lina 0.1\noutput application/json\n---\npayload.a + \"x\"")
        .unwrap();
    let error = run_json(&script, r#"{"a": true}"#).unwrap_err();
    assert!(matches!(error.kind, ErrorClass::Runtime(_)), "{error:?}");
    assert_eq!(error.data_path, None);
}

/// A host thread with a small stack can compile and run the deepest
/// expressions the parser accepts: the passes make room for themselves.
#[test]
fn deep_expressions_run_on_a_small_host_stack() {
    let worker = std::thread::Builder::new()
        .stack_size(512 * 1024)
        .spawn(|| {
            // Not a constant: the compiled tree is as deep as the source.
            let sum = vec!["payload"; 1900].join(" + ");
            let script = Engine::new()
                .compile(&format!("%lina 0.1\n---\n{sum}"))
                .unwrap();
            let output = run_json(&script, "1").unwrap();
            assert_eq!(output, "1900");
            drop(script);
            let mut nested = "1".to_owned();
            for _ in 0..1900 {
                nested = format!("\"$({nested})\"");
            }
            let script = Engine::new()
                .compile(&format!("%lina 0.1\n---\n{nested}"))
                .unwrap();
            assert_eq!(run_json(&script, "null").unwrap(), "\"1\"");
            let too_long = vec!["1"; 5000].join(" + ");
            let error = Engine::new()
                .compile(&format!("%lina 0.1\n---\n{too_long}"))
                .err()
                .unwrap();
            assert_eq!(error.code, "LP001");
            assert!(
                error.message.contains("nested too deeply"),
                "{}",
                error.message
            );
        })
        .unwrap();
    worker.join().unwrap();
}

/// `RunOptions::default()` gives the script no host: `read` fails until the
/// embedder sets `StandardHost`, as the Rust embedding page says.
#[test]
fn the_default_host_provides_nothing_and_the_standard_host_reads_formats() {
    let script = Engine::new()
        .compile("output application/json indent=false\n---\nread(\"[1]\", \"application/json\")")
        .unwrap();
    let error = script
        .run(Inputs::new(), &RunOptions::default())
        .err()
        .unwrap();
    assert!(error.message.contains("no reader"), "{error:?}");
    let options = RunOptions {
        host: std::sync::Arc::new(lina::StandardHost::default()),
        ..RunOptions::default()
    };
    let output = script.run(Inputs::new(), &options).unwrap();
    assert_eq!(output.bytes, b"[1]");
}

/// Every host runs a script whose `input` directive declares an input the
/// run does not give as an error (`LI007`), never on empty content.
#[test]
fn a_declared_input_must_be_given() {
    let script = Engine::new()
        .compile("%lina 0.1\noutput application/json indent=false\ninput payload application/csv\n---\npayload")
        .unwrap();
    let missing = script
        .run(Inputs::new(), &RunOptions::default())
        .unwrap_err();
    assert_eq!(missing.code, "LI007");
    assert_eq!(missing.kind, ErrorClass::Format);
    assert_eq!(
        missing.message,
        "the input `payload` is declared as CSV (`application/csv`), but the run does not give it"
    );
    assert_eq!(missing.data_path.as_deref(), Some("payload"));
    let missing = script
        .evaluate(&HashMap::new(), &RunOptions::default())
        .unwrap_err();
    assert_eq!(missing.code, "LI007");
    // A streamed run checks the other inputs too.
    let streams = Engine::new()
        .compile("%lina 0.1\noutput application/json indent=false\ninput vars application/json\n---\npayload map ($.n + vars.k)")
        .unwrap();
    let missing = streams
        .run_to(
            Inputs::new().reader("payload", &br#"[{"n": 1}]"#[..], Some("application/json")),
            Vec::new(),
            &RunOptions::default(),
        )
        .unwrap_err();
    assert_eq!(missing.code, "LI007", "{missing:?}");
    assert!(missing.message.contains("`vars`"), "{missing:?}");

    // Empty content is given: an empty CSV is no rows.
    let empty = script
        .run(
            Inputs::new().bytes("payload", Vec::new(), None),
            &RunOptions::default(),
        )
        .unwrap();
    assert_eq!(empty.bytes, b"[]");
    // An input the script only uses is not declared.
    let undeclared = Engine::new()
        .compile("%lina 0.1\n---\npayload default 1")
        .unwrap();
    let failure = undeclared
        .run(Inputs::new(), &RunOptions::default())
        .unwrap_err();
    assert_eq!(failure.code, "LR004", "{failure:?}");
    // A script given to `eval` fails the same way.
    let nested = Engine::new()
        .compile(
            "%lina 0.1\noutput application/json indent=false\nimport Runtime from \"lina::Runtime\"\n---\nRuntime.eval(\"main.lina\", { \"main.lina\": \"%lina 0.1\\ninput payload application/json\\n---\\npayload\" }).error.message",
        )
        .unwrap();
    let options = RunOptions {
        host: std::sync::Arc::new(lina::StandardHost::default()),
        ..RunOptions::default()
    };
    let message = nested.run(Inputs::new(), &options).unwrap();
    assert_eq!(
        String::from_utf8(message.bytes).unwrap(),
        r#""the input `payload` is declared as JSON (`application/json`), but the run does not give it""#
    );
}

/// `StandardHost::with_classpath_of` reads `classpath://` URLs from the
/// script engine's module roots, then its in-memory classpath files.
#[test]
fn the_classpath_is_the_module_roots() {
    let root = std::env::temp_dir().join(format!("lina-classpath-{}", std::process::id()));
    std::fs::create_dir_all(root.join("data")).unwrap();
    std::fs::write(root.join("data/rates.json"), r#"{"eur": 1.1}"#).unwrap();
    let source = "%lina 0.1\noutput application/json indent=false\n---\nreadUrl(\"classpath://data/rates.json\")";
    let run = |engine: Engine| {
        let script = engine.compile(source).unwrap();
        let host = lina::StandardHost::default().with_classpath_of(&script);
        let options = RunOptions {
            host: std::sync::Arc::new(host),
            ..RunOptions::default()
        };
        script
            .run(Inputs::new(), &options)
            .map(|output| String::from_utf8(output.bytes).unwrap())
    };
    assert_eq!(
        run(Engine::with_module_roots(vec![root.clone()])).unwrap(),
        r#"{"eur":1.1}"#
    );
    let memory = Engine::new()
        .with_classpath_files([("/data/rates.json".to_owned(), br#"{"eur": 1.2}"#.to_vec())]);
    assert_eq!(run(memory).unwrap(), r#"{"eur":1.2}"#);
    // An engine without roots has no classpath.
    assert_eq!(run(Engine::new()).unwrap_err().code, "LR009");
    let missing = Engine::with_module_roots(vec![root.clone()]);
    let failure = missing
        .compile("%lina 0.1\n---\nreadUrl(\"classpath://data/missing.json\")")
        .unwrap();
    let host = lina::StandardHost::default().with_classpath_of(&failure);
    let error = failure
        .run(
            Inputs::new(),
            &RunOptions {
                host: std::sync::Arc::new(host),
                ..RunOptions::default()
            },
        )
        .unwrap_err();
    assert_eq!(error.code, "LR008", "{error:?}");
    std::fs::remove_dir_all(&root).unwrap();
}
