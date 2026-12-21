#![no_main]

//! Reads JSON, NDJSON, CSV and XML both as a whole and record
//! by record. For the first three it also writes both ways. The two ways must
//! agree: the streamed records are the items of the whole document (a JSON
//! document that is not an array is its only record), an input one way
//! rejects the other rejects too, the JSON reader of a stream gives the
//! value of the bytes, and `RecordWriter` writes the bytes `write` writes
//! for the whole array, or fails where it fails.
//!
//! The first byte selects the format and how many bytes each read of the
//! stream returns, so that records, strings and characters end at every
//! boundary between reads.

use std::io::Read;

use libfuzzer_sys::fuzz_target;
use lina_formats::{
    Properties, RecordWriter, read_input, read_input_from, read_records, read_records_at, write,
};
use lina_value::Value;

const MIMES: &[&str] = &[
    "application/json",
    "application/x-ndjson",
    "application/csv",
    "application/xml",
];

/// Returns at most `chunk` bytes per read.
struct Chunked<'a> {
    bytes: &'a [u8],
    chunk: usize,
}

impl Read for Chunked<'_> {
    fn read(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
        let n = buf.len().min(self.chunk).min(self.bytes.len());
        buf[..n].copy_from_slice(&self.bytes[..n]);
        self.bytes = &self.bytes[n..];
        Ok(n)
    }
}

/// The reader properties: CSV fills short records out to the header with
/// empty fields, by default up to a million, so a small input can take
/// seconds under the fuzzer; a low limit keeps it on other cases.
fn reader_properties(mime: &str) -> Properties {
    if mime == "application/csv" {
        Properties::new().with("maxFilledFields", 10_000)
    } else {
        Properties::new()
    }
}

/// Selecting the root as a single record must preserve the entire tree.
/// Only the outer document holds metadata about the XML declaration or DTD.
fn check_xml(bytes: &[u8], chunk: usize, support_dtd: bool) {
    let mime = "application/xml";
    let props = Properties::new()
        .with("supportDtd", support_dtd)
        .with("maxEntityCount", 1000)
        .with("maxEntitySize", 1 << 20);
    let whole = read_input(mime, bytes, &props);
    let root = whole
        .as_ref()
        .ok()
        .and_then(Value::as_object)
        .and_then(|object| object.keys().next())
        .map_or_else(|| "root".to_owned(), |key| key.name.to_string());
    let streamed = read_records_at(mime, Chunked { bytes, chunk }, &props, &[root])
        .and_then(|records| records.collect::<Result<Vec<_>, _>>());
    match (&whole, &streamed) {
        (Ok(doc), Ok(items)) => assert_eq!(
            items.as_slice(),
            std::slice::from_ref(doc.plain()),
            "XML read in {chunk}-byte pieces"
        ),
        (Err(_), Err(_)) => {}
        _ => panic!("XML read in {chunk}-byte pieces: whole {whole:?}, streamed {streamed:?}"),
    }
}

fuzz_target!(|data: &[u8]| {
    let Some((selector, bytes)) = data.split_first() else {
        return;
    };
    let mime = MIMES[*selector as usize % MIMES.len()];
    let chunk = [1, 2, 3, 7, 64, 4096][(*selector as usize / MIMES.len()) % 6];
    // Small reads find boundary bugs in small inputs; on large ones they
    // only take time.
    if chunk < 64 && bytes.len() > 1 << 16 {
        return;
    }
    if mime == "application/xml" {
        check_xml(bytes, chunk, selector & 128 != 0);
        return;
    }
    let reading = reader_properties(mime);
    let properties = Properties::new();
    let whole = read_input(mime, bytes, &reading);
    let streamed = read_records(mime, Chunked { bytes, chunk }, &reading)
        .and_then(|records| records.collect::<Result<Vec<_>, _>>());
    let text = String::from_utf8_lossy(bytes);
    let items = match (&whole, &streamed) {
        (Ok(whole), Ok(streamed)) => {
            let items = match whole.as_array() {
                Some(items) => items.iter().cloned().collect::<Vec<_>>(),
                None => vec![whole.clone()],
            };
            assert!(
                &items == streamed,
                "{mime}: the streamed records differ from the whole document\ninput: {text:?}\nwhole: {whole:?}\nstreamed: {streamed:?}"
            );
            items
        }
        (Err(_), Err(_)) => return,
        (Ok(whole), Err(error)) => panic!(
            "{mime}: only the whole document reads\ninput: {text:?}\nwhole: {whole:?}\nstreamed: {error}"
        ),
        (Err(error), Ok(streamed)) => panic!(
            "{mime}: only the records read\ninput: {text:?}\nwhole: {error}\nstreamed: {streamed:?}"
        ),
    };
    let whole = whole.unwrap();
    if let Some(from_stream) = read_input_from(mime, &mut Chunked { bytes, chunk }, &reading) {
        match from_stream {
            Ok(value) => assert!(
                value == whole,
                "{mime}: the stream reads differently from its bytes\ninput: {text:?}\nbytes: {whole:?}\nstream: {value:?}"
            ),
            Err(error) => panic!(
                "{mime}: the stream does not read, its bytes do\ninput: {text:?}\nbytes: {whole:?}\nstream: {error}"
            ),
        }
    }
    let array = Value::array(items.clone());
    let at_once = write(&array, mime, &properties);
    // CSV fills every record out to the columns of the first, so a short
    // input can write megabytes; writing them again record by record only
    // runs the fuzzer into its timeout.
    if at_once
        .as_ref()
        .is_ok_and(|bytes_written| bytes_written.len() > 16 * bytes.len() + (1 << 20))
    {
        return;
    }
    let by_record = RecordWriter::new(mime, &properties, Vec::new()).and_then(|mut writer| {
        for item in &items {
            writer.write(item)?;
        }
        writer.finish()
    });
    match (at_once, by_record) {
        (Ok(at_once), Ok(by_record)) => assert!(
            at_once == by_record,
            "{mime}: the records write differently from the array\nvalue: {array:?}\nwhole: {:?}\nrecords: {:?}",
            String::from_utf8_lossy(&at_once),
            String::from_utf8_lossy(&by_record)
        ),
        (Err(_), Err(_)) => {}
        (Ok(at_once), Err(error)) => panic!(
            "{mime}: only the whole array writes\nvalue: {array:?}\nwhole: {:?}\nrecords: {error}",
            String::from_utf8_lossy(&at_once)
        ),
        (Err(error), Ok(by_record)) => panic!(
            "{mime}: only the records write\nvalue: {array:?}\nwhole: {error}\nrecords: {:?}",
            String::from_utf8_lossy(&by_record)
        ),
    }
});
