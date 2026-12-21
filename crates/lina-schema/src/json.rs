//! JSON Schema (and OpenAPI schema objects) to types.

use std::collections::{BTreeSet, HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::Arc;

use lina_tree::{ExprKind, FieldTypeExpr, TypeExpr, TypeKind};
use serde_json::Value as JsonValue;

use crate::{
    Definition, Documents, Limits, Reader, Result, Schema, SchemaError, array, field, intersection,
    json_literal, literal, named, object, union, with_facets,
};

pub(crate) struct Converter<'a> {
    name: String,
    read: Reader<'a>,
    /// The directory the schema's path is relative to: messages name files
    /// relative to it.
    base_dir: PathBuf,
    limits: Limits,
    documents: Documents,
    shared: &'a mut Documents,
    /// Each referenced schema, by file and pointer, and the name of its
    /// definition.
    symbols: HashMap<(PathBuf, String), String>,
    names: HashSet<String>,
    definitions: Vec<Definition>,
    /// Definitions that are nothing but a reference to another one.
    aliases: HashMap<String, String>,
    nodes: usize,
}

/// The node a JSON Pointer (`#/components/schemas/Customer`) selects.
pub(crate) fn pointer<'v>(document: &'v JsonValue, pointer: &str) -> Option<&'v JsonValue> {
    let pointer = pointer.strip_prefix('#').unwrap_or(pointer);
    if pointer.is_empty() {
        return Some(document);
    }
    document.pointer(pointer)
}

