//! External schema contracts: JSON Schema, OpenAPI and XSD documents read
//! as Lina types.
//!
//! A Lina script declares `schema Customer from "./customer.schema.json"
//! format application/json` (an OpenAPI document needs a JSON Pointer
//! fragment, `./api.yaml#/components/schemas/Customer`; an XSD file may name
//! its root element, `./customer.xsd#customer`). [`load`] turns the document
//! into a [`lina_tree::TypeExpr`] the compiler compiles like any declared
//! type.
//!
//! `$ref`s are not expanded in place. Each referenced schema becomes one
//! named [`Definition`] and every reference to it a type reference by name,
//! so recursive schemas stay finite and a schema referenced a thousand times
//! is converted once. Loading is bounded: by the number of type nodes, the
//! number of documents and the nesting depth ([`Limits`]); a `$ref` cycle
//! with no schema in between is an error.
//!
//! Constraints a type cannot express (`minLength`, `maximum`, `minItems`,
//! `pattern`, `integer`) are kept as metadata on the type (`String
//! {minLength: 3}`), where input validation reads them.

#![deny(clippy::unwrap_used, clippy::expect_used)]
#![cfg_attr(test, allow(clippy::unwrap_used, clippy::expect_used))]

mod json;
mod xsd;

use std::collections::HashMap;
use std::fmt;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use lina_tree::{Expr, ExprKind, FieldTypeExpr, Ident, Span, StringPart, TypeExpr, TypeKind};
use serde_json::Value as JsonValue;

/// A schema read as a type, with the named types its `$ref`s refer to.
#[derive(Clone, Debug, PartialEq)]
pub struct Schema {
    pub root: TypeExpr,
    /// Declare these next to the schema's own type; `root` refers to them
    /// by name.
    pub definitions: Vec<Definition>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Definition {
    pub name: String,
    pub ty: TypeExpr,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SchemaError {
    pub message: String,
}

impl SchemaError {
    fn new(message: impl Into<String>) -> SchemaError {
        SchemaError {
            message: message.into(),
        }
    }
}

impl fmt::Display for SchemaError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.message)
    }
}

impl std::error::Error for SchemaError {}

pub type Result<T> = std::result::Result<T, SchemaError>;

/// Bounds on what one schema may expand to.
#[derive(Clone, Copy, Debug)]
pub struct Limits {
    /// Type nodes created, over the schema and everything it refers to.
    pub max_nodes: usize,
    /// Documents read, the first one included.
    pub max_documents: usize,
    /// Nesting of schemas inside schemas.
    pub max_depth: usize,
}

impl Default for Limits {
    fn default() -> Limits {
        Limits {
            max_nodes: 20_000,
            max_documents: 64,
            max_depth: 128,
        }
    }
}

/// Why the host's reader gives no schema file.
#[derive(Debug)]
pub enum Unread {
    /// The file is outside the directories schemas may be read from.
    Outside,
    /// No file is there.
    Missing,
    /// The file cannot be read, and why.
    Failed(String),
}

/// Reads a schema file, named by its path with `.` and `..` resolved: its
/// bytes, or why there are none. The host decides which files a schema may
/// read; this crate opens no file itself.
pub type Reader<'a> = &'a dyn Fn(&Path) -> std::result::Result<Vec<u8>, Unread>;

/// Reads the schema `source` (a path relative to `base_dir`, optionally
/// with a `#fragment`) as the type named `name`. Every file, the
/// referenced ones included, is read with `read`.
pub fn load(
    name: &str,
    source: &str,
    base_dir: &Path,
    read: Reader<'_>,
    limits: Limits,
) -> Result<Schema> {
    Loader::new(read).load(name, source, &[base_dir.to_owned()], limits)
}

/// Documents shared by schema declarations of one module. The reader
/// fixes the access boundary for the lifetime of the loader. Every
/// declaration still has its own symbol table and expansion limits.
pub struct Loader<'a> {
    read: Reader<'a>,
    documents: Documents,
}

impl<'a> Loader<'a> {
    pub fn new(read: Reader<'a>) -> Self {
        Self {
            read,
            documents: HashMap::new(),
        }
    }

