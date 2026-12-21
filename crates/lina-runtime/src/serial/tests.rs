use std::collections::HashMap;
use std::sync::Arc;

use lina_value::temporal::{parse_time_zone, utc_region};
use lina_value::{
    Annotated, Attributes, FieldType, FunctionType, Key, Namespace, Number, Object, ObjectType,
    ParamType, Period, QName, Range, RegexValue, Type, TypeReference, Value,
};

use super::*;
use crate::{CompileOptions, NoModules, RunOptions, compile, run};

fn round_trip_value(value: &Value) -> Value {
    let mut writer = Writer::default();
    writer.value(value).unwrap();
    let mut reader = Reader::new(&writer.buf);
    let read = reader.value().unwrap();
    assert_eq!(reader.remaining(), 0);
    read
}

fn round_trip_type(ty: &Type) -> Type {
    let mut writer = Writer::default();
    writer.ty(ty).unwrap();
    let mut reader = Reader::new(&writer.buf);
    let read = reader.ty().unwrap();
    assert_eq!(reader.remaining(), 0);
    read
}

fn program(source: &str) -> Program {
    let parsed = lina_lower::parse(source);
    assert!(parsed.errors.is_empty(), "{:?}", parsed.errors);
    let options = CompileOptions {
        source: Some(Arc::new(SourceText::new(source, "main"))),
        ..CompileOptions::default()
    };
    compile(&parsed.module, &NoModules, &options).unwrap_or_else(|errors| panic!("{errors:?}"))
}

fn evaluate(program: &Program, payload: Value) -> String {
    let inputs = HashMap::from([("payload".to_owned(), payload)]);
    match run(program, &inputs, &RunOptions::default()) {
        Ok(value) => format!("{value:?}"),
        Err(error) => format!("error {}: {}", error.kind.code(), error.message),
    }
}

#[test]
fn literal_formats_are_local_to_the_expression_and_obey_each_runs_limits() {
    let source = r#"%lina 0.1
---
payload as String {format: "0.00", locale: "de-DE"}"#;
    let original = program(source);
    let bytes = original.to_bytes(&[]).unwrap();
    let (loaded, _) = Program::from_bytes(&bytes).unwrap();
    for script in [&original, &loaded] {
        let with = |value, options: &RunOptions| {
            run(
                script,
                &HashMap::from([("payload".to_string(), value)]),
                options,
            )
        };
        // One call site can use the same literal as a number pattern, a
        // date pattern, or metadata on text that needs no pattern at all.
        std::thread::scope(|scope| {
            for (input, expected) in [
                (Value::from(12), "12,00"),
                (
                    Value::Date(lina_value::temporal::parse_date("2024-02-29").unwrap()),
                    "0.00",
                ),
                (Value::string("plain"), "plain"),
                (Value::from(-7), "-7,00"),
            ] {
                scope.spawn(move || {
                    let result = with(input, &RunOptions::default()).unwrap();
                    assert_eq!(result.as_str(), Some(expected));
                    assert_eq!(
                        result
                            .metadata()
                            .unwrap()
                            .get("locale")
                            .and_then(Value::as_str),
                        Some("de-DE")
                    );
                });
            }
        });
        for limits in [
            crate::Limits {
                max_string_bytes: 3,
                ..Default::default()
            },
            crate::Limits {
                max_collection_len: 1,
                ..Default::default()
            },
        ] {
            let error = with(
                Value::from(2),
                &RunOptions {
                    limits,
                    ..Default::default()
                },
            )
            .unwrap_err();
            assert_eq!(error.kind, crate::ErrorKind::Limit);
        }
        assert_eq!(script.to_bytes(&[]).unwrap(), bytes);
    }
}

#[test]
fn computed_conversion_options_are_evaluated_for_every_input() {
    let script = program(
        r#"%lina 0.1
---
payload.n as String {format: payload.mask, locale: payload.language}"#,
    );
    for (mask, language, expected) in [
        ("00.000", "en-US", "03.000"),
        ("0.0", "de-DE", "3,0"),
        ("0", "en-US", "3"),
    ] {
        let value = Value::object(Object::from_entries(vec![
            (Key::new("n"), Value::from(3)),
            (Key::new("mask"), Value::string(mask)),
            (Key::new("language"), Value::string(language)),
        ]));
        let result = run(
            &script,
            &HashMap::from([("payload".to_owned(), value)]),
            &RunOptions::default(),
        )
        .unwrap();
        assert_eq!(result.as_str(), Some(expected));
        assert_eq!(
            result
                .metadata()
                .unwrap()
                .get("format")
                .and_then(Value::as_str),
            Some(mask)
        );
    }
}

