//! Errors for JavaScript.
//!
//! N-API errors carry only a message, so the native side puts every field
//! of a Lina error into it as JSON after [`MARKER`]; `index.js` parses it
//! and throws a `LinaError` with the fields as properties.

use std::fmt::Write;

/// Starts the message of every error this module creates.
const MARKER: &str = "\u{1}lina-error:";

/// The fields of a thrown `LinaError`.
pub struct Failure {
    pub code: String,
    pub kind: &'static str,
    pub message: String,
    pub line: Option<usize>,
    pub column: Option<usize>,
    pub module: String,
    pub help: Option<String>,
    pub data_path: Option<String>,
    pub rendered: String,
    /// Log entries of the run, written before it failed.
    pub logs: Vec<crate::LogEntry>,
}

impl Failure {
    /// A Lina error; `source` is the text its location points into.
    pub fn from_lina(error: &lina::Error, source: Option<&str>) -> Failure {
        let kind = match (error.code, error.kind) {
            ("LI091", _) => "argument",
            (_, lina::ErrorClass::Io) => "io",
            (_, lina::ErrorClass::Syntax) => "syntax",
            (_, lina::ErrorClass::Compile) => "compile",
            (_, lina::ErrorClass::Runtime(_)) => "runtime",
            (_, lina::ErrorClass::Format) => "format",
        };
        Failure {
            code: error.code.to_owned(),
            kind,
            message: error.message.clone(),
            line: error.location.map(|location| location.line),
            column: error.location.map(|location| location.column),
            module: error.module.clone(),
            help: error.help.clone(),
            data_path: error.data_path.clone(),
            rendered: lina::render(error, source),
            logs: Vec::new(),
        }
    }

    /// An invalid argument or run option (`LI090`, `LI091`).
    pub fn argument(code: &str, message: impl Into<String>) -> Failure {
        let message = message.into();
        Failure {
            rendered: format!("error[{code}]: {message}\n"),
            code: code.to_owned(),
            kind: "argument",
            message,
            line: None,
            column: None,
            module: String::new(),
            help: None,
            data_path: None,
            logs: Vec::new(),
        }
    }

    /// A panic in Lina (`LI099`).
    pub fn panic(payload: &(dyn std::any::Any + Send)) -> Failure {
        let detail = payload
            .downcast_ref::<&str>()
            .map(|text| (*text).to_owned())
            .or_else(|| payload.downcast_ref::<String>().cloned())
            .unwrap_or_else(|| "unknown cause".to_owned());
        let mut failure = Failure::argument("LI099", format!("Lina panicked: {detail}"));
        failure.kind = "internal";
        failure
    }

    pub fn with_logs(mut self, logs: Vec<crate::LogEntry>) -> Failure {
        self.logs = logs;
        self
    }

    fn to_json(&self) -> String {
        let mut out = String::from("{");
        field(&mut out, "code", &self.code);
        out.push(',');
        field(&mut out, "kind", self.kind);
        out.push(',');
        field(&mut out, "message", &self.message);
        out.push(',');
        field(&mut out, "module", &self.module);
        out.push(',');
        field(&mut out, "rendered", &self.rendered);
        if let Some(help) = &self.help {
            out.push(',');
            field(&mut out, "help", help);
        }
        if let Some(path) = &self.data_path {
            out.push(',');
            field(&mut out, "dataPath", path);
        }
        if let (Some(line), Some(column)) = (self.line, self.column) {
            let _ = write!(out, r#","line":{line},"column":{column}"#);
        }
        out.push_str(r#","logs":["#);
        for (index, entry) in self.logs.iter().enumerate() {
            if index > 0 {
                out.push(',');
            }
            out.push('{');
            field(&mut out, "level", &entry.level);
            out.push(',');
            field(&mut out, "prefix", &entry.prefix);
            out.push(',');
            field(&mut out, "text", &entry.text);
            out.push('}');
        }
        out.push_str("]}");
        out
    }
}

impl From<Failure> for napi::Error {
    fn from(failure: Failure) -> napi::Error {
        napi::Error::from_reason(format!("{MARKER}{}", failure.to_json()))
    }
}

fn field(out: &mut String, name: &str, value: &str) {
    string(out, name);
    out.push(':');
    string(out, value);
}

/// A JSON string literal.
fn string(out: &mut String, text: &str) {
    out.push('"');
    for ch in text.chars() {
        match ch {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            ch if (ch as u32) < 0x20 => {
                let _ = write!(out, "\\u{:04x}", ch as u32);
            }
            ch => out.push(ch),
        }
    }
    out.push('"');
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn escapes_json() {
        let mut out = String::new();
        string(&mut out, "a\"b\\c\nd\u{1}");
        assert_eq!(out, r#""a\"b\\c\nd\u0001""#);
    }
}
