//! The command-line contract of the clap-parsed commands: `--help`,
//! `--version`, `lina run`, `lina check` and `lina unit`, and the exit
//! codes documented in `docs/cli.md`.

use std::{
    fs,
    io::Write,
    path::{Path, PathBuf},
    process::{Command, Output, Stdio},
};

fn lina(args: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_lina"))
        .args(args)
        .output()
        .unwrap()
}

fn lina_with_stdin(args: &[&str], stdin: &[u8]) -> Output {
    let mut child = Command::new(env!("CARGO_BIN_EXE_lina"))
        .args(args)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    child.stdin.take().unwrap().write_all(stdin).unwrap();
    child.wait_with_output().unwrap()
}

fn scratch(name: &str) -> PathBuf {
    // One directory per process: a second run of this binary at the same
    // time would otherwise remove the files of the first.
    let dir =
        Path::new(env!("CARGO_TARGET_TMPDIR")).join(format!("cli-{name}-{}", std::process::id()));
    if dir.exists() {
        fs::remove_dir_all(&dir).unwrap();
    }
    fs::create_dir_all(&dir).unwrap();
    dir
}

fn path(path: &Path) -> &str {
    path.to_str().unwrap()
}

fn stdout(output: &Output) -> String {
    String::from_utf8_lossy(&output.stdout).into_owned()
}

fn stderr(output: &Output) -> String {
    String::from_utf8_lossy(&output.stderr).into_owned()
}

#[test]
fn help_and_version_exit_zero() {
    for flag in ["--help", "-h"] {
        let output = lina(&[flag]);
        assert_eq!(output.status.code(), Some(0), "{flag}");
        let text = stdout(&output);
        assert!(text.contains("run"), "{text}");
        assert!(text.contains("serve"), "{text}");
        assert!(text.contains("Exit codes"), "{text}");
    }
    for flag in ["--version", "-V"] {
        let output = lina(&[flag]);
        assert_eq!(output.status.code(), Some(0), "{flag}");
        let text = stdout(&output);
        assert!(text.contains(env!("CARGO_PKG_VERSION")), "{text}");
    }
    assert_eq!(lina(&["run", "--help"]).status.code(), Some(0));
    assert_eq!(lina(&["help", "check"]).status.code(), Some(0));
}

#[test]
fn other_commands_print_their_help() {
    for command in [
        "test",
        "fmt",
        "eval",
        "stream-plan",
        "analyze",
        "parse",
        "parse-cst",
        "lower",
        "fetch",
    ] {
        for args in [
            &[command, "--help"][..],
            &[command, "-h"],
            &["help", command],
        ] {
            let output = lina(args);
            assert_eq!(output.status.code(), Some(0), "{args:?}");
            let text = stdout(&output);
            assert!(
                text.starts_with(&format!("usage: lina {command}")),
                "{args:?}: {text}"
            );
        }
    }
}

#[test]
fn unknown_flags_are_usage_errors() {
    for args in [
        &["run", "--no-such-flag", "1"][..],
        &["check", "--no-such-flag", "a.lina"],
        &["run", "-i", "no-equals-sign", "1"],
        &["run"],
        // A flag after the file must not be ignored: `fmt` would format.
        &["fmt", "a.lina", "--no-such-flag"],
        &["fmt", "a.lina", "b.lina"],
        &["fmt"],
        &["analyze", "a.lina", "--no-such-flag"],
        &["test", "--no-such-flag"],
        &["test", "--tag"],
        &["parse", "--no-such-flag", "a.lina"],
        &["parse-cst"],
        &["lower", "a.lina", "b.lina"],
        &["no-such-command"],
        &[],
    ] {
        let output = lina(args);
        assert_eq!(output.status.code(), Some(2), "{args:?}");
        assert!(stderr(&output).starts_with("error[LI002]"), "{args:?}");
    }
    for command in ["fmt", "analyze", "parse", "parse-cst", "lower"] {
        let output = lina(&[command, "no-such-file.lina"]);
        assert_eq!(output.status.code(), Some(3), "{command}");
        assert!(stderr(&output).starts_with("error[LI001]"), "{command}");
    }
    let output = lina(&["run", "--diagnostics=json", "--no-such-flag", "1"]);
    assert_eq!(output.status.code(), Some(2));
    let json: serde_json::Value = serde_json::from_str(stderr(&output).trim()).unwrap();
    assert_eq!(json["code"], "LI002");
}

#[test]
fn host_errors_carry_their_codes() {
    let dir = scratch("host-codes");
    let script = "%lina 0.1\n---\n1";
    let first_line = |output: &Output| stderr(output).lines().next().unwrap_or("").to_owned();
    // LI003: an input that cannot be read.
    let missing = format!("payload={}", path(&dir.join("missing.json")));
    let output = lina(&["run", "-i", &missing, "payload"]);
    assert_eq!(output.status.code(), Some(3), "{output:?}");
    assert!(
        first_line(&output).starts_with("error[LI003]: cannot read"),
        "{output:?}"
    );
    // LI004: an output that cannot be written.
    let out = path(&dir.join("no-such-dir").join("out.json")).to_owned();
    let output = lina(&["run", "-o", &out, script]);
    assert_eq!(output.status.code(), Some(3), "{output:?}");
    assert!(
        first_line(&output).starts_with("error[LI004]: cannot write"),
        "{output:?}"
    );
    // LI005: a properties file that is missing, or cannot be parsed.
    let properties = dir.join("bad.properties");
    fs::write(&properties, "region = \\u12").unwrap();
    for file in [dir.join("missing.properties"), properties] {
        let output = lina(&["run", "--properties", path(&file), script]);
        assert_eq!(output.status.code(), Some(3), "{output:?}");
        assert!(
            first_line(&output).starts_with("error[LI005]: cannot read"),
            "{output:?}"
        );
    }
    // LI091: an option that cannot be used, a usage error on the command line.
    let output = lina(&["run", "--time-zone", "Mars/Olympus", script]);
    assert_eq!(output.status.code(), Some(2), "{output:?}");
    assert_eq!(
        first_line(&output),
        "error[LI091]: unknown time zone `Mars/Olympus`"
    );
}

