#![no_main]

//! Reads arbitrary bytes as Excel workbooks, Avro (container files and
//! single values) and Protobuf messages, and writes what was read back.
//! Readers must reject bad input with an error, never a panic, an
//! overflow or an unbounded allocation (zip bombs, huge block counts).

use std::sync::Arc;

use libfuzzer_sys::fuzz_target;
use lina_formats::{Properties, ResourceLoader, read, write};

const AVRO_SCHEMA: &str = r#"{"type": "record", "name": "R", "fields": [
  {"name": "a", "type": ["null", "long", "string"]},
  {"name": "b", "type": {"type": "array", "items": {"type": "map", "values": "double"}}},
  {"name": "c", "type": {"type": "bytes", "logicalType": "decimal", "precision": 20, "scale": 3}},
  {"name": "d", "type": {"type": "enum", "name": "E", "symbols": ["X", "Y"]}},
  {"name": "e", "type": {"type": "fixed", "name": "F", "size": 3}},
  {"name": "f", "type": {"type": "long", "logicalType": "timestamp-micros"}},
  {"name": "next", "type": ["null", "R"]}
]}"#;

const DESCRIPTOR: &[u8] = include_bytes!("../../crates/lina-formats/tests/data/protobuf/shop.desc");

struct Resource(&'static [u8]);

impl ResourceLoader for Resource {
    fn load(&self, _name: &str) -> lina_formats::Result<Vec<u8>> {
        Ok(self.0.to_vec())
    }
}

fn round_trip(mime: &str, data: &[u8], props: Properties) {
    if let Ok(value) = read(mime, data, &props) {
        let _ = write(&value, mime, &props);
    }
}

fuzz_target!(|data: &[u8]| {
    let Some((selector, rest)) = data.split_first() else {
        return;
    };
    match selector % 5 {
        0 => round_trip("application/xlsx", rest, Properties::new()),
        1 => round_trip(
            "application/xlsx",
            rest,
            Properties::new()
                .with("header", false)
                .with("ignoreEmptyLine", false),
        ),
        2 => {
            let mut container = b"Obj\x01".to_vec();
            container.extend_from_slice(rest);
            let props = Properties::new()
                .with("schemaUrl", "r.avsc")
                .with_loader(Arc::new(Resource(AVRO_SCHEMA.as_bytes())));
            round_trip("application/avro", &container, props);
        }
        3 => {
            let props = Properties::new()
                .with("schemaUrl", "r.avsc")
                .with_loader(Arc::new(Resource(AVRO_SCHEMA.as_bytes())));
            round_trip("application/avro", rest, props);
        }
        _ => {
            let message = match rest.first().map(|byte| byte % 3) {
                Some(0) => "shop.Order",
                Some(1) => "google.protobuf.Struct",
                _ => "shop.Line",
            };
            let props = Properties::new()
                .with("descriptorUrl", "shop.desc")
                .with("messageType", message)
                .with_loader(Arc::new(Resource(DESCRIPTOR)));
            round_trip("application/protobuf", rest.get(1..).unwrap_or_default(), props);
        }
    }
});
