//! `lina::module::Mime`: parsing and writing media types.
//!
//! A media type is `{type, subtype, parameters}`. `fromString` lower-cases
//! the type and subtype, trims parameter names and keeps parameter values
//! as written apart from their quotes.

use lina_tree::Span;
use lina_value::{Object, ObjectBuilder, Value};

use crate::error::{Result, RuntimeError};
use crate::eval::Interp;
use crate::registry::RegistryBuilder;
use crate::stdlib::util::arg_at;
use crate::stdlib::util::{expecting, text_arg};

pub(crate) const MODULE: &str = "lina::module::Mime";

pub(crate) fn register(r: &mut RegistryBuilder) {
    r.func(
        MODULE,
        "fromString",
        1,
        1,
        "fromString(mimeType: String): Result<MimeType, MimeTypeError>",
        "Parses a media type such as `text/csv; charset=UTF-8` into `{success, result}` or `{success: false, error}`. The type, subtype and parameter names are lower-cased; a quoted value loses its quotes and backslash escapes. A parameter without `=` or a name fails, and so does a quoted value that is not closed or that text follows; an empty parameter, as after a trailing `;`, is skipped.",
        from_string,
    ).example(r#"Mime::fromString("text/csv; charset=UTF-8")"#, r#"{success: true, result: {"type": "text", subtype: "csv", parameters: {charset: "UTF-8"}}}"#);
    r.func(
        MODULE,
        "toString",
        1,
        1,
        "toString(mimeType: MimeType): String",
        "Writes a media type, quoting a parameter value that is empty or holds a space, a separator, a control or a character outside ASCII. Missing or null `parameters` are none; other values that are not an object fail. A type, subtype or parameter name that is not a token (RFC 2045), and a parameter value with a control character other than a tab, fail with `InvalidArgument`: a line break would start another header.",
        to_string,
    ).example(r#"Mime::toString({"type": "application", subtype: "json", parameters: {charset: "UTF-8"}})"#, r#""application/json;charset=UTF-8""#);
    // The type checker rejects `isHandledBy(fromString(…).result, …)`:
    // `result` may be null.
    r.func(
        MODULE,
        "isHandledBy",
        2,
        2,
        "isHandledBy(handledMimeType: MimeType, mimeType: MimeType): Boolean",
        "Whether a handler for the first media type accepts the second. `*` matches any type or subtype; names compare ignoring ASCII case, and parameters are ignored.",
        is_handled_by,
    ).example(r#"Mime::isHandledBy({"type": "text", subtype: "*", parameters: {}}, {"type": "text", subtype: "csv", parameters: {}})"#, r#"true"#);
}

fn from_string(_interp: &mut Interp<'_>, args: &[Value], _span: Span) -> Result<Value> {
    let text = text_arg(args, 0)?;
    let mut outcome = ObjectBuilder::new();
    match parse(&text) {
        Ok(mime) => {
            outcome.push("success", Value::Bool(true));
            outcome.push("result", Value::object(mime));
        }
        Err(reason) => {
            let mut error = ObjectBuilder::new();
            error.push(
                "message",
                Value::string(if text.is_empty() {
                    "the empty string is not a MIME type".to_owned()
                } else {
                    format!("`{text}` is not a MIME type: {reason}")
                }),
            );
            outcome.push("success", Value::Bool(false));
            outcome.push("error", Value::object(error.build()));
        }
    }
    Ok(Value::object(outcome.build()))
}

/// Parses `type/subtype; name=value; …`. Fails, saying why, without a
/// slash before the first `;` (`<x>&amp;</x>` has none), with an empty
/// type or subtype (`/`, `text/`), or with a parameter that has no `=` or
/// no name (`text/plain; utf-8`, `text/plain; =x`).
fn parse(text: &str) -> std::result::Result<Object, &'static str> {
    let mut segments = split_outside_quotes(text).into_iter();
    let (kind, subtype) = segments
        .next()
        .unwrap_or_default()
        .split_once('/')
        .ok_or("it has no subtype")?;
    if kind.trim().is_empty() {
        return Err("the type is empty");
    }
    if subtype.trim().is_empty() {
        return Err("the subtype is empty");
    }
    let mut parameters: Vec<(String, String)> = Vec::new();
    for segment in segments {
        // A trailing `;` is common and harmless; a parameter without a
        // name or `=` is no parameter, and fails rather than vanish.
        if segment.trim().is_empty() {
            continue;
        }
        let (name, value) = segment.split_once('=').ok_or("a parameter has no `=`")?;
        // Names are case-insensitive (RFC 2045), so they are lower-cased like
        // the type; a quoted value loses its quotes and backslash escapes.
        let name = name.trim().to_lowercase();
        if name.is_empty() {
            return Err("a parameter name is empty");
        }
        let value = unquote(value.trim())?;
        match parameters
            .iter_mut()
            .find(|(existing, _)| *existing == name)
        {
            Some(entry) => entry.1 = value,
            None => parameters.push((name, value)),
        }
    }
    let mut params = ObjectBuilder::new();
    for (name, value) in parameters {
        params.push(name.as_str(), Value::string(value));
    }
    let mut mime = ObjectBuilder::new();
    mime.push("type", Value::string(kind.trim().to_lowercase()));
    mime.push("subtype", Value::string(subtype.trim().to_lowercase()));
    mime.push("parameters", Value::object(params.build()));
    Ok(mime.build())
}

/// A parameter value: the text of a quoted string, with `\x` read as `x`,
/// or the value as it is. A quoted string must be closed and end the
/// value, so no text is dropped.
fn unquote(value: &str) -> std::result::Result<String, &'static str> {
    let Some(body) = value.strip_prefix('"') else {
        return Ok(value.to_owned());
    };
    let mut out = String::with_capacity(body.len());
    let mut chars = body.chars();
    while let Some(c) = chars.next() {
        match c {
            '"' if chars.as_str().is_empty() => return Ok(out),
            '"' => return Err("text follows a quoted parameter value"),
            '\\' => out.extend(chars.next()),
            c => out.push(c),
        }
    }
    Err("a quoted parameter value is not closed")
}

/// Splits at `;` except inside double quotes, where `\"` does not end
/// the quotes.
fn split_outside_quotes(text: &str) -> Vec<&str> {
    let mut segments = Vec::new();
    let mut quoted = false;
    let mut escaped = false;
    let mut start = 0;
    for (index, c) in text.char_indices() {
        if escaped {
            escaped = false;
            continue;
        }
        match c {
            '\\' if quoted => escaped = true,
            '"' => quoted = !quoted,
            ';' if !quoted => {
                segments.push(&text[start..index]);
                start = index.saturating_add(1);
            }
            _ => {}
        }
    }
    segments.push(&text[start..]);
    segments
}

fn to_string(_interp: &mut Interp<'_>, args: &[Value], _span: Span) -> Result<Value> {
    // A missing type or subtype is an error; missing parameters are none.
    let empty = Object::new();
    let mime = match arg_at(args, 0).as_object() {
        Some(object) => Mime {
            kind: object
                .get("type")
                .and_then(Value::as_str)
                .unwrap_or_default(),
            subtype: object
                .get("subtype")
                .and_then(Value::as_str)
                .unwrap_or_default(),
            // Missing or null parameters are none; anything else that is no
            // object fails rather than vanish.
            parameters: match object.get("parameters").map(Value::plain) {
                None | Some(Value::Null) => &empty,
                Some(Value::Object(parameters)) => parameters,
                Some(other) => return Err(expecting("Object", other)),
            },
        },
        None => mime_arg(arg_at(args, 0))?,
    };
    for (part, name) in [(mime.kind, "type"), (mime.subtype, "subtype")] {
        if part.trim().is_empty() {
            return Err(crate::message::invalid_argument(format!(
                "a MIME type needs a {name}, but `{name}` is missing or empty"
            )));
        }
        // The text goes into headers: a line break in it would start one.
        if !is_token(part) {
            return Err(not_a_token(&format!("the {name}"), part));
        }
    }
    let mut out = format!("{}/{}", mime.kind, mime.subtype);
    for (name, value) in mime.parameters.iter() {
        let value =
            crate::stdlib::util::coerced_text(value).ok_or_else(|| expecting("String", value))?;
        if !is_token(&name.name) {
            return Err(not_a_token("a parameter name", &name.name));
        }
        // A quoted value holds no control characters but the tab (RFC 822
        // `qtext`).
        if value.chars().any(|c| c.is_control() && c != '\t') {
            return Err(crate::message::invalid_argument(format!(
                "the value of the parameter `{}` holds a control character, which a MIME type cannot hold",
                name.name
            )));
        }
        out.push(';');
        out.push_str(&name.name);
        out.push('=');
        out.push_str(&quote_if_needed(&value));
    }
    Ok(Value::string(out))
}

/// Whether text is a token (RFC 2045): not empty, and only ASCII that is
/// no space, control or separator.
fn is_token(text: &str) -> bool {
    let special = |c: char| {
        c.is_whitespace()
            || c.is_control()
            || matches!(
                c,
                '(' | ')'
                    | '<'
                    | '>'
                    | '@'
                    | ','
                    | ';'
                    | ':'
                    | '\\'
                    | '"'
                    | '/'
                    | '['
                    | ']'
                    | '?'
                    | '='
            )
    };
    !text.is_empty() && !text.chars().any(|c| special(c) || !c.is_ascii())
}

fn not_a_token(what: &str, text: &str) -> RuntimeError {
    crate::message::invalid_argument(format!(
        "{what} `{}` of a MIME type is not a token: it holds a space, a control character, a separator such as `/` or `;`, or a character outside ASCII",
        text.escape_debug()
    ))
}

/// Quotes a parameter value that is no token (RFC 2045): one that is
/// empty or holds a space, a control, a separator or a character outside
/// ASCII.
fn quote_if_needed(value: &str) -> String {
    if is_token(value) {
        return value.to_owned();
    }
    let mut out = String::with_capacity(value.len().saturating_add(2));
    out.push('"');
    for c in value.chars() {
        if matches!(c, '"' | '\\') {
            out.push('\\');
        }
        out.push(c);
    }
    out.push('"');
    out
}

struct Mime<'v> {
    kind: &'v str,
    subtype: &'v str,
    parameters: &'v Object,
}