impl<'a> Converter<'a> {
    pub(crate) fn new(
        name: &str,
        base_dir: &Path,
        read: Reader<'a>,
        shared: &'a mut Documents,
        limits: Limits,
    ) -> Converter<'a> {
        Converter {
            name: name.to_owned(),
            read,
            base_dir: base_dir.to_path_buf(),
            limits,
            documents: HashMap::new(),
            shared,
            symbols: HashMap::new(),
            names: HashSet::new(),
            definitions: Vec::new(),
            aliases: HashMap::new(),
            nodes: 0,
        }
    }

    /// How messages name `path`: relative to the directory the schema's
    /// path is relative to, never as an absolute path. Worked out from the
    /// paths' text alone; whether the file may be read is the reader's call.
    pub(crate) fn shown(&self, path: &Path) -> String {
        crate::relative_path(&self.base_dir, path)
    }

    pub(crate) fn add_document(&mut self, path: &Path, document: Arc<JsonValue>) {
        self.documents.insert(path.to_path_buf(), document);
    }

    /// A JSON or YAML document, read once.
    pub(crate) fn document(&mut self, path: &Path) -> Result<Arc<JsonValue>> {
        if let Some(document) = self.documents.get(path) {
            return Ok(document.clone());
        }
        if self.documents.len() >= self.limits.max_documents {
            return Err(SchemaError::new(format!(
                "the schema refers to more than {} documents",
                self.limits.max_documents
            )));
        }
        // Count a referenced file even if another declaration already
        // read it. XSD roots are private to the selected element.
        let document = if let Some(known) = self.shared.get(path) {
            known.clone()
        } else {
            let shown = self.shown(path);
            let text = crate::decode_text((self.read)(path), &shown)?;
            let document = Arc::new(crate::parse_document(path, &shown, &text)?);
            self.shared.insert(path.to_path_buf(), document.clone());
            document
        };
        self.documents.insert(path.to_path_buf(), document.clone());
        Ok(document)
    }

    pub(crate) fn finish(self, root: TypeExpr) -> Result<Schema> {
        // In name order, so the message names the same cycle every time.
        let mut starts: Vec<&String> = self.aliases.keys().collect();
        starts.sort();
        for start in starts {
            let mut current = start;
            for _ in 0..=self.aliases.len() {
                match self.aliases.get(current) {
                    Some(next) if next == start => {
                        return Err(SchemaError::new(format!(
                            "the schema `{}` has a `$ref` cycle with no schema in between (at `{start}`)",
                            self.name
                        )));
                    }
                    Some(next) => current = next,
                    None => break,
                }
            }
        }
        Ok(Schema {
            root,
            definitions: self.definitions,
        })
    }

    fn count(&mut self) -> Result<()> {
        self.nodes += 1;
        if self.nodes > self.limits.max_nodes {
            return Err(SchemaError::new(format!(
                "the schema `{}` expands to more than {} types",
                self.name, self.limits.max_nodes
            )));
        }
        Ok(())
    }

    /// The type of a schema node of `document` (read from `file`).
    pub(crate) fn convert(
        &mut self,
        file: &Path,
        document: &Arc<JsonValue>,
        schema: &JsonValue,
        depth: usize,
    ) -> Result<TypeExpr> {
        self.count()?;
        if depth > self.limits.max_depth {
            return Err(SchemaError::new(format!(
                "the schema `{}` nests deeper than {} levels",
                self.name, self.limits.max_depth
            )));
        }
        let JsonValue::Object(object) = schema else {
            return match schema {
                JsonValue::Bool(false) => Ok(named("Nothing")),
                JsonValue::Bool(true) => Ok(named("Any")),
                _ => Err(SchemaError::new("expected a schema object or a boolean")),
            };
        };
        validate_keywords(object)?;

        // Every keyword at this level constrains the same value. In
        // particular a reference or a composition must not discard its
        // siblings. Keep distinct oneOf branches even when they describe
        // identical types: matching both is an error.
        let mut ty = named("Any");
        if let Some(JsonValue::String(reference)) = object.get("$ref") {
            ty = self.reference(file, reference, depth)?;
        }
        for keyword in ["allOf", "anyOf", "oneOf"] {
            let Some(JsonValue::Array(parts)) = object.get(keyword) else {
                continue;
            };
            let mut members = Vec::new();
            for part in parts {
                let part = self.convert(file, document, part, depth + 1)?;
                if keyword == "allOf" {
                    ty = merge(ty, part);
                } else {
                    members.push(part);
                }
            }
            if keyword == "oneOf" {
                let branch = TypeExpr {
                    kind: TypeKind::Union(members),
                    span: crate::span(),
                };
                ty = merge(
                    ty,
                    with_facets(branch, vec![("oneOf".to_owned(), ExprKind::Bool(true))]),
                );
            } else if keyword == "anyOf" {
                ty = merge(ty, union(members));
            }
        }

        let types = match object.get("type") {
            Some(JsonValue::String(name)) => vec![name.as_str()],
            Some(JsonValue::Array(names)) => names.iter().filter_map(JsonValue::as_str).collect(),
            _ if ["properties", "required", "additionalProperties"]
                .iter()
                .any(|key| object.contains_key(*key)) =>
            {
                vec!["object"]
            }
            _ if object.contains_key("items") => vec!["array"],
            _ => Vec::new(),
        };
        let mut members = Vec::new();
        for name in types {
            members.push(self.typed(file, document, object, name, depth)?);
        }
        if !members.is_empty() {
            ty = merge(ty, union(members));
        } else {
            // A bound next to a `$ref` or in a separate `allOf` member
            // need not repeat the constrained type.
            ty = merge(ty, with_facets(named("Any"), facets(object, None)));
        }

        if let Some(JsonValue::Array(values)) = object.get("enum") {
            let mut members = Vec::new();
            for value in values {
                self.count()?;
                members.push(constant(value)?);
            }
            ty = merge(ty, union(members));
        }
        if let Some(value) = object.get("const") {
            ty = merge(ty, constant(value)?);
        }
        Ok(nullable(ty, object))
    }

    /// A schema with `"type": name`, its facets as metadata.
    fn typed(
        &mut self,
        file: &Path,
        document: &Arc<JsonValue>,
        object: &serde_json::Map<String, JsonValue>,
        name: &str,
        depth: usize,
    ) -> Result<TypeExpr> {
        let ty = match name {
            "null" => named("Null"),
            "boolean" => named("Boolean"),
            "string" => named("String"),
            "number" | "integer" => named("Number"),
            "array" => {
                let item = match object.get("items") {
                    Some(items) => self.convert(file, document, items, depth + 1)?,
                    None => named("Any"),
                };
                array(item)
            }
            "object" => {
                let mut required: BTreeSet<&str> = object
                    .get("required")
                    .and_then(JsonValue::as_array)
                    .into_iter()
                    .flatten()
                    .filter_map(JsonValue::as_str)
                    .collect();
                let mut fields = Vec::new();
                if let Some(JsonValue::Object(properties)) = object.get("properties") {
                    for (name, property) in properties {
                        let ty = self.convert(file, document, property, depth + 1)?;
                        fields.push(field(name, ty, !required.remove(name.as_str())));
                    }
                }
                let closed = object.get("additionalProperties") == Some(&JsonValue::Bool(false));
                if let Some(extra @ JsonValue::Object(_)) = object.get("additionalProperties") {
                    let ty = self.convert(file, document, extra, depth + 1)?;
                    // A schema for additional properties covers only names
                    // absent from `properties`. A Lina wildcard covers all.
                    fields.push(FieldTypeExpr {
                        name: None,
                        ..field(
                            "_",
                            with_facets(
                                ty,
                                vec![("additionalProperties".to_owned(), ExprKind::Bool(true))],
                            ),
                            false,
                        )
                    });
                }
                let declared = crate::object(fields, closed);
                if required.is_empty() {
                    declared
                } else {
                    // A required name absent from `properties` must exist
                    // and still counts as an additional property.
                    let mut extra = Vec::new();
                    for name in required {
                        self.count()?;
                        extra.push(field(name, named("Any"), false));
                    }
                    merge(declared, crate::object(extra, false))
                }
            }
            _ => return Err(SchemaError::new(format!("unknown schema type `{name}`"))),
        };
        Ok(with_facets(ty, facets(object, Some(name))))
    }

    /// A `$ref`: the name of the definition of its target, converted the
    /// first time it is referred to.
    fn reference(&mut self, file: &Path, reference: &str, depth: usize) -> Result<TypeExpr> {
        let (target_file, fragment) = match reference.split_once('#') {
            Some(("", fragment)) => (file.to_path_buf(), format!("#{fragment}")),
            Some((path, fragment)) => (self.relative(file, path)?, format!("#{fragment}")),
            None => (self.relative(file, reference)?, "#".to_owned()),
        };
        let key = (target_file.clone(), fragment.clone());
        if let Some(name) = self.symbols.get(&key) {
            return Ok(named(name));
        }
        let name = self.fresh_name(&target_file, &fragment);
        self.symbols.insert(key, name.clone());
        let document = self.document(&target_file)?;
        let node = pointer(&document, &fragment).ok_or_else(|| {
            SchemaError::new(format!(
                "the `$ref` `{reference}` points to nothing in {}",
                self.shown(&target_file)
            ))
        })?;
        let ty = self.convert(&target_file, &document, node, depth + 1)?;
        if let TypeKind::Named { path, args } = &ty.kind
            && args.is_empty()
            && let [target] = &path[..]
            && self.names.contains(&target.name)
        {
            self.aliases.insert(name.clone(), target.name.clone());
        }
        self.definitions.push(Definition {
            name: name.clone(),
            ty,
        });
        Ok(named(&name))
    }

    fn relative(&self, file: &Path, path: &str) -> Result<PathBuf> {
        let base = file.parent().unwrap_or_else(|| Path::new("."));
        Ok(crate::normalize(&base.join(path)))
    }

    /// `Customer$Address` for `#/components/schemas/Address`, unique.
    fn fresh_name(&mut self, file: &Path, fragment: &str) -> String {
        let last = fragment
            .rsplit('/')
            .find(|segment| !segment.is_empty() && *segment != "#")
            .map(str::to_owned)
            .or_else(|| {
                file.file_stem().map(|stem| {
                    stem.to_string_lossy()
                        .split('.')
                        .next()
                        .unwrap_or("")
                        .to_owned()
                })
            })
            .unwrap_or_else(|| "ref".to_owned());
        let base = format!("{}${last}", self.name);
        let mut name = base.clone();
        let mut counter = 2;
        while self.names.contains(&name) {
            name = format!("{base}{counter}");
            counter += 1;
        }
        self.names.insert(name.clone());
        name
    }
}

