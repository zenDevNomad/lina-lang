//! The fixtures in `tests/data/protobuf` come from `shop.proto`, compiled
//! and serialized by the Python Protobuf runtime (`tests/data/protobuf/generate.py`).

use std::sync::Arc;

use lina_value::Value;

use super::{read, write};
use crate::props::{Properties, ResourceLoader};

const DESCRIPTOR: &[u8] = include_bytes!("../../tests/data/protobuf/shop.desc");
const ORDER: &[u8] = include_bytes!("../../tests/data/protobuf/order.bin");

struct Descriptor;

impl ResourceLoader for Descriptor {
    fn load(&self, name: &str) -> crate::Result<Vec<u8>> {
        assert_eq!(name, "classpath://shop.desc");
        Ok(DESCRIPTOR.to_vec())
    }
}

fn props(message: &str) -> Properties {
    Properties::new()
        .with("descriptorUrl", "classpath://shop.desc")
        .with("messageType", message)
        .with_loader(Arc::new(Descriptor))
}

fn json(value: &Value) -> String {
    let bytes = crate::json::write(value, &Properties::new().with("indent", false)).unwrap();
    String::from_utf8(bytes).unwrap()
}

#[test]
fn reads_a_message() {
    let value = read(ORDER, &props("shop.Order")).unwrap();
    assert_eq!(
        json(&value),
        r#"{"id":9007199254740993,"customer":"Ann","status":"PAID","lines":[{"sku":"A-1","quantity":3,"price":2.5},{"sku":"B-2","quantity":-1,"price":0.1}],"codes":[1,-2,300],"counts":{"x":1,"y":-5},"placed":"2024-03-05T10:00:00.5Z","wait":"PT1M30S","extra":{"b":[true,null,"s"],"a":1,"c":{"d":"e"}},"note":"hello","priority":0,"card":"visa","delta":-3,"crc":4000000000,"big":18446744073709551615,"rush":true}"#
    );
}

#[test]
fn writes_what_it_reads() {
    let value = read(ORDER, &props("shop.Order")).unwrap();
    let bytes = write(&value, &props("shop.Order")).unwrap();
    assert_eq!(read(&bytes, &props("shop.Order")).unwrap(), value);
    // Field order and encodings match the reference runtime, except that
    // map entries and Struct fields keep the order of the object.
    assert_eq!(bytes.len(), ORDER.len());
}

#[test]
fn reads_an_empty_message() {
    let value = read(b"", &props("shop.Order")).unwrap();
    assert_eq!(json(&value), "{}");
    assert_eq!(write(&value, &props(".shop.Order")).unwrap(), b"");
}

