//! Runtime tests through the Lina front end. The corpus in `tests/corpus`
//! is the main conformance suite; these cover runtime mechanics.

use std::collections::HashMap;

use lina_value::{Key, Object, Value};

use crate::{CompileOptions, Limits, NoModules, RunOptions, compile, run};

fn eval_with(source: &str, payload: Option<Value>, options: &RunOptions) -> crate::Result<Value> {
    let parsed = lina_lower::parse(source);
    assert!(parsed.errors.is_empty(), "{:?}", parsed.errors);
    let program = compile(&parsed.module, &NoModules, &CompileOptions::default())
        .unwrap_or_else(|errors| panic!("{errors:?}"));
    let mut inputs = HashMap::new();
    if let Some(payload) = payload {
        inputs.insert("payload".to_owned(), payload);
    }
    run(&program, &inputs, options)
}

fn eval(source: &str) -> Value {
    eval_with(source, None, &RunOptions::default()).unwrap_or_else(|error| panic!("{error:?}"))
}

fn show(value: &Value) -> String {
    format!("{value:?}")
}

#[test]
fn evaluates_core_expressions() {
    assert_eq!(show(&eval("---\n1 + 2 * 3")), "7");
    assert_eq!(show(&eval("---\n10 / 4")), "2.5");
    assert_eq!(
        show(&eval("---\n[1, 2, 3] map ((x) -> x * 2)")),
        "[2, 4, 6]"
    );
    assert_eq!(show(&eval("---\n{ a: 1, b: \"x\" }.b")), "\"x\"");
    assert_eq!(show(&eval("---\nif (1 > 2) \"yes\" else \"no\"")), "\"no\"");
    assert_eq!(show(&eval("---\nnull ?? 5")), "5");
    assert_eq!(show(&eval("---\n`n=${1 + 1}`")), "\"n=2\"");
}

#[test]
fn closures_capture_values() {
    let source =
        "var factor = 3\nvar scale = (x) -> x * factor\n---\n[1, 2] map ((x) -> scale(x) + 1)";
    assert_eq!(show(&eval(source)), "[4, 7]");
}

#[test]
fn selectors_spread_over_arrays() {
    let payload = Value::Object(Object::from_entries(vec![(
        Key::new("items"),
        Value::array(vec![
            Value::Object(Object::from_entries(vec![(
                Key::new("id"),
                Value::from(1i64),
            )])),
            Value::Object(Object::from_entries(vec![(
                Key::new("id"),
                Value::from(2i64),
            )])),
        ]),
    )]));
    let options = RunOptions::default();
    let result = eval_with("---\npayload.items.id", Some(payload.clone()), &options).unwrap();
    assert_eq!(show(&result), "[1, 2]");
    let missing = eval_with("---\npayload.missing.deep", Some(payload), &options).unwrap();
    assert!(missing.is_null());
}

#[test]
fn group_by_keeps_first_appearance_order() {
    let source = "---\n[{ c: \"z\" }, { c: \"a\" }, { c: \"z\" }] groupBy ((item) -> item.c)";
    let result = eval(source);
    let keys: Vec<_> = result
        .as_object()
        .unwrap()
        .keys()
        .map(|key| key.name.to_string())
        .collect();
    assert_eq!(keys, ["z", "a"]);
}

#[test]
fn limits_end_runaway_recursion() {
    let options = RunOptions {
        limits: Limits {
            max_call_depth: 200,
            ..Limits::default()
        },
        ..RunOptions::default()
    };
    let source = "var loop = (n) -> loop(n + 1) + 1\n---\nloop(0)";
    let error = eval_with(source, None, &options).unwrap_err();
    assert_eq!(error.kind, crate::ErrorKind::Limit, "{error:?}");
}

#[test]
fn call_frames_keep_arguments_locals_and_closure_captures_independent() {
    let source = r#"
var add = (n, v = 2) -> do { var x = n + v --- (a) -> x + a }
var wide = (a,b,c,d,e) -> [e,d,c,b,a]
---
[1,2] map (i) -> do {
  var plus = add(i)
  var extra = add(i, 10)
  ---
  wide(plus(1), extra(2), ((v) -> v+i)(3), i, plus(5))
}"#;
    let actual = eval(source);
    let expected = eval("[[8,1,4,13,4],[9,2,5,14,5]]");
    assert_eq!(actual, expected);
}

