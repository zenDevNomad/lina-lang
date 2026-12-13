#![no_main]

//! Reads arbitrary bytes with every format reader, and writes whatever was
//! read back with the same format. Readers must reject bad input with an
//! error, never a panic, and must stay within their depth limit.

use libfuzzer_sys::fuzz_target;
use lina_formats::{Properties, read, write};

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

fuzz_target!(|data: &[u8]| {
    let Some((selector, bytes)) = data.split_first() else {
        return;
    };
    let mime = MIMES[*selector as usize % MIMES.len()];
    let properties = Properties::new();
    if let Ok(value) = read(mime, bytes, &properties) {
        let _ = write(&value, mime, &properties);
    }
});