#[test]
fn rejects_unknown_fields_and_types() {
    let value = crate::json::read(br#"{"nope": 1}"#, &Properties::new()).unwrap();
    let error = write(&value, &props("shop.Order")).unwrap_err();
    assert!(error.message.contains("not a field"), "{error}");
    let value = crate::json::read(br#"{"status": "LOST"}"#, &Properties::new()).unwrap();
    assert!(write(&value, &props("shop.Order")).is_err());
    assert!(read(ORDER, &props("shop.Missing")).is_err());
    assert!(read(b"\x0a\xff", &props("shop.Order")).is_err());
    let error = read(ORDER, &Properties::new().with("messageType", "shop.Order")).unwrap_err();
    assert!(error.message.contains("descriptorUrl"), "{error}");
}

#[test]
fn rejects_a_known_field_with_an_incompatible_wire_type() {
    // Field 1 is an int64. Field 2 is a string.
    for (bytes, name) in [([0x0a, 0x00], "id"), ([0x10, 0x01], "customer")] {
        let error = read(&bytes, &props("shop.Order")).unwrap_err();
        assert!(error.message.contains(name), "{error}");
        assert!(error.message.contains("wire type"), "{error}");
    }
}

#[test]
fn rejects_field_numbers_outside_the_tag() {
    // The highest 29-bit field number is valid, including for fields
    // unknown to the descriptor. The next one overflows the tag.
    for number in [(1 << 29) - 1, 1 << 29, (1 << 32) + 1] {
        let mut bytes = Vec::new();
        super::put_varint(&mut bytes, number << 3);
        bytes.push(5);
        let mut field = vec![0x0a, 1, b'x', 0x18];
        super::put_varint(&mut field, number);
        assert_eq!(
            read(&bytes, &props("shop.Order")).is_ok(),
            number < (1 << 29)
        );
        assert_eq!(
            super::Pool::field(&field, false).is_ok(),
            number < (1 << 29)
        );
    }
}

#[test]
fn rejects_ambiguous_descriptor_fields() {
    for (number, name) in [(1, b'y'), (2, b'x')] {
        let mut message = vec![0x0a, 1, b'M'];
        for (n, key) in [(1, b'x'), (number, name)] {
            super::put_delimited(&mut message, 2, &[0x0a, 1, key, 0x18, n]);
        }
        let mut pool = super::Pool::default();
        assert!(pool.message(&message, "shop", false, 0).is_err());
    }
}

#[test]
fn writing_a_map_refuses_a_duplicate_key() {
    let order = crate::literal::read(br#"{counts: {x: 1, x: 2}}"#, &Properties::new()).unwrap();
    let error = write(&order, &props("shop.Order")).unwrap_err();
    assert!(error.message.contains("given twice"), "{error}");
}

#[test]
fn skips_unknown_fields_on_the_wire() {
    // Field 99 (varint 7), then id = 5.
    let bytes = [0x98, 0x06, 0x07, 0x08, 0x05];
    let value = read(&bytes, &props("shop.Order")).unwrap();
    assert_eq!(json(&value), r#"{"id":5}"#);
}

#[test]
fn bounds_nesting() {
    // A Struct nested deeper than the limit: struct_value (field 5 of
    // Value) inside fields (map entry field 2 of the entry).
    let mut bytes: Vec<u8> = Vec::new();
    for _ in 0..1200 {
        let mut entry = vec![0x0a, 0x01, b'k'];
        let mut value = vec![0x2a];
        let mut inner = vec![0x0a];
        super::put_varint(&mut inner, 0);
        super::put_varint(&mut value, bytes.len() as u64);
        value.extend_from_slice(&bytes);
        entry.push(0x12);
        super::put_varint(&mut entry, value.len() as u64);
        entry.extend_from_slice(&value);
        let mut next = vec![0x0a];
        super::put_varint(&mut next, entry.len() as u64);
        next.extend_from_slice(&entry);
        bytes = next;
    }
    let error = read(&bytes, &props("google.protobuf.Struct")).unwrap_err();
    assert!(error.message.contains("levels deep"), "{error}");
}

#[test]
fn converts_nothing_implicitly() {
    let order = |text: &str| crate::literal::read(text.as_bytes(), &Properties::new()).unwrap();
    for bad in [
        r#"{id: "5"}"#,
        "{id: true}",
        "{customer: 5}",
        "{customer: true}",
        "{customer: |2024-03-05|}",
        r#"{rush: "true"}"#,
        "{extra: {when: |2024-03-05|}}",
    ] {
        let error = write(&order(bad), &props("shop.Order")).unwrap_err();
        assert!(error.message.contains("cannot write"), "{bad}: {error}");
    }
    assert!(
        write(
            &order(r#"{id: 5, customer: "Ann", rush: true}"#),
            &props("shop.Order")
        )
        .is_ok()
    );
}

#[test]
fn reads_map_entries_missing_a_part_as_defaults() {
    // counts (map<string, int64>, field 6): {key "x"}, {value 3} and
    // {key "x", value 9}. The missing value is 0, the missing key "", and
    // the repeated key keeps its last value.
    let bytes = [
        0x32, 0x03, 0x0a, 0x01, b'x', 0x32, 0x02, 0x10, 0x03, 0x32, 0x05, 0x0a, 0x01, b'x', 0x10,
        0x09,
    ];
    let value = read(&bytes, &props("shop.Order")).unwrap();
    assert_eq!(json(&value), r#"{"counts":{"x":9,"":3}}"#);
}

#[test]
fn reads_a_float_as_its_shortest_text() {
    let mut bytes = vec![0x0d];
    bytes.extend(0.1f32.to_le_bytes());
    let value = read(&bytes, &props("google.protobuf.FloatValue")).unwrap();
    let text = json(&value);
    assert!(text.contains("0.1") && !text.contains("0.100"), "{text}");
}

#[test]
fn merges_singular_messages_before_converting_well_known_types() {
    // Order.placed in two wire records, seconds first and then nanoseconds.
    let bytes = b"\x3a\x02\x08\x01\x3a\x02\x10\x07";
    let order = read(bytes, &props("shop.Order")).unwrap();
    assert_eq!(
        json(&order),
        r#"{"placed":"1970-01-01T00:00:01.000000007Z"}"#
    );
    // An empty fragment doesn't clear a wrapper's earlier scalar.
    let note = read(b"\x52\x03\x0a\x01a\x52\x00", &props("shop.Order")).unwrap();
    assert_eq!(json(&note), r#"{"note":"a"}"#);
    // A truncated varint in one fragment must not consume the next one.
    assert!(read(b"\x3a\x01\x08\x3a\x01\x01", &props("shop.Order")).is_err());
}

#[test]
fn merges_a_oneof_message_until_another_member_is_selected() {
    let a = b"\x32\x05\x0a\x03\x1a\x01a".as_slice();
    let b = b"\x32\x05\x0a\x03\x1a\x01b".as_slice();
    let value = |data: &[u8]| json(&read(data, &props("google.protobuf.Value")).unwrap());
    assert_eq!(value(&[a, b].concat()), r#"["a","b"]"#);
    assert_eq!(value(&[a, b"\x20\x01", b].concat()), r#"["b"]"#);
    assert_eq!(value(&[a, b"\x20\x01"].concat()), "true");
}

#[test]
fn struct_uses_map_semantics_for_duplicate_entries() {
    let bytes = b"\x0a\x07\x0a\x01x\x12\x02\x20\x01\x0a\x07\x0a\x01x\x12\x02\x20\x00";
    assert_eq!(
        json(&read(bytes, &props("google.protobuf.Struct")).unwrap()),
        r#"{"x":false}"#
    );
}

#[test]
fn keeps_the_last_member_of_a_oneof() {
    // card = "a" (field 12), then token = 0x01 (field 13).
    let bytes = [0x62, 0x01, b'a', 0x6a, 0x01, 0x01];
    let value = read(&bytes, &props("shop.Order")).unwrap();
    assert_eq!(json(&value), r#"{"token":"AQ=="}"#);
    // `optional` makes a oneof of one field, which does not clear others.
    let bytes = [0x58, 0x05, 0x62, 0x01, b'a'];
    let value = read(&bytes, &props("shop.Order")).unwrap();
    assert_eq!(json(&value), r#"{"priority":5,"card":"a"}"#);
}

#[test]
fn writes_one_member_of_a_oneof_and_each_field_once() {
    let value = crate::literal::read(br#"{card: "a", token: null}"#, &Properties::new()).unwrap();
    assert!(write(&value, &props("shop.Order")).is_ok());
    let both = crate::literal::read(
        br#"{card: "a", token: "AQ==" as Binary {base: "64"}}"#,
        &Properties::new(),
    )
    .unwrap();
    let error = write(&both, &props("shop.Order")).unwrap_err();
    assert!(error.message.contains("oneof"), "{error}");
    let twice = crate::literal::read(br#"{id: 1, id: 2}"#, &Properties::new()).unwrap();
    let error = write(&twice, &props("shop.Order")).unwrap_err();
    assert!(error.message.contains("given twice"), "{error}");
}