#[test]
fn tail_calls_keep_default_argument_order_and_the_call_depth_limit() {
    for source in [
        "var f = (a=1, n) -> if (n == 0) a else f(a + n, n-1)\n---\nf(2000)",
        "var f = (n, a=1) -> if (n == 0) a else f(n-1, a + n)\n---\nf(2000)",
        "var f = (n, a, b, c) -> if (n == 0) a else f(n-1, a+n, c, b)\n---\nf(2000,1,2,3)",
    ] {
        let options = limited(Limits {
            max_call_depth: 2,
            ..Limits::default()
        });
        assert_eq!(show(&eval_with(source, None, &options).unwrap()), "2001001");
    }
}

#[test]
fn deep_recursion_does_not_overflow_the_stack() {
    let source = "var count = (n) -> if (n == 0) 0 else 1 + count(n - 1)\n---\ncount(5000)";
    assert_eq!(show(&eval(source)), "5000");
}

#[test]
fn programs_are_thread_safe() {
    fn assert_send_sync<T: Send + Sync>() {}
    assert_send_sync::<crate::Program>();
}

#[test]
fn a_run_cancelled_before_it_starts_does_not_start() {
    let cancel = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(true));
    let options = RunOptions {
        cancel: Some(cancel),
        ..RunOptions::default()
    };
    let error = eval_with("1 + 1", None, &options).unwrap_err();
    assert_eq!(error.kind, crate::ErrorKind::Cancelled);
}

#[test]
fn var_bound_lambdas_call_themselves_in_tail_position_without_nesting() {
    let deep = "%lina 0.1\nvar sum = (n, acc) -> if (n <= 0) acc else sum(n - 1, acc + n)\n---\nsum(100000, 0)";
    assert_eq!(show(&eval(deep)), "5000050000");
    // A call that is not in tail position still nests and meets the limit.
    let nested = "%lina 0.1\nvar sum = (n) -> if (n <= 0) 0 else n + sum(n - 1)\n---\nsum(100000)";
    let error = eval_with(nested, None, &RunOptions::default()).unwrap_err();
    assert_eq!(error.kind, crate::ErrorKind::Limit, "{error:?}");
}

#[test]
fn a_wait_too_long_for_the_clock_ends_at_the_deadline() {
    let parsed = lina_lower::parse(
        "%lina 0.1\nimport wait from lina::Runtime\n---\nwait(1, 9223372036854775807)",
    );
    let program = compile(&parsed.module, &NoModules, &CompileOptions::default()).unwrap();
    let options = RunOptions {
        limits: Limits {
            timeout: Some(std::time::Duration::from_millis(50)),
            ..Limits::default()
        },
        ..RunOptions::default()
    };
    let error = run(&program, &HashMap::new(), &options).unwrap_err();
    assert_eq!(error.kind, crate::ErrorKind::Cancelled, "{error:?}");
}

#[test]
fn large_constants_are_combined_when_the_script_runs() {
    let half = "x".repeat(crate::compile::FOLD_MAX_BYTES / 2 + 1);
    let source = format!("%lina 0.1\n---\nsizeOf(\"{half}\" ++ \"{half}\")");
    assert_eq!(show(&eval(&source)), (half.len() * 2).to_string());
    // Left for the run, the concatenation meets the run's limits.
    let options = RunOptions {
        limits: Limits {
            max_string_bytes: half.len() + 10,
            ..Limits::default()
        },
        ..RunOptions::default()
    };
    let error = eval_with(&source, None, &options).unwrap_err();
    assert_eq!(error.kind, crate::ErrorKind::Limit, "{error:?}");
    // A constant operation that fails is left for the run too, with a
    // warning when the script compiles.
    let parsed = lina_lower::parse("%lina 0.1\n---\nif (true) 1 else \"x\" * 2");
    let program = compile(&parsed.module, &NoModules, &CompileOptions::default()).unwrap();
    assert_eq!(program.warnings().len(), 1, "{:?}", program.warnings());
}

#[test]
fn a_date_time_in_a_region_reports_the_region_as_its_timezone() {
    let source = "---\n[(|2024-06-01T08:00:00Z| >> \"Europe/Lisbon\").timezone, \
                  ((|2024-06-01T08:00:00Z| >> \"Europe/Lisbon\") + |P6M|).timezone, \
                  |2024-06-01T08:00:00+05:30|.timezone, |08:00:00-04:00|.timezone]";
    assert_eq!(
        show(&eval(source)),
        "[|Europe/Lisbon|, |Europe/Lisbon|, |+05:30|, |-04:00|]"
    );
}