fn mime_arg(value: &Value) -> Result<Mime<'_>> {
    let Some(object) = value.as_object() else {
        return Err(expecting("MimeType", value.plain()));
    };
    let field = |name: &str| -> Result<&Value> {
        object.get(name).ok_or_else(|| {
            RuntimeError::type_error(format!("a MimeType must have the field `{name}`"))
        })
    };
    let text = |name: &str| -> Result<&str> {
        let value = field(name)?;
        value
            .as_str()
            .ok_or_else(|| expecting("String", value.plain()))
    };
    let parameters = field("parameters")?;
    let parameters = parameters
        .as_object()
        .ok_or_else(|| expecting("Object", parameters.plain()))?;
    Ok(Mime {
        kind: text("type")?,
        subtype: text("subtype")?,
        parameters,
    })
}

/// `isHandledBy(handler, mime)`.
fn is_handled_by(_interp: &mut Interp<'_>, args: &[Value], _span: Span) -> Result<Value> {
    // A MIME type object needs a `type` and a `subtype` String; an object
    // without them describes no media type.
    let parts = |value: &Value| -> Result<(Option<String>, Option<String>)> {
        let fields = value.as_object().and_then(|object| {
            let part = |name: &str| object.get(name).and_then(Value::as_str).map(str::to_owned);
            Some((part("type")?, part("subtype")?))
        });
        match fields {
            Some((kind, subtype)) => Ok((Some(kind), Some(subtype))),
            None => Err(expecting("MimeType", value.plain())),
        }
    };
    let (handler_kind, handler_subtype) = parts(arg_at(args, 0))?;
    let (kind, subtype) = parts(arg_at(args, 1))?;
    Ok(Value::Bool(handles_parts(
        (handler_kind.as_deref(), handler_subtype.as_deref()),
        (kind.as_deref(), subtype.as_deref()),
    )))
}

