//! Runs the format fixture suite under `tests/fixtures`.
//!
//! Each case reads its input with the MIME type and properties of
//! the script's `input payload …` directive (or the MIME type Lina derives
//! from the extension), writes the value with the `output …` directive, and
//! compares the bytes with `expected.out`. A case with `expected.err` must
//! fail in the reader or the writer.
//!
//! Set `LINA_FIXTURES` to a comma-separated list of substrings to run only
//! matching cases, for example `LINA_FIXTURES=json/,csv/quote`.
//! Most cases use `in.<ext>` and `expected.out`. Run with
//! `LINA_UPDATE_FIXTURES=1` to refresh output files and review the diff.
//! The large stress cases use the builders in `support/`. Their expected
//! outputs are checked even when updating the other fixtures.

#[path = "support/expected.rs"]
mod expected;
#[path = "support/inputs.rs"]
mod inputs;

use std::fs;
use std::path::Path;

use lina_formats::{Properties, input_schema, read_input, resolve_mime, write};
use lina_value::{Object, Value};

struct Directive {
    mime: String,
    props: Properties,
}

struct Script {
    input: Option<Directive>,
    output: Directive,
}

fn parse_directive(rest: &str) -> Result<Directive, String> {
    let rest = rest.trim();
    let (mime, props) = match rest.find(char::is_whitespace) {
        Some(index) => (&rest[..index], &rest[index..]),
        None => (rest, ""),
    };
    let props = Properties::parse(props).map_err(|error| format!("bad properties: {error}"))?;
    Ok(Directive {
        mime: mime.to_owned(),
        props,
    })
}

fn parse_script(text: &str) -> Result<Script, String> {
    let (header, body) = text
        .split_once("\n---")
        .or_else(|| text.split_once("---"))
        .ok_or("script has no `---`")?;
    if body.trim() != "payload" {
        return Err(format!(
            "script body must be `payload`, found {:?}",
            body.trim()
        ));
    }
    let mut input = None;
    let mut output = None;
    for line in header.lines() {
        let line = line.trim();
        if line.is_empty() || line.starts_with("%lina") {
            continue;
        }
        if let Some(rest) = line.strip_prefix("input payload ") {
            input = Some(parse_directive(rest)?);
        } else if let Some(rest) = line.strip_prefix("output ") {
            output = Some(parse_directive(rest)?);
        } else {
            return Err(format!("unsupported header line {line:?}"));
        }
    }
    Ok(Script {
        input,
        output: output.ok_or("script has no output directive")?,
    })
}

fn mime_for_extension(extension: &str) -> Option<&'static str> {
    Some(match extension {
        "json" => "application/json",
        "xml" => "application/xml",
        "csv" => "application/csv",
        "yaml" | "yml" => "application/yaml",
        "txt" => "text/plain",
        "bin" => "application/octet-stream",
        "properties" => "text/x-java-properties",
        "urlencoded" => "application/x-www-form-urlencoded",
        "multipart" => "multipart/form-data",
        "lina" => "application/lina",
        _ => return None,
    })
}

enum Outcome {
    Pass,
    Fail(String),
}