#[test]
fn zero_periods_keep_their_kind() {
    assert_eq!(
        show(&eval("---\n[-|PT0S|, -|PT0S| == |PT0S|, -|P0D|]")),
        "[|PT0S|, true, |P0D|]"
    );
    assert!(eval_with("---\n|2024-01-01| + |PT0S|", None, &RunOptions::default()).is_err());
    assert!(eval_with("---\n|10:00:00| - |P0D|", None, &RunOptions::default()).is_err());
}

/// The error kind a failing script reports.
fn error_kind(source: &str) -> &'static str {
    eval_with(source, None, &RunOptions::default())
        .expect_err(source)
        .kind_name()
}

#[test]
fn sorting_and_extremes_compare_as_less_than_does() {
    assert_eq!(
        show(&eval(
            "---\n[|2024-01-02|, |2024-01-01T10:00:00Z|] orderBy $"
        )),
        "[|2024-01-01T10:00:00Z|, |2024-01-02|]"
    );
    assert_eq!(
        show(&eval("---\n[|2024-01-02|, |2024-01-01T10:00:00Z|] minBy $")),
        "|2024-01-01T10:00:00Z|"
    );
    // Every key needs an order, also the only one.
    for source in [
        "---\n[null] orderBy $",
        "---\n[{a: 1}] orderBy $",
        "---\n{a: null} orderBy $",
        "---\nmax([null])",
        "---\nmin([[1]])",
        "---\n[null] maxBy $",
        "---\n[{a: 1}] minBy $",
    ] {
        assert_eq!(error_kind(source), "TypeMismatch", "{source}");
    }
    assert_eq!(
        show(&eval("---\n[[1, 4] maxBy $, max([2]), [3] orderBy $]")),
        "[4, 2, [3]]"
    );
}

#[test]
fn a_selection_that_found_null_is_null_for_every_selector() {
    let payload = Value::Object(Object::from_entries(vec![(Key::new("a"), Value::Null)]));
    let run = |source: &str| {
        eval_with(source, Some(payload.clone()), &RunOptions::default())
            .unwrap_or_else(|error| panic!("{source}: {error:?}"))
    };
    for selector in [
        "[0]",
        "[0 to 1]",
        "[(1 / 0)]",
        "[\"x\"]",
        ".x",
        "..x",
        ".*x",
    ] {
        assert_eq!(
            run(&format!("---\npayload.a{selector}")),
            Value::Null,
            "{selector}"
        );
        assert_eq!(
            run(&format!("---\npayload.missing{selector}")),
            Value::Null,
            "{selector}"
        );
    }
    // A null of its own is no selection: a range of it fails.
    assert_eq!(error_kind("var n = null\n---\nn[0 to 1]"), "TypeMismatch");
}

#[test]
fn removing_names_from_an_object_takes_names_only() {
    assert_eq!(show(&eval("---\n{a: 1, b: 2} -- [\"b\"]")), "{\"a\": 1}");
    for source in [
        "---\n{a: 1, b: 2} -- [1, true, null, \"b\"]",
        "---\n{a: 1} -- [null]",
    ] {
        assert_eq!(error_kind(source), "TypeMismatch", "{source}");
    }
}

#[test]
fn map_object_takes_objects_from_its_function_only() {
    assert_eq!(
        show(&eval("---\n{a: 1} mapObject (v, k) -> {(k): v + 1}")),
        "{\"a\": 2}"
    );
    for source in [
        "---\n{a: 1} mapObject (v, k) -> null",
        "---\n{a: 1} mapObject (v, k) -> [{x: v}]",
    ] {
        assert_eq!(error_kind(source), "TypeMismatch", "{source}");
    }
}

