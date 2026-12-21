#![no_main]

//! Reads arbitrary bytes with a text format reader, writes the value back
//! with the same format, and reads and writes that output once more. What
//! a writer writes, its reader must read, and the second round must give
//! the bytes of the first: a writer's output is already in the form it
//! writes, so any change in the second round is data the pair loses or
//! alters. Plain text follows the explicit single-BOM rule below.
//! Inputs a reader rejects, and values a writer cannot write in
//! its format, are skipped. The first byte selects the format and a set of
//! properties for it (the defaults, separators, quoting, indentation and
//! XML's encodings), the same for the reader and the writer.

use libfuzzer_sys::fuzz_target;
use lina_formats::{FormatError, ProgressWatch, Properties, read, write};
use std::sync::Arc;

/// A CSV header can have just one column while the first data record
/// sets the writer's width to thousands. Enforce the round-trip budget
/// while padding subsequent rows, before allocating the entire output.
struct OutputLimit(usize);

impl ProgressWatch for OutputLimit {
    fn check(&self, len: usize) -> lina_formats::Result<()> {
        if len > self.0 {
            return Err(FormatError::new("round-trip output budget exceeded"));
        }
        Ok(())
    }
}

// The order of the `formats` target, so that both share their seeds.
const MIMES: &[&str] = &[
    "application/json",
    "application/xml",
    "application/csv",
    "application/yaml",
    "text/plain",
    "application/x-www-form-urlencoded",
    "text/x-java-properties",
    "application/x-ndjson",
];

/// The reader and writer properties of variant `variant` of `mime`; the
/// first is the defaults. Both sides of a variant agree, so that what the
/// writer writes is what the reader expects. CSV fills short records out
/// to the header with empty fields, by default up to a million, so a small
/// input can take seconds under the fuzzer; a low limit keeps it on other
/// cases.
fn properties(mime: &str, variant: usize) -> (Properties, Properties) {
    let both = |pairs: &[(&str, &str)]| {
        let mut reader = Properties::new();
        let mut writer = Properties::new();
        for (name, value) in pairs {
            reader = reader.with(*name, *value);
            writer = writer.with(*name, *value);
        }
        (reader, writer)
    };
    let (reader, writer) = match (mime, variant % 4) {
        ("application/csv", 1) => both(&[("separator", ";")]),
        ("application/csv", 2) => {
            let (reader, writer) = both(&[("separator", "\t"), ("quote", "'")]);
            (reader, writer.with("quoteValues", true))
        }
        ("application/csv", 3) => {
            let (reader, writer) = (Properties::new().with("header", false), Properties::new());
            (
                reader,
                writer.with("header", false).with("lineSeparator", "\r\n"),
            )
        }
        ("application/xml", 1) => (Properties::new(), Properties::new().with("indent", false)),
        ("application/xml", 2) => (
            Properties::new(),
            Properties::new()
                .with("escapeGT", true)
                .with("encoding", "ISO-8859-1"),
        ),
        ("application/xml", 3) => (
            Properties::new(),
            Properties::new()
                .with("indent", false)
                .with("encoding", "UTF-16"),
        ),
        ("application/json", 1) => (Properties::new(), Properties::new().with("indent", false)),
        // JSON, NDJSON and YAML are read as UTF-8 only (formats.md 5.1.6),
        // so their writers' other encodings do not read back.
        _ => (Properties::new(), Properties::new()),
    };
    if mime == "application/csv" {
        (reader.with("maxFilledFields", 10_000), writer)
    } else {
        (reader, writer)
    }
}

fuzz_target!(|data: &[u8]| {
    let Some((selector, bytes)) = data.split_first() else {
        return;
    };
    let mime = MIMES[*selector as usize % MIMES.len()];
    let (reading, mut properties) = properties(mime, *selector as usize / MIMES.len());
    let Ok(value) = read(mime, bytes, &reading) else {
        return;
    };
    let limit = 16 * bytes.len() + (1 << 20);
    if mime == "application/csv" {
        properties.set_watch(Arc::new(OutputLimit(limit)));
    }
    let Ok(first) = write(&value, mime, &properties) else {
        return;
    };
    // CSV fills every record out to the columns of the first, so a short
    // input can write megabytes; reading and writing them once more only
    // runs the fuzzer into its timeout.
    if first.len() > limit {
        return;
    }
    let again = match read(mime, &first, &reading) {
        Ok(again) => again,
        Err(error) => panic!(
            "{mime}: the writer's output does not read back: {error}\nread: {value:?}\nwritten: {:?}",
            String::from_utf8_lossy(&first)
        ),
    };
    let second = match write(&again, mime, &properties) {
        Ok(second) => second,
        Err(error) => panic!(
            "{mime}: what was read back does not write: {error}\nwritten: {:?}\nread back: {again:?}",
            String::from_utf8_lossy(&first)
        ),
    };
    if mime == "text/plain" {
        // Formats 5.1.6 and 5.6: no writer-added UTF-8 BOM, and exactly
        // one leading BOM consumed per read. An actual initial U+FEFF in
        // the string therefore becomes the next read's byte order mark.
        let text = value.as_str().unwrap();
        let reread = text.strip_prefix('\u{feff}').unwrap_or(text);
        assert_eq!(first, text.as_bytes());
        assert_eq!(again.as_str(), Some(reread));
        assert_eq!(second, reread.as_bytes());
        return;
    }
    assert!(
        first == second,
        "{mime}: the second round changed the output\nread: {value:?}\nfirst: {:?}\nread back: {again:?}\nsecond: {:?}",
        String::from_utf8_lossy(&first),
        String::from_utf8_lossy(&second)
    );
});
