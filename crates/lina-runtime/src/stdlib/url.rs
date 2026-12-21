//! `lina::core::URL`: percent-encoding, URI parsing and `compose`.
//!
//! `parseURI` follows the generic URI grammar of RFC 2396: an authority that is not a valid `user@host:port` is
//! kept as a registry-based authority without host and port, and decoded
//! parts replace escapes with their UTF-8 characters.

// Allowed: a percent-decoding cursor compared with the input's length, and
// hex digits below 16.
#![allow(clippy::arithmetic_side_effects, clippy::indexing_slicing)]

use lina_tree::Span;
use lina_value::{Number, ObjectBuilder, Value};

use crate::error::{Result, RuntimeError};
use crate::eval::Interp;
use crate::registry::RegistryBuilder;
use crate::stdlib::util::arg_at;
use crate::stdlib::util::{expecting, text_arg};

pub(crate) const MODULE: &str = "lina::core::URL";

pub(crate) fn register(r: &mut RegistryBuilder) {
    r.func(
        MODULE,
        "encodeURI",
        1,
        1,
        "encodeURI(text: String): String",
        "Percent-encodes a URI, keeping reserved characters except `+`.",
        encode_uri,
    )
    .example(
        r#"URL::encodeURI("https://shop.example/search?q=blue mug")"#,
        r#""https://shop.example/search?q=blue%20mug""#,
    );
    r.func(
        MODULE,
        "encodeURIComponent",
        1,
        1,
        "encodeURIComponent(text: String): String",
        "Percent-encodes everything except letters, digits and `-_.!~*'()`.",
        encode_uri_component,
    )
    .example(
        r#"URL::encodeURIComponent("blue mug & cup")"#,
        r#""blue%20mug%20%26%20cup""#,
    );
    r.func(
        MODULE,
        "decodeURI",
        1,
        1,
        "decodeURI(text: String): String",
        "Decodes every percent escape, and `+` as a space.",
        decode_uri,
    )
    .example(
        r#"URL::decodeURI("https://shop.example/blue%20mug")"#,
        r#""https://shop.example/blue mug""#,
    );
    r.func(
        MODULE,
        "decodeURIComponent",
        1,
        1,
        "decodeURIComponent(text: String): String",
        "Decodes every percent escape, and `+` as a space.",
        decode_uri,
    )
    .example(
        r#"URL::decodeURIComponent("blue%20mug%26cup")"#,
        r#""blue mug&cup""#,
    );
    r.func(
        MODULE,
        "parseURI",
        1,
        1,
        "parseURI(uri: String): URI",
        "The parts of a URI: scheme, authority, user, host, port, path, query and fragment, decoded. A URI that does not parse, or whose escapes do not decode to UTF-8, gives only `isValid: false` and `raw`.",
        parse_uri,
    ).example(r#"URL::parseURI("https://shop.example:8443/orders?id=42#lines")"#, r#"{isValid: true, raw: "https://shop.example:8443/orders?id=42#lines", host: "shop.example", authority: "shop.example:8443", fragment: "lines", path: "/orders", port: 8443, query: "id=42", scheme: "https", isAbsolute: true, isOpaque: false}"#);
    r.func(
        MODULE,
        "compose",
        2,
        2,
        "compose(parts: Array<String>, interpolation: Array<String>): String",
        "Joins the text parts with each value percent-encoded as a URI component: compose([\"/orders/\", \"/lines\"], [id]) puts the encoded id between the two parts. There is one part more than values; any other count fails with `CoercionFailed`.",
        compose,
    ).example(r#"URL::compose(["https://shop.example/search?q=", ""], ["blue mug"])"#, r#""https://shop.example/search?q=blue%20mug""#);
    r.func(
        MODULE,
        "toQueryString",
        1,
        1,
        "toQueryString(params: Object): String\ntoQueryString(params: Null): Null",
        "Encodes an object's entries as a URL query string (`key=value&...`), percent-encoding keys and values. Array values repeat the key for each non-null item; `null` entries are omitted.",
        to_query_string,
    )
    .example(
        r#"URL::toQueryString({q: "blue mug", page: 2, tag: ["sale", "new"]})"#,
        r#""q=blue%20mug&page=2&tag=sale&tag=new""#,
    );
    r.func(
        MODULE,
        "parseQueryString",
        1,
        1,
        "parseQueryString(query: String): Object\nparseQueryString(query: Null): Null",
        "Parses a URL query string (with or without a leading `?`) into an object, percent-decoding keys and values (`+` becomes space). Repeated keys are preserved in order.",
        parse_query_string,
    )
    .example(
        r#"URL::parseQueryString("?q=blue%20mug&page=2")"#,
        r#"{q: "blue mug", page: "2"}"#,
    );
}

/// Characters `encodeURIComponent` keeps.
fn is_unreserved(c: char) -> bool {
    c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.' | '!' | '~' | '*' | '\'' | '(' | ')')
}

/// Characters `encodeURI` keeps in addition (`+` is encoded).
fn is_uri_reserved(c: char) -> bool {
    matches!(c, ';' | ',' | '/' | '?' | ':' | '@' | '&' | '=' | '$' | '#')
}

fn percent_encode(text: &str, keep: impl Fn(char) -> bool) -> String {
    let mut out = String::with_capacity(text.len());
    let mut buffer = [0u8; 4];
    for c in text.chars() {
        if keep(c) {
            out.push(c);
        } else {
            for byte in c.encode_utf8(&mut buffer).bytes() {
                out.push('%');
                out.push_str(&format!("{byte:02X}"));
            }
        }
    }
    out
}

pub(crate) fn encode_component(text: &str) -> String {
    percent_encode(text, is_unreserved)
}

fn encode_uri(_interp: &mut Interp<'_>, args: &[Value], _span: Span) -> Result<Value> {
    let text = text_arg(args, 0)?;
    Ok(Value::string(percent_encode(&text, |c| {
        is_unreserved(c) || is_uri_reserved(c)
    })))
}

fn encode_uri_component(_interp: &mut Interp<'_>, args: &[Value], _span: Span) -> Result<Value> {
    let text = text_arg(args, 0)?;
    Ok(Value::string(encode_component(&text)))
}

fn decode_uri(_interp: &mut Interp<'_>, args: &[Value], _span: Span) -> Result<Value> {
    let text = text_arg(args, 0)?;
    percent_decode(&text, true)
        .map(Value::string)
        .ok_or_else(|| {
            RuntimeError::coercion(format!(
                "`{}` is not valid URL encoding: a `%` must be followed by two hexadecimal digits of UTF-8 text",
                crate::message::cut(&text)
            ))
            .with_kind_label(crate::error::kind::INVALID_ENCODING)
        })
}

/// Decodes percent escapes (and `+` when `plus` is set). `None` when an
/// escape is not `%` and two hex digits, or the bytes are not UTF-8.
fn percent_decode(text: &str, plus: bool) -> Option<String> {
    let bytes = text.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut index = 0;
    while index < bytes.len() {
        match bytes[index] {
            b'%' => {
                let high = bytes
                    .get(index + 1)
                    .and_then(|b| char::from(*b).to_digit(16))?;
                let low = bytes
                    .get(index + 2)
                    .and_then(|b| char::from(*b).to_digit(16))?;
                out.push((high * 16 + low) as u8);
                index += 3;
            }
            b'+' if plus => {
                out.push(b' ');
                index += 1;
            }
            byte => {
                out.push(byte);
                index += 1;
            }
        }
    }
    String::from_utf8(out).ok()
}

fn compose(interp: &mut Interp<'_>, args: &[Value], _span: Span) -> Result<Value> {
    let Some(parts) = arg_at(args, 0).items() else {
        return Err(expecting("Array<String>", arg_at(args, 0).plain()));
    };
    let Some(values) = arg_at(args, 1).items() else {
        return Err(expecting("Array<String>", arg_at(args, 1).plain()));
    };
    // Only text is joined: `[42]` fails (write `["$(42)"]`).
    let part = |value: &Value| -> Result<lina_value::Str> {
        crate::stdlib::util::coerced_text(value).ok_or_else(|| expecting("String", value))
    };
    let text = part;
    let mut out = crate::grow::Text::new(interp);
    if let Some(first) = parts.get(0) {
        out.push_str(&part(&first)?)?;
    }
    for (index, value) in values.iter().enumerate() {
        interp.tick(1)?;
        out.push_str(&encode_component(&text(&value)?))?;
        match parts.get(index + 1) {
            Some(next) => out.push_str(&part(&next)?)?,
            None => {
                return Err(RuntimeError::coercion(
                    "compose has more interpolated values than text parts",
                ));
            }
        }
    }
    // A part after the last value would have no value before it: rather
    // than drop it, fail as for a value too many.
    if parts.len() > values.len() + 1 {
        let values = values.len();
        let plural = if values == 1 { "" } else { "s" };
        return Err(RuntimeError::coercion(format!(
            "compose takes one text part more than its interpolated values, got {} parts for {values} value{plural}",
            parts.len()
        )));
    }
    Ok(Value::string(out.into_string()))
}

fn parse_uri(_interp: &mut Interp<'_>, args: &[Value], _span: Span) -> Result<Value> {
    let raw = text_arg(args, 0)?;
    let mut object = ObjectBuilder::new();
    let invalid = |mut object: ObjectBuilder| {
        object.push("isValid", Value::Bool(false));
        object.push("raw", Value::string(raw.as_str()));
        Ok(Value::object(object.build()))
    };
    let Some(uri) = Uri::parse(&raw) else {
        return invalid(object);
    };
    // A part whose escapes do not decode to UTF-8 makes the URI invalid,
    // rather than come back empty.
    let decoded = |part: Option<&str>| match part {
        None => Some(None),
        Some(part) => percent_decode(part, false).map(Some),
    };
    let (Some(authority), Some(fragment), Some(path), Some(query), Some(user)) = (
        decoded(uri.authority),
        decoded(uri.fragment),
        decoded(uri.path),
        decoded(uri.query),
        decoded(uri.user),
    ) else {
        return invalid(object);
    };
    object.push("isValid", Value::Bool(true));
    object.push("raw", Value::string(raw.as_str()));
    if let Some(host) = uri.host {
        object.push("host", Value::string(host));
    }
    if let Some(authority) = authority {
        object.push("authority", Value::string(authority));
    }
    if let Some(fragment) = fragment {
        object.push("fragment", Value::string(fragment));
    }
    if let Some(path) = path {
        object.push("path", Value::string(path));
    }
    if let Some(port) = uri.port {
        object.push("port", Value::Number(Number::from(port)));
    }
    if let Some(query) = query {
        object.push("query", Value::string(query));
    }
    if let Some(scheme) = uri.scheme {
        object.push("scheme", Value::string(scheme));
    }
    if let Some(user) = user {
        object.push("user", Value::string(user));
    }
    object.push("isAbsolute", Value::Bool(uri.scheme.is_some()));
    object.push("isOpaque", Value::Bool(uri.opaque));
    Ok(Value::object(object.build()))
}

#[derive(Debug, Default)]
struct Uri<'a> {
    scheme: Option<&'a str>,
    authority: Option<&'a str>,
    user: Option<&'a str>,
    host: Option<&'a str>,
    port: Option<i64>,
    path: Option<&'a str>,
    query: Option<&'a str>,
    fragment: Option<&'a str>,
    opaque: bool,
}