#[test]
fn builtins_check_the_arguments_they_do_not_use() {
    // The checker warns about each (`check/tests.rs`).
    for source in [
        "---\nonNull(\"a\", (x) -> x)",
        "---\nonNull(null, 2)",
        "---\nonNull(\"a\", null)",
        "---\nthen(null, null)",
        "---\nthen(null, (x, y) -> x)",
        "---\nmaxBy([], (x, y, z) -> x)",
        "---\n[] minBy (x, y, z) -> x",
        "---\nnull replace \"a\" with 1",
        "---\n\"a\" replace \"a\" with 2",
        "import lina::Runtime\n---\nRuntime::orElse(Runtime::try(() -> 1), 0)",
        "import lina::Runtime\n---\nRuntime::orElseTry(Runtime::try(() -> 1), (x) -> x)",
        "import lina::Test\n---\nTest::assertEquals(1, 1, 2)",
        "import lina::Test\n---\nTest::test(\"t\", (x) -> x)",
        "import lina::Test\n---\nTest::assertFails((x) -> x)",
        "import lina::util::Timer\n---\nTimer::toMilliseconds(|2024-01-15T10:00:00|)",
        "import lina::core::Dates\n---\nDates::dateTime({year: 2024, month: 1, day: 1, hour: 0, minutes: 0, seconds: 0, timeZone: \"Europe/Berlin\"})",
        "import lina::core::Dates\n---\nDates::time({hour: 0, minutes: 0, seconds: 0, timeZone: \"+01:00\"})",
        "---\nreadUrl(\"classpath://a.json\", \"application/json\", 5)",
    ] {
        assert_eq!(error_kind(source), "TypeMismatch", "{source}");
    }
}

#[test]
fn builtins_take_what_their_signatures_widen() {
    for (source, expected) in [
        ("---\n\"a-b\" replace \"-\" with \"+\"", "\"a+b\""),
        // `with` calls the function it completes with any value.
        ("---\n((x) -> x) with 2", "2"),
        ("---\n[3, 1, 2] maxBy (x, index) -> index", "2"),
        ("---\n[3, 1, 2] minBy $$", "3"),
        ("---\nthen(null, (x) -> 1)", "null"),
        ("---\nnull orderBy (x) -> 1", "null"),
        (
            "import lina::util::Coercions\n---\nCoercions::toTimeZone(|2024-01-15T10:00:00+02:00|)",
            "|+02:00|",
        ),
        (
            "import lina::util::Diff\n---\nDiff::diff([2, 1], [1, 2], null).matches",
            "false",
        ),
        ("---\n[{a: null, b: 2}] map ($.a onNull $.b)", "[2]"),
    ] {
        assert_eq!(show(&eval(source)), expected, "{source}");
    }
}

#[test]
fn joins_report_an_item_that_is_no_object_as_a_type_mismatch() {
    for function in ["join", "leftJoin", "outerJoin"] {
        let source = format!(
            "import Arrays from \"lina::core::Arrays\"\n---\nArrays.{function}([{{id: 1}}], [1], (l) -> l.id, (r) -> r)"
        );
        assert_eq!(error_kind(&source), "TypeMismatch", "{source}");
    }
    // XML elements with attributes are items too:
    // `arrays/join-xml-elements` in the corpus.
}

#[test]
fn unzip_reports_an_item_that_is_no_array_as_a_type_mismatch() {
    assert_eq!(error_kind("---\nunzip([[1, 2], 3])"), "TypeMismatch");
}

fn limited(limits: Limits) -> RunOptions {
    RunOptions {
        limits,
        ..RunOptions::default()
    }
}

#[test]
fn a_single_expensive_regex_search_checks_the_deadline() {
    for (source, text) in [
        ("payload contains /a(?=[a-y]*$)z/", "a".repeat(80_000)),
        ("payload scan /a(?=[a-y]*$)z/", "a".repeat(80_000)),
        (
            r"payload contains /(?:\G|a)(?=[a-y]*$)z/",
            "a".repeat(80_000),
        ),
        (
            "payload contains /[0-9]*[1-5][0-9]{3000}/",
            ("1".repeat(2999) + "a").repeat(45),
        ),
    ] {
        let options = limited(Limits {
            timeout: Some(std::time::Duration::from_millis(50)),
            ..Limits::default()
        });
        let payload = Some(Value::string(text));
        let started = std::time::Instant::now();
        let error = eval_with(source, payload, &options).unwrap_err();
        assert_eq!(
            error.kind,
            crate::ErrorKind::Cancelled,
            "{source}: {error:?}"
        );
        assert!(
            started.elapsed() < std::time::Duration::from_secs(1),
            "{source}: {:?}",
            started.elapsed()
        );
    }
}

#[test]
fn a_loop_of_backtracking_searches_stops_at_the_deadline() {
    // Each search takes up to a million backtracking steps, about 20 ms,
    // so the deadline is checked before every search, not every 4,096
    // steps.
    let source = "%lina 0.1\nimport { try } from \"lina::Runtime\"\n---\n\
        (1 to 1000000000) reduce (i, acc = 0) -> acc + \
        (if (try(() -> \"aaaaaaaaaaaaaaaaaaaaaaaaaaaaaa!\" matches /(?=a)(a|aa)*b/).success) 1 else 0)";
    let options = limited(Limits {
        timeout: Some(std::time::Duration::from_millis(200)),
        ..Limits::default()
    });
    let started = std::time::Instant::now();
    let error = eval_with(source, None, &options).unwrap_err();
    assert_eq!(error.kind, crate::ErrorKind::Cancelled, "{error:?}");
    assert!(
        started.elapsed() < std::time::Duration::from_secs(1),
        "{:?}",
        started.elapsed()
    );
}

