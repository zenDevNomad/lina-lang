//! `lina::util::Validate`: common data-validation predicates and field checks.

#![allow(clippy::arithmetic_side_effects, clippy::indexing_slicing)]

use std::sync::OnceLock;

use lina_tree::Span;
use lina_value::Value;
use regex::Regex;

use crate::error::Result;
use crate::eval::Interp;
use crate::registry::{NullPolicy, RegistryBuilder};
use crate::stdlib::util::{arg_at, expecting};

pub(crate) const MODULE: &str = "lina::util::Validate";

pub(crate) fn register(r: &mut RegistryBuilder) {
    r.func(
        MODULE,
        "isEmail",
        1,
        1,
        "isEmail(text: String | Null): Boolean",
        "True when `text` is a valid email address (`local@domain.tld`). Returns `false` for `null` or blank text.",
        is_email,
    )
    .nulls(NullPolicy::Accepts)
    .example(r#"Validate::isEmail("ada@example.org")"#, r#"true"#);

    r.func(
        MODULE,
        "isUuid",
        1,
        1,
        "isUuid(text: String | Null): Boolean",
        "True when `text` is a canonical 36-character UUID (`xxxxxxxx-xxxx-xxxx-xxxx-xxxxxxxxxxxx`), case-insensitively.",
        is_uuid,
    )
    .nulls(NullPolicy::Accepts)
    .example(
        r#"Validate::isUuid("550e8400-e29b-41d4-a716-446655440000")"#,
        r#"true"#,
    );

    r.func(
        MODULE,
        "isUrl",
        1,
        1,
        "isUrl(text: String | Null): Boolean",
        "True when `text` is a valid `http` or `https` URL with a non-empty host.",
        is_url,
    )
    .nulls(NullPolicy::Accepts)
    .example(
        r#"Validate::isUrl("https://lina.example/orders?page=1")"#,
        r#"true"#,
    );

    r.func(
        MODULE,
        "isIpv4",
        1,
        1,
        "isIpv4(text: String | Null): Boolean",
        "True when `text` is a dotted-quad IPv4 address with four octets from `0` to `255` and no leading zeros.",
        is_ipv4,
    )
    .nulls(NullPolicy::Accepts)
    .example(r#"Validate::isIpv4("192.168.1.42")"#, r#"true"#);

    r.func(
        MODULE,
        "isPhoneE164",
        1,
        1,
        "isPhoneE164(text: String | Null): Boolean",
        "True when `text` matches E.164 international phone format (`+` followed by 7 to 15 digits, starting with 1-9).",
        is_phone_e164,
    )
    .nulls(NullPolicy::Accepts)
    .example(r#"Validate::isPhoneE164("+4315550199")"#, r#"true"#);

    r.func(
        MODULE,
        "isLuhn",
        1,
        1,
        "isLuhn(text: String | Null): Boolean",
        "True when `text` passes the Luhn checksum (12 to 19 ASCII digits; spaces and hyphens are ignored).",
        is_luhn,
    )
    .nulls(NullPolicy::Accepts)
    .example(r#"Validate::isLuhn("4532 0151 1283 0366")"#, r#"true"#);

    r.func(
        MODULE,
        "isJson",
        1,
        1,
        "isJson(text: String | Null): Boolean",
        "True when `text` is a valid RFC 8259 JSON document.",
        is_json,
    )
    .nulls(NullPolicy::Accepts)
    .example(r#"Validate::isJson("{\"id\":1,\"ok\":true}")"#, r#"true"#);

    r.func(
        MODULE,
        "missingFields",
        2,
        2,
        "missingFields(object: Object | Null, required: Array<String>): Array<String>",
        "The names in `required` that are missing from `object` or whose value is `null`, in the order listed. For a `null` object, every required name is returned.",
        missing_fields,
    )
    .nulls(NullPolicy::Accepts)
    .example(
        r#"Validate::missingFields({id: "A1", email: null}, ["id", "email", "total"])"#,
        r#"["email", "total"]"#,
    );
}

fn opt_text(args: &[Value]) -> Result<Option<&str>> {
    let v = arg_at(args, 0).plain();
    if v.is_null() {
        return Ok(None);
    }
    match v {
        Value::String(s) => Ok(Some(s)),
        Value::Key(k) => Ok(Some(&k.name)),
        _ => Err(expecting("String", v)),
    }
}

fn is_email(_interp: &mut Interp<'_>, args: &[Value], _span: Span) -> Result<Value> {
    static RE: OnceLock<Option<Regex>> = OnceLock::new();
    let Some(text) = opt_text(args)? else {
        return Ok(Value::Bool(false));
    };
    if text.len() > 254 {
        return Ok(Value::Bool(false));
    }
    let Some(re) = RE
        .get_or_init(|| {
            Regex::new(r"^[A-Za-z0-9.!#$%&'*+/=?^_`{|}~-]{1,64}@[A-Za-z0-9](?:[A-Za-z0-9-]{0,61}[A-Za-z0-9])?(?:\.[A-Za-z0-9](?:[A-Za-z0-9-]{0,61}[A-Za-z0-9])?)+$")
                .ok()
        })
        .as_ref()
    else {
        return Ok(Value::Bool(false));
    };
    let valid = re.is_match(text)
        && !text.starts_with('.')
        && !text.contains("..")
        && !text
            .split('@')
            .next()
            .is_some_and(|local| local.ends_with('.'));
    Ok(Value::Bool(valid))
}

fn is_uuid(_interp: &mut Interp<'_>, args: &[Value], _span: Span) -> Result<Value> {
    let Some(text) = opt_text(args)? else {
        return Ok(Value::Bool(false));
    };
    let bytes = text.as_bytes();
    if bytes.len() != 36 {
        return Ok(Value::Bool(false));
    }
    let valid = bytes.iter().enumerate().all(|(i, &b)| match i {
        8 | 13 | 18 | 23 => b == b'-',
        _ => b.is_ascii_hexdigit(),
    });
    Ok(Value::Bool(valid))
}

fn is_url(_interp: &mut Interp<'_>, args: &[Value], _span: Span) -> Result<Value> {
    let Some(text) = opt_text(args)? else {
        return Ok(Value::Bool(false));
    };
    if crate::stdlib::uri_syntax::check(text).is_err() {
        return Ok(Value::Bool(false));
    }
    let lower = text.to_ascii_lowercase();
    let rest = if let Some(r) = lower.strip_prefix("https://") {
        r
    } else if let Some(r) = lower.strip_prefix("http://") {
        r
    } else {
        return Ok(Value::Bool(false));
    };
    let authority = rest.split(['/', '?', '#']).next().unwrap_or("");
    let host_port = authority.rsplit('@').next().unwrap_or("");
    let host = if host_port.starts_with('[') {
        host_port.split(']').next().unwrap_or("")
    } else {
        host_port.split(':').next().unwrap_or("")
    };
    Ok(Value::Bool(!host.is_empty()))
}

fn is_ipv4(_interp: &mut Interp<'_>, args: &[Value], _span: Span) -> Result<Value> {
    let Some(text) = opt_text(args)? else {
        return Ok(Value::Bool(false));
    };
    Ok(Value::Bool(text.parse::<std::net::Ipv4Addr>().is_ok()))
}

fn is_phone_e164(_interp: &mut Interp<'_>, args: &[Value], _span: Span) -> Result<Value> {
    let Some(text) = opt_text(args)? else {
        return Ok(Value::Bool(false));
    };
    let Some(rest) = text.strip_prefix('+') else {
        return Ok(Value::Bool(false));
    };
    let bytes = rest.as_bytes();
    let valid =
        (7..=15).contains(&bytes.len()) && bytes[0] != b'0' && bytes.iter().all(u8::is_ascii_digit);
    Ok(Value::Bool(valid))
}

fn is_luhn(_interp: &mut Interp<'_>, args: &[Value], _span: Span) -> Result<Value> {
    let Some(text) = opt_text(args)? else {
        return Ok(Value::Bool(false));
    };
    let mut digits = Vec::with_capacity(19);
    for b in text.bytes() {
        if b == b' ' || b == b'-' {
            continue;
        }
        if digits.len() >= 19 || !b.is_ascii_digit() {
            return Ok(Value::Bool(false));
        }
        digits.push(u32::from(b - b'0'));
    }
    if !(12..=19).contains(&digits.len()) {
        return Ok(Value::Bool(false));
    }
    let mut sum = 0u32;
    for (idx, &d) in digits.iter().rev().enumerate() {
        if idx % 2 == 1 {
            let doubled = d * 2;
            sum += if doubled > 9 { doubled - 9 } else { doubled };
        } else {
            sum += d;
        }
    }
    Ok(Value::Bool(sum.is_multiple_of(10)))
}

fn is_json(interp: &mut Interp<'_>, args: &[Value], _span: Span) -> Result<Value> {
    let Some(text) = opt_text(args)? else {
        return Ok(Value::Bool(false));
    };
    // IgnoredAny validates a complete document iteratively, without
    // constructing a value tree or converting large numbers to floats.
    interp.work(text.len())?;
    let valid = serde_json::from_str::<serde::de::IgnoredAny>(text).is_ok();
    interp.check_interrupt()?;
    Ok(Value::Bool(valid))
}

fn missing_fields(interp: &mut Interp<'_>, args: &[Value], _span: Span) -> Result<Value> {
    let req_val = arg_at(args, 1).plain();
    let Some(required) = req_val.as_array() else {
        return Err(expecting("Array", req_val));
    };
    let mut present = std::collections::HashSet::new();
    match arg_at(args, 0).plain() {
        Value::Null => {}
        Value::Object(obj) => {
            for (k, v) in obj.entries() {
                interp.tick(1)?;
                if !v.plain().is_null() {
                    present.insert(&*k.name);
                }
            }
        }
        other => return Err(expecting("Object", other)),
    }
    let mut missing = crate::grow::Items::new(interp);
    for item in required {
        interp.tick(1)?;
        let name = match item.plain() {
            Value::String(s) => s,
            Value::Key(k) => &k.name,
            other => return Err(expecting("String", other)),
        };
        if !present.contains(&**name) {
            missing.push(Value::string(name.clone()))?;
        }
    }
    Ok(Value::array(missing.into_vec()))
}