/// Whether a handler for one media type accepts another. `*` matches any
/// type or subtype, and a subtype such as `*+json` matches any subtype with
/// that suffix. Names compare ignoring ASCII case (RFC 2045); parameters
/// are ignored.
#[cfg(test)]
fn handles(handler: &Mime<'_>, mime: &Mime<'_>) -> bool {
    handles_parts(
        (Some(handler.kind), Some(handler.subtype)),
        (Some(mime.kind), Some(mime.subtype)),
    )
}

/// [`handles`] on the type and subtype, either of which may be missing.
fn handles_parts(
    (handler_kind, handler_subtype): (Option<&str>, Option<&str>),
    (kind, subtype): (Option<&str>, Option<&str>),
) -> bool {
    let same = |a: Option<&str>, b: Option<&str>| match (a, b) {
        (Some(a), Some(b)) => a.eq_ignore_ascii_case(b),
        _ => a == b,
    };
    let kind = handler_kind == Some("*") || same(handler_kind, kind);
    let subtype = handler_subtype == Some("*")
        || same(handler_subtype, subtype)
        || handler_subtype
            .and_then(|handler| handler.strip_prefix('*'))
            .is_some_and(|suffix| {
                !suffix.is_empty()
                    && subtype.is_some_and(|subtype| {
                        subtype
                            .len()
                            .checked_sub(suffix.len())
                            .and_then(|start| subtype.get(start..))
                            .is_some_and(|end| end.eq_ignore_ascii_case(suffix))
                    })
            });
    kind && subtype
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::RunOptions;
    use crate::stdlib::util::call_builtin;

    fn call(name: &str, args: &[Value]) -> Result<Value> {
        call_builtin(MODULE, name, args, &RunOptions::default())
    }

    #[test]
    fn from_string_normalises_type_and_keeps_values() {
        let parsed = call(
            "fromString",
            &[Value::string("Text/Plain ;  charset = utf-8; b=\"a b\"")],
        )
        .unwrap();
        assert_eq!(
            format!("{parsed:?}"),
            r#"{"success": true, "result": {"type": "text", "subtype": "plain", "parameters": {"charset": "utf-8", "b": "a b"}}}"#
        );
        let failed = call("fromString", &[Value::string("jsondata")]).unwrap();
        assert_eq!(
            format!("{failed:?}"),
            r#"{"success": false, "error": {"message": "`jsondata` is not a MIME type: it has no subtype"}}"#
        );
    }

    #[test]
    fn from_string_skips_empty_parameters_and_refuses_broken_ones() {
        let parsed = call("fromString", &[Value::string("text/plain; a=1;")]).unwrap();
        assert_eq!(
            format!("{parsed:?}"),
            r#"{"success": true, "result": {"type": "text", "subtype": "plain", "parameters": {"a": "1"}}}"#
        );
        for (text, why) in [
            ("text/plain; utf-8", "a parameter has no `=`"),
            ("text/plain; =x", "a parameter name is empty"),
            (
                "text/plain; charset=\"utf-8\"junk",
                "text follows a quoted parameter value",
            ),
            (
                "text/plain; charset=\"utf-8",
                "a quoted parameter value is not closed",
            ),
            (
                "text/plain; a=\"x\\\"",
                "a quoted parameter value is not closed",
            ),
        ] {
            let failed = call("fromString", &[Value::string(text)]).unwrap();
            assert!(format!("{failed:?}").contains(why), "{text}: {failed:?}");
        }
    }

    #[test]
    fn to_string_quotes_special_values() {
        let parsed = call(
            "fromString",
            &[Value::string("application/xml; charset=UTF-8; x=\"a;b\"")],
        )
        .unwrap();
        let result = parsed.as_object().and_then(|o| o.get("result")).unwrap();
        let written = call("toString", std::slice::from_ref(result)).unwrap();
        assert_eq!(
            written.as_str(),
            Some("application/xml;charset=UTF-8;x=\"a;b\"")
        );
    }

    #[test]
    fn to_string_refuses_parameters_that_are_no_object() {
        let mime = |parameters: Value| {
            Value::object(Object::from_entries(vec![
                (lina_value::Key::new("type"), Value::string("text")),
                (lina_value::Key::new("subtype"), Value::string("plain")),
                (lina_value::Key::new("parameters"), parameters),
            ]))
        };
        let written = call("toString", &[mime(Value::Null)]).unwrap();
        assert_eq!(written.as_str(), Some("text/plain"));
        let error = call("toString", &[mime(Value::string("charset=UTF-8"))]).unwrap_err();
        assert!(error.message.contains("expected"), "{error}");
    }

    #[test]
    fn values_that_are_no_tokens_round_trip() {
        let written = Value::string("text/plain;a=\"\";b=\"é\";c=\"q\\\"t;\\\\\"");
        let parsed = call("fromString", std::slice::from_ref(&written)).unwrap();
        let result = parsed.as_object().and_then(|o| o.get("result")).unwrap();
        assert_eq!(
            format!("{result:?}"),
            r#"{"type": "text", "subtype": "plain", "parameters": {"a": "", "b": "é", "c": "q\"t;\\"}}"#
        );
        let again = call("toString", std::slice::from_ref(result)).unwrap();
        assert_eq!(again.as_str(), written.as_str());
    }

    #[test]
    fn handlers_match_wildcards_and_suffixes() {
        let empty = Object::new();
        let mime = |kind, subtype| Mime {
            kind,
            subtype,
            parameters: &empty,
        };
        assert!(handles(
            &mime("application", "*"),
            &mime("application", "json")
        ));
        assert!(handles(&mime("*", "*"), &mime("text", "csv")));
        assert!(handles(
            &mime("application", "*+json"),
            &mime("application", "vnd+json")
        ));
        assert!(!handles(
            &mime("application", "json"),
            &mime("application", "*")
        ));
        assert!(handles(
            &mime("Application", "JSON"),
            &mime("application", "json")
        ));
        assert!(handles(
            &mime("application", "*+JSON"),
            &mime("application", "vnd+json")
        ));
    }
}