#[test]
fn compound_coercions_hold_for_the_whole_target() {
    for source in [
        "(1 to 3) as Array<String> | Null",
        "(1 to 3) as Array<Number> & Array<String>",
        "1 as Number & String",
        r#""1" as Number & String"#,
    ] {
        let error = eval_with(source, None, &RunOptions::default()).unwrap_err();
        assert_eq!(error.kind, crate::ErrorKind::Coercion, "{source}: {error}");
    }
    assert_eq!(eval(r#""5" as Number & Any"#), Value::from(5));
    assert_eq!(
        eval("((1 to 3) as Array<Number> | Null) is Array<Number>"),
        Value::Bool(true)
    );
    assert_eq!(
        eval("((1 to 3) as Array<Number> | Range) is Range"),
        Value::Bool(true)
    );
}

#[test]
fn aggregate_range_steps_preserve_the_first_failure() {
    let parsed = lina_lower::parse("---\n1");
    let program = compile(&parsed.module, &NoModules, &CompileOptions::default()).unwrap();
    let inputs = HashMap::new();
    for max_steps in [100, 4095, 4096, 50_000, u64::MAX] {
        for cancelled in [false, true] {
            let options = RunOptions {
                cancel: Some(std::sync::Arc::new(std::sync::atomic::AtomicBool::new(
                    cancelled,
                ))),
                limits: Limits {
                    max_steps,
                    ..Limits::default()
                },
                ..RunOptions::default()
            };
            let mut each = crate::eval::Interp::new(&program, &options, &inputs);
            let mut bulk = crate::eval::Interp::new(&program, &options, &inputs);
            each.tick(10).unwrap();
            bulk.tick(10).unwrap();
            let expected = (0..100_000).try_for_each(|_| each.tick(1));
            let actual = bulk.tick_range(100_000);
            assert_eq!(actual.err().map(|e| e.kind), expected.err().map(|e| e.kind));
            assert_eq!(bulk.stats(), each.stats());
        }
    }
}

#[test]
fn numeric_aggregates_preserve_order_errors_and_limits() {
    for (range, list) in [
        ("1 to 5", "[1,2,3,4,5]"),
        ("3 to -2", "[3,2,1,0,-1,-2]"),
        ("-1 to -1", "[-1]"),
        (
            "9223372036854775806 to 9223372036854775807",
            "[9223372036854775806,9223372036854775807]",
        ),
    ] {
        for name in ["sum", "avg"] {
            assert_eq!(
                eval(&format!("{name}({range})")),
                eval(&format!("{name}({list})"))
            );
        }
    }
    assert_eq!(eval("sum([])"), Value::from(0));
    for name in ["sum", "avg"] {
        let options = limited(Limits {
            max_steps: 40,
            ..Limits::default()
        });
        let err = eval_with(&format!("{name}(1 to 50)"), None, &options).unwrap_err();
        assert_eq!(err.kind, crate::ErrorKind::Limit);
        let options = limited(Limits {
            max_collection_len: 4,
            ..Limits::default()
        });
        let err = eval_with(&format!("{name}(5 to 1)"), None, &options).unwrap_err();
        assert_eq!(err.kind, crate::ErrorKind::Limit);
        assert!(err.message.contains("4 items"));
        let err = eval_with(
            &format!("{name}([1.2, 1, \"1\"])"),
            None,
            &RunOptions::default(),
        )
        .unwrap_err();
        assert!(err.message.contains("Number"));
    }
}

#[test]
fn range_coercions_share_the_run_limits_inside_compound_types() {
    let options = limited(Limits {
        max_collection_len: 4,
        ..Limits::default()
    });
    for source in [
        "(1 to 10) as Array<Number> | Null",
        "(10 to 1) as Array<Number> & Any",
        "type Numbers = Array<Number> | Null\n---\n(1 to 10) as Numbers",
    ] {
        let error = eval_with(source, None, &options).unwrap_err();
        assert_eq!(error.kind, crate::ErrorKind::Limit, "{source}: {error}");
        assert!(error.message.contains("4 items"), "{source}: {error}");
    }
}

#[test]
fn growing_results_stop_at_the_collection_limit() {
    let options = limited(Limits {
        max_collection_len: 100,
        ..Limits::default()
    });
    for source in [
        "sizeOf((1 to 1e12) filter ($ > 0))",
        "sizeOf((1 to 1e12) distinctBy $)",
        "sizeOf((1 to 1e12) groupBy ((x) -> \"k$(x)\"))",
        "sizeOf((1 to 1e12) groupBy ((x) -> \"all\"))",
        "sizeOf((1 to 1e12) flatMap [$])",
        "sizeOf((1 to 1e12) -- [0])",
        "sizeOf((1 to 1e12) reduce (i, acc = {}) -> acc ++ {(\"k$(i)\"): i})",
        "sizeOf((1 to 1e12) reduce (i, acc = []) -> acc + i)",
        "sizeOf({a: 1, b: 2} mapObject (v, k) -> (1 to 60) reduce (i, acc = {}) -> acc ++ {(\"k$(i)\"): v})",
        "sizeOf(((1 to 40) reduce (i, acc = {a: 1}) -> {a: acc, b: acc})..a)",
    ] {
        let error = eval_with(&format!("---\n{source}"), None, &options).unwrap_err();
        assert_eq!(
            error.message, "a collection would exceed the limit of 100 items",
            "{source}"
        );
    }
}

#[test]
fn growing_strings_stop_at_the_string_limit() {
    let options = limited(Limits {
        max_string_bytes: 1024,
        ..Limits::default()
    });
    for source in [
        "var s = (1 to 9) reduce (i, acc = \"ab\") -> acc ++ \"ab\"\n---\nsizeOf((s ++ s ++ s) replace /./ with (s ++ s))",
        "var s = (1 to 9) reduce (i, acc = \"ab\") -> acc ++ \"ab\"\n---\nsizeOf((s ++ s ++ s) replace \"a\" with (s ++ s))",
        "---\nsizeOf((1 to 1e12) reduce (i, acc = \"\") -> acc ++ \"x\")",
        "---\nsizeOf(toString(1 to 1e12))",
        "var s = (1 to 99) reduce (i, acc = \"ab\") -> acc ++ \"ab\"\n---\nsizeOf([s, s, s, s, s, s] joinBy \",\")",
    ] {
        let error = eval_with(source, None, &options).unwrap_err();
        assert_eq!(
            error.message, "a string would exceed the limit of 1024 bytes",
            "{source}"
        );
    }
}

#[test]
fn a_second_metadata_replaces_the_first_also_when_empty() {
    assert_eq!(
        show(&eval(
            "---\n[({a: 1} <~ {x: 1} <~ {}).^, (5 <~ {x: 1} <~ {}).^x]"
        )),
        "[{}, null]"
    );
    assert_eq!(
        show(&eval(
            "var none = {}\nvar t = [1] <~ {x: 1}\n---\n[(t <~ none).^, ((t) <~ {}).^]"
        )),
        "[{}, {}]"
    );
}

#[test]
fn interpolating_a_value_without_text_is_a_coercion_error() {
    for source in [
        "---\n\"x$([1])\"",
        "---\n\"x$({a: 1})\"",
        "var n = null\n---\n\"x$(n)\"",
        "---\n\"$([1])\"",
    ] {
        assert_eq!(error_kind(source), "CoercionFailed", "{source}");
    }
    assert_eq!(
        show(&eval(
            "---\n[\"x$([1])\" default \"c\", \"$({})\" default \"d\"]"
        )),
        "[\"c\", \"d\"]"
    );
}

#[test]
fn a_typed_or_literal_binding_takes_a_guard() {
    let source = "---\n[5, 2, \"a\", \"b\"] map (v) -> match (v) {\n  \
        n: Number if n > 3 -> \"big\",\n  n: Number -> \"small\",\n  \
        s: \"a\" if s == v -> \"is a\",\n  s: String if false -> \"never\",\n  _ -> \"other\"\n}";
    assert_eq!(
        show(&eval(source)),
        "[\"big\", \"small\", \"is a\", \"other\"]"
    );
}

#[test]
fn with_sets_paths_in_objects_only() {
    for source in [
        "---\n[1, 2] with {a: 1}",
        "---\n[] with {a: 1}",
        "---\n{k: [{a: 1}]} with {k.a: 2}",
    ] {
        let error = eval_with(source, None, &RunOptions::default()).expect_err(source);
        assert_eq!(error.kind_name(), "TypeMismatch", "{source}");
        assert!(
            error.message.ends_with("on Array"),
            "{source}: {}",
            error.message
        );
    }
    assert_eq!(
        show(&eval("---\n{a: null} with {a.b: 2}")),
        "{\"a\": {\"b\": 2}}"
    );
}

#[test]
fn update_indexes_the_members_of_an_object() {
    assert_eq!(
        show(&eval(
            "---\n[{a: 1, b: 2} update {[1] -> 9}, {a: 1, b: 2} update {[-2] -> 9}, {a: 1} update {[3] -> 9}, {a: 1} update {[0]! -> 9}]"
        )),
        "[{\"a\": 1, \"b\": 9}, {\"a\": 9, \"b\": 2}, {\"a\": 1}, {\"a\": 9}]"
    );
    for source in [
        "---\n{a: 1} update {[1]! -> 9}",
        "---\n[1, 2] update {[-3]! -> 9}",
        "---\n{} update {.a[-1]! -> 9}",
    ] {
        assert_eq!(error_kind(source), "InvalidArgument", "{source}");
    }
    assert_eq!(show(&eval("---\n[1, 2] update {[2]! -> 9}")), "[1, 2, 9]");
}

#[test]
fn an_empty_descendant_selection_is_null() {
    assert_eq!(
        show(&eval("---\n[{}..*, []..*, {}.*, {a: []}..*]")),
        "[null, null, null, [[]]]"
    );
}

/// A list longer than one sorting run is sorted in runs merged in turn,
/// stably, as one sort would.
#[test]
fn long_lists_sort_stably() {
    let sorted =
        eval("---\n((1 to 200000) map ((i) -> { k: (i * 7919) mod 1000, i: i })) orderBy $.k");
    let Value::Array(items) = &sorted else {
        panic!("{sorted:?}");
    };
    let pairs: Vec<(String, String)> = items
        .iter()
        .map(|item| {
            let Value::Object(object) = item else {
                panic!("{item:?}");
            };
            let field = |name: &str| show(object.get(name).unwrap());
            (field("k"), field("i"))
        })
        .collect();
    let number = |text: &str| text.parse::<u64>().unwrap();
    assert_eq!(pairs.len(), 200_000);
    for pair in pairs.windows(2) {
        let (a, b) = (&pair[0], &pair[1]);
        assert!(
            number(&a.0) < number(&b.0) || (a.0 == b.0 && number(&a.1) < number(&b.1)),
            "{a:?} {b:?}"
        );
    }
}

/// `orderBy` on more than one sorting run of items of mixed types, by keys
/// with many ties, gives what one stable sort gives; keys that have no
/// order between them fail as they did.
#[test]
fn long_lists_sort_as_one_stable_sort() {
    let count = 100_003usize;
    let indices = |source: &str| -> Vec<usize> {
        let sorted = eval(source);
        let Value::Array(items) = &sorted else {
            panic!("{source}");
        };
        items
            .iter()
            .map(|item| show(item).parse::<usize>().unwrap())
            .collect()
    };
    let items = format!(
        "((1 to {count}) map ((i) -> {{ i: i, v: [i, \"s$(i)\", true, null, {{ a: [i] }}, |2024-01-01|][i mod 6] }}))"
    );
    // Number keys: the index of the item, modulo 97.
    let mut expected: Vec<usize> = (1..=count).collect();
    expected.sort_by_key(|i| (i - 1) % 97);
    assert_eq!(
        indices(&format!(
            "---\n({items} orderBy ((item, index) -> index mod 97)) map $.i"
        )),
        expected
    );
    // Text keys, compared as text: `k10` before `k2`.
    let mut expected: Vec<usize> = (1..=count).collect();
    expected.sort_by_key(|i| format!("k{}", i % 13));
    assert_eq!(
        indices(&format!(
            "---\n({items} orderBy \"k$($.i mod 13)\") map $.i"
        )),
        expected
    );
    // Numbers and text have no order between them.
    let error = eval_with(
        &format!("---\n{items} orderBy (if (($.i mod 50000) == 0) \"x\" else $.i)"),
        None,
        &RunOptions::default(),
    )
    .unwrap_err();
    assert!(error.message.contains("cannot order by"), "{error:?}");
    // Each run sorts alone; merging them compares numbers with text.
    let error = eval_with(
        &format!("---\n{items} orderBy (if ($.i > 65536) \"x\" else $.i)"),
        None,
        &RunOptions::default(),
    )
    .unwrap_err();
    assert!(error.message.contains("cannot order by"), "{error:?}");
}

#[test]
fn uuids_have_122_random_bits() {
    let ids = eval("---\n(1 to 400) map (i) -> uuid()");
    let ids: Vec<String> = ids
        .as_array()
        .unwrap()
        .iter()
        .map(|id| id.as_str().unwrap().to_owned())
        .collect();
    // Version 4 and the RFC 9562 variant, and every other hex digit takes
    // all its values: no bits are stuck.
    for id in &ids {
        assert_eq!(&id[14..15], "4", "{id}");
        assert!("89ab".contains(&id[19..20]), "{id}");
    }
    for position in (0..36).filter(|position| ![8, 13, 14, 18, 23].contains(position)) {
        let seen: std::collections::HashSet<char> = ids
            .iter()
            .map(|id| id.chars().nth(position).unwrap())
            .collect();
        let expected = if position == 19 { 4 } else { 16 };
        assert_eq!(seen.len(), expected, "position {position}");
    }
}

#[test]
fn a_seed_repeats_the_random_values() {
    let options = |seed: u64| RunOptions {
        random_seed: Some(seed),
        ..RunOptions::default()
    };
    let source = "---\n[uuid(), random(), randomInt(1000)]";
    let first = show(&eval_with(source, None, &options(42)).unwrap());
    assert_eq!(first, show(&eval_with(source, None, &options(42)).unwrap()));
    assert_ne!(first, show(&eval_with(source, None, &options(43)).unwrap()));
}

#[test]
fn random_integers_are_uniform_for_any_bound() {
    // Above 2^53 the low digits vary too, and a bound past the range of
    // floating point works.
    let parity =
        eval("---\n((1 to 60) map (i) -> randomInt(1000000000000000000) mod 2) distinctBy $");
    assert!(
        matches!(show(&parity).as_str(), "[0, 1]" | "[1, 0]"),
        "{parity:?}"
    );
    assert_eq!(
        show(&eval("---\nrandomInt(10 pow 400) < (10 pow 400)")),
        "true"
    );
    assert_eq!(
        show(&eval(
            "---\n((1 to 50) map (i) -> randomInt(1)) distinctBy $"
        )),
        "[0]"
    );
}

/// A run that a host starts with [`crate::run`] alone, without the `lina`
/// crate's scope, still stops a walk over a value whose parts are shared
/// at its deadline.
#[test]
fn walks_stop_at_the_deadline_of_a_bare_run() {
    let source = "var a = 1 to 60 reduce ((i, acc = [1]) -> [acc, acc])\n\
                  var b = 1 to 60 reduce ((i, acc = [1]) -> [acc, acc])\n---\na == b";
    let parsed = lina_lower::parse(source);
    let program = compile(&parsed.module, &NoModules, &CompileOptions::default())
        .unwrap_or_else(|errors| panic!("{errors:?}"));
    let options = RunOptions {
        limits: crate::Limits {
            timeout: Some(std::time::Duration::from_millis(50)),
            ..crate::Limits::default()
        },
        ..RunOptions::default()
    };
    let started = std::time::Instant::now();
    let error = run(&program, &HashMap::new(), &options).unwrap_err();
    assert_eq!(error.kind, crate::ErrorKind::Cancelled, "{}", error.message);
    assert!(started.elapsed() < std::time::Duration::from_secs(10));
}

#[test]
fn dynamic_regex_reuse_preserves_identity_and_pattern_changes() {
    let source = r#"
        import Coercions from "lina::util::Coercions"
        var pattern = "a+"
        var first = pattern as Regex
        ---
        [
          first == first,
          first == (pattern as Regex),
          first == Coercions.toRegex(pattern),
          ["a+", "a+", "b+", "a+"] map ((p) -> "aa" matches (p as Regex))
        ]
    "#;
    assert_eq!(
        show(&eval(source)),
        "[true, false, false, [true, true, false, true]]"
    );
}

#[test]
fn key_selection_keeps_source_order_duplicates_and_nulls() {
    let source = r#"
        var row = { x: null, y: 1, x: 2, z: 3 }
        var names = ["z", "x", "z"]
        ---
        [valuesOf(pick(row, names)), valuesOf(omit(row, names)), valuesOf(row.&x)]
    "#;
    assert_eq!(show(&eval(source)), "[[null, 2, 3], [1], [null, 2]]");
}
