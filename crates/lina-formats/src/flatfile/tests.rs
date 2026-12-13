use std::collections::HashMap;
use std::sync::Arc;

use lina_value::Value;

use crate::props::{Properties, ResourceLoader};

struct Files(HashMap<&'static str, &'static [u8]>);

impl ResourceLoader for Files {
    fn load(&self, name: &str) -> crate::Result<Vec<u8>> {
        let name = name.strip_prefix("classpath://").unwrap_or(name);
        self.0
            .get(name)
            .map(|bytes| bytes.to_vec())
            .ok_or_else(|| crate::FormatError::new(format!("no resource {name}")))
    }
}

const ORDERS: &[u8] = b"form: FIXEDWIDTH
id: order
values:
  - { name: id, type: Integer, length: 5 }
  - { name: customer, length: 10 }
  - { name: total, type: Decimal, length: 8, format: { implicit: 2 } }
  - { name: paid, type: Boolean, length: 1 }
  - { name: placed, type: Date, length: 8, format: { pattern: yyyyMMdd } }
";

const BATCH: &[u8] = b"form: FLATFILE
tag: { length: 3 }
segments:
  - id: HDR
    tag: HDR
    values:
      - { name: batch, type: Integer, length: 4 }
  - id: ITM
    tag: ITM
    values:
      - { name: sku, length: 6 }
      - { name: qty, type: Integer, length: 3, format: { sign: LEADING } }
  - id: TRL
    tag: TRL
    values:
      - { name: count, type: Integer, length: 4 }
structures:
  - id: batch
    data:
      - { idRef: HDR }
      - { groupId: lines, count: '>1', usage: O, items: [ { idRef: ITM } ] }
      - { idRef: TRL }
";

const ACCOUNT: &[u8] = b"       01  ACCOUNT.
           05  ACCT-ID     PIC 9(4).
           05  NAME        PIC X(6).
           05  BALANCE     PIC S9(5)V99 COMP-3.
           05  FLAGS       PIC S9(4) COMP.
           05  DELTA       PIC S9(3).
           05  N-ITEMS     PIC 9.
           05  ITEMS       OCCURS 0 TO 3 TIMES DEPENDING ON N-ITEMS.
               10  CODE    PIC XX.
";

fn props(schema: &'static str, extra: &[(&str, Value)]) -> Properties {
    let files = Files(HashMap::from([
        ("orders.ffd", ORDERS),
        ("batch.ffd", BATCH),
        ("account.cpy", ACCOUNT),
    ]));
    let mut props = Properties::new()
        .with("schemaPath", schema)
        .with_loader(Arc::new(files));
    for (name, value) in extra {
        props.push(*name, value.clone());
    }
    props
}

fn json(value: &Value) -> String {
    let bytes = crate::json::write(value, &Properties::new().with("indent", false)).unwrap();
    String::from_utf8(bytes).unwrap()
}

fn from_json(text: &str) -> Value {
    crate::json::read(text.as_bytes(), &Properties::new()).unwrap()
}

#[test]
fn reads_and_writes_fixed_width_records() {
    let input = b"00042Ann       00001250Y20240305\n-0007Bo        00000099N20231231\n";
    let props = props("orders.ffd", &[]);
    let value = super::read(input, &props).unwrap();
    assert_eq!(
        json(&value),
        r#"[{"id":42,"customer":"Ann","total":12.5,"paid":true,"placed":"2024-03-05"},{"id":-7,"customer":"Bo","total":0.99,"paid":false,"placed":"2023-12-31"}]"#
    );
    assert_eq!(super::write(&value, &props).unwrap(), input);
}