#[test]
fn values_round_trip() {
    let ns = Arc::new(Namespace::new("x", "urn:x"));
    let key = Key::new("item")
        .with_namespace(Some(ns.clone()))
        .with_attributes(Attributes::from_entries(vec![(
            QName::namespaced("id", ns.clone()),
            Value::string("7"),
        )]));
    let object = Object::from_entries(vec![
        (key.clone(), Value::number(Number::from_i64(1))),
        (Key::new("item"), Value::Null),
    ]);
    let zoned: lina_value::Zoned = "2020-07-01T10:00:00.123456789-04:00[America/New_York]"
        .parse()
        .unwrap();
    let values = vec![
        Value::Null,
        Value::Bool(true),
        Value::number(Number::from_i64(-42)),
        Value::number(Number::parse("1.50").unwrap()),
        Value::number(Number::parse("123456789012345678901234567890.0001").unwrap()),
        Value::number(Number::parse("-1e-30").unwrap()),
        Value::number(Number::with_source_text(
            Number::parse("1.5").unwrap(),
            "1.50",
        )),
        Value::string("héllo"),
        Value::array(vec![Value::Bool(false), Value::string("a")]),
        Value::object(object.clone()),
        Value::Date(lina_value::Date::new(2024, 2, 29).unwrap()),
        Value::LocalTime(lina_value::LocalTime::new(23, 59, 58, 7).unwrap()),
        Value::Time(lina_value::OffsetTime {
            time: lina_value::LocalTime::new(1, 2, 3, 0).unwrap(),
            offset: lina_value::Offset::from_seconds(-3600).unwrap(),
        }),
        Value::datetime(zoned),
        Value::LocalDateTime("2020-01-02T03:04:05".parse().unwrap()),
        Value::TimeZone(parse_time_zone("+05:30").unwrap()),
        Value::TimeZone(parse_time_zone("Europe/Berlin").unwrap()),
        Value::TimeZone(utc_region()),
        Value::Period(Period::Date {
            years: 1,
            months: -2,
            days: 3,
        }),
        Value::Period(Period::Duration {
            seconds: -1,
            nanos: 500_000_000,
        }),
        Value::binary(vec![0u8, 1, 255]),
        Value::Regex(Arc::new(RegexValue::new("a+b").unwrap())),
        Value::Range(Range { start: 5, end: -2 }),
        Value::Key(Arc::new(key)),
        Value::Namespace(ns),
        Value::Uri("urn:x".into()),
        Value::ty(Type::Array(Box::new(Type::String))),
        registry().function_value(registry().lookup(crate::CORE, "upper").unwrap()),
        Value::Annotated(Arc::new(Annotated {
            value: Value::string("v"),
            metadata: Object::from_entries(vec![(Key::new("class"), Value::string("c"))]),
            attributes: Some(Arc::new(Attributes::from_entries(vec![(
                QName::local("a"),
                Value::Bool(true),
            )]))),
            namespace: Some(Arc::new(Namespace::new("h", "http://h.example"))),
            raw: Some(Arc::from(&b"raw"[..])),
        })),
    ];
    for value in &values {
        let read = round_trip_value(value);
        assert_eq!(format!("{read:?}"), format!("{value:?}"));
        assert_eq!(read.type_name(), value.type_name());
        match (value, &read) {
            (Value::Number(a), Value::Number(b)) => {
                assert_eq!(a.to_canonical_string(), b.to_canonical_string());
                assert_eq!(a.source_text(), b.source_text());
                assert_eq!(
                    a.to_decimal().as_bigint_and_exponent(),
                    b.to_decimal().as_bigint_and_exponent()
                );
            }
            (Value::DateTime(a), Value::DateTime(b)) => {
                assert_eq!(a.to_string(), b.to_string());
            }
            (Value::TimeZone(a), Value::TimeZone(b)) => {
                assert_eq!(
                    lina_value::temporal::format_time_zone(a),
                    lina_value::temporal::format_time_zone(b)
                );
            }
            (Value::Regex(a), Value::Regex(b)) => {
                assert_eq!(a.source, b.source);
                assert_eq!(a.regex.as_str(), b.regex.as_str());
            }
            (Value::Annotated(a), Value::Annotated(b)) => {
                assert_eq!(a.raw, b.raw);
                assert_eq!(a.attributes, b.attributes);
            }
            (Value::Function(a), Value::Function(b)) => {
                assert_eq!(
                    a.downcast::<BuiltinValue>().map(|f| f.id),
                    b.downcast::<BuiltinValue>().map(|f| f.id)
                );
            }
            _ => assert!(read == *value, "{value:?}"),
        }
    }
}

