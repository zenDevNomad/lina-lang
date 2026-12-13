//! The hand-written cases of the binary and schema-driven formats (flat
//! file, Excel, Avro, Protobuf), in `tests/formats`.
//!
//! A case directory holds `script.lina`, its inputs (every other file, named
//! up to the first dot, as in `tests/corpus`), resources the script names in a
//! `resources/` directory, and `expected.out` (the exact output) or
//! `expected.err` (text the first error line must contain). Each case runs
//! as `lina run --path <case> -f script.lina -i name=file …` in its
//! directory, and again with `--stream`, which must give the same result.
//! `LINA_UPDATE_FORMATS=1` rewrites the expected files from the current
//! output; review the diff before committing it.

use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

const RESERVED: &[&str] = &["script.lina", "expected.out", "expected.err", "README.md"];

fn cases_dir() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../tests/formats")
}

/// Whether the format of an area is built in.
fn enabled(area: &str) -> bool {
    let features = [
        ("excel", cfg!(feature = "xlsx")),
        ("avro", cfg!(feature = "avro")),
        ("protobuf", cfg!(feature = "protobuf")),
    ];
    features
        .iter()
        .find(|(name, _)| *name == area)
        .is_none_or(|(_, on)| *on)
}

fn run(case: &Path, stream: bool) -> (bool, Vec<u8>, String) {
    let mut inputs: Vec<PathBuf> = fs::read_dir(case)
        .unwrap()
        .map(|entry| entry.unwrap().path())
        .filter(|path| path.is_file())
        .filter(|path| {
            let name = path.file_name().unwrap().to_str().unwrap();
            !RESERVED.contains(&name)
        })
        .collect();
    inputs.sort();
    let mut command = Command::new(env!("CARGO_BIN_EXE_lina"));
    command
        .current_dir(case)
        .args(["run", "--path", ".", "-f", "script.lina"])
        .env("TZ", "UTC");
    if stream {
        command.arg("--stream");
    }
    for input in &inputs {
        let file = input.file_name().unwrap().to_str().unwrap();
        let name = file.split('.').next().unwrap();
        command.arg("-i").arg(format!("{name}={file}"));
    }
    let output = command.output().unwrap();
    let stderr = String::from_utf8_lossy(&output.stderr);
    let first = stderr
        .lines()
        .find(|line| !line.trim().is_empty())
        .unwrap_or_default()
        .to_owned();
    (output.status.success(), output.stdout, first)
}

#[test]
fn format_cases() {
    let update = std::env::var_os("LINA_UPDATE_FORMATS").is_some();
    let mut failures = Vec::new();
    let mut count = 0;
    let mut areas: Vec<PathBuf> = fs::read_dir(cases_dir())
        .unwrap()
        .map(|entry| entry.unwrap().path())
        .filter(|path| path.is_dir())
        .collect();
    areas.sort();
    for area in areas {
        let area_name = area.file_name().unwrap().to_str().unwrap().to_owned();
        if !enabled(&area_name) {
            continue;
        }
        let mut cases: Vec<PathBuf> = fs::read_dir(&area)
            .unwrap()
            .map(|entry| entry.unwrap().path())
            .filter(|path| path.join("script.lina").is_file())
            .collect();
        cases.sort();
        for case in cases {
            count += 1;
            let label = format!(
                "{area_name}/{}",
                case.file_name().unwrap().to_str().unwrap()
            );
            let (ok, stdout, error) = run(&case, false);
            if update {
                let _ = fs::remove_file(case.join("expected.out"));
                let _ = fs::remove_file(case.join("expected.err"));
                if ok {
                    fs::write(case.join("expected.out"), &stdout).unwrap();
                } else {
                    fs::write(case.join("expected.err"), format!("{error}\n")).unwrap();
                }
                continue;
            }
            if let Ok(expected) = fs::read(case.join("expected.out")) {
                if !ok {
                    failures.push(format!("{label}: failed with `{error}`"));
                } else if stdout != expected {
                    failures.push(format!(
                        "{label}: output differs\n--- expected\n{}\n--- actual\n{}",
                        String::from_utf8_lossy(&expected),
                        String::from_utf8_lossy(&stdout)
                    ));
                }
            } else if let Ok(expected) = fs::read_to_string(case.join("expected.err")) {
                let expected = expected.trim();
                if ok {
                    failures.push(format!(
                        "{label}: succeeded, but should fail with `{expected}`"
                    ));
                } else if !error.contains(expected) {
                    failures.push(format!(
                        "{label}: failed with `{error}`, expected `{expected}`"
                    ));
                }
            } else {
                failures.push(format!("{label}: no expected.out or expected.err"));
                continue;
            }
            let (stream_ok, stream_out, stream_error) = run(&case, true);
            if (stream_ok, &stream_out) != (ok, &stdout) && !(!ok && !stream_ok) {
                failures.push(format!(
                    "{label}: --stream gives a different result (`{stream_error}`)\n{}",
                    String::from_utf8_lossy(&stream_out)
                ));
            }
        }
    }
    assert!(count > 0, "no cases in {}", cases_dir().display());
    assert!(failures.is_empty(), "{}", failures.join("\n\n"));
}