fn constant(value: &JsonValue) -> Result<TypeExpr> {
    match value {
        JsonValue::Null => Ok(named("Null")),
        value => json_literal(value).map(literal).ok_or_else(|| {
            SchemaError::new("`const` and `enum` require scalar values in a Lina schema")
        }),
    }
}

/// Validate constraints as the schema is loaded. A malformed bound must
/// not disappear when it cannot be converted to type metadata.
fn validate_keywords(object: &serde_json::Map<String, JsonValue>) -> Result<()> {
    for (key, value) in object {
        let valid = match key.as_str() {
            "type" => {
                value.is_string()
                    || value.as_array().is_some_and(|names| {
                        !names.is_empty() && names.iter().all(JsonValue::is_string)
                    })
            }
            "allOf" | "anyOf" | "oneOf" | "enum" => value.as_array().is_some_and(|v| !v.is_empty()),
            "properties" => value.is_object(),
            "additionalProperties" | "items" => value.is_object() || value.is_boolean(),
            "required" => value
                .as_array()
                .is_some_and(|v| v.iter().all(JsonValue::is_string)),
            "nullable" | "uniqueItems" => value.is_boolean(),
            "minLength" | "maxLength" | "minItems" | "maxItems" | "minProperties"
            | "maxProperties" => value.as_u64().is_some(),
            "minimum" | "maximum" => value.is_number(),
            "exclusiveMinimum" | "exclusiveMaximum" => {
                value.is_number()
                    || (value.is_boolean()
                        && object.contains_key(if key == "exclusiveMinimum" {
                            "minimum"
                        } else {
                            "maximum"
                        }))
            }
            "multipleOf" => value.as_f64().is_some_and(|n| n > 0.0),
            "$ref" => value.is_string(),
            "pattern" => {
                if let Some(pattern) = value.as_str() {
                    regex::Regex::new(pattern).map_err(|error| {
                        SchemaError::new(format!("invalid schema `pattern`: {error}"))
                    })?;
                }
                value.is_string()
            }
            "not"
            | "if"
            | "then"
            | "else"
            | "propertyNames"
            | "patternProperties"
            | "dependencies"
            | "dependentRequired"
            | "dependentSchemas"
            | "unevaluatedProperties"
            | "unevaluatedItems"
            | "prefixItems"
            | "contains"
            | "minContains"
            | "maxContains"
            | "additionalItems"
            | "$dynamicRef"
            | "$recursiveRef" => {
                return Err(SchemaError::new(format!(
                    "the schema keyword `{key}` is not supported"
                )));
            }
            // Schema annotations, definitions and vendor extensions.
            _ => true,
        };
        if !valid {
            return Err(SchemaError::new(format!(
                "invalid value for the schema keyword `{key}`"
            )));
        }
    }
    Ok(())
}