#[test]
fn run_reads_standard_input() {
    let output = lina_with_stdin(
        &[
            "run",
            "-i",
            "payload=-",
            "output application/json indent=false --- payload.a",
        ],
        br#"{"a": [1, 2]}"#,
    );
    assert_eq!(output.status.code(), Some(0), "{}", stderr(&output));
    assert_eq!(stdout(&output), "[1,2]");

    let output = lina_with_stdin(
        &[
            "run",
            "--stdin-format",
            "csv",
            "-i",
            "payload=-",
            "output application/json indent=false --- payload.name",
        ],
        b"name\nada\n",
    );
    assert_eq!(output.status.code(), Some(0), "{}", stderr(&output));
    assert_eq!(stdout(&output), r#"["ada"]"#);
}

#[test]
fn run_reads_inputs_params_and_writes_a_file() {
    let dir = scratch("run-flags");
    fs::write(dir.join("payload.json"), r#"{"n": 2}"#).unwrap();
    fs::write(
        dir.join("script.lina"),
        "%lina 0.1\noutput application/json indent=false\n---\n[payload.n, params.k, extra.x]",
    )
    .unwrap();
    let out = dir.join("out.json");
    let output = lina(&[
        "run",
        "-f",
        path(&dir.join("script.lina")),
        "-i",
        &format!("payload={}", path(&dir.join("payload.json"))),
        "--literal-input",
        r#"extra={"x": true}"#,
        "-p",
        "k=v",
        "-o",
        path(&out),
    ]);
    assert_eq!(output.status.code(), Some(0), "{}", stderr(&output));
    assert_eq!(fs::read_to_string(&out).unwrap(), r#"[2,"v",true]"#);
}

#[test]
fn exit_codes_follow_the_contract() {
    let dir = scratch("exit-codes");
    // 1: a runtime error.
    let output = lina(&["run", "%lina 0.1\n---\n\"x\" as Number"]);
    assert_eq!(output.status.code(), Some(1), "{}", stderr(&output));
    assert!(stderr(&output).starts_with("error[LR002]"));
    // 3: an input that cannot be read, or cannot be parsed.
    let output = lina(&["run", "-i", "payload=/no/such/file.json", "payload"]);
    assert_eq!(output.status.code(), Some(3));
    fs::write(dir.join("bad.json"), "{").unwrap();
    let input = format!("payload={}", path(&dir.join("bad.json")));
    let output = lina(&["run", "-i", &input, "payload"]);
    assert_eq!(output.status.code(), Some(3));
    // 4: a syntax error, reported with the file and position.
    fs::write(dir.join("broken.lina"), "%lina 0.1\n---\n{a: }").unwrap();
    let output = lina(&[
        "run",
        "--diagnostics=json",
        "-f",
        path(&dir.join("broken.lina")),
    ]);
    assert_eq!(output.status.code(), Some(4));
    let json: serde_json::Value = serde_json::from_str(stderr(&output).trim()).unwrap();
    assert_eq!(json["code"], "LP001");
    assert_eq!(json["line"], 3);
    assert_eq!(json["column"], 5);
    assert!(json["file"].as_str().unwrap().ends_with("broken.lina"));
    assert!(json.get("help").is_some());
}

#[test]
fn run_streams_large_output_and_holds_back_small_failures() {
    let dir = scratch("streamed-output");
    let script =
        "%lina 0.1\noutput application/json\n---\nto(1, 100000) map {id: $, name: \"item $($)\"}";
    let output = lina(&["run", script]);
    assert!(output.status.success(), "{}", stderr(&output));
    assert!(output.stdout.len() > 2 * 1024 * 1024);
    let file = dir.join("out.json");
    let to_file = lina(&["run", "-o", path(&file), script]);
    assert!(to_file.status.success(), "{}", stderr(&to_file));
    assert_eq!(fs::read(&file).unwrap(), output.stdout);
    let items: serde_json::Value = serde_json::from_slice(&output.stdout).unwrap();
    assert_eq!(items.as_array().map(Vec::len), Some(100000));
    // A small output that fails part way writes nothing.
    let failed = lina(&[
        "run",
        "%lina 0.1\noutput application/json\n---\n[1, 2, (x) -> x]",
    ]);
    assert!(!failed.status.success());
    assert!(failed.stdout.is_empty(), "{}", stdout(&failed));
}

#[test]
fn run_applies_limits() {
    let output = lina(&[
        "run",
        "--max-depth",
        "20",
        "var f = (n) -> if (n == 0) 0 else f(n - 1) + 1 --- f(100)",
    ]);
    assert_eq!(output.status.code(), Some(1));
    assert!(stderr(&output).contains("LR010"), "{}", stderr(&output));
    let output = lina(&["run", "--max-steps", "5", "to(1, 100) map $ + 1"]);
    assert!(stderr(&output).contains("LR010"), "{}", stderr(&output));
    let output = lina(&[
        "run",
        "--timeout",
        "50ms",
        "var f = (n) -> if (n == 0) 0 else f(n - 1) + f(n - 1) --- f(60)",
    ]);
    assert_eq!(output.status.code(), Some(1));
    assert!(stderr(&output).contains("LR011"), "{}", stderr(&output));
}

#[test]
fn size_limits_cover_literals_and_concatenation() {
    let limited = |flag: &str, value: &str, script: &str| {
        let output = lina(&["run", flag, value, script]);
        assert_eq!(output.status.code(), Some(1), "{script}");
        assert!(stderr(&output).contains("LR010"), "{}", stderr(&output));
    };
    limited("--max-string-size", "10", "\"abcdef\" ++ \"ghijkl\"");
    limited(
        "--max-string-size",
        "10",
        "(\"abcdef\" ++ \"gh\") ++ \"ijkl\"",
    );
    limited("--max-items", "3", "[1, 2, 3, 4, 5]");
    limited("--max-items", "3", "[1, 2] ++ [3, 4]");
    limited("--max-items", "3", "{a: 1, b: 2} ++ {c: 3, d: 4}");
    limited("--max-items", "3", "{a: 1, b: 2, c: 3, d: 4}");
    let output = lina(&["run", "--max-items", "3", "[1, 2] ++ [3]"]);
    assert_eq!(output.status.code(), Some(0), "{}", stderr(&output));
}

#[test]
fn writing_shared_structure_stops_at_the_time_limit() {
    // The result shares its parts, so it is small in memory and
    // exponentially large as text.
    for output in [
        "application/json",
        "application/yaml",
        "application/xml",
        "application/lina",
    ] {
        let started = std::time::Instant::now();
        let script = format!(
            "output {output}\n---\n{{ root: to(0, 60) reduce ((item, acc = {{}}) -> {{ a: acc, b: acc }}) }}"
        );
        let output = lina(&["run", "--timeout", "500ms", &script]);
        assert_eq!(output.status.code(), Some(1), "{}", stderr(&output));
        assert!(stderr(&output).contains("LR011"), "{}", stderr(&output));
        assert!(started.elapsed() < std::time::Duration::from_secs(10));
    }
}

#[test]
fn wait_stops_at_the_time_limit() {
    let started = std::time::Instant::now();
    let output = lina(&[
        "run",
        "--timeout",
        "200ms",
        "import * from lina::Runtime\n---\n\"x\" wait 5000",
    ]);
    assert_eq!(output.status.code(), Some(1));
    assert!(stderr(&output).contains("LR011"), "{}", stderr(&output));
    assert!(started.elapsed() < std::time::Duration::from_secs(4));
}

#[test]
fn check_compiles_without_running() {
    let dir = scratch("check");
    fs::write(dir.join("good.lina"), "%lina 0.1\n---\npayload.a").unwrap();
    fs::write(dir.join("bad.lina"), "%lina 0.1\n---\n{a: }").unwrap();
    let output = lina(&["check", path(&dir.join("good.lina"))]);
    assert_eq!(output.status.code(), Some(0), "{}", stderr(&output));
    let output = lina(&[
        "check",
        path(&dir.join("good.lina")),
        path(&dir.join("bad.lina")),
    ]);
    assert_eq!(output.status.code(), Some(4));
    assert!(
        stderr(&output).contains("bad.lina:3:5"),
        "{}",
        stderr(&output)
    );
    let output = lina(&["check", path(&dir.join("missing.lina"))]);
    assert_eq!(output.status.code(), Some(3));
}

#[test]
fn unit_runs_lina_test_scripts_with_coverage() {
    let dir = scratch("unit");
    fs::create_dir_all(dir.join("acme")).unwrap();
    fs::write(
        dir.join("acme/Fees.lina"),
        "%lina 0.1\nexport var fee = (amount) ->\n  if (amount > 100)\n    amount / 50\n  else\n    sizeOf([amount])\n",
    )
    .unwrap();
    fs::write(
        dir.join("fees.test.lina"),
        "%lina 0.1\nimport t from \"lina::Test\"\nimport fees from \"./acme/Fees.lina\"\n---\n{\n  big: t.test(\"big fee\", () -> t.assertEquals(fees.fee(500), 10)),\n  failing: [t.test(\"wrong\", () -> t.assertEquals(fees.fee(1000), 1))]\n}\n",
    )
    .unwrap();
    let lcov = dir.join("out.lcov");
    let junit = dir.join("junit.xml");
    let output = lina(&[
        "unit",
        "--lcov",
        path(&lcov),
        "--junit",
        path(&junit),
        path(&dir),
    ]);
    let out = String::from_utf8_lossy(&output.stdout);
    assert_eq!(output.status.code(), Some(1), "{out}");
    assert!(
        out.contains("> wrong: assertion failed: expected 1 but got 20"),
        "{out}"
    );
    assert!(
        out.contains("2 tests in 1 file: 1 passed, 1 failed"),
        "{out}"
    );
    // The else branch never ran.
    assert!(out.contains("not run: 6"), "{out}");
    let lcov = fs::read_to_string(&lcov).unwrap();
    assert!(lcov.contains("Fees.lina\nDA:3,2\n"), "{lcov}");
    assert!(lcov.contains("DA:6,0\n"), "{lcov}");
    let junit = fs::read_to_string(&junit).unwrap();
    assert!(junit.contains("tests=\"2\" failures=\"1\""), "{junit}");

    fs::write(
        dir.join("passing.test.lina"),
        "%lina 0.1\nimport t from \"lina::Test\"\n---\nt.test(\"ok\", () -> t.assert(true))\n",
    )
    .unwrap();
    let output = lina(&["unit", path(&dir.join("passing.test.lina"))]);
    assert_eq!(
        output.status.code(),
        Some(0),
        "{}",
        String::from_utf8_lossy(&output.stdout)
    );
}

#[test]
fn unit_runs_each_test_script_once() {
    let dir = scratch("unit-once");
    fs::write(
        dir.join("one.test.lina"),
        "%lina 0.1\nimport t from \"lina::Test\"\n---\nt.test(\"ok\", () -> t.assert(true))\n",
    )
    .unwrap();
    // A link back to the directory itself, which a search must not follow
    // forever.
    #[cfg(unix)]
    std::os::unix::fs::symlink(&dir, dir.join("again")).unwrap();
    let output = lina(&[
        "unit",
        path(&dir),
        path(&dir.join("one.test.lina")),
        path(&dir),
    ]);
    assert_eq!(output.status.code(), Some(0), "{}", stdout(&output));
    assert!(
        stdout(&output).contains("1 test in 1 file: 1 passed, 0 failed"),
        "{}",
        stdout(&output)
    );
}

#[test]
fn check_json_reports_warnings_without_failing() {
    let dir = scratch("check-json-warnings");
    let script = dir.join("warning.lina");
    fs::write(&script, "%lina 0.1\n---\n'word' * 2").unwrap();
    let output = lina(&["check", "--diagnostics=json", path(&script)]);
    assert!(output.status.success());
    assert!(output.stdout.is_empty());
    let warning: serde_json::Value = serde_json::from_slice(&output.stderr).unwrap();
    assert_eq!(warning["severity"], "warning");
    assert_eq!(warning["code"], "LC017");
    assert_eq!(warning["file"], path(&script));
    assert_eq!(warning["line"], 3);
    assert_eq!(warning["column"], 1);
    fs::remove_dir_all(dir).unwrap();
}

#[test]
fn check_writes_a_sarif_log() {
    let dir = scratch("check-sarif");
    fs::write(dir.join("good.lina"), "%lina 0.1\n---\npayload.a").unwrap();
    fs::write(dir.join("bad.lina"), "%lina 0.1\n---\n{a: }").unwrap();
    let output = lina(&[
        "check",
        "--diagnostics=sarif",
        path(&dir.join("good.lina")),
        path(&dir.join("bad.lina")),
    ]);
    assert_eq!(output.status.code(), Some(4));
    let log: serde_json::Value = serde_json::from_slice(&output.stdout).unwrap();
    assert_eq!(log["version"], "2.1.0");
    let results = log["runs"][0]["results"].as_array().unwrap();
    assert_eq!(results.len(), 1, "{log}");
    assert_eq!(results[0]["ruleId"], "LP001");
    let location = &results[0]["locations"][0]["physicalLocation"];
    assert!(
        location["artifactLocation"]["uri"]
            .as_str()
            .unwrap()
            .ends_with("bad.lina"),
        "{log}"
    );
    assert_eq!(location["region"]["startLine"], 3);
    // Usage errors come as SARIF too.
    let output = lina(&["check", "--diagnostics", "sarif", "--no-such-flag"]);
    assert_eq!(output.status.code(), Some(2));
    let log: serde_json::Value = serde_json::from_slice(&output.stderr).unwrap();
    assert_eq!(log["runs"][0]["results"][0]["ruleId"], "LI002");
}

#[test]
#[allow(clippy::result_large_err)]
fn embedding_guide_example_runs() -> Result<(), lina::Error> {
    use lina::{Engine, Inputs, Limits, RunOptions};
    use std::time::Duration;

    let engine = Engine::new();
    let script = engine.compile(
        "%lina 0.1\noutput application/json indent=false\n---\n{ name: upper(payload.name) }",
    )?;

    let options = RunOptions {
        limits: Limits {
            timeout: Some(Duration::from_secs(5)),
            ..Limits::default()
        },
        ..RunOptions::default()
    };
    let output = script.run(
        Inputs::new().payload_bytes(br#"{"name": "Ada"}"#, "application/json"),
        &options,
    )?;
    assert_eq!(output.bytes, br#"{"name":"ADA"}"#);
    assert_eq!(output.mime, "application/json");
    Ok(())
}

#[test]
fn repl_reads_entries_from_a_pipe() {
    let dir = scratch("repl");
    fs::write(dir.join("in.json"), r#"{"n": 2}"#).unwrap();
    let script = format!(
        "output application/json\nvar f = (x) ->\n  x * 10\n:input payload {}\nf(payload.n)\n:type payload\n1 +\n:quit\n",
        path(&dir.join("in.json"))
    );
    let output = lina_with_stdin(&["repl"], script.as_bytes());
    // An entry failed (`1 +`), so the piped session exits 1.
    assert_eq!(output.status.code(), Some(1));
    let stdout = String::from_utf8_lossy(&output.stdout);
    assert_eq!(stdout, "20\n{n: Number}\n");
    assert!(String::from_utf8_lossy(&output.stderr).contains("LP001"));
    let output = lina_with_stdin(&["repl"], b"1 + 1\n");
    assert!(output.status.success(), "{output:?}");
}

#[test]
fn repl_stops_at_a_line_it_cannot_read() {
    // The second line is not UTF-8: the session ends there as an input
    // error, and the entries after it do not run.
    let output = lina_with_stdin(&["repl"], b"1 + 1\n\"\xff\"\n2 + 2\n");
    assert_eq!(output.status.code(), Some(3), "{output:?}");
    assert_eq!(stdout(&output), "2\n");
    assert!(stderr(&output).contains("LI003"), "{}", stderr(&output));
}

#[test]
fn lina_path_adds_module_roots() {
    let dir = scratch("lina-path");
    let modules = dir.join("modules");
    fs::create_dir_all(modules.join("lib")).unwrap();
    fs::write(
        modules.join("lib/Greet.lina"),
        "%lina 0.1\nexport var hi = (n) -> \"hi \" ++ n\n",
    )
    .unwrap();
    let script = dir.join("s.lina");
    fs::write(
        &script,
        "%lina 0.1\nimport hi from lib::Greet\noutput application/json\n---\nhi(\"x\")",
    )
    .unwrap();
    let run = |lina_path: Option<&Path>, options: &[&str]| {
        let mut command = Command::new(env!("CARGO_BIN_EXE_lina"));
        command.args(["run", "-f", path(&script)]).args(options);
        match lina_path {
            Some(dir) => command.env("LINA_PATH", dir),
            None => command.env_remove("LINA_PATH"),
        };
        command.output().unwrap()
    };
    let output = run(Some(&modules), &[]);
    assert!(output.status.success(), "{}", stderr(&output));
    assert_eq!(stdout(&output), "\"hi x\"");
    assert!(!run(None, &[]).status.success());

    // Untrusted runs use the same explicit roots even when LINA_PATH is set.
    let restricted = run(Some(&modules), &["--untrusted"]);
    assert_eq!(restricted.status.code(), Some(4), "{restricted:?}");
    let granted = run(None, &["--untrusted", "--path", path(&modules)]);
    assert!(granted.status.success(), "{}", stderr(&granted));
    assert_eq!(granted.stdout, output.stdout);
}

#[test]
fn run_watch_reruns_on_change() {
    let dir = scratch("watch");
    let script = dir.join("s.lina");
    fs::write(&script, "%lina 0.1\noutput application/json\n---\n1").unwrap();
    let child = Command::new(env!("CARGO_BIN_EXE_lina"))
        .args(["run", "--watch", "--watch-runs", "2", "-f", path(&script)])
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    // Change the script once the first run has had time to finish.
    std::thread::sleep(std::time::Duration::from_millis(1500));
    fs::write(&script, "%lina 0.1\noutput application/json\n---\n12345").unwrap();
    let output = child.wait_with_output().unwrap();
    assert!(output.status.success(), "{output:?}");
    assert_eq!(String::from_utf8_lossy(&output.stdout), "1\n12345\n");
    assert!(String::from_utf8_lossy(&output.stderr).contains("[watch] run 1 finished"));
    let refused = lina(&["run", "--watch", "-f", path(&script), "-i", "payload=-"]);
    assert_eq!(refused.status.code(), Some(2));
    // Script text on the command line has nothing to watch.
    let refused = lina(&["run", "-w", "1"]);
    assert_eq!(refused.status.code(), Some(2), "{refused:?}");
    assert!(String::from_utf8_lossy(&refused.stderr).contains("--watch needs"));
}

#[test]
fn run_watch_reruns_on_a_change_during_a_run() {
    let dir = scratch("watch-during");
    let script = dir.join("s.lina");
    let input = dir.join("in.json");
    fs::write(&input, "1").unwrap();
    // The run takes 1.5 s, and the input changes half a second into it.
    fs::write(
        &script,
        "%lina 0.1\nimport * from lina::Runtime\noutput application/json\n---\npayload wait 1500",
    )
    .unwrap();
    let mut child = Command::new(env!("CARGO_BIN_EXE_lina"))
        .args(["run", "--watch", "--watch-runs", "2", "--trace"])
        .args([
            "-f",
            path(&script),
            "-i",
            &format!("payload={}", path(&input)),
        ])
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    std::thread::sleep(std::time::Duration::from_millis(500));
    fs::write(&input, "2").unwrap();
    // Nothing changes after that: the second run must start by itself.
    let started = std::time::Instant::now();
    while child.try_wait().unwrap().is_none() {
        if started.elapsed() > std::time::Duration::from_secs(30) {
            child.kill().unwrap();
            panic!("the change during the first run started no second run");
        }
        std::thread::sleep(std::time::Duration::from_millis(100));
    }
    let output = child.wait_with_output().unwrap();
    assert!(output.status.success(), "{output:?}");
    assert_eq!(stdout(&output), "1\n2\n");
    // `--trace` has no effect with `--watch`.
    assert!(
        !stderr(&output).contains("\"event\""),
        "{}",
        stderr(&output)
    );
}

#[test]
fn analyze_exits_4_on_compile_and_type_errors() {
    let dir = scratch("analyze");
    let broken = dir.join("broken.lina");
    fs::write(&broken, "output application/json\n---\n{a: nope}").unwrap();
    assert_eq!(lina(&["analyze", path(&broken)]).status.code(), Some(4));
    let typed = dir.join("typed.lina");
    fs::write(&typed, "var n: Number = \"x\"\n---\nn").unwrap();
    assert_eq!(lina(&["analyze", path(&typed)]).status.code(), Some(4));
    let fine = dir.join("fine.lina");
    fs::write(&fine, "---\n1").unwrap();
    let output = lina(&["analyze", path(&fine)]);
    assert_eq!(output.status.code(), Some(0), "{output:?}");
}

#[test]
fn help_lists_fetch_and_help_takes_help() {
    let output = lina(&["--help"]);
    assert!(String::from_utf8_lossy(&output.stdout).contains("  fetch "));
    let output = lina(&["help", "--help"]);
    assert_eq!(output.status.code(), Some(0), "{output:?}");
    assert!(String::from_utf8_lossy(&output.stdout).contains("Usage: lina"));
    let output = lina(&["fetch", "--bogus"]);
    assert_eq!(output.status.code(), Some(2));
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(
        stderr.contains("error[LI002]: unknown flag `--bogus`"),
        "{stderr}"
    );
}

/// The JSON objects of stderr's lines; every line must be one.
fn json_lines(text: &str) -> Vec<serde_json::Value> {
    text.lines()
        .map(|line| serde_json::from_str(line).unwrap_or_else(|error| panic!("{error}: {line:?}")))
        .collect()
}

#[test]
fn run_traces_phases_as_json_lines() {
    let dir = scratch("trace");
    let script = dir.join("double.lina");
    fs::write(
        &script,
        "%lina 0.1\noutput application/json indent=false\nvar f = (n) -> if (n <= 0) 0 else f(n - 1) + 1\n---\n{ d: payload.a map ($ * 2), r: f(20) }",
    )
    .unwrap();
    let payload = dir.join("payload.json");
    fs::write(&payload, r#"{"a": [1, 2]}"#).unwrap();
    let output = lina(&[
        "run",
        "--trace",
        "-f",
        path(&script),
        "-i",
        &format!("payload={}", path(&payload)),
    ]);
    assert_eq!(output.status.code(), Some(0), "{}", stderr(&output));
    assert_eq!(stdout(&output), r#"{"d":[2,4],"r":20}"#);
    let events = json_lines(&stderr(&output));
    let phases: Vec<&str> = events
        .iter()
        .filter(|event| event["event"] == "phase")
        .map(|event| {
            assert!(event["ms"].as_f64().is_some_and(|ms| ms >= 0.0), "{event}");
            event["phase"].as_str().unwrap()
        })
        .collect();
    assert_eq!(
        phases,
        ["parse", "check", "compile", "read", "eval", "write"]
    );
    let stats = events.last().unwrap();
    assert_eq!(stats["event"], "stats", "{stats}");
    assert_eq!(stats["ok"], true);
    assert!(stats["steps"].as_u64().unwrap() > 20, "{stats}");
    assert!(stats["peak_depth"].as_u64().unwrap() > 20, "{stats}");
    assert!(stats["allocations"].as_u64().unwrap() > 0, "{stats}");
    assert!(
        stats["allocated_bytes"].as_u64().unwrap() >= stats["allocations"].as_u64().unwrap(),
        "{stats}"
    );

    // Without --trace, stderr stays empty.
    let quiet = lina(&[
        "run",
        "-f",
        path(&script),
        "-i",
        &format!("payload={}", path(&payload)),
    ]);
    assert_eq!(stderr(&quiet), "");

    // A compile error still ends with the stats line, before the diagnostic.
    let broken = lina(&["run", "--trace", "--diagnostics", "json", "payload."]);
    assert_eq!(broken.status.code(), Some(4));
    let events = json_lines(&stderr(&broken));
    assert!(
        events
            .iter()
            .any(|event| event["event"] == "stats" && event["ok"] == false)
    );
}

#[test]
fn privileges_gate_what_scripts_ask_of_the_host() {
    let env = "%lina 0.1\nimport * from lina::System\noutput application/json\n---\nenvVar(\"LINA_CLI_TEST_UNSET\")";
    let props =
        "%lina 0.1\nimport * from lina::Runtime\noutput application/json\n---\nsizeOf(props())";
    let eval = "%lina 0.1\nimport * from lina::Runtime\noutput application/json\n---\neval(\"main.lina\", {\"main.lina\": \"1 + 1\"}).success";
    let denied = |output: &Output, privilege: &str| {
        assert_eq!(output.status.code(), Some(1), "{}", stderr(output));
        assert!(
            stderr(output).contains(&format!(
                "this run does not have the privilege `{privilege}`"
            )),
            "{}",
            stderr(output)
        );
    };
    // By default: no environment, but properties and scripts.
    denied(&lina(&["run", env]), "Environment");
    assert_eq!(stdout(&lina(&["run", props])), "0");
    assert_eq!(stdout(&lina(&["run", eval])), "true");
    // `--privileges` grants exactly what it lists.
    let granted = lina(&["run", "--privileges", "Environment", env]);
    assert_eq!(stdout(&granted), "null", "{}", stderr(&granted));
    denied(
        &lina(&["run", "--privileges", "Environment", props]),
        "Properties",
    );
    denied(
        &lina(&["run", "--privileges=Resource,Properties", eval]),
        "Execution",
    );
    // `--untrusted` grants nothing.
    denied(&lina(&["run", "--untrusted", props]), "Properties");
}

#[test]
fn json_diagnostics_carry_the_data_path() {
    let output = lina(&[
        "run",
        "--diagnostics",
        "json",
        "--literal-input",
        r#"payload={"rows": [{"id": 1}, {"id": nope}]}"#,
        "%lina 0.1\ninput payload application/json\noutput application/json\n---\npayload",
    ]);
    assert_ne!(output.status.code(), Some(0));
    let events = json_lines(&stderr(&output));
    let error = events
        .iter()
        .find(|event| event["severity"] == "error")
        .unwrap_or_else(|| panic!("{events:?}"));
    assert_eq!(error["data_path"], "payload.rows[1].id", "{error}");

    // Errors raised by expressions have none.
    let output = lina(&["run", "--diagnostics", "json", "1 + true"]);
    let events = json_lines(&stderr(&output));
    assert_eq!(events[0]["data_path"], serde_json::Value::Null);
}

#[test]
fn run_logs_as_json_lines() {
    let script = "%lina 0.1\noutput application/json indent=false\n---\nlog(\"seen\", {a: [1, 2]}) ++ {b: log(\"x\")}";
    let output = lina(&["run", "--log-format", "json", script]);
    assert_eq!(output.status.code(), Some(0), "{}", stderr(&output));
    assert_eq!(stdout(&output), r#"{"a":[1,2],"b":"x"}"#);
    let events = json_lines(&stderr(&output));
    assert_eq!(events.len(), 2, "{events:?}");
    assert_eq!(events[0]["event"], "log");
    assert_eq!(events[0]["level"], "info");
    assert_eq!(events[0]["prefix"], "seen");
    assert_eq!(events[0]["value"], serde_json::json!({"a": [1, 2]}));
    assert_eq!(events[1]["prefix"], "");
    assert_eq!(events[1]["value"], "x");

    // The default is the plain text form.
    let text = lina(&["run", "%lina 0.1\n---\nlog(\"seen\", 1)"]);
    assert_eq!(stderr(&text), "seen - 1\n");
}

fn lina_in(dir: &Path, args: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_lina"))
        .args(args)
        .current_dir(dir)
        .output()
        .unwrap()
}

/// A script named without a directory (`main.lina`) is confined to the
/// current directory like `./main.lina`: imports and schemas outside it
/// are refused, and the refused file's contents are never printed.
#[test]
fn imports_and_schemas_stay_inside_for_a_bare_script_name() {
    let root = scratch("sandbox-bare-name");
    let work = root.join("work");
    fs::create_dir_all(work.join("sub")).unwrap();
    fs::write(root.join("secret.lina"), "TOPSECRET contents\n").unwrap();
    fs::write(root.join("secret.json"), "{\"title\": \"TOPSECRET\"}").unwrap();
    let secret = root.join("secret.lina");
    let scripts = [
        (
            "abs.lina",
            format!("import x from \"{}\"\n---\n1\n", path(&secret)),
        ),
        (
            "rel.lina",
            "import x from \"../secret.lina\"\n---\n1\n".to_owned(),
        ),
        (
            "schema.lina",
            "schema S from \"../secret.json\" format application/json\n---\n1\n".to_owned(),
        ),
    ];
    for (name, text) in &scripts {
        fs::write(work.join(name), text).unwrap();
    }
    let absolute = |name: &str| work.join(name).to_str().unwrap().to_owned();
    for (name, _) in &scripts {
        let dotted = format!("./{name}");
        let full = absolute(name);
        let runs: Vec<Vec<&str>> = vec![
            vec!["run", "-f", name],
            vec!["run", "-f", &dotted],
            vec!["run", "-f", &full],
            vec!["check", name],
            vec!["run", "--untrusted", "-f", name],
            vec!["run", "--path", ".", "-f", name],
            vec!["run", "--path", "sub", "-f", name],
        ];
        for args in runs {
            let output = lina_in(&work, &args);
            let err = stderr(&output);
            assert_eq!(output.status.code(), Some(4), "{args:?}: {err}");
            assert!(
                err.contains("LC011") || err.contains("LC020"),
                "{args:?}: {err}"
            );
            assert!(err.contains("outside"), "{args:?}: {err}");
            assert!(!err.contains("TOPSECRET"), "{args:?}: {err}");
            assert!(!stdout(&output).contains("TOPSECRET"), "{args:?}");
        }
    }
    // Allowed files next to the script still load.
    fs::write(work.join("ok.lina"), "export var y = 2\n").unwrap();
    fs::write(work.join("n.json"), "{\"type\": \"number\"}").unwrap();
    fs::write(
        work.join("good.lina"),
        "import * from \"./ok.lina\"\nschema N from \"n.json\" format application/json\n---\n(y as N) + 1\n",
    )
    .unwrap();
    let output = lina_in(&work, &["run", "-f", "good.lina"]);
    assert_eq!(stdout(&output).trim(), "3", "{}", stderr(&output));
}

/// Long flat expressions, which the parser builds in loops, nest in the
/// tree as deeply as they are long. Just under the depth limit they run;
/// past it they are a syntax error. No script aborts the process.
#[test]
fn long_flat_expressions_never_overflow_the_stack() {
    let dir = scratch("long-flat-expressions");
    let nested = |open: &str, close: &str, count: usize| {
        let mut text = "1".to_owned();
        for _ in 0..count {
            text = format!("{open}{text}{close}");
        }
        text
    };
    type Build = Box<dyn Fn(usize) -> String>;
    let kinds: Vec<(&str, Build)> = vec![
        ("plus", Box::new(|n| vec!["1"; n].join(" + "))),
        ("and", Box::new(|n| vec!["true"; n].join(" && "))),
        ("concat", Box::new(|n| vec!["\"a\""; n].join(" ++ "))),
        (
            "select",
            Box::new(|n| format!("{{a: 1}}{}", ".a".repeat(n))),
        ),
        (
            "call",
            Box::new(|n| format!("((x) -> x){}", "(1)".repeat(n))),
        ),
        ("map", Box::new(|n| format!("[1]{}", " map $".repeat(n)))),
        (
            "else-if",
            Box::new(|n| {
                let branches: String = (0..n).map(|i| format!("if (false) {i} else ")).collect();
                format!("{branches}0")
            }),
        ),
        ("interpolation", Box::new(move |n| nested("\"$(", ")\"", n))),
        ("template", Box::new(move |n| nested("`${", "}`", n))),
    ];
    for (name, build) in &kinds {
        for (count, fits) in [(1900, true), (20_000, false)] {
            let file = dir.join(format!("{name}-{count}.lina"));
            fs::write(&file, format!("---\n{}\n", build(count))).unwrap();
            let file = path(&file);
            for args in [
                vec!["run", "-f", file],
                vec!["run", "--untrusted", "-f", file],
                vec!["check", file],
            ] {
                let output = lina(&args);
                let code = output.status.code();
                let err = stderr(&output);
                assert!(!err.contains("overflow"), "{name} {count} {args:?}: {err}");
                if fits {
                    // Selecting from a Number or calling one fails when it
                    // runs; nothing else does.
                    assert!(
                        matches!(code, Some(0 | 1)),
                        "{name} {count} {args:?}: {err}"
                    );
                } else {
                    assert_eq!(code, Some(4), "{name} {count} {args:?}: {err}");
                    assert!(err.contains("LP001"), "{name} {count} {args:?}: {err}");
                    assert!(err.contains("nested too deeply"), "{name} {count}: {err}");
                }
            }
            let output = lina(&["fmt", "--check", file]);
            assert!(
                matches!(output.status.code(), Some(0 | 1 | 4)),
                "fmt {name} {count}: {}",
                stderr(&output)
            );
        }
    }
}

/// `fmt`, `parse` and `lower` report a syntax error as `check` does, with
/// the file's location and exit code 4; `fmt --check` exits 1 only for a
/// valid script that is not formatted.
#[test]
fn syntax_errors_in_fmt_parse_and_lower_name_the_file_and_exit_4() {
    let dir = scratch("fmt-syntax-errors");
    let broken = dir.join("broken.lina");
    fs::write(&broken, "{a:\n").unwrap();
    let file = path(&broken);
    for args in [
        vec!["fmt", file],
        vec!["fmt", file, "--check"],
        vec!["parse", file],
        vec!["lower", file],
    ] {
        let output = lina(&args);
        let err = stderr(&output);
        assert_eq!(output.status.code(), Some(4), "{args:?}: {err}");
        assert!(err.starts_with("error[LP001]: "), "{args:?}: {err}");
        assert!(err.contains(&format!("{file}:2:1")), "{args:?}: {err}");
        assert!(!err.contains("E100"), "{args:?}: {err}");
    }
    assert_eq!(fs::read_to_string(&broken).unwrap(), "{a:\n");
    let unformatted = dir.join("unformatted.lina");
    fs::write(&unformatted, "{a:1} // keep\n").unwrap();
    let output = lina(&["fmt", path(&unformatted), "--check"]);
    assert_eq!(output.status.code(), Some(1), "{}", stderr(&output));
    let output = lina(&["fmt", path(&unformatted)]);
    assert_eq!(output.status.code(), Some(0), "{}", stderr(&output));
    assert_eq!(
        fs::read_to_string(&unformatted).unwrap(),
        "{ a: 1 } // keep\n"
    );
    let output = lina(&["fmt", path(&unformatted), "--check"]);
    assert_eq!(output.status.code(), Some(0), "{}", stderr(&output));
}

/// A byte order mark at the start is ignored; invisible characters are
/// named by code point; a header on one line ends at `---`; lines that
/// continue no declaration get a message that says so.
#[test]
fn header_lines_and_invisible_characters_get_clear_handling() {
    let dir = scratch("header-lines");
    let run_file = |name: &str, text: &[u8]| {
        let file = dir.join(name);
        fs::write(&file, text).unwrap();
        lina(&["run", "-f", path(&file)])
    };
    let output = run_file(
        "bom.lina",
        b"\xef\xbb\xbfoutput application/json\n---\n[1]\n",
    );
    assert_eq!(output.status.code(), Some(0), "{}", stderr(&output));
    let output = run_file("bom-error.lina", b"\xef\xbb\xbf---\n1 +\n");
    assert!(
        stderr(&output).contains("bom-error.lina:3:1"),
        "{}",
        stderr(&output)
    );
    let output = run_file("feed.lina", b"---\n1 \x0c+ 2\n");
    let err = stderr(&output);
    assert!(err.contains("unexpected character U+000C"), "{err}");
    assert!(err.contains("1 \u{240c}+ 2"), "{err}");
    assert!(!err.contains('\x0c'), "{err}");

    for (script, out) in [
        ("output application/json --- |2024-01-01|", "\"2024-01-01\""),
        (
            "output application/json --- [|P1D|, 4 / 2]",
            "[\n  \"P1D\",\n  2\n]",
        ),
    ] {
        let output = lina(&["run", script]);
        assert_eq!(stdout(&output), out, "{script}: {}", stderr(&output));
    }

    let cases: &[(&str, &str, &str)] = &[
        (
            "var x = 1\nx + 1\n",
            "expected a declaration or `---`",
            ":2:1",
        ),
        (
            "---\ndo {\n  var a = 1\n  a\n}\n",
            "in the `do` block",
            ":4:3",
        ),
        (
            "input payload: Array<{ a: String }>\n  format application/csv\n---\npayload\n",
            "the `format` of an `input` must be on the line where its type ends",
            ":2:3",
        ),
        (
            "output application/csv\n  separator=\";\"\n---\n[]\n",
            "the properties of a format must be on the line of the format",
            ":2:3",
        ),
        (
            "type T = Number\n  | String\n---\n1\n",
            "a type continues on the next line only after a `|` or `&`",
            ":2:3",
        ),
        (
            "ns h\n  http://example.com/h\n---\n1\n",
            "the URI of an `ns` declaration must be on its line",
            ":1:1",
        ),
    ];
    for (index, (text, message, location)) in cases.iter().enumerate() {
        let output = run_file(&format!("case{index}.lina"), text.as_bytes());
        let err = stderr(&output);
        assert_eq!(output.status.code(), Some(4), "{text}: {err}");
        assert!(err.contains(message), "{text}: {err}");
        assert!(err.contains(location), "{text}: {err}");
        assert!(!err.contains("regex"), "{text}: {err}");
    }
}

#[test]
fn check_reports_header_format_errors() {
    let dir = scratch("header-formats");
    for (header, message) in [
        (
            "output application/foo",
            "unknown content type `application/foo`",
        ),
        (
            "output application/json indnt=false",
            "unknown writer property `indnt` for JSON",
        ),
        (
            "output application/json indent=7",
            "the writer property `indent`: expected a Boolean",
        ),
        ("output", "`output` needs a format"),
        (
            "input payload application/json bar=1",
            "unknown reader property `bar` for JSON",
        ),
        (
            "output application/json skipNullOn=\"bogus\"",
            "`bogus` is not a valid value for the writer property `skipNullOn`",
        ),
        (
            "output application/xml onInvalidChar=\"bogus\"",
            "`bogus` is not a valid value for the writer property `onInvalidChar`",
        ),
        (
            "output application/yaml deferred=true",
            "unknown writer property `deferred` for YAML",
        ),
        (
            "output text/plain deferred=true",
            "unknown writer property `deferred`",
        ),
    ] {
        let script = dir.join("s.lina");
        fs::write(&script, format!("%lina 0.1\n{header}\n---\n1\n")).unwrap();
        let output = lina(&["check", path(&script)]);
        assert_eq!(output.status.code(), Some(4), "{header}");
        let text = format!("{}{}", stdout(&output), stderr(&output));
        assert!(
            text.contains("LC002") && text.contains(message),
            "{header}: {text}"
        );
        // A run reports the problem before it evaluates anything.
        fs::write(
            &script,
            format!("%lina 0.1\n{header}\n---\nlog(\"evaluated\", 1)\n"),
        )
        .unwrap();
        let output = lina(&["run", "-f", path(&script)]);
        assert_eq!(output.status.code(), Some(4), "{header}");
        assert!(!stderr(&output).contains("evaluated"), "{header}");
    }
    // NDJSON takes `streaming` and `deferred` as the other streaming
    // formats do.
    let script = dir.join("s.lina");
    fs::write(
        &script,
        "%lina 0.1\ninput payload application/x-ndjson streaming=true\noutput application/x-ndjson deferred=true\n---\npayload map $\n",
    )
    .unwrap();
    let output = lina(&["check", path(&script)]);
    assert_eq!(output.status.code(), Some(0), "{}", stderr(&output));
    // … and they make the run stream.
    let payload = dir.join("p.ndjson");
    fs::write(&payload, "{\"a\":1}\n{\"a\":2}\n").unwrap();
    let input = format!("payload={}", path(&payload));
    let output = lina(&["run", "--trace", "-f", path(&script), "-i", &input]);
    assert_eq!(stdout(&output), "{\"a\":1}\n{\"a\":2}\n");
    assert!(
        stderr(&output).contains("\"streamed\":true"),
        "{}",
        stderr(&output)
    );
}

#[test]
fn conversions_that_would_lose_data_fail() {
    // A character the encoding lacks, a partial number and a day the month
    // does not have are runtime errors, never `?`, `1.5` or a clamped day.
    for script in [
        "\"5 €\" as Binary { encoding: \"ISO-8859-1\" }",
        "\"1.5.5\" as Number { format: \"#.#\" }",
        "\"31.02.2024\" as Date { format: \"dd.MM.yyyy\" }",
    ] {
        let output = lina(&["run", &format!("%lina 0.1\n---\n{script}")]);
        assert_eq!(
            output.status.code(),
            Some(1),
            "{script}: {}",
            stderr(&output)
        );
        assert!(
            stderr(&output).starts_with("error[LR002]"),
            "{}",
            stderr(&output)
        );
    }
}

#[test]
fn unit_exits_3_without_test_scripts() {
    let dir = scratch("unit-empty");
    let output = lina(&["unit", path(&dir)]);
    assert_eq!(output.status.code(), Some(3), "{output:?}");
    let output = lina(&["unit", path(&dir.join("missing"))]);
    assert_eq!(output.status.code(), Some(3), "{output:?}");
}

#[test]
fn an_input_given_twice_or_named_params_is_a_usage_error() {
    let dir = scratch("input-names");
    let input = dir.join("in.json");
    fs::write(&input, "1").unwrap();
    let payload = format!("payload={}", path(&input));
    for args in [
        vec!["run", "-i", &payload, "-li", "payload=2", "payload"],
        vec!["run", "-i", &payload, "-i", &payload, "payload"],
        vec!["run", "-li", "params={\"a\": 1}", "params"],
    ] {
        let output = lina(&args);
        assert_eq!(output.status.code(), Some(2), "{args:?}: {output:?}");
        assert!(stderr(&output).contains("LI002"), "{}", stderr(&output));
    }
    let script = dir.join("s.lina");
    fs::write(&script, "%lina 0.1\n---\nvars").unwrap();
    let output = lina(&[
        "eval",
        path(&script),
        "--input",
        "vars=1",
        "--input",
        "vars=2",
    ]);
    assert_eq!(output.status.code(), Some(2), "{output:?}");
    let output = lina(&[
        "eval",
        path(&script),
        "--payload",
        "1",
        "--payload-file",
        path(&input),
    ]);
    assert_eq!(output.status.code(), Some(2), "{output:?}");
}

#[test]
fn eval_accepts_negative_scientific_notation() {
    let dir = scratch("scientific-notation");
    let file = dir.join("number.lina");
    fs::write(&file, "output application/json\n---\npayload").unwrap();
    let result = lina(&["eval", path(&file), "--payload", "-0.1e-4"]);
    assert_eq!(result.status.code(), Some(0), "{result:?}");
    assert_eq!(stdout(&result).trim(), "-0.1e-4");
}

#[test]
fn eval_reports_the_first_bad_input_in_argument_order() {
    let dir = scratch("input-order");
    let script = dir.join("order.lina");
    fs::write(
        &script,
        "input flag application/json\ninput meta application/json\n---\n[flag, meta]",
    )
    .unwrap();
    let missing = format!("flag={}", path(&dir.join("missing.json")));
    for (first, second, message) in [
        (
            ["--input-file", missing.as_str()],
            ["--input", "meta=oops"],
            "missing.json",
        ),
        (
            ["--input", "meta=oops"],
            ["--input-file", missing.as_str()],
            "a literal input is always JSON",
        ),
    ] {
        let output = lina(&[
            "eval",
            path(&script),
            first[0],
            first[1],
            second[0],
            second[1],
        ]);
        assert_eq!(output.status.code(), Some(3), "{output:?}");
        assert!(stderr(&output).contains(message), "{output:?}");
    }
}

#[test]
fn literal_inputs_are_always_json() {
    let dir = scratch("literal-json");
    let script = dir.join("q.lina");
    fs::write(
        &script,
        "input payload application/csv\noutput application/json indent=false\n---\npayload map ($.qty as Number) * 2",
    )
    .unwrap();
    // JSON for an input declared as CSV is read as JSON, not as a CSV
    // header with no rows.
    let output = lina(&[
        "run",
        "-f",
        path(&script),
        "-li",
        r#"payload=[{"id":1,"qty":5}]"#,
    ]);
    assert_eq!(
        String::from_utf8_lossy(&output.stdout),
        "[10]",
        "{output:?}"
    );
    let output = lina(&["eval", path(&script), "--payload", r#"[{"qty":"2"}]"#]);
    assert_eq!(
        String::from_utf8_lossy(&output.stdout).trim(),
        "[4]",
        "{output:?}"
    );
    // Text that is not JSON is an input error, not an empty result.
    let output = lina(&["eval", path(&script), "--payload", "id,qty\n1,5"]);
    assert_eq!(output.status.code(), Some(3), "{output:?}");
    assert!(String::from_utf8_lossy(&output.stderr).contains("a literal input is always JSON"));
    let output = lina(&["run", "-f", path(&script), "-li", "payload=id,qty"]);
    assert_eq!(output.status.code(), Some(3), "{output:?}");
}

#[test]
fn a_closed_standard_output_is_an_output_error_not_a_panic() {
    let dir = scratch("closed-stdout");
    let script = dir.join("big.lina");
    // `lina parse` prints far more than a pipe holds, so it writes after
    // the reader has gone.
    let body: Vec<String> = (0..5000).map(|i| format!("  f{i}: {i} + 1")).collect();
    fs::write(
        &script,
        format!("%lina 0.1\n---\n{{\n{}\n}}\n", body.join(",\n")),
    )
    .unwrap();
    let mut child = Command::new(env!("CARGO_BIN_EXE_lina"))
        .args(["parse", path(&script)])
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    drop(child.stdout.take());
    let output = child.wait_with_output().unwrap();
    assert_eq!(output.status.code(), Some(3), "{}", stderr(&output));
    assert!(stderr(&output).contains("LI004"), "{}", stderr(&output));
    assert!(!stderr(&output).contains("panicked"), "{}", stderr(&output));
}

#[cfg(unix)]
#[test]
fn fmt_exits_3_when_it_cannot_write_the_file() {
    use std::os::unix::fs::PermissionsExt as _;
    let dir = scratch("fmt-read-only");
    let script = dir.join("s.lina");
    fs::write(&script, "%lina 0.1\n---\n1+2\n").unwrap();
    fs::set_permissions(&script, fs::Permissions::from_mode(0o444)).unwrap();
    // Root writes read-only files; nothing to test then.
    if fs::OpenOptions::new().append(true).open(&script).is_ok() {
        return;
    }
    let output = lina(&["fmt", path(&script)]);
    assert_eq!(output.status.code(), Some(3), "{output:?}");
    assert!(stderr(&output).contains("LI004"), "{}", stderr(&output));
}

/// `--timeout` covers compiling: a script whose type check takes long
/// (one call between two deep chains of object types) stops at the
/// deadline with `LR011` instead of compiling for many seconds.
#[test]
fn run_timeout_bounds_compiling() {
    let dir = scratch("compile-timeout");
    let mut script = String::from(
        "%lina 0.1\ntype T0 = {a: Number, b: String}\ntype U0 = {a: Number, b: String}\n",
    );
    for level in 1..=30 {
        let below = level - 1;
        script.push_str(&format!("type T{level} = {{l: T{below}, r: T{below}}}\n"));
        script.push_str(&format!("type U{level} = {{l: U{below}, r: U{below}}}\n"));
    }
    script.push_str("var f = (x: T30) -> 1\nvar g = (y: U30) -> f(y)\n---\n1\n");
    let file = dir.join("types.lina");
    fs::write(&file, script).unwrap();
    let started = std::time::Instant::now();
    let output = lina(&["run", "--timeout", "500ms", "-f", path(&file)]);
    let err = stderr(&output);
    assert_eq!(output.status.code(), Some(1), "{err}");
    assert!(err.contains("LR011"), "{err}");
    assert!(started.elapsed() < std::time::Duration::from_secs(10));
}