/// Characters allowed anywhere in a URI component, besides escapes:
/// unreserved and reserved ASCII, and any non-ASCII character that is not
/// a control or space character.
fn is_uric(c: char) -> bool {
    is_unreserved(c)
        || matches!(c, ';' | '/' | '?' | ':' | '@' | '&' | '=' | '+' | '$' | ',')
        || (!c.is_ascii() && !c.is_control() && !c.is_whitespace())
}

/// True when every character is allowed by `allowed` or is part of a valid
/// percent escape.
fn valid_chars(text: &str, allowed: impl Fn(char) -> bool) -> bool {
    let bytes = text.as_bytes();
    let mut chars = text.char_indices();
    while let Some((index, c)) = chars.next() {
        if c == '%' {
            let valid = bytes.get(index + 1).is_some_and(u8::is_ascii_hexdigit)
                && bytes.get(index + 2).is_some_and(u8::is_ascii_hexdigit);
            if !valid {
                return false;
            }
            chars.next();
            chars.next();
        } else if !allowed(c) {
            return false;
        }
    }
    true
}

impl<'a> Uri<'a> {
    fn parse(text: &'a str) -> Option<Uri<'a>> {
        let mut uri = Uri::default();
        let mut rest = text;
        // A colon before any `/`, `?` or `#` ends a scheme.
        let delimiter = rest.find([':', '/', '?', '#']);
        if let Some(position) = delimiter
            && rest.as_bytes()[position] == b':'
        {
            let scheme = &rest[..position];
            let mut chars = scheme.chars();
            let valid = chars.next().is_some_and(|c| c.is_ascii_alphabetic())
                && chars.all(|c| c.is_ascii_alphanumeric() || matches!(c, '+' | '-' | '.'));
            if !valid {
                return None;
            }
            uri.scheme = Some(scheme);
            rest = &rest[position + 1..];
            if rest.is_empty() {
                return None;
            }
        }
        let (body, fragment) = match rest.find('#') {
            Some(position) => (&rest[..position], Some(&rest[position + 1..])),
            None => (rest, None),
        };
        if let Some(fragment) = fragment {
            if !valid_chars(fragment, is_uric) {
                return None;
            }
            uri.fragment = Some(fragment);
        }
        if uri.scheme.is_some() && !body.starts_with('/') {
            // An opaque URI such as `mailto:…` or `urn:…`.
            if body.is_empty() || !valid_chars(body, is_uric) {
                return None;
            }
            uri.opaque = true;
            return Some(uri);
        }
        let (body, query) = match body.find('?') {
            Some(position) => (&body[..position], Some(&body[position + 1..])),
            None => (body, None),
        };
        if let Some(query) = query {
            if !valid_chars(query, is_uric) {
                return None;
            }
            uri.query = Some(query);
        }
        let path = match body.strip_prefix("//") {
            Some(after) => {
                let end = after.find('/').unwrap_or(after.len());
                let authority = &after[..end];
                if !authority.is_empty() {
                    uri.parse_authority(authority)?;
                }
                &after[end..]
            }
            None => body,
        };
        let path_char = |c: char| is_uric(c) && c != '?';
        if !valid_chars(path, path_char) {
            return None;
        }
        uri.path = Some(path);
        Some(uri)
    }

    fn parse_authority(&mut self, authority: &'a str) -> Option<()> {
        self.authority = Some(authority);
        if let Some((user, host, port)) = server_authority(authority) {
            self.user = user;
            self.host = Some(host);
            self.port = port;
            return Some(());
        }
        // A registry-based authority: no `[`, and only these characters.
        let registry_char = |c: char| {
            is_unreserved(c)
                || matches!(c, '$' | ',' | ';' | ':' | '@' | '&' | '=' | '+')
                || (!c.is_ascii() && !c.is_control() && !c.is_whitespace())
        };
        valid_chars(authority, registry_char).then_some(())
    }
}

/// Splits a server-based authority into user information, host and port.
#[allow(clippy::type_complexity)]
fn server_authority(authority: &str) -> Option<(Option<&str>, &str, Option<i64>)> {
    let (user, host_port) = match authority.rfind('@') {
        Some(position) => (Some(&authority[..position]), &authority[position + 1..]),
        None => (None, authority),
    };
    if let Some(user) = user {
        let user_char = |c: char| {
            is_unreserved(c)
                || matches!(c, ';' | ':' | '&' | '=' | '+' | '$' | ',')
                || (!c.is_ascii() && !c.is_control() && !c.is_whitespace())
        };
        if !valid_chars(user, user_char) {
            return None;
        }
    }
    let (host, port) = if host_port.starts_with('[') {
        let end = host_port.find(']')?;
        let host = &host_port[..=end];
        if !valid_ipv6(&host[1..end]) {
            return None;
        }
        (host, &host_port[end + 1..])
    } else {
        match host_port.rfind(':') {
            Some(position) => (&host_port[..position], &host_port[position..]),
            None => (host_port, ""),
        }
    };
    let port = match port.strip_prefix(':') {
        None if port.is_empty() => None,
        None => return None,
        Some("") => None,
        Some(digits) if digits.bytes().all(|b| b.is_ascii_digit()) => {
            Some(digits.parse::<i32>().ok()?.into())
        }
        Some(_) => return None,
    };
    if host.starts_with('[') || valid_ipv4(host) || valid_hostname(host) {
        Some((user, host, port))
    } else {
        None
    }
}

fn valid_ipv4(host: &str) -> bool {
    let parts: Vec<_> = host.split('.').collect();
    parts.len() == 4
        && parts.iter().all(|part| {
            !part.is_empty()
                && part.len() <= 3
                && part.bytes().all(|b| b.is_ascii_digit())
                && part.parse::<u16>().is_ok_and(|n| n <= 255)
        })
}

fn valid_hostname(host: &str) -> bool {
    if host.is_empty() {
        return false;
    }
    let host = host.strip_suffix('.').unwrap_or(host);
    !host.is_empty()
        && host.split('.').all(|label| {
            let bytes = label.as_bytes();
            !bytes.is_empty()
                && bytes[0].is_ascii_alphanumeric()
                && bytes[bytes.len() - 1].is_ascii_alphanumeric()
                && bytes
                    .iter()
                    .all(|b| b.is_ascii_alphanumeric() || *b == b'-')
        })
}

fn valid_ipv6(address: &str) -> bool {
    address.parse::<std::net::Ipv6Addr>().is_ok()
}

fn scalar_query_text(v: &Value) -> Option<String> {
    match v.plain() {
        Value::String(s) => Some(s.to_string()),
        Value::Key(k) => Some(k.name.to_string()),
        Value::Number(n) => Some(n.to_canonical_string()),
        Value::Bool(b) => Some(if *b { "true" } else { "false" }.to_owned()),
        other => crate::coerce::to_string(other, None).ok(),
    }
}

fn to_query_string(interp: &mut Interp<'_>, args: &[Value], _span: Span) -> Result<Value> {
    let first = arg_at(args, 0).plain();
    if first.is_null() {
        return Ok(Value::Null);
    }
    let Some(obj) = first.as_object() else {
        return Err(expecting("Object", first));
    };
    let mut out = crate::grow::Text::new(interp);
    for (key, value) in obj.entries() {
        interp.tick(1)?;
        let enc_key = encode_component(&key.name);
        let mut append = |item: &Value| -> Result<()> {
            if item.plain().is_null() {
                return Ok(());
            }
            let text = scalar_query_text(item).ok_or_else(|| expecting("String", item.plain()))?;
            if !out.is_empty() {
                out.push_str("&")?;
            }
            out.push_str(&enc_key)?;
            out.push_str("=")?;
            out.push_str(&encode_component(&text))
        };
        match value.plain() {
            Value::Array(items) => {
                for item in items.iter() {
                    interp.tick(1)?;
                    append(item)?;
                }
            }
            other => append(other)?,
        }
    }
    Ok(Value::string(out.into_string()))
}

fn parse_query_string(interp: &mut Interp<'_>, args: &[Value], _span: Span) -> Result<Value> {
    let first = arg_at(args, 0).plain();
    if first.is_null() {
        return Ok(Value::Null);
    }
    let raw = text_arg(args, 0)?;
    let query = raw.strip_prefix('?').unwrap_or(&raw);
    let mut builder = ObjectBuilder::new();
    if query.is_empty() {
        return Ok(Value::Object(builder.build()));
    }
    for pair in query.split('&') {
        interp.tick(1)?;
        if pair.is_empty() {
            continue;
        }
        let (raw_k, raw_v) = match pair.split_once('=') {
            Some((k, v)) => (k, v),
            None => (pair, ""),
        };
        let key = percent_decode(raw_k, true).ok_or_else(|| {
            RuntimeError::coercion(format!(
                "`{}` is not valid URL encoding: a `%` must be followed by two hexadecimal digits of UTF-8 text",
                crate::message::cut(raw_k)
            ))
            .with_kind_label(crate::error::kind::INVALID_ENCODING)
        })?;
        let val = percent_decode(raw_v, true).ok_or_else(|| {
            RuntimeError::coercion(format!(
                "`{}` is not valid URL encoding: a `%` must be followed by two hexadecimal digits of UTF-8 text",
                crate::message::cut(raw_v)
            ))
            .with_kind_label(crate::error::kind::INVALID_ENCODING)
        })?;
        interp.check_string_len(key.len())?;
        interp.check_string_len(val.len())?;
        interp.check_len(builder.len().saturating_add(1))?;
        builder.push(key, Value::string(val));
    }
    let out = Value::Object(builder.build());
    interp.check_size(&out)?;
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::RunOptions;
    use crate::stdlib::util::call_builtin;

    fn call(name: &str, args: &[Value]) -> Result<Value> {
        call_builtin(MODULE, name, args, &RunOptions::default())
    }

    fn text(name: &str, input: &str) -> String {
        call(name, &[Value::string(input)])
            .unwrap()
            .as_str()
            .unwrap_or_default()
            .to_owned()
    }

    #[test]
    fn encoding_keeps_the_documented_characters() {
        assert_eq!(text("encodeURI", ";,/?:@&=+$#"), ";,/?:@&=%2B$#");
        assert_eq!(text("encodeURI", "a b%"), "a%20b%25");
        assert_eq!(text("encodeURIComponent", "a+b/c~!*'()"), "a%2Bb%2Fc~!*'()");
        assert_eq!(text("encodeURIComponent", "€"), "%E2%82%AC");
    }

    #[test]
    fn decoding_handles_plus_and_bad_escapes() {
        assert_eq!(text("decodeURI", "a+b%2Fc%c3%a4"), "a b/cä");
        assert!(call("decodeURIComponent", &[Value::string("%C3%28")]).is_err());
        let error = call("decodeURI", &[Value::string("10%")]).unwrap_err();
        assert_eq!(
            error.message,
            "`10%` is not valid URL encoding: a `%` must be followed by two hexadecimal digits of UTF-8 text"
        );
    }

    #[test]
    fn compose_encodes_interpolated_values() {
        let parts = Value::array(vec![Value::string("/a/"), Value::string("/b")]);
        let values = Value::array(vec![Value::string("x y&z")]);
        let composed = call("compose", &[parts, values]).unwrap();
        assert_eq!(composed.as_str(), Some("/a/x%20y%26z/b"));
    }

    #[test]
    fn compose_refuses_parts_no_value_comes_before() {
        let parts = Value::array(vec![Value::string("a"), Value::string("b")]);
        let error = call("compose", &[parts, Value::array(Vec::new())]).unwrap_err();
        assert!(
            error.to_string().contains("got 2 parts for 0 values"),
            "{error}"
        );
    }

    #[test]
    fn parse_uri_refuses_escapes_that_are_not_utf8() {
        let result = call("parseURI", &[Value::string("http://h/a%FFb?q=1")]).unwrap();
        let object = result.as_object().unwrap();
        assert_eq!(object.get("isValid"), Some(&Value::Bool(false)));
        assert_eq!(object.get("path"), None);
    }

    fn parsed(uri: &str) -> String {
        format!("{:?}", call("parseURI", &[Value::string(uri)]).unwrap())
    }

    #[test]
    fn parse_uri_splits_and_decodes_parts() {
        let full = Uri::parse("https://ops:s@host.example:8443/a%20b?q=1#f").unwrap();
        assert_eq!(full.scheme, Some("https"));
        assert_eq!(full.user, Some("ops:s"));
        assert_eq!(full.host, Some("host.example"));
        assert_eq!(full.port, Some(8443));
        assert_eq!(full.path, Some("/a%20b"));
        assert_eq!(full.query, Some("q=1"));
        assert_eq!(full.fragment, Some("f"));
        assert!(parsed("http://h/a%20b").contains("\"/a b\""));
        let ipv6 = Uri::parse("http://[2001:db8::7]:8080/").unwrap();
        assert_eq!(ipv6.host, Some("[2001:db8::7]"));
        assert!(Uri::parse("mailto:x@example.org").unwrap().opaque);
    }

    #[test]
    fn parse_uri_falls_back_to_a_registry_authority() {
        let registry = Uri::parse("http://a_b:80/x").unwrap();
        assert_eq!(registry.authority, Some("a_b:80"));
        assert_eq!(registry.host, None);
        assert_eq!(registry.port, None);
        let no_port = Uri::parse("ftp://host:/p").unwrap();
        assert_eq!(no_port.host, Some("host"));
        assert_eq!(no_port.port, None);
    }

    #[test]
    fn parse_uri_reports_invalid_uris() {
        for invalid in [
            "http://exa mple.com/",
            "http:",
            "1http://x",
            "a/b%zz",
            "http://[::1/",
        ] {
            assert!(Uri::parse(invalid).is_none(), "{invalid}");
        }
        assert!(parsed("http:").contains("isValid: false") || parsed("http:").contains("false"));
    }
}
