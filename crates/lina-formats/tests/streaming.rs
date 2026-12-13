//! Record streaming: `read_records` must give the same items as reading
//! the whole input (`read_input`), and
//! `RecordWriter` the same bytes as `write` of the whole array.

use std::io::Read;

use lina_formats::{Properties, RecordWriter, read, read_input, read_records, write};
use lina_value::Value;

fn items(mime: &str, input: &[u8], props: &Properties) -> Vec<Value> {
    read_records(mime, input, props)
        .unwrap()
        .collect::<Result<Vec<_>, _>>()
        .unwrap()
}

fn record_bytes(mime: &str, props: &Properties, records: &[Value]) -> Vec<u8> {
    let mut writer = RecordWriter::new(mime, props, Vec::new()).unwrap();
    for record in records {
        writer.write(record).unwrap();
    }
    writer.finish().unwrap()
}

#[test]
fn json_records_match_the_whole_document() {
    let input = br#"[{"a": 1, "b": [1, {}]}, 2, "three", [] , null, {"x": 1.50e30}]"#;
    let whole = read_input("application/json", input, &Properties::new()).unwrap();
    let streamed = items("application/json", input, &Properties::new());
    assert_eq!(Value::array(streamed.clone()), whole);
    // Streamed numbers keep their text as the whole input's do.
    let text = |value: &Value| {
        value
            .as_object()
            .unwrap()
            .get("x")
            .unwrap()
            .as_number()
            .unwrap()
            .source_text()
            .map(str::to_owned)
    };
    assert_eq!(text(&streamed[5]), Some("1.50e30".to_owned()));
    assert_eq!(
        text(&whole.as_array().unwrap()[5]),
        Some("1.50e30".to_owned())
    );
}

#[test]
fn json_records_of_a_non_array_document() {
    let streamed = items("json", br#" {"a": 1} "#, &Properties::new());
    assert_eq!(streamed.len(), 1);
    assert_eq!(streamed[0].as_object().map(|object| object.len()), Some(1));
    // Text after the value is an error, as when the whole input is read.
    let mut trailing =
        read_records("json", &br#" {"a": 1} trailing"#[..], &Properties::new()).unwrap();
    assert!(trailing.next().unwrap().is_err());
}

#[test]
fn json_records_follow_the_reader_rules() {
    // Items of the root array are read strictly, as by `read`.
    let mut records = read_records(
        "json",
        &br#"[{"a": 1}, {"a": 1 "b": 2}, 3]"#[..],
        &Properties::new(),
    )
    .unwrap();
    assert!(records.next().unwrap().is_ok());
    assert!(records.next().unwrap().is_err());
    assert!(records.next().is_none());
    assert!(
        read(
            "json",
            br#"[{"a": 1}, {"a": 1 "b": 2}, 3]"#,
            &Properties::new()
        )
        .is_err()
    );
    // A truncated root array fails after its last complete record, and
    // missing or trailing commas between records fail.
    for bad in [
        &b"[1, 2, 3"[..],
        b"[1, 2,",
        b"[1 2]",
        b"[1, 2,]",
        b"[1, 2] [3]",
    ] {
        let results: Vec<_> = read_records("json", bad, &Properties::new())
            .unwrap()
            .collect();
        assert!(
            results.last().unwrap().is_err(),
            "{}",
            String::from_utf8_lossy(bad)
        );
        assert!(read_input("json", bad, &Properties::new()).is_err());
    }
}

#[test]
fn json_records_reject_unknown_properties() {
    let props = Properties::new().with("indent", false);
    assert!(read_records("json", &b"[]"[..], &props).is_err());
}

/// Generates `[{"i": 0}, {"i": 1}, …]` lazily.
struct Generated {
    next: usize,
    count: usize,
    pending: Vec<u8>,
    done: bool,
}

impl Read for Generated {
    fn read(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
        while self.pending.len() < buf.len() && !self.done {
            if self.next == 0 {
                self.pending.push(b'[');
            }
            if self.next == self.count {
                self.pending.push(b']');
                self.done = true;
            } else {
                if self.next > 0 {
                    self.pending.push(b',');
                }
                self.pending
                    .extend_from_slice(format!("{{\"i\": {}}}", self.next).as_bytes());
                self.next += 1;
            }
        }
        let count = buf.len().min(self.pending.len());
        buf[..count].copy_from_slice(&self.pending[..count]);
        self.pending.drain(..count);
        Ok(count)
    }
}

#[test]
fn json_records_stream_large_inputs() {
    let input = Generated {
        next: 0,
        count: 200_000,
        pending: Vec::new(),
        done: false,
    };
    let mut count = 0usize;
    for record in read_records("application/json", input, &Properties::new()).unwrap() {
        let record = record.unwrap();
        assert!(record.as_object().is_some());
        count += 1;
    }
    assert_eq!(count, 200_000);
}

fn sample_records() -> Vec<Value> {
    let document = read(
        "json",
        br#"[{"a": 1, "b": null, "c": [null, {}], "d": "\u00e9"}, null, [], {}, "x", 1.50]"#,
        &Properties::new(),
    )
    .unwrap();
    document.as_array().unwrap().to_vec()
}

#[test]
fn json_record_writer_matches_write() {
    let records = sample_records();
    let whole = Value::array(records.clone());
    let variants = [
        Properties::new(),
        Properties::new().with("indent", false),
        Properties::new().with("skipNullOn", "arrays"),
        Properties::new().with("skipNullOn", "everywhere"),
        Properties::new()
            .with("indent", false)
            .with("skipNullOn", "everywhere"),
        Properties::new().with("encoding", "UTF-16"),
        Properties::new().with("encoding", "ISO-8859-1"),
    ];
    for props in variants {
        let expected = write(&whole, "application/json", &props).unwrap();
        assert_eq!(
            record_bytes("application/json", &props, &records),
            expected,
            "{props:?}"
        );
        assert_eq!(
            record_bytes("application/json", &props, &[]),
            write(&Value::array(Vec::new()), "application/json", &props).unwrap(),
            "{props:?}"
        );
    }
}

#[test]
fn ndjson_round_trips_through_records() {
    let records = sample_records();
    let bytes = record_bytes("application/x-ndjson", &Properties::new(), &records);
    assert_eq!(
        bytes,
        write(&Value::array(records.clone()), "ndjson", &Properties::new()).unwrap()
    );
    let back = items("application/x-ndjson", &bytes, &Properties::new());
    assert_eq!(Value::array(back), Value::array(records));
}

#[test]
fn record_writer_validates_properties() {
    assert!(RecordWriter::new("json", &Properties::new().with("bogus", 1i64), Vec::new()).is_err());
    assert!(
        RecordWriter::new(
            "json",
            &Properties::new().with("encoding", "FOO"),
            Vec::new()
        )
        .is_err()
    );
    assert!(RecordWriter::new("text/plain", &Properties::new(), Vec::new()).is_err());
}