#[test]
fn types_round_trip() {
    let ns = Arc::new(Namespace::new("x", "urn:x"));
    let types = vec![
        Type::Any,
        Type::Union(vec![
            Type::Null,
            Type::Number,
            Type::Literal(Value::string("a")),
        ]),
        Type::Intersection(vec![Type::Object(ObjectType::default())]),
        Type::Object(ObjectType {
            fields: vec![FieldType {
                name: Some("a".into()),
                optional: true,
                repeated: false,
                value: Type::Type(Box::new(Type::Binary)),
                namespace: Some(ns),
                attributes: vec![FieldType {
                    name: None,
                    optional: false,
                    repeated: true,
                    value: Type::Uri,
                    namespace: None,
                    attributes: Vec::new(),
                }],
            }]
            .into(),
            closed: true,
            ordered: false,
        }),
        Type::Function(FunctionType {
            params: vec![ParamType {
                name: Some("x".into()),
                value: Type::Parameter("T".into()),
                optional: true,
            }],
            result: Some(Box::new(Type::Period)),
        }),
        Type::Named {
            name: "Amount".into(),
            target: Box::new(Type::WithMetadata {
                ty: Box::new(Type::Number),
                metadata: Object::from_entries(vec![(Key::new("unit"), Value::string("EUR"))]),
            }),
        },
    ];
    for ty in &types {
        assert_eq!(round_trip_type(ty), *ty);
    }

    // A recursive type: `type Tree = { children: Array<Tree> }`.
    let reference = Arc::new(TypeReference::new("Tree"));
    let tree = Type::Object(ObjectType {
        fields: vec![FieldType {
            name: Some("children".into()),
            optional: false,
            repeated: false,
            value: Type::Array(Box::new(Type::Reference(reference.clone()))),
            namespace: None,
            attributes: Vec::new(),
        }]
        .into(),
        closed: false,
        ordered: false,
    });
    let tree = Arc::new(tree);
    reference.set(&tree);
    let mut writer = Writer::default();
    writer.ty(&Type::Reference(reference)).unwrap();
    // The reader keeps the types it read alive, as a loaded program does.
    let mut reader = Reader::new(&writer.buf);
    let read = reader.ty().unwrap();
    assert_eq!(reader.remaining(), 0);
    let Type::Reference(read) = read else {
        panic!("not a reference: {read:?}");
    };
    let target = read.target().expect("no target");
    let Type::Object(object) = &*target else {
        panic!("not an object");
    };
    let Type::Array(item) = &object.fields[0].value else {
        panic!("not an array");
    };
    let Type::Reference(inner) = &**item else {
        panic!("not a reference");
    };
    assert!(Arc::ptr_eq(inner, &read), "the cycle is kept");
}

#[test]
fn closures_in_constants_are_unsupported() {
    let program = program("%lina 0.1\n---\n1");
    let closure = crate::NativeClosure::value("f", 0, Vec::new(), |_, _, _, _| Ok(Value::Null));
    let mut writer = Writer::default();
    assert!(matches!(
        writer.value(&closure),
        Err(SerialError::Unsupported(_))
    ));
    // A real program still serializes.
    assert!(program.to_bytes(&[]).is_ok());
}