#[test]
fn missing_values_are_left_out_and_written_as_spaces() {
    let input = b"00001          00000100 20240101\n";
    let props = props("orders.ffd", &[]);
    let value = super::read(input, &props).unwrap();
    assert_eq!(
        json(&value),
        r#"[{"id":1,"total":1,"placed":"2024-01-01"}]"#
    );
    assert_eq!(super::write(&value, &props).unwrap(), input);
    let retained = super::read(
        input,
        &self::props("orders.ffd", &[("keepEmptyStrings", Value::Bool(true))]),
    )
    .unwrap();
    assert!(json(&retained).contains(r#""customer":"""#));
}

#[test]
fn strict_parsing_checks_record_lengths() {
    let props = props("orders.ffd", &[]);
    let error = super::read(b"00001Ann\n", &props).unwrap_err();
    assert!(error.message.contains("is 8 long"), "{error}");
    let lenient = self::props("orders.ffd", &[("recordParsing", Value::string("lenient"))]);
    let value = super::read(b"00001Ann\n\n00002Bo\n", &lenient).unwrap();
    assert_eq!(
        json(&value),
        r#"[{"id":1,"customer":"Ann"},{"id":2,"customer":"Bo"}]"#
    );
}

#[test]
fn reads_and_writes_structures() {
    let input = b"HDR0007\nITMABC123+05\nITMXYZ999-02\nTRL0002\n";
    let props = props("batch.ffd", &[]);
    let value = super::read(input, &props).unwrap();
    assert_eq!(
        json(&value),
        r#"{"HDR":{"batch":7},"lines":[{"ITM":{"sku":"ABC123","qty":5}},{"ITM":{"sku":"XYZ999","qty":-2}}],"TRL":{"count":2}}"#
    );
    assert_eq!(super::write(&value, &props).unwrap(), input);
    let error = super::read(b"HDR0007\nTRL0002\nITMABC123+05\n", &props).unwrap_err();
    assert!(error.message.contains("not expected"), "{error}");
    let error = super::read(b"ITMABC123+05\n", &props).unwrap_err();
    assert!(error.message.contains("required `HDR`"), "{error}");
}

#[test]
fn reads_segments_without_a_structure() {
    let input = b"HDR0007\nITMABC123+05\n";
    let props = props("batch.ffd", &[("segmentIdent", Value::string("ITM"))]);
    assert!(super::read(input, &props).is_err());
    let value = super::read(b"ITMABC123+05\n", &props).unwrap();
    assert_eq!(json(&value), r#"[{"sku":"ABC123","qty":5}]"#);
}

fn account_bytes() -> Vec<u8> {
    let mut record = Vec::new();
    record.extend_from_slice(b"0042");
    record.extend_from_slice(b"ANN   ");
    // -123.45 packed in 4 bytes: 0012345D.
    record.extend_from_slice(&[0x00, 0x12, 0x34, 0x5D]);
    record.extend_from_slice(&(-2i16).to_be_bytes());
    // -15 zoned with an overpunched last digit.
    record.extend_from_slice(b"01N");
    record.extend_from_slice(b"2");
    record.extend_from_slice(b"AABB");
    record
}

#[test]
fn reads_copybook_records() {
    let props = props(
        "account.cpy",
        &[
            ("recordParsing", Value::string("noTerminator")),
            ("truncateDependingOn", Value::Bool(true)),
            ("encoding", Value::string("ISO-8859-1")),
        ],
    );
    let mut input = account_bytes();
    input.extend(account_bytes());
    let value = super::read(&input, &props).unwrap();
    let expected = r#"{"ACCT-ID":42,"NAME":"ANN","BALANCE":-123.45,"FLAGS":-2,"DELTA":-15,"N-ITEMS":2,"ITEMS":[{"CODE":"AA"},{"CODE":"BB"}]}"#;
    assert_eq!(json(&value), format!("[{expected},{expected}]"));
    let written = super::write(&value, &props.clone().with("recordTerminator", "none")).unwrap();
    assert_eq!(written, input);
}

#[test]
fn reserves_space_for_absent_occurrences() {
    let props = props(
        "account.cpy",
        &[
            ("recordParsing", Value::string("noTerminator")),
            ("encoding", Value::string("ISO-8859-1")),
            ("missingValues", Value::string("spaces")),
        ],
    );
    let mut input = account_bytes();
    input.extend_from_slice(b"  ");
    let value = super::read(&input, &props).unwrap();
    assert!(json(&value).contains(r#""ITEMS":[{"CODE":"AA"},{"CODE":"BB"}]"#));
    let written = super::write(&value, &props.clone().with("recordTerminator", "none")).unwrap();
    assert_eq!(written, input);
}

#[test]
fn ebcdic_is_binary_for_both_mime_and_property_encodings() {
    let value = crate::literal::read(
        br#"[{id: 1, customer: "A", total: 1, paid: true, placed: |2024-03-05|}]"#,
        &Properties::new(),
    )
    .unwrap();
    let mime = "application/flatfile";
    let write = props("orders.ffd", &[]).with("recordTerminator", "none");
    let read = props("orders.ffd", &[]).with("recordParsing", "noTerminator");
    for name in ["IBM037", "IBM500", "IBM01140"] {
        let typed = format!("{mime}; charset={name}");
        let explicit = write.clone().with("encoding", name);
        assert!(crate::writes_binary(&typed, &write).unwrap());
        assert!(crate::writes_binary(mime, &explicit).unwrap());
        let bytes = crate::write(&value, &typed, &write).unwrap();
        assert_eq!(crate::write(&value, mime, &explicit).unwrap(), bytes);
        assert_eq!(crate::read(&typed, &bytes, &read).unwrap(), value);
        assert_eq!(
            crate::read(mime, &bytes, &read.clone().with("encoding", name)).unwrap(),
            value
        );
    }
    assert!(crate::write(&value, "flatfile; charset=unknown", &write).is_err());
}

#[test]
fn writes_ebcdic() {
    let props = props(
        "orders.ffd",
        &[
            ("encoding", Value::string("IBM037")),
            ("recordTerminator", Value::string("none")),
        ],
    );
    let value = crate::literal::read(
        br#"[{id: 1, customer: "A", total: 1, paid: true, placed: |2024-03-05|}]"#,
        &Properties::new(),
    )
    .unwrap();
    let bytes = super::write(&value, &props).unwrap();
    assert_eq!(&bytes[..5], &[0xF0, 0xF0, 0xF0, 0xF0, 0xF1]);
    assert_eq!(bytes[5], 0xC1);
    let back = super::read(&bytes, &props.clone().with("recordParsing", "noTerminator")).unwrap();
    assert_eq!(back, value);
}

#[test]
fn writes_values_of_the_field_type_only() {
    let props = props("orders.ffd", &[]);
    for (bad, message) in [
        (r#"[{id: "1"}]"#, "cannot write a String as a number"),
        ("[{id: true}]", "cannot write a Boolean as a number"),
        (r#"[{paid: "Y"}]"#, "cannot write a String as a Boolean"),
        (
            r#"[{placed: "2024-03-05"}]"#,
            "cannot write a String as a Date",
        ),
        ("[{total: 12.345}]", "more decimal places"),
        ("[{id: 1.5}]", "more decimal places"),
    ] {
        let value = crate::literal::read(bad.as_bytes(), &Properties::new()).unwrap();
        let error = super::write(&value, &props).unwrap_err();
        assert!(error.message.contains(message), "{bad}: {error}");
    }
}

#[test]
fn rejects_values_that_do_not_fit() {
    let props = props("orders.ffd", &[]);
    let long = from_json(r#"[{"id": 123456}]"#);
    assert!(super::write(&long, &props).is_err());
    let text = from_json(r#"[{"customer": "a very long name"}]"#);
    assert!(super::write(&text, &props).is_err());
    let trimmed = super::write(
        &text,
        &self::props("orders.ffd", &[("trimValues", Value::Bool(true))]),
    )
    .unwrap();
    assert!(trimmed.starts_with(b"     a very lon"));
}

#[test]
fn streams_records() {
    let input: &[u8] = b"00042Ann       00001250Y20240305\n00043Bo        00000099N20231231\n";
    let props = props("orders.ffd", &[]);
    let records: Vec<Value> = super::records(Box::new(input), &props)
        .unwrap()
        .collect::<crate::Result<_>>()
        .unwrap();
    assert_eq!(records.len(), 2);
    assert_eq!(Value::array(records), super::read(input, &props).unwrap());
}

#[test]
fn needs_a_schema() {
    let error = super::read(b"x", &Properties::new()).unwrap_err();
    assert!(error.message.contains("schemaPath"), "{error}");
    let error = super::read(b"x", &Properties::new().with("schemaPath", "x.ffd")).unwrap_err();
    assert!(error.message.contains("no access"), "{error}");
}

#[test]
fn rejects_non_standard_sign_codes() {
    let props = props(
        "account.cpy",
        &[
            ("recordParsing", Value::string("noTerminator")),
            ("truncateDependingOn", Value::Bool(true)),
            ("encoding", Value::string("ISO-8859-1")),
        ],
    );
    // A packed number whose sign half-byte is a digit.
    let mut packed = account_bytes();
    packed[13] = 0x55;
    let error = super::read(&packed, &props).unwrap_err();
    assert!(
        error.message.contains("not a valid packed decimal"),
        "{error}"
    );
    // A lowercase overpunch letter.
    let mut zoned = account_bytes();
    zoned[18] = b'u';
    let error = super::read(&zoned, &props).unwrap_err();
    assert!(error.message.contains("not a valid number"), "{error}");
}

#[test]
fn rejects_removed_properties() {
    for name in [
        "zonedDecimalStrict",
        "useMissCharAsDefault",
        "bufferSize",
        "substituteCharacterAsMissingValue",
    ] {
        let props = props("orders.ffd", &[(name, Value::Bool(true))]);
        let error = crate::read("application/flatfile", b"", &props).unwrap_err();
        assert!(error.message.contains("unknown reader property"), "{error}");
    }
}
