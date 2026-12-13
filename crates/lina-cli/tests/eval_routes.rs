//! `lina eval` must stream exactly when `lina stream-plan` reports a plan.
//! These tests run the real binary.
//!
//! Streaming is visible from outside: records are evaluated one at a time,
//! so the output for an earlier record is written before a later record
//! fails. A materialized run writes nothing before it fails.

use std::{
    fs,
    path::{Path, PathBuf},
    process::{Command, Output},
};

/// The same two records in every streamable payload format. The second
/// record makes `item.name as Number` fail.
const PAYLOADS: [(&str, &str); 3] = [
    ("probe.json", "[{\"name\":\"1\"},{\"name\":\"a\"}]\n"),
    ("probe.ndjson", "{\"name\":\"1\"}\n{\"name\":\"a\"}\n"),
    ("probe.csv", "name\n1\na\n"),
];

fn scratch_dir(name: &str, module: &str) -> PathBuf {
    let dir = Path::new(env!("CARGO_TARGET_TMPDIR")).join(name);
    fs::create_dir_all(&dir).unwrap();
    fs::write(dir.join("module.lina"), module).unwrap();
    for (file, contents) in PAYLOADS {
        fs::write(dir.join(file), contents).unwrap();
    }
    dir
}

fn lina(dir: &Path, args: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_lina"))
        .current_dir(dir)
        .args(args)
        .output()
        .unwrap()
}

fn stream_plan_streams(dir: &Path) -> bool {
    let output = lina(dir, &["stream-plan", "module.lina"]);
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    let report = String::from_utf8(output.stdout).unwrap();
    report
        .lines()
        .find_map(|line| line.strip_prefix("streamable: "))
        .expect("stream-plan prints whether the script streams")
        .starts_with("yes")
}

#[test]
fn eval_streams_records_when_stream_plan_reports_a_plan() {
    let dir = scratch_dir(
        "eval_routes_records",
        "%lina 0.1\noutput application/x-ndjson\n---\npayload map ((item) -> item.name as Number)\n",
    );
    assert!(stream_plan_streams(&dir));
    for (payload, _) in PAYLOADS {
        let output = lina(&dir, &["eval", "module.lina", "--payload-file", payload]);
        assert!(
            !output.status.success(),
            "{payload}: second record must fail"
        );
        assert_eq!(
            String::from_utf8_lossy(&output.stdout),
            "1\n",
            "{payload}: the first record's output is written before the second record fails"
        );
    }
}

#[test]
fn eval_streams_terminals() {
    let dir = scratch_dir(
        "eval_routes_terminal",
        "%lina 0.1\noutput application/json\n---\nsizeOf(payload filter ((item) -> item.name == \"a\"))\n",
    );
    assert!(stream_plan_streams(&dir));
    for (payload, _) in PAYLOADS {
        let output = lina(&dir, &["eval", "module.lina", "--payload-file", payload]);
        assert!(
            output.status.success(),
            "{payload}: {}",
            String::from_utf8_lossy(&output.stderr)
        );
        assert_eq!(String::from_utf8_lossy(&output.stdout), "1", "{payload}");
    }
}

#[test]
fn eval_materializes_when_stream_plan_reports_none() {
    let dir = scratch_dir(
        "eval_routes_materialized",
        "%lina 0.1\noutput application/x-ndjson\n---\npayload orderBy ((item) -> item.name) map ((item) -> item.name as Number)\n",
    );
    assert!(!stream_plan_streams(&dir));
    for (payload, _) in PAYLOADS {
        let output = lina(&dir, &["eval", "module.lina", "--payload-file", payload]);
        assert!(
            !output.status.success(),
            "{payload}: second record must fail"
        );
        assert_eq!(
            String::from_utf8_lossy(&output.stdout),
            "",
            "{payload}: a materialized run writes nothing before failing"
        );
    }
}

#[test]
fn inline_and_file_payloads_give_the_same_output() {
    let dir = scratch_dir("eval_routes_inline", "---\n`ORD-${payload.id}`\n");
    fs::write(dir.join("order.json"), "{\"id\":12345}\n").unwrap();
    let inline = lina(
        &dir,
        &["eval", "module.lina", "--payload", "{\"id\":12345}"],
    );
    let file = lina(
        &dir,
        &["eval", "module.lina", "--payload-file", "order.json"],
    );
    assert!(inline.status.success() && file.status.success());
    assert_eq!(String::from_utf8_lossy(&inline.stdout), "\"ORD-12345\"");
    assert_eq!(inline.stdout, file.stdout);
}

#[test]
fn eval_takes_named_inputs_and_rejects_unknown_flags() {
    let dir = scratch_dir(
        "eval_routes_inputs",
        "%lina 0.1\noutput application/json indent=false\n---\n{ a: config.a, b: extra.b }\n",
    );
    fs::write(dir.join("extra.json"), "{\"b\": 2}").unwrap();
    let output = lina(
        &dir,
        &[
            "eval",
            "module.lina",
            "--input",
            "config={\"a\": 1}",
            "--input-file",
            "extra=extra.json",
        ],
    );
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert_eq!(String::from_utf8_lossy(&output.stdout), "{\"a\":1,\"b\":2}");

    let output = lina(&dir, &["eval", "module.lina", "--paylod", "{}"]);
    assert_eq!(output.status.code(), Some(2));
}
