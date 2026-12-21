use std::fs;
use std::path::{Path, PathBuf};

use lina_tree::TypeKind;

use super::*;

fn fixtures() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../tests/fixtures")
}

fn anywhere(path: &Path) -> std::result::Result<Vec<u8>, Unread> {
    fs::read(path).map_err(|_| Unread::Missing)
}

fn load_fixture(source: &str) -> Result<Schema> {
    load("S", source, &fixtures(), &anywhere, Limits::default())
}

fn object_fields(ty: &TypeExpr) -> Vec<(String, bool)> {
    match &ty.kind {
        TypeKind::Object { fields, .. } => fields
            .iter()
            .map(|field| (field.name.clone().unwrap_or_default(), field.optional))
            .collect(),
        TypeKind::WithMetadata { ty, .. } => object_fields(ty),
        other => panic!("not an object: {other:?}"),
    }
}

/// A scratch directory with the given files.
fn scratch(name: &str, files: &[(&str, &str)]) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("lina-schema-{name}-{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();
    for (file, text) in files {
        fs::write(dir.join(file), text).unwrap();
    }
    dir
}

#[test]
fn reads_json_schema_with_external_refs() {
    let schema = load_fixture("./customer_external.schema.json").unwrap();
    assert_eq!(
        object_fields(&schema.root),
        vec![
            ("id".to_owned(), false),
            ("name".to_owned(), false),
            ("alias".to_owned(), true),
            ("tags".to_owned(), false)
        ]
    );
    assert_eq!(schema.definitions.len(), 1, "{:?}", schema.definitions);
    assert!(schema.definitions[0].name.starts_with("S$"));
}

#[test]
fn reads_openapi_schemas_by_pointer() {
    let schema = load_fixture("./customer_openapi.yaml#/components/schemas/Customer").unwrap();
    assert!(!object_fields(&schema.root).is_empty());
    let error = load_fixture("./customer_openapi.yaml").unwrap_err();
    assert!(error.message.contains("JSON Pointer"), "{error}");
}

#[test]
fn keeps_the_key_sets_of_closed_all_of_members_separate() {
    let schema = load_fixture("./customer_composed.schema.json").unwrap();
    assert!(matches!(schema.root.kind, TypeKind::Intersection(_)));
}

#[test]
fn merges_open_all_of_objects() {
    let document = br#"{"allOf":[{"properties":{"id":{"type":"number"},"kind":{"type":"string"}}},{"properties":{"name":{"type":"string"},"tags":{"type":"array"}}}]}"#;
    let schema = load(
        "S",
        "open.json",
        Path::new("."),
        &|_| Ok(document.to_vec()),
        Limits::default(),
    )
    .unwrap();
    let names: Vec<String> = object_fields(&schema.root)
        .into_iter()
        .map(|(name, _)| name)
        .collect();
    assert_eq!(names, ["id", "kind", "name", "tags"]);
}

#[test]
fn reads_xsd_with_attributes_and_facets() {
    let schema = load_fixture("./customer.xsd").unwrap();
    let fields = object_fields(&schema.root);
    assert_eq!(fields, vec![("customer".to_owned(), false)]);
    let faceted = load_fixture("./customer_faceted.xsd").unwrap();
    // Named simple types become definitions.
    assert_eq!(faceted.definitions.len(), 3);
}

#[test]
fn recursive_references_are_named_once() {
    let dir = scratch(
        "recursive",
        &[(
            "tree.json",
            r##"{"$defs": {"Node": {"type": "object", "properties": {"children": {"type": "array", "items": {"$ref": "#/$defs/Node"}}}}}, "$ref": "#/$defs/Node"}"##,
        )],
    );
    let schema = load("Tree", "tree.json", &dir, &anywhere, Limits::default()).unwrap();
    assert_eq!(schema.definitions.len(), 1);
    assert_eq!(schema.definitions[0].name, "Tree$Node");
    assert_eq!(schema.root, named("Tree$Node"));
}

