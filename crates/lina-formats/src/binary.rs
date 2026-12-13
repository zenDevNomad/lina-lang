//! Raw bytes (`application/octet-stream`).
//!
//! Reader: no properties; the input becomes one binary value, unchanged.
//!
//! Writer: no properties. Binaries are written as they are and strings as
//! their UTF-8 bytes. Everything else, numbers included, is an error: a
//! number has no single byte form, so the script converts it first.

use lina_value::Value;

use crate::error::Result;
use crate::props::{Properties, PropertySpec};

pub(crate) const READER_PROPERTIES: &[PropertySpec] = &[];

pub(crate) const WRITER_PROPERTIES: &[PropertySpec] = &[];

pub(crate) fn read(bytes: &[u8], _props: &Properties) -> Result<Value> {
    Ok(Value::binary(bytes))
}

pub(crate) fn write(value: &Value, _props: &Properties) -> Result<Vec<u8>> {
    match value.plain() {
        Value::Binary(bytes) => Ok(bytes.to_vec()),
        Value::String(text) => Ok(text.as_bytes().to_vec()),
        _ => Err(crate::text::coercion_error(value, "Binary")),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use lina_value::Number;

    #[test]
    fn writes_bytes_and_strings_but_not_numbers() {
        let props = Properties::new();
        assert_eq!(
            write(&Value::from("h\u{e9}"), &props).unwrap(),
            "h\u{e9}".as_bytes()
        );
        let number = |text| Value::Number(Number::parse(text).unwrap());
        for text in ["300", "-1.7", "0"] {
            let error = write(&number(text), &props).unwrap_err();
            assert!(error.message.contains("Number"), "{error}");
        }
        assert!(write(&Value::Bool(true), &props).is_err());
    }
}
