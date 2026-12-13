//! The Lina fixtures in `tests/conformance/eval`: every
//! `<name>.lina` runs on its payload, `<name>.payload.<ext>` (`json`,
//! `csv`, `xml`, `properties` or `urlencoded`, read in the format the
//! extension names), and must print `<name>.expected.json` or fail as
//! `<name>.expected.err` says: its first line is the error code, and each
//! further line is text the message, the help or the data path
//! (`data path: payload[1].qty`) contains. Outputs are compared without
//! whitespace, so key order and the exact text of numbers count.

use std::fs;
use std::path::PathBuf;

use lina::{Engine, Inputs, RunOptions};

fn fixtures_dir() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../tests/conformance/eval")
}

/// JSON text without the whitespace between tokens.
fn compact(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut in_string = false;
    let mut escaped = false;
    for ch in text.chars() {
        if in_string {
            out.push(ch);
            match ch {
                _ if escaped => escaped = false,
                '\\' => escaped = true,
                '"' => in_string = false,
                _ => {}
            }
        } else if ch == '"' {
            in_string = true;
            out.push(ch);
        } else if !ch.is_whitespace() {
            out.push(ch);
        }
    }
    out
}

#[test]
fn eval_fixtures() {
    let mut bases: Vec<PathBuf> = fs::read_dir(fixtures_dir())
        .unwrap()
        .filter_map(|entry| {
            let path = entry.ok()?.path();
            (path.extension()? == "lina").then(|| path.with_extension(""))
        })
        .collect();
    bases.sort();
    assert!(!bases.is_empty());

    let engine = Engine::new();
    let mut failures = Vec::new();
    for base in &bases {
        let script = engine.compile_file(&base.with_extension("lina")).unwrap();
        let (payload, mime) = payload_of(base);
        let output = script.run(
            Inputs::new().payload_bytes(&payload, mime),
            &RunOptions::default(),
        );
        let error_file = base.with_extension("expected.err");
        if error_file.exists() {
            let expected = fs::read_to_string(&error_file).unwrap();
            let mut lines = expected.lines();
            let code = lines.next().unwrap_or_default().trim();
            match output {
                Ok(output) => failures.push(format!(
                    "{}: expected {code}, got {}",
                    base.display(),
                    String::from_utf8_lossy(&output.bytes)
                )),
                Err(error) => {
                    let shown = format!(
                        "{}\nhelp: {}\ndata path: {}",
                        error.message,
                        error.help.as_deref().unwrap_or_default(),
                        error.data_path.as_deref().unwrap_or_default()
                    );
                    if error.code != code {
                        failures.push(format!(
                            "{}: expected {code}, got {}: {shown}",
                            base.display(),
                            error.code
                        ));
                    }
                    for line in lines.map(str::trim).filter(|line| !line.is_empty()) {
                        if !shown.contains(line) {
                            failures
                                .push(format!("{}: expected `{line}` in\n{shown}", base.display()));
                        }
                    }
                }
            }
            continue;
        }
        let expected = fs::read_to_string(base.with_extension("expected.json")).unwrap();
        match output {
            Ok(output) => {
                let actual = String::from_utf8(output.bytes).unwrap();
                if compact(&actual) != compact(&expected) {
                    failures.push(format!(
                        "{}\n  expected: {}\n  actual:   {}",
                        base.display(),
                        compact(&expected),
                        compact(&actual)
                    ));
                }
            }
            Err(error) => failures.push(format!("{}: {error}", base.display())),
        }
    }
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}

/// The payload of a fixture and the media type its extension names.
fn payload_of(base: &std::path::Path) -> (Vec<u8>, &'static str) {
    for (extension, mime) in [
        ("json", "application/json"),
        ("csv", "application/csv"),
        ("xml", "application/xml"),
        ("properties", "text/x-java-properties"),
        ("urlencoded", "application/x-www-form-urlencoded"),
    ] {
        let path = base.with_extension(format!("payload.{extension}"));
        if let Ok(bytes) = fs::read(&path) {
            return (bytes, mime);
        }
    }
    panic!("{}: no payload", base.display());
}