    /// Search the bases in order. As with module imports, a path missing
    /// or outside an allowed base can still exist in a later one.
    pub fn load(
        &mut self,
        name: &str,
        source: &str,
        bases: &[PathBuf],
        limits: Limits,
    ) -> Result<Schema> {
        let (raw_path, fragment) = split_source(source);
        let mut first_error = None;
        let empty = PathBuf::new();
        let bases = if bases.is_empty() {
            std::slice::from_ref(&empty)
        } else {
            bases
        };
        for base in bases {
            let path = normalize(&base.join(raw_path));
            let is_xsd = path.extension().and_then(|ext| ext.to_str()) == Some("xsd");
            if !is_xsd && limits.max_documents == 0 {
                return Err(SchemaError::new(
                    "the schema refers to more than 0 documents",
                ));
            }
            let shown = relative_path(base, &path);
            // Locating a schema already reads its bytes. Pass those same
            // bytes to the parser, including for non-repeatable host reads.
            let document = if let Some(known) = self.documents.get(&path).filter(|_| !is_xsd) {
                known.clone()
            } else {
                let text = match (self.read)(&path) {
                    Err(reason @ (Unread::Missing | Unread::Outside)) => {
                        first_error.get_or_insert_with(|| read_error(reason, &shown));
                        continue;
                    }
                    result => decode_text(result, &shown)?,
                };
                if is_xsd {
                    Arc::new(xsd::to_json_schema(&text, fragment, &shown, limits)?)
                } else {
                    let document = Arc::new(parse_document(&path, &shown, &text)?);
                    self.documents.insert(path.clone(), document.clone());
                    document
                }
            };
            let pointer = match fragment {
                _ if is_xsd => "#".to_owned(),
                Some(fragment) => format!("#{fragment}"),
                None if is_openapi(&document) => {
                    return Err(SchemaError::new(format!(
                        "the OpenAPI document {shown} needs a JSON Pointer to a schema, such as `#/components/schemas/Customer`"
                    )));
                }
                None => "#".to_owned(),
            };
            let node = json::pointer(&document, &pointer).ok_or_else(|| {
                SchemaError::new(format!(
                    "the schema pointer `{pointer}` was not found in {shown}"
                ))
            })?;
            let mut converter =
                json::Converter::new(name, base, self.read, &mut self.documents, limits);
            converter.add_document(&path, document.clone());
            let root = converter.convert(&path, &document, node, 0)?;
            return converter.finish(root);
        }
        Err(first_error.unwrap_or_else(|| SchemaError::new("no schema search directory")))
    }
}

/// `./file.json#/a/b` into the path and the fragment after `#`.
fn split_source(source: &str) -> (&str, Option<&str>) {
    match source.split_once('#') {
        Some((path, fragment)) => (path, Some(fragment)),
        None => (source, None),
    }
}

fn read_error(unread: Unread, shown: &str) -> SchemaError {
    SchemaError::new(match unread {
        Unread::Outside => {
            format!("the schema {shown} is outside the directories schemas may be read from")
        }
        Unread::Missing => format!("the schema {shown} does not exist"),
        Unread::Failed(why) => format!("cannot read the schema {shown}: {why}"),
    })
}

fn decode_text(bytes: std::result::Result<Vec<u8>, Unread>, shown: &str) -> Result<String> {
    let bytes = bytes.map_err(|unread| read_error(unread, shown))?;
    String::from_utf8(bytes).map_err(|_| {
        SchemaError::new(format!(
            "cannot read the schema {shown}: it is not valid UTF-8"
        ))
    })
}

/// `path` named relative to `dir`, as messages name files: `orders/sku.json`
/// inside it, `../shared/sku.json` outside. `.` and `..` in either path are
/// resolved as written. Messages name files this way so that they read the
/// same on every machine and do not show the host's directories.
pub fn relative_path(dir: &Path, path: &Path) -> String {
    let (dir, path) = (normalize(dir), normalize(path));
    let rooted = dir.has_root() || path.has_root();
    let dir: Vec<_> = dir.components().collect();
    let target: Vec<_> = path.components().collect();
    let common = dir.iter().zip(&target).take_while(|(a, b)| a == b).count();
    if common == 0 && rooted {
        // Another drive: the file name alone.
        return path
            .file_name()
            .map(|name| name.to_string_lossy().into_owned())
            .unwrap_or_default();
    }
    let parts: Vec<String> = std::iter::repeat_n("..".to_owned(), dir.len() - common)
        .chain(
            target[common..]
                .iter()
                .map(|part| part.as_os_str().to_string_lossy().into_owned()),
        )
        .collect();
    if parts.is_empty() {
        ".".to_owned()
    } else {
        parts.join("/")
    }
}

/// `path` with `.` and `..` resolved by its text, as the file a `$ref`
/// names is found: `a/../b.json` is `b.json`.
pub fn normalize(path: &Path) -> PathBuf {
    let mut out = PathBuf::new();
    for component in path.components() {
        match component {
            std::path::Component::CurDir => {}
            std::path::Component::ParentDir => {
                if matches!(
                    out.components().next_back(),
                    Some(std::path::Component::Normal(_))
                ) {
                    out.pop();
                } else if !out.has_root() {
                    out.push("..");
                }
            }
            other => out.push(other.as_os_str()),
        }
    }
    out
}

fn is_openapi(document: &JsonValue) -> bool {
    document.get("openapi").is_some() || document.get("swagger").is_some()
}

