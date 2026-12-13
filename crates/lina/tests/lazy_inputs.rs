//! Inputs are read in their formats when the script first uses them.

#![allow(clippy::result_large_err)]

use lina::{Engine, ErrorClass, Inputs, RunOptions};

const MALFORMED: &[u8] = b"{k: 1}";

fn run(source: &str, inputs: Inputs<'_>) -> Result<String, lina::Error> {
    let script = Engine::new().compile(source)?;
    let output = script.run(inputs, &RunOptions::default())?;
    Ok(String::from_utf8(output.bytes).unwrap())
}

fn malformed_vars() -> Inputs<'static> {
    Inputs::new()
        .payload_bytes(b"{\"a\": 1}", "application/json")
        .bytes("vars", MALFORMED, Some("application/json"))
}

#[test]
fn an_unused_malformed_input_is_never_read() {
    let output = run(
        "%lina 0.1\noutput application/json\n---\npayload.a",
        malformed_vars(),
    );
    assert_eq!(output.unwrap(), "1");
}

#[test]
fn a_used_malformed_input_fails_as_when_read_first() {
    let error = run(
        "%lina 0.1\noutput application/json\n---\nvars.k",
        malformed_vars(),
    )
    .expect_err("vars cannot be read");
    assert_eq!(error.kind, ErrorClass::Format);
    assert_eq!(error.code, "LR007");
    assert!(
        error
            .message
            .starts_with("cannot read the input `vars` as JSON: "),
        "{}",
        error.message
    );
    assert!(error.location.is_none());
}

#[test]
fn metadata_that_needs_no_parsing_is_available() {
    let output = run(
        "%lina 0.1\noutput application/json indent=false\n---\n[vars.^mediaType, vars.^encoding]",
        malformed_vars(),
    );
    assert_eq!(output.unwrap(), r#"["application/json","UTF-8"]"#);
}

#[test]
fn try_catches_an_input_that_cannot_be_read() {
    let output = run(
        "%lina 0.1\nimport try from lina::Runtime\noutput application/json indent=false\n---\ntry(() -> vars.k).error.kind",
        malformed_vars(),
    );
    assert_eq!(output.unwrap(), r#""InputReadFailed""#);
}

#[test]
fn read_inputs_reads_on_demand() {
    let script = Engine::new()
        .compile("%lina 0.1\noutput application/json\n---\npayload.a")
        .unwrap();
    let inputs = script
        .read_inputs(malformed_vars(), &RunOptions::default())
        .unwrap();
    assert!(inputs.contains("vars"));
    let value = script.evaluate(&inputs, &RunOptions::default()).unwrap();
    assert_eq!(value, lina::Value::from(1i64));
    assert_eq!(inputs.get("vars").unwrap().unwrap_err().code, "LR007");
    assert!(inputs.into_values().is_err());
}

#[test]
fn lina_inputs_with_a_declared_type_are_read_before_the_run() {
    let source = "%lina 0.1\ninput vars: { k: Number }\noutput application/json\n---\n1";
    let error = run(
        source,
        Inputs::new().bytes("vars", MALFORMED, Some("application/json")),
    )
    .expect_err("a typed input is checked first");
    assert_eq!(error.kind, ErrorClass::Format);
    assert_eq!(error.code, "LR007");
    let untyped = "%lina 0.1\noutput application/json\n---\n1";
    assert_eq!(
        run(
            untyped,
            Inputs::new().bytes("vars", MALFORMED, Some("application/json"))
        )
        .unwrap(),
        "1"
    );
}

/// An input given as an open file behaves as the same bytes would; a JSON
/// file is parsed from the stream unless the script reads `.^raw`.
#[test]
fn file_inputs_behave_as_their_bytes() {
    let dir = std::env::temp_dir().join(format!("lina-file-inputs-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let files: [(&str, &[u8]); 3] = [
        ("payload.json", b"{\"a\": 1.50, \"s\": \"x\xFFy\"}"),
        ("vars.json", MALFORMED),
        ("rows.csv", b"a,b\n1,2\n"),
    ];
    for (name, bytes) in files {
        std::fs::write(dir.join(name), bytes).unwrap();
    }
    let scripts = [
        "%lina 0.1\noutput application/json indent=false\n---\n[payload.a, payload.s]",
        "%lina 0.1\noutput application/json\n---\nvars.k",
        "%lina 0.1\noutput application/json indent=false\n---\n[vars.^mediaType, vars.^encoding, payload.^mediaType]",
        "%lina 0.1\nimport try from lina::Runtime\noutput application/json indent=false\n---\ntry(() -> vars.k).error.kind",
        "%lina 0.1\noutput application/json indent=false\n---\n[sizeOf(payload.^raw), payload.a, payload.a]",
        "%lina 0.1\noutput application/json indent=false\n---\nrows",
    ];
    let open = |name: &str| std::fs::File::open(dir.join(name)).unwrap();
    for source in scripts {
        let mut by_file = Inputs::new();
        let mut by_bytes = Inputs::new();
        for (name, bytes) in files {
            let (input, extension) = name.split_once('.').unwrap();
            let mime = lina::mime_for_extension(extension);
            by_file = by_file.file(input, open(name), mime);
            by_bytes = by_bytes.bytes(input, bytes, mime);
        }
        let from_file = run(source, by_file).map_err(|error| (error.code, error.message));
        let from_bytes = run(source, by_bytes).map_err(|error| (error.code, error.message));
        assert_eq!(from_file, from_bytes, "{source}");
    }
    std::fs::remove_dir_all(&dir).unwrap();
}
