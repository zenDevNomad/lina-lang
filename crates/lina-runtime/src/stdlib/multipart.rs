//! `lina::module::Multipart`: building multipart values.
//!
//! A part is `{headers: {"Content-Type"?: mime, "Content-Disposition":
//! {name, filename?}}, content}`; a multipart value is `{parts: {name:
//! part, …}}`. Writing them as `multipart/form-data` is the formats' job.

use lina_tree::Span;
use lina_value::{Object, ObjectBuilder, Value};

use crate::error::{ErrorKind, Result, RuntimeError};
use crate::eval::Interp;
use crate::registry::Effects;
use crate::registry::RegistryBuilder;
use crate::stdlib::util::arg_at;
use crate::stdlib::util::{expecting, text_arg};

pub(crate) const MODULE: &str = "lina::module::Multipart";

/// The length of a generated boundary when none is given.
const DEFAULT_BOUNDARY_LENGTH: i64 = 70;

pub(crate) fn register(r: &mut RegistryBuilder) {
    r.func(
        MODULE,
        "field",
        1,
        4,
        "field(name: String, value: Any, mime: String = \"\", fileName: String = \"\"): MultipartPart\nfield(opts: {|name: String, value: Any, mime?: String, fileName?: String|}): MultipartPart",
        "A form-data part. An empty mime or file name leaves out its header; the options object takes only the fields of the signature.",
        field,
    ).example(r#"Multipart::field("sku", "A1")"#, r#"{headers: {"Content-Disposition": {name: "sku"}}, content: "A1"}"#);
    r.func(
        MODULE,
        "file",
        1,
        4,
        "file(fieldName: String, path: String, mime: String = \"application/octet-stream\", fileName?: String): MultipartPart\nfile(opts: {|name: String, path: String, mime?: String, fileName?: String|}): MultipartPart",
        "A form-data part with the content of a resource on the module path; the file name defaults to the path's last segment. The options object takes only the fields of the signature.",
        file,
    ).effects(Effects::HOST).example_call(r#"Multipart::file("invoice", "invoice.pdf", "application/pdf")"#);
    r.func(
        MODULE,
        "form",
        1,
        1,
        "form(parts: Array<MultipartPart>): Multipart",
        "A multipart value with the parts, keyed by their Content-Disposition name.",
        form,
    ).example(r#"Multipart::form([Multipart::field("sku", "A1"), Multipart::field("qty", "2")])"#, r#"{parts: {sku: {headers: {"Content-Disposition": {name: "sku"}}, content: "A1"}, qty: {headers: {"Content-Disposition": {name: "qty"}}, content: "2"}}}"#);
    r.func(
        MODULE,
        "generateBoundary",
        0,
        1,
        "generateBoundary(len: Number = 70): String",
        "A random boundary of `len` letters, digits, `_` and `-`; `len` must be from 1 to 70.",
        generate_boundary,
    )
    .effects(Effects::RANDOM)
    .example_call(r#"sizeOf(Multipart::generateBoundary(24))"#);
}

/// The arguments of `field` and `file`, from positions or an object.
struct PartArgs {
    name: String,
    value: Value,
    mime: String,
    /// `None` when the call does not give one.
    file_name: Option<String>,
}

fn part_args(args: &[Value], value_key: &str, default_mime: &str) -> Result<PartArgs> {
    if args.len() == 1
        && let Some(options) = arg_at(args, 0).as_object()
    {
        // A misspelt field, such as `filename`, would silently leave out
        // its header.
        crate::stdlib::util::only_known_fields(
            options,
            &["name", value_key, "mime", "fileName"],
            "an options object",
            "field",
        )?;
        let required = |key: &str| -> Result<&Value> {
            options.get(key).ok_or_else(|| {
                RuntimeError::type_error(format!("the part options must have the field `{key}`"))
            })
        };
        let optional = |key: &str, default: &str| -> Result<String> {
            match options.get(key) {
                None => Ok(default.to_owned()),
                Some(value) => text_arg(std::slice::from_ref(value), 0),
            }
        };
        return Ok(PartArgs {
            name: text_arg(std::slice::from_ref(required("name")?), 0)?,
            value: required(value_key)?.clone(),
            mime: optional("mime", default_mime)?,
            file_name: match options.get("fileName") {
                None => None,
                Some(value) => Some(text_arg(std::slice::from_ref(value), 0)?),
            },
        });
    }
    if args.len() < 2 {
        return Err(expecting(
            "Object",
            args.first().map_or(&lina_value::NULL, Value::plain),
        ));
    }
    let optional = |index: usize, default: &str| -> Result<String> {
        if args.len() > index {
            text_arg(args, index)
        } else {
            Ok(default.to_owned())
        }
    };
    Ok(PartArgs {
        name: text_arg(args, 0)?,
        value: arg_at(args, 1).clone(),
        mime: optional(2, default_mime)?,
        file_name: if args.len() > 3 {
            Some(text_arg(args, 3)?)
        } else {
            None
        },
    })
}

fn part(name: &str, mime: &str, file_name: &str, content: Value) -> Value {
    let mut disposition = ObjectBuilder::new();
    disposition.push("name", Value::string(name));
    if !file_name.is_empty() {
        disposition.push("filename", Value::string(file_name));
    }
    let mut headers = ObjectBuilder::new();
    if !mime.is_empty() {
        headers.push("Content-Type", Value::string(mime));
    }
    headers.push("Content-Disposition", Value::object(disposition.build()));
    let mut part = ObjectBuilder::new();
    part.push("headers", Value::object(headers.build()));
    part.push("content", content);
    Value::object(part.build())
}

fn field(_interp: &mut Interp<'_>, args: &[Value], _span: Span) -> Result<Value> {
    let args = part_args(args, "value", "")?;
    let file_name = args.file_name.unwrap_or_default();
    Ok(part(&args.name, &args.mime, &file_name, args.value))
}

fn file(interp: &mut Interp<'_>, args: &[Value], _span: Span) -> Result<Value> {
    // `fileName` defaults to the last segment of the path.
    let args = part_args(args, "path", "application/octet-stream")?;
    let path = text_arg(std::slice::from_ref(&args.value), 0)?;
    let file_name = args
        .file_name
        .unwrap_or_else(|| default_file_name(&path).to_owned());
    let not_found = || {
        RuntimeError::new(
            ErrorKind::Resource,
            format!("cannot find the resource `{path}`"),
        )
    };
    // The path names a resource in the host's resource path (the module
    // path under `--path`), with or without a `classpath:` prefix, read as
    // `readUrl` reads it: with the `Resource` privilege.
    let host = interp.options().host.clone();
    host.check_privilege(crate::Privilege::Resource)?;
    let url = if path.starts_with("classpath:") {
        path.clone()
    } else {
        format!("classpath://{path}")
    };
    let content = host
        .read_url(
            &url,
            Some("application/octet-stream"),
            &Object::new(),
            &interp.options().limits,
            interp.watch(),
        )
        .map_err(|error| match error.kind {
            ErrorKind::Limit | ErrorKind::Cancelled | ErrorKind::Internal => error,
            _ => not_found(),
        })?;
    Ok(part(&args.name, &args.mime, &file_name, content))
}

/// The file name a path ends in: `docs/invoice.pdf` gives `invoice.pdf`.
fn default_file_name(path: &str) -> &str {
    let path = path
        .strip_prefix("classpath:")
        .unwrap_or(path)
        .trim_end_matches(['/', '\\']);
    path.rsplit(['/', '\\']).next().unwrap_or(path)
}

fn form(interp: &mut Interp<'_>, args: &[Value], _span: Span) -> Result<Value> {
    let Some(parts) = arg_at(args, 0).items() else {
        return Err(expecting("Array<MultipartPart>", arg_at(args, 0).plain()));
    };
    interp.tick(parts.len() as u64)?;
    let mut entries = ObjectBuilder::with_capacity(parts.len());
    for part in parts.iter() {
        let name = part
            .as_object()
            .and_then(|part| part.get("headers"))
            .and_then(Value::as_object)
            .and_then(|headers| headers.get("Content-Disposition"))
            .and_then(Value::as_object)
            .and_then(|disposition| disposition.get("name"))
            .and_then(Value::as_str)
            .ok_or_else(|| {
                RuntimeError::type_error(
                    "a multipart part must have the field `headers.Content-Disposition.name`",
                )
            })?;
        entries.push(name, part.clone());
    }
    let mut multipart = ObjectBuilder::new();
    multipart.push("parts", Value::object(entries.build()));
    Ok(Value::object(multipart.build()))
}

fn generate_boundary(interp: &mut Interp<'_>, args: &[Value], _span: Span) -> Result<Value> {
    const ALPHABET: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789_-";
    let length = match args.first() {
        None => DEFAULT_BOUNDARY_LENGTH,
        Some(value) => match value.as_number() {
            Some(number) => crate::stdlib::util::whole_number(number, "boundary length")?,
            None => return Err(expecting("Number", value.plain())),
        },
    };
    // RFC 2046 allows boundaries of 1 to 70 characters.
    if !(1..=DEFAULT_BOUNDARY_LENGTH).contains(&length) {
        return Err(crate::message::invalid_argument(format!(
            "the boundary length must be from 1 to 70 (RFC 2046), got {length}"
        )));
    }
    let length = usize::try_from(length).unwrap_or(0);
    let boundary: String = (0..length)
        .map(|_| {
            let index = ((interp.random() * 64.0) as usize).min(63);
            char::from(ALPHABET.get(index).copied().unwrap_or(b'0'))
        })
        .collect();
    Ok(Value::string(boundary))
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
    fn field_leaves_out_empty_headers() {
        let plain = call("field", &[Value::string("ref"), Value::string("R-1")]).unwrap();
        assert_eq!(
            format!("{plain:?}"),
            r#"{"headers": {"Content-Disposition": {"name": "ref"}}, "content": "R-1"}"#
        );
        let full = call(
            "field",
            &[
                Value::string("scan"),
                Value::string("abc"),
                Value::string("text/plain"),
                Value::string("scan.txt"),
            ],
        )
        .unwrap();
        assert_eq!(
            format!("{full:?}"),
            r#"{"headers": {"Content-Type": "text/plain", "Content-Disposition": {"name": "scan", "filename": "scan.txt"}}, "content": "abc"}"#
        );
    }

    #[test]
    fn part_options_refuse_unknown_fields() {
        let options = Value::object(Object::from_entries(vec![
            (lina_value::Key::new("name"), Value::string("doc")),
            (lina_value::Key::new("value"), Value::string("abc")),
            (lina_value::Key::new("filename"), Value::string("a.pdf")),
        ]));
        let error = call("field", &[options]).unwrap_err();
        assert_eq!(error.message, "an options object has no field `filename`");
    }

    #[test]
    fn file_names_default_to_the_last_path_segment() {
        assert_eq!(default_file_name("invoice.pdf"), "invoice.pdf");
        assert_eq!(default_file_name("/docs/2024/invoice.pdf"), "invoice.pdf");
        assert_eq!(default_file_name("classpath://docs/scan.png"), "scan.png");
        assert_eq!(default_file_name("docs\\scan.png"), "scan.png");
    }

    #[test]
    fn form_keys_parts_by_name() {
        let part = call("field", &[Value::string("tag"), Value::string("cold")]).unwrap();
        let form = call("form", &[Value::array(vec![part.clone(), part])]).unwrap();
        let parts = form
            .as_object()
            .and_then(|form| form.get("parts"))
            .and_then(Value::as_object)
            .unwrap();
        assert_eq!(parts.len(), 2);
        assert!(parts.keys().all(|key| &*key.name == "tag"));
    }

    #[test]
    fn boundaries_use_a_url_safe_alphabet() {
        let boundary = call("generateBoundary", &[]).unwrap();
        let text = boundary.as_str().unwrap();
        assert_eq!(text.len(), 70);
        assert!(
            text.bytes()
                .all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-')
        );
        let short = call("generateBoundary", &[Value::from(12i64)]).unwrap();
        assert_eq!(short.as_str().map(str::len), Some(12));
        let empty = call("generateBoundary", &[Value::from(0i64)]).unwrap_err();
        assert_eq!(
            empty.message,
            "the boundary length must be from 1 to 70 (RFC 2046), got 0"
        );
        let long = call("generateBoundary", &[Value::from(71i64)]).unwrap_err();
        assert_eq!(
            long.message,
            "the boundary length must be from 1 to 70 (RFC 2046), got 71"
        );
    }

    #[test]
    fn file_needs_a_readable_resource() {
        let error = call("file", &[Value::string("upload"), Value::string("x.txt")]).unwrap_err();
        assert_eq!(error.message, "cannot find the resource `x.txt`");
    }

    /// A host that grants no privilege and would read any URL.
    struct NoResource;

    impl crate::Host for NoResource {
        fn check_privilege(&self, privilege: crate::Privilege) -> Result<()> {
            Err(privilege.denied())
        }

        fn read_url(
            &self,
            _url: &str,
            _mime: Option<&str>,
            _properties: &Object,
            _limits: &crate::Limits,
            _watch: &crate::Watch,
        ) -> Result<Value> {
            Ok(Value::string("secret"))
        }
    }

    #[test]
    fn file_needs_the_resource_privilege() {
        let options = RunOptions {
            host: std::sync::Arc::new(NoResource),
            ..RunOptions::default()
        };
        let args = [Value::string("upload"), Value::string("x.txt")];
        let error = call_builtin(MODULE, "file", &args, &options).unwrap_err();
        assert_eq!(error.kind, ErrorKind::Permission);
        assert!(error.message.contains("`Resource`"), "{}", error.message);
    }
}