fn facets(
    object: &serde_json::Map<String, JsonValue>,
    ty: Option<&str>,
) -> Vec<(String, ExprKind)> {
    let mut result = Vec::new();
    for (key, value) in object {
        let applies = match key.as_str() {
            "minLength" | "maxLength" | "pattern" => ty.is_none_or(|ty| ty == "string"),
            "minItems" | "maxItems" | "uniqueItems" => ty.is_none_or(|ty| ty == "array"),
            "minProperties" | "maxProperties" => ty.is_none_or(|ty| ty == "object"),
            "minimum" | "maximum" | "multipleOf" | "exclusiveMinimum" | "exclusiveMaximum" => {
                ty.is_none_or(|ty| matches!(ty, "integer" | "number"))
            }
            _ => false,
        };
        if !applies || value.is_boolean() && key.starts_with("exclusive") {
            continue;
        }
        // Draft 4 uses a boolean to make a bound exclusive.
        let key = match key.as_str() {
            "minimum" if object.get("exclusiveMinimum") == Some(&JsonValue::Bool(true)) => {
                "exclusiveMinimum"
            }
            "maximum" if object.get("exclusiveMaximum") == Some(&JsonValue::Bool(true)) => {
                "exclusiveMaximum"
            }
            name => name,
        };
        if let Some(value) = json_literal(value) {
            result.push((key.to_owned(), value));
        }
    }
    if ty == Some("integer") {
        result.push(("integer".to_owned(), ExprKind::Bool(true)));
    }
    result
}

/// OpenAPI 3.0's `nullable: true`.
fn nullable(ty: TypeExpr, object: &serde_json::Map<String, JsonValue>) -> TypeExpr {
    if object.get("nullable") == Some(&JsonValue::Bool(true)) {
        union(vec![ty, named("Null")])
    } else {
        ty
    }
}

/// Open objects without a wildcard can be combined field by field.
/// Closed objects and additional-property schemas must each check their
/// own set of keys. Merging their keys changes which ones are allowed.
fn merge(left: TypeExpr, right: TypeExpr) -> TypeExpr {
    let is_any = |ty: &TypeExpr| matches!(&ty.kind, TypeKind::Named { path, args } if args.is_empty() && path.len() == 1 && path[0].name == "Any");
    if is_any(&left) {
        return right;
    }
    if is_any(&right) {
        return left;
    }
    match (left.kind, right.kind) {
        (
            TypeKind::Object {
                fields: mut left_fields,
                closed: left_closed,
                ..
            },
            TypeKind::Object {
                fields: right_fields,
                closed: right_closed,
                ..
            },
        ) if !left_closed
            && !right_closed
            && left_fields
                .iter()
                .chain(&right_fields)
                .all(|field| field.name.is_some()) =>
        {
            for field in right_fields {
                match left_fields
                    .iter_mut()
                    .find(|known| known.name == field.name)
                {
                    Some(known) => {
                        known.optional &= field.optional;
                        let ty = std::mem::replace(&mut known.ty, named("Any"));
                        known.ty = merge(ty, field.ty);
                    }
                    None => left_fields.push(field),
                }
            }
            object(left_fields, false)
        }
        (TypeKind::Intersection(mut members), right_kind) => {
            members.push(TypeExpr {
                kind: right_kind,
                span: right.span,
            });
            intersection(members)
        }
        (left_kind, right_kind) => intersection(vec![
            TypeExpr {
                kind: left_kind,
                span: left.span,
            },
            TypeExpr {
                kind: right_kind,
                span: right.span,
            },
        ]),
    }
}