/// Parses a JSON or YAML schema document. YAML gets the same nesting limit
/// as JSON input; the parser's budget also caps alias expansion.
fn parse_document(path: &Path, shown: &str, text: &str) -> Result<JsonValue> {
    let invalid =
        |error: &dyn fmt::Display| SchemaError::new(format!("invalid schema {shown}: {error}"));
    match path.extension().and_then(|ext| ext.to_str()) {
        Some("json") => serde_json::from_str(text).map_err(|error| invalid(&error)),
        Some("yaml" | "yml") => {
            let mut budget = serde_saphyr::budget::Budget::default();
            budget.max_depth = 128;
            let mut options = serde_saphyr::Options::default();
            options.budget = Some(budget);
            serde_saphyr::from_str_with_options(text, options).map_err(|error| invalid(&error))
        }
        Some(extension) => Err(SchemaError::new(format!(
            "unsupported schema file extension `.{extension}` of {shown}"
        ))),
        None => Err(SchemaError::new(format!(
            "the schema {shown} has no file extension (.json, .yaml, .yml or .xsd)"
        ))),
    }
}

// ---- type expressions ----

fn span() -> Span {
    Span::default()
}

pub(crate) fn named(name: &str) -> TypeExpr {
    TypeExpr::named(name, span())
}

pub(crate) fn array(item: TypeExpr) -> TypeExpr {
    TypeExpr {
        kind: TypeKind::Named {
            path: vec![Ident::new("Array", span())],
            args: vec![item],
        },
        span: span(),
    }
}

pub(crate) fn object(fields: Vec<FieldTypeExpr>, closed: bool) -> TypeExpr {
    TypeExpr {
        kind: TypeKind::Object {
            fields,
            closed,
            ordered: false,
        },
        span: span(),
    }
}

pub(crate) fn field(name: &str, ty: TypeExpr, optional: bool) -> FieldTypeExpr {
    FieldTypeExpr {
        name: Some(name.to_owned()),
        namespace: None,
        optional,
        repeated: false,
        attributes: Vec::new(),
        ty,
    }
}

pub(crate) fn union(mut members: Vec<TypeExpr>) -> TypeExpr {
    let mut unique: Vec<TypeExpr> = Vec::new();
    for member in members.drain(..) {
        match member.kind {
            TypeKind::Union(inner) => {
                for inner in inner {
                    if !unique.contains(&inner) {
                        unique.push(inner);
                    }
                }
            }
            _ if unique.contains(&member) => {}
            _ => unique.push(member),
        }
    }
    match unique.len() {
        0 => named("Nothing"),
        1 => unique.pop().unwrap_or_else(|| named("Any")),
        _ => TypeExpr {
            kind: TypeKind::Union(unique),
            span: span(),
        },
    }
}

pub(crate) fn intersection(members: Vec<TypeExpr>) -> TypeExpr {
    TypeExpr {
        kind: TypeKind::Intersection(members),
        span: span(),
    }
}

pub(crate) fn literal(kind: ExprKind) -> TypeExpr {
    TypeExpr {
        kind: TypeKind::Literal(Box::new(Expr::new(kind, span()))),
        span: span(),
    }
}

pub(crate) fn text(value: &str) -> ExprKind {
    ExprKind::String(vec![StringPart::Text(value.to_owned())])
}

/// A JSON value as a literal expression, for enums, constants and facets.
pub(crate) fn json_literal(value: &JsonValue) -> Option<ExprKind> {
    Some(match value {
        JsonValue::Null => ExprKind::Null,
        JsonValue::Bool(value) => ExprKind::Bool(*value),
        JsonValue::Number(number) => ExprKind::Number(number.to_string()),
        JsonValue::String(value) => text(value),
        _ => return None,
    })
}

/// `ty { key: value, … }`: constraints as metadata on the type.
pub(crate) fn with_facets(ty: TypeExpr, facets: Vec<(String, ExprKind)>) -> TypeExpr {
    if facets.is_empty() {
        return ty;
    }
    let members = facets
        .into_iter()
        .map(|(name, value)| lina_tree::ObjectMember::Field {
            key: lina_tree::KeyExpr {
                name: lina_tree::KeyName::Static(name),
                namespace: None,
                attributes: Vec::new(),
                span: span(),
            },
            value: Expr::new(value, span()),
            condition: None,
        })
        .collect();
    TypeExpr {
        kind: TypeKind::WithMetadata {
            ty: Box::new(ty),
            metadata: Box::new(Expr::new(ExprKind::Object(members), span())),
        },
        span: span(),
    }
}

/// Canonical form of a path for the symbol table and the access check.
type Documents = HashMap<PathBuf, Arc<JsonValue>>;

#[cfg(test)]
mod tests;