const SCRIPT: &str = r#"%lina 0.1
output application/json
import * from lina::core::Strings
import * from lina::Runtime
ns x urn:x
type Item = { name: String, tags?: Array<String> }
var base = 10
var count = (n, acc) -> if (n == 0) acc else count(n - 1, acc + 1)
var describe = (v: Number) -> "number"
var describe = (v: String) -> "string"
var describe = (v) -> "other"
---
{
  sum: payload.items reduce ((item, acc = base) -> acc + item.n),
  names: payload.items map ((item, i) -> `${i}: ${capitalize(item.name)}`),
  kinds: [1, "a", true] map describe($),
  loop: count(20000, 0),
  matched: match (payload.items[0]) {
    o if (o.name startsWith "a") -> "starts with a",
    o: Object -> "object",
    _ -> "other"
  },
  regex: "abc123" match /([a-z]+)([0-9]+)/,
  updated: payload update { n at .items[0].name -> upper(n) },
  local: do {
    var even = (n) -> if (n == 0) true else odd(n - 1)
    var odd = (n) -> if (n == 0) false else even(n - 1)
    var v = 7
    ---
    even(v)
  },
  typed: (payload.items[0] is Item),
  dates: |2020-01-01| + |P1D|,
  namespaced: { x#a @(x#b: 1): "c" },
  range: [1, 2, 3][0 to 1],
  meta: ("v" <~ { class: "c" }).^class,
  located: location(base).start.line,
  failure: try(() -> fail("boom")).error.location
}
"#;

fn payload() -> Value {
    let item = |name: &str, n: i64| {
        Value::object(Object::from_entries(vec![
            (Key::new("name"), Value::string(name)),
            (Key::new("n"), Value::number(Number::from_i64(n))),
        ]))
    };
    Value::object(Object::from_entries(vec![(
        Key::new("items"),
        Value::array(vec![item("ada", 1), item("bob", 2)]),
    )]))
}

#[test]
fn programs_round_trip() {
    let original = program(SCRIPT);
    let bytes = original.to_bytes(&["extra", ""]).unwrap();
    assert_eq!(&bytes[..8], MAGIC);
    assert_eq!(original.to_bytes(&["extra", ""]).unwrap(), bytes, "stable");
    let (loaded, extras) = Program::from_bytes(&bytes).unwrap();
    assert_eq!(extras, ["extra", ""]);
    let expected = evaluate(&original, payload());
    assert!(!expected.starts_with("error"), "{expected}");
    assert_eq!(evaluate(&loaded, payload()), expected);
    assert_eq!(
        loaded.source_of(None).map(SourceText::text),
        Some(SCRIPT),
        "the source travels with the program"
    );
    assert_eq!(
        loaded.output().map(|o| o.mime.as_str()),
        Some("application/json")
    );
    // Loading again writes the same bytes.
    assert_eq!(loaded.to_bytes(&["extra", ""]).unwrap(), bytes);
}

#[test]
fn incompatible_bytes_are_refused() {
    let bytes = program("%lina 0.1\n---\n1").to_bytes(&[]).unwrap();

    let mut other_version = bytes.clone();
    other_version[8..12].copy_from_slice(&(FORMAT_VERSION + 1).to_le_bytes());
    assert!(matches!(
        Program::from_bytes(&other_version),
        Err(SerialError::Incompatible(message)) if message.contains("format version")
    ));

    // The engine version string follows the format version.
    let mut other_engine = bytes.clone();
    let last = 16 + ENGINE_VERSION.len() - 1;
    other_engine[last] = other_engine[last].wrapping_add(1);
    assert!(matches!(
        Program::from_bytes(&other_engine),
        Err(SerialError::Incompatible(message)) if message.contains("compiled by Lina")
    ));

    let mut other_registry = bytes.clone();
    other_registry[16 + ENGINE_VERSION.len()] ^= 1;
    assert!(matches!(
        Program::from_bytes(&other_registry),
        Err(SerialError::Incompatible(message)) if message.contains("builtin")
    ));

    let mut not_lina = bytes.clone();
    not_lina[0] = b'X';
    assert!(matches!(
        Program::from_bytes(&not_lina),
        Err(SerialError::Corrupt(_))
    ));

    let mut modified = bytes.clone();
    let middle = bytes.len() / 2 + 8;
    modified[middle] ^= 0x40;
    assert!(matches!(
        Program::from_bytes(&modified),
        Err(SerialError::Corrupt(_))
    ));

    let mut trailing = bytes.clone();
    trailing.push(0);
    assert!(Program::from_bytes(&trailing).is_err());
}

#[test]
fn truncated_bytes_are_refused_at_every_offset() {
    let bytes = program("%lina 0.1\nvar f = (x) -> x + 1\n---\n{ a: f(1), b: [1, 2] map $ }")
        .to_bytes(&["name"])
        .unwrap();
    for len in 0..bytes.len() {
        assert!(Program::from_bytes(&bytes[..len]).is_err(), "length {len}");
    }
    assert!(Program::from_bytes(&bytes).is_ok());
}

/// The body decoder must not panic on any input, even one whose checksum
/// was recomputed: try every truncation and many single-byte changes.
#[test]
fn corrupt_bodies_never_panic() {
    let bytes = program(SCRIPT).to_bytes(&["name"]).unwrap();
    let header = 8 + 4 + 4 + ENGINE_VERSION.len() + 8;
    let body = &bytes[header..bytes.len() - 8];
    assert!(decode_body(body).is_ok());
    for len in 0..body.len() {
        assert!(decode_body(&body[..len]).is_err(), "length {len}");
    }
    let mut mutated = body.to_vec();
    for offset in 0..body.len() {
        for delta in [1u8, 0x80, 0xff] {
            mutated[offset] = body[offset].wrapping_add(delta);
            let _ = decode_body(&mutated);
        }
        mutated[offset] = body[offset];
    }
    // Huge counts do not allocate.
    let mut huge = Vec::new();
    huge.extend_from_slice(&u32::MAX.to_le_bytes());
    assert!(decode_body(&huge).is_err());
}

/// A template whose frame is larger than its body could bind is refused:
/// a call would allocate the whole frame, gigabytes for a tampered size.
#[test]
fn frames_larger_than_their_body_are_refused() {
    let write = |frame_size: u32| {
        let tampered = Arc::new(Template {
            name: None,
            module: 0,
            params: Vec::new(),
            ret: None,
            checks_ret: false,
            is_var: false,
            frame_size,
            body: Node::Const(Value::Null),
            span: Default::default(),
            locals: Vec::new(),
        });
        let mut writer = Writer::default();
        writer.template(&tampered).unwrap();
        writer.buf
    };
    assert!(Reader::new(&write(1)).template().is_ok());
    assert!(Reader::new(&write(u32::MAX)).template().is_err());
}

#[test]
fn shared_templates_stay_shared() {
    let original = program(
        "%lina 0.1\nvar f = (n: Number) -> if (n == 0) 0 else f(n - 1)\nvar f = (n: String) -> f(sizeOf(n))\n---\nf(3)",
    );
    let (loaded, _) = Program::from_bytes(&original.to_bytes(&[]).unwrap()).unwrap();
    let module = &loaded.modules[loaded.main as usize];
    let function = &module.functions[0];
    // `f` refers to itself by index; each overload is one template.
    assert_eq!(function.overloads.len(), 2);
    assert_eq!(evaluate(&loaded, Value::Null), "0");
}

#[test]
fn local_function_groups_capture_only_their_visible_prefix() {
    let source = r#"%lina 0.1
---
do {
    var base = 41
    var f = (x: Number) -> base + x
    var first = f(1)
    var suffix = "!"
    var f = (x: String) -> x ++ suffix
    var second = f("hello")
    var both = (n) -> [f(n), f("again")]
    ---
    [first, second, both(2)]
}"#;
    let original = program(source);
    let bytes = original.to_bytes(&[]).unwrap();
    let (loaded, _) = Program::from_bytes(&bytes).unwrap();
    let expected = Value::array(vec![
        Value::from(42_i64),
        Value::string("hello!"),
        Value::array(vec![Value::from(43_i64), Value::string("again!")]),
    ]);
    for script in [&original, &loaded] {
        assert_eq!(
            run(script, &HashMap::new(), &RunOptions::default()).unwrap(),
            expected
        );
        assert_eq!(script.to_bytes(&[]).unwrap(), bytes);
    }
    let forward = program(
        "%lina 0.1\n---\ndo { var early = () -> late()\nvar now = early()\nvar late = () -> 1\n--- now }",
    );
    let (loaded, _) = Program::from_bytes(&forward.to_bytes(&[]).unwrap()).unwrap();
    for script in [&forward, &loaded] {
        let diagnostic = evaluate(script, Value::Null);
        assert!(
            diagnostic.contains("before its declaration"),
            "{diagnostic}"
        );
    }
}

#[test]
fn separate_reads_of_the_same_function_hash_equally() {
    use std::hash::{BuildHasher, RandomState};
    let hasher = RandomState::new();
    let script = program(
        r#"%lina 0.1
var mainFn = (x) -> x
---
do {
    var local = (x) -> x
    var choose = (x: String) -> x
    var choose = (x: Number) -> x
    ---
    [[upper, upper], [mainFn, mainFn], [local, local], [choose, choose]]
}"#,
    );
    let Value::Array(ref pairs) = run(&script, &HashMap::new(), &RunOptions::default()).unwrap()
    else {
        panic!()
    };
    for pair in pairs.iter() {
        let Value::Array(pair) = pair else { panic!() };
        assert_eq!(pair[0], pair[1]);
        assert_eq!(hasher.hash_one(&pair[0]), hasher.hash_one(&pair[1]));
        assert_eq!(
            hasher.hash_one(crate::ops::Equal(pair[0].clone())),
            hasher.hash_one(crate::ops::Equal(pair[1].clone()))
        );
    }
}
