#![no_main]

//! Reads arbitrary bytes as flat files, with fixed schemas and with the
//! schema itself taken from the input, and writes what was read back.
//! Readers must reject bad input and bad schemas with an error, never a
//! panic, an overflow or an unbounded allocation.

use std::sync::Arc;

use libfuzzer_sys::fuzz_target;
use lina_formats::{Properties, ResourceLoader, read, write};

const FIXED: &str = "form: FIXEDWIDTH
values:
  - { name: id, type: Integer, length: 4 }
  - { name: name, length: 6 }
  - { name: total, type: Decimal, length: 7, format: { implicit: 2, sign: TRAILING } }
  - { name: when, type: Date, length: 8, format: { pattern: yyyyMMdd } }
  - { name: ok, type: Boolean, length: 1 }
  - { name: items, count: 2, values: [ { name: code, length: 2 } ] }
";

const SEGMENTS: &str = "form: FLATFILE
tag: { length: 2 }
segments:
  - { id: H, tag: H, values: [ { name: n, type: Integer, length: 3 } ] }
  - { id: L, tag: L, values: [ { name: z, type: Zoned, length: 3 } ] }
structures:
  - id: s
    data:
      - { idRef: H }
      - { groupId: g, count: '>1', usage: O, items: [ { idRef: L } ] }
";

const COPYBOOK: &str = "       01  REC.
           05  A    PIC 9(3).
           05  B    PIC S9(5)V99 COMP-3.
           05  C    PIC S9(4) COMP.
           05  N    PIC 9.
           05  D    OCCURS 0 TO 4 TIMES DEPENDING ON N PIC X(2).
";

struct Schema(Vec<u8>);

impl ResourceLoader for Schema {
    fn load(&self, _name: &str) -> lina_formats::Result<Vec<u8>> {
        Ok(self.0.clone())
    }
}

/// Reads `data` with the schema and `reader` properties, then writes the
/// value back with the same schema and encoding.
fn round_trip(schema: &[u8], name: &str, data: &[u8], reader: Properties, encoding: Option<&str>) {
    let loader: Arc<dyn ResourceLoader> = Arc::new(Schema(schema.to_vec()));
    let mut props = reader.with("schemaPath", name);
    props.set_loader(loader.clone());
    if let Ok(value) = read("application/flatfile", data, &props) {
        let mut writer = Properties::new().with("schemaPath", name).with_loader(loader);
        if let Some(encoding) = encoding {
            writer.push("encoding", encoding);
        }
        let _ = write(&value, "application/flatfile", &writer);
    }
}

/// The input up to the first NUL as a schema, the rest as data.
fn split(rest: &[u8]) -> (&[u8], &[u8]) {
    let at = rest.iter().position(|byte| *byte == 0).unwrap_or(rest.len());
    (&rest[..at], rest.get(at + 1..).unwrap_or_default())
}

fuzz_target!(|data: &[u8]| {
    let Some((selector, rest)) = data.split_first() else {
        return;
    };
    match selector % 6 {
        0 => round_trip(FIXED.as_bytes(), "a.ffd", rest, Properties::new(), None),
        1 => round_trip(
            FIXED.as_bytes(),
            "a.ffd",
            rest,
            Properties::new().with("recordParsing", "lenient"),
            None,
        ),
        2 => round_trip(SEGMENTS.as_bytes(), "a.ffd", rest, Properties::new(), None),
        3 => round_trip(
            COPYBOOK.as_bytes(),
            "a.cpy",
            rest,
            Properties::new()
                .with("recordParsing", "noTerminator")
                .with("truncateDependingOn", true)
                .with("encoding", "IBM037"),
            Some("IBM037"),
        ),
        4 => {
            let (schema, data) = split(rest);
            round_trip(schema, "a.ffd", data, Properties::new(), None);
        }
        _ => {
            let (schema, data) = split(rest);
            round_trip(
                schema,
                "a.cpy",
                data,
                Properties::new()
                    .with("recordParsing", "noTerminator")
                    .with("encoding", "ISO-8859-1"),
                Some("ISO-8859-1"),
            );
        }
    }
});