#[test]
fn reference_cycles_without_a_schema_fail() {
    let dir = scratch(
        "cycle",
        &[(
            "cycle.json",
            r##"{"$defs": {"A": {"$ref": "#/$defs/B"}, "B": {"$ref": "#/$defs/A"}}, "$ref": "#/$defs/A"}"##,
        )],
    );
    let error = load("C", "cycle.json", &dir, &anywhere, Limits::default()).unwrap_err();
    assert!(error.message.contains("cycle"), "{error}");
}

#[test]
fn expansion_is_bounded() {
    // Each level refers to the next twice: inlined, this doubles per level.
    let mut defs = Vec::new();
    for level in 0..40 {
        defs.push(format!(
            r##""L{level}": {{"type": "object", "properties": {{"a": {{"$ref": "#/$defs/L{next}"}}, "b": {{"$ref": "#/$defs/L{next}"}}}}}}"##,
            next = level + 1
        ));
    }
    defs.push(r#""L40": {"type": "string"}"#.to_owned());
    let document = format!(
        r##"{{"$defs": {{{}}}, "$ref": "#/$defs/L0"}}"##,
        defs.join(",")
    );
    let dir = scratch("bounded", &[("wide.json", &document)]);
    let schema = load("W", "wide.json", &dir, &anywhere, Limits::default()).unwrap();
    assert_eq!(schema.definitions.len(), 41);
    let small = Limits {
        max_nodes: 20,
        ..Limits::default()
    };
    let error = load("W", "wide.json", &dir, &anywhere, small).unwrap_err();
    assert!(error.message.contains("more than 20 types"), "{error}");
}

#[test]
fn files_outside_the_allowed_directories_are_refused() {
    let error = load(
        "S",
        "./customer_external.schema.json",
        &fixtures(),
        &|_| Err(Unread::Outside),
        Limits::default(),
    )
    .unwrap_err();
    assert!(error.message.contains("outside"), "{error}");
}

#[test]
fn messages_name_files_relative_to_the_script() {
    assert_eq!(
        relative_path(Path::new(""), Path::new("types/order.json")),
        "types/order.json"
    );
    assert_eq!(
        relative_path(Path::new("lib"), Path::new("shared/sku.json")),
        "../shared/sku.json"
    );
    assert_eq!(
        relative_path(Path::new(""), Path::new("../../order.json")),
        "../../order.json"
    );
    let error = load_fixture("./missing/order.json").unwrap_err();
    assert_eq!(
        error.message,
        "the schema missing/order.json does not exist"
    );
    let error = load_fixture("customer_external.schema.json#/nope").unwrap_err();
    assert_eq!(
        error.message,
        "the schema pointer `#/nope` was not found in customer_external.schema.json"
    );
    assert_eq!(
        relative_path(
            Path::new("/srv/app/scripts"),
            Path::new("/srv/app/shared/./a.json")
        ),
        "../shared/a.json"
    );
    assert_eq!(
        relative_path(Path::new("/srv/app"), Path::new("/srv/app")),
        "."
    );
}

#[test]
fn shared_documents_keep_per_declaration_limits_and_loader_scope() {
    let reads = std::cell::Cell::new(0);
    let read = |path: &Path| {
        if path.starts_with("blocked") {
            return Err(Unread::Outside);
        }
        reads.set(reads.get() + 1);
        match path.to_str().unwrap() {
            "ok/model.json" => {
                Ok(br##"{"a":{"$ref":"field.json"},"b":{"$ref":"field.json"}}"##.to_vec())
            }
            "ok/field.json" => Ok(br#"{"type":"string"}"#.to_vec()),
            _ => Err(Unread::Missing),
        }
    };
    let bases = [PathBuf::from("blocked"), PathBuf::from("ok")];
    let mut loader = Loader::new(&read);
    for (name, source) in [("A", "model.json#/a"), ("B", "./model.json#/b")] {
        loader
            .load(name, source, &bases, Limits::default())
            .unwrap();
    }
    assert_eq!(reads.get(), 2);
    for max_documents in [0, 1] {
        assert!(
            loader
                .load(
                    "C",
                    "model.json#/b",
                    &bases,
                    Limits {
                        max_documents,
                        ..Limits::default()
                    }
                )
                .is_err()
        );
    }
    Loader::new(&read)
        .load("D", "model.json#/a", &bases, Limits::default())
        .unwrap();
    assert_eq!(reads.get(), 4);
}