fn run_case(root: &Path, name: &str) -> Result<Outcome, String> {
    let dir = root.join(name);
    let script_text = fs::read_to_string(dir.join("script.lina")).map_err(|e| e.to_string())?;
    let script = parse_script(&script_text)?;
    let (extension, bytes) = inputs::read(root, name).map_err(|e| e.to_string())?;
    let input = match script.input {
        Some(input) => input,
        None => Directive {
            mime: mime_for_extension(&extension)
                .ok_or_else(|| format!("no MIME type for extension {extension:?}"))?
                .to_owned(),
            props: Properties::new(),
        },
    };

    let generated = expected::output(name);
    let can_update = generated.is_none() && std::env::var_os("LINA_UPDATE_FIXTURES").is_some();
    let expected_out = if dir.join("expected.err").is_file() {
        None
    } else if let Some(output) = generated {
        Some(output)
    } else {
        Some(fs::read(dir.join("expected.out")).map_err(|e| format!("expected.out: {e}"))?)
    };

    let written = read_input(&input.mime, &bytes, &input.props)
        .map_err(|error| format!("read error: {error}"))
        .and_then(|value| {
            let value = if resolve_mime(&script.output.mime)
                .is_some_and(|info| info.mime == "application/lina")
            {
                with_input_schema(value, &input)?
            } else {
                value
            };
            write(&value, &script.output.mime, &script.output.props)
                .map_err(|error| format!("write error: {error}"))
        });
    Ok(match (written, expected_out) {
        (Err(_), None) => Outcome::Pass,
        (Err(error), Some(_)) => Outcome::Fail(error),
        (Ok(bytes), None) => {
            Outcome::Fail(format!("expected an error, got {:?}", preview(&bytes, 0)))
        }
        (Ok(bytes), Some(expected)) if bytes == expected => Outcome::Pass,
        // The properties writer starts with a comment holding the current
        // date; compare from the second line on.
        (Ok(bytes), Some(expected))
            if writes_properties(&script.output.mime)
                && bytes.starts_with(b"#")
                && expected.starts_with(b"#")
                && after_first_line(&bytes) == after_first_line(&expected) =>
        {
            Outcome::Pass
        }
        (Ok(bytes), Some(_)) if can_update => {
            fs::write(dir.join("expected.out"), &bytes).map_err(|e| e.to_string())?;
            Outcome::Pass
        }
        (Ok(bytes), Some(expected)) => {
            let offset = bytes
                .iter()
                .zip(&expected)
                .position(|(actual, wanted)| actual != wanted)
                .unwrap_or(bytes.len().min(expected.len()));
            Outcome::Fail(format!(
                "first difference at byte {offset}\nexpected ({} bytes) {:?}\n  actual ({} bytes) {:?}",
                expected.len(),
                preview(&expected, offset),
                bytes.len(),
                preview(&bytes, offset)
            ))
        }
    })
}

/// The literal writer includes the input schema, followed by any metadata
/// that the value adds to it.
fn with_input_schema(value: Value, input: &Directive) -> Result<Value, String> {
    let schema = input_schema(&input.mime, &input.props).map_err(|e| e.to_string())?;
    let mut entries = schema.into_entries();
    if let Some(own) = value.metadata() {
        for (key, item) in own.iter() {
            if !entries
                .iter()
                .any(|(existing, _)| existing.name == key.name)
            {
                entries.push((key.clone(), item.clone()));
            }
        }
    }
    Ok(value.with_metadata(Object::from_entries(entries)))
}

fn writes_properties(mime: &str) -> bool {
    resolve_mime(mime).is_some_and(|info| info.mime == "text/x-java-properties")
}

fn after_first_line(bytes: &[u8]) -> &[u8] {
    match bytes.iter().position(|byte| *byte == b'\n') {
        Some(index) => &bytes[index + 1..],
        None => &[],
    }
}

fn preview(bytes: &[u8], offset: usize) -> std::borrow::Cow<'_, str> {
    let start = offset.saturating_sub(40);
    String::from_utf8_lossy(&bytes[start..bytes.len().min(offset + 120)])
}

#[test]
fn format_fixtures() {
    let filters: Vec<String> = std::env::var("LINA_FIXTURES")
        .map(|value| value.split(',').map(str::to_owned).collect())
        .unwrap_or_default();
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures");
    let mut total = 0usize;
    let mut failures = Vec::new();
    let mut per_format: std::collections::BTreeMap<String, (usize, usize)> = Default::default();
    for name in inputs::cases(&root).expect("list format fixtures") {
        if !filters.is_empty() && !filters.iter().any(|filter| name.contains(filter.as_str())) {
            continue;
        }
        total += 1;
        let format = name.split('/').next().unwrap_or("").to_owned();
        let counts = per_format.entry(format).or_default();
        counts.0 += 1;
        let outcome = std::panic::catch_unwind(|| run_case(&root, &name))
            .unwrap_or_else(|_| Ok(Outcome::Fail("panicked".into())));
        match outcome {
            Ok(Outcome::Pass) => counts.1 += 1,
            Ok(Outcome::Fail(message)) => failures.push(format!("{name}: {message}")),
            Err(message) => failures.push(format!("{name}: invalid case: {message}")),
        }
    }
    for (format, (count, passed)) in &per_format {
        eprintln!("{format:>12}: {passed}/{count} pass");
    }
    eprintln!("{:>12}: {}/{} pass", "total", total - failures.len(), total);
    assert!(total > 0, "no format fixtures matched {filters:?}");
    if !failures.is_empty() {
        for failure in &failures {
            eprintln!("\nFAIL {failure}");
        }
        panic!("{} of {} fixture cases failed", failures.len(), total);
    }
}
