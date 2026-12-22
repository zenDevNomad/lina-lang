//! Input contracts: declared input types and external schemas are checked
//! when a Lina script runs, through every way of running.

#![allow(clippy::result_large_err)]

use std::fs;
use std::path::PathBuf;

use lina::{Engine, ErrorClass, Inputs, RunOptions};

fn run(script: &lina::Script, payload: &str, mime: &str) -> Result<String, lina::Error> {
    let output = script.run(
        Inputs::new().payload_bytes(payload.as_bytes(), mime),
        &RunOptions::default(),
    )?;
    Ok(String::from_utf8(output.bytes).unwrap())
}

fn scratch(name: &str, files: &[(&str, &str)]) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("lina-contracts-{name}-{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();
    for (file, text) in files {
        fs::write(dir.join(file), text).unwrap();
    }
    dir
}

#[test]
fn declared_input_types_are_checked_in_lina() {
    let source = "%lina 0.1\ninput payload: { id: Number } format application/json\noutput application/json\n---\npayload.id";
    let script = Engine::new().compile(source).unwrap();
    assert_eq!(
        run(&script, r#"{"id": 7}"#, "application/json").unwrap(),
        "7"
    );
    let error = run(&script, r#"{"id": "seven"}"#, "application/json").unwrap_err();
    assert_eq!(error.code, "LI006");
    assert_eq!(error.kind, ErrorClass::Format);
    assert_eq!(error.data_path.as_deref(), Some("payload.id"));
    assert!(
        error.message.starts_with("`payload.id`: expected Number"),
        "{}",
        error.message
    );
}

#[test]
fn nested_aliases_keep_their_arguments_across_module_and_program_boundaries() {
    let dir = scratch(
        "generic",
        &[
            ("types.lina", "export type Box<T> = { value: T }"),
            (
                "main.lina",
                r#"import types from "./types.lina"
import { Box as Envelope } from "./types.lina"
type Page<T> = types.Box<Array<Envelope<T>>>
type Text = Page<String>
input payload: Text
---
payload.value[0].value"#,
            ),
        ],
    );
    let engine = Engine::new();
    let script = engine.compile_file(&dir.join("main.lina")).unwrap();
    fs::remove_dir_all(&dir).unwrap();
    let saved = script.to_bytes().unwrap();
    for script in [script, engine.load(&saved).unwrap()] {
        assert_eq!(
            run(&script, r#"{"value":[{"value":"ok"}]}"#, "json").unwrap(),
            r#""ok""#
        );
        let error = run(&script, r#"{"value":[{"value":7}]}"#, "json").unwrap_err();
        assert_eq!(error.code, "LI006");
        assert_eq!(error.data_path.as_deref(), Some("payload.value[0].value"));
    }
}

#[test]
fn recursive_generic_aliases_check_each_link() {
    let engine = Engine::new();
    let script = engine
        .compile(
            r#"
type Link<T> = { value: T, next: Link<T> | Null }
type Chain = Link<Number>
input payload: Chain
---
payload is Chain"#,
        )
        .unwrap();
    let saved = script.to_bytes().unwrap();
    for script in [script, engine.load(&saved).unwrap()] {
        assert_eq!(
            run(
                &script,
                r#"{"value":1,"next":{"value":2,"next":null}}"#,
                "json"
            )
            .unwrap(),
            "true"
        );
        let error = run(
            &script,
            r#"{"value":1,"next":{"value":"two","next":null}}"#,
            "json",
        )
        .unwrap_err();
        assert_eq!(error.code, "LI006");
    }
}

#[test]
fn aliases_keep_arguments_across_recursive_edges_and_cut_unguarded_cycles() {
    let source = r#"
type Link<T> = {value: T, next?: Link<T>}
type List<U> = Link<U>
type A<T> = {v: T, b?: B<T>}
type B<U> = {v: U, a?: A<U>}
type Id<T> = T
type Loop = Id<Loop>
output application/json indent=false
---
[
  {value:1,next:{value:"x"}} is List<Number>,
  {value:1,next:{value:2}} is List<Number>,
  {v:1,b:{v:"x"}} is A<Number>,
  {v:1,a:{v:"x"}} is B<Number>,
  {v:1,a:{v:2,b:{v:3}}} is B<Number>,
  "x" is Loop
]"#;
    let engine = Engine::new();
    let script = engine.compile(source).unwrap();
    let saved = script.to_bytes().unwrap();
    for script in [script, engine.load(&saved).unwrap()] {
        assert_eq!(
            run(&script, "{}", "json").unwrap(),
            "[false,true,false,false,true,true]"
        );
    }
}

#[test]
fn eval_callbacks_can_reenter_their_defining_run() {
    let source = r#"import lina::Runtime
var prefix = payload
var decorate = (x) -> prefix ++ x
var wrap = Runtime.eval("main.lina", {"main.lina": "var prefix = 'inner'\n---\n(f) -> f(prefix)"}).result.value
var first = Runtime.eval("main.lina", {"main.lina":"payload('hello')"}, {}, {payload:decorate})
var second = Runtime.eval("main.lina", {"main.lina":"payload((x) -> upper(x))"}, {}, {payload:wrap})
var failed = Runtime.eval("main.lina", {"main.lina":"payload(1)"}, {}, {payload:(n: String) -> n})
output application/json indent=false
---
[wrap(decorate), first.result.value, second.result.value, failed.success, wrap((x) -> wrap(decorate) ++ x), decorate("!"), prefix]"#;
    let engine = Engine::new();
    let script = engine.compile(source).unwrap();
    let options = RunOptions {
        host: std::sync::Arc::new(lina::StandardHost::default()),
        ..RunOptions::default()
    };
    for script in [engine.load(&script.to_bytes().unwrap()).unwrap(), script] {
        let out = script
            .run(Inputs::new().payload_bytes(br#""outer""#, "json"), &options)
            .unwrap();
        assert_eq!(
            out.bytes,
            br#"["outerinner","outerhello","INNER",false,"outerinnerinner","outer!","outer"]"#
        );
    }
}

#[test]
fn eval_preserves_its_types_inputs_and_module_bindings() {
    let source = r#"import lina::Runtime
var a = Runtime.eval("main.lina", {"main.lina": "type S = String\nvar tag = payload\n---\n(x: S) -> tag ++ x"}, {}, {payload: "A"}).result.value
var b = Runtime.eval("main.lina", {"main.lina": "var tag = 'B'\n---\n{f: (x) -> tag ++ x}"}).result.value.f
var failed = Runtime.eval("main.lina", {"main.lina": "input v: Number\n---\nv"}, {}, {v: "bad"})
output application/json indent=false
---
[a("!"), b("."), ["a", "b"] map a, failed.success]"#;
    let options = RunOptions {
        host: std::sync::Arc::new(lina::StandardHost::default()),
        ..RunOptions::default()
    };
    let run_nested = |source: &str| {
        let script = Engine::new().compile(source).unwrap();
        script.run(Inputs::new().payload_bytes(br#""outer""#, "json"), &options)
    };
    let output = run_nested(source).unwrap();
    assert_eq!(output.bytes, br#"["A!","B.",["Aa","Ab"],false]"#);
    let invalid = source.replace("a(\"!\")", "a(1)");
    let error = run_nested(&invalid).unwrap_err();
    assert_eq!(error.code, "LR001");
    assert!(error.message.contains("must be S"), "{}", error.message);
}

#[test]
fn ranges_fit_nested_declarations_but_stay_ranges_in_type_tests() {
    let source = r#"var f = (x: {ids: Array<Number>}): Array<Array<Number>> -> [x.ids]
output application/json indent=false
---
[f({ids: 2 to 4}), (2 to 4) is Array<Number>]"#;
    let script = Engine::new().compile(source).unwrap();
    assert_eq!(run(&script, "{}", "json").unwrap(), "[[[2,3,4]],false]");
}

#[test]
fn declared_types_reject_invalid_arguments_before_a_run() {
    for source in [
        "type Box<T> = { item: T }\n---\n1 is Box<String, Number>",
        "type Box<T> = { item: T }\n---\n1 is Box",
        "type Box<T <: Number> = { item: T }\n---\n1 is Box<String>",
        "var id = <T <: Number>(x: T): T -> x\n---\nid(\"one\")",
        "var f = <T <: Number>(x:T):T -> x\nvar x: String = f(1)\n---\nx",
        "type Bad = Type<Number, Number>\n---\n1",
        "type Bad = Dictionary<Number, Number>\n---\n1",
        "var f = (xs: Array<String>) -> xs\n---\nf(1 to 3)",
        "var f = (x: { a?: Object | Null }) -> x\n---\nf({ a: \"no\" })",
        "var x: { a?: Object | Null } = { a: \"no\" }\n---\nx",
        "var xs: Array<String> = [\"a\"]\n---\nxs map ((n: Number) -> n)",
        "var f = (n: Number) -> n\n---\n[\"a\"] map f",
        "var f: (Number) -> String = (s: String) -> s\n---\nf(1)",
    ] {
        let Err(error) = Engine::new().compile(source) else {
            panic!("accepted {source}")
        };
        assert_eq!(error.code, "LC017", "{source}: {error}");
    }
}

#[test]
fn callback_types_are_checked_even_when_the_payload_is_unknown() {
    for body in [
        "payload map ((n: Number) -> n)",
        "payload filter ((n: Number) -> true)",
        "payload reduce ((n: Number, acc = 0) -> acc)",
        "payload map id",
        "payload map bounded",
    ] {
        let source = format!(
            "var id = (n: Number) -> n\nvar bounded = <T <: Number>(x: T): T -> x\n---\n{body}"
        );
        let script = Engine::new().compile(&source).unwrap();
        let error = run(&script, r#"["wrong"]"#, "json").unwrap_err();
        assert_eq!(error.code, "LR001", "{body}: {error}");
        run(&script, "[1]", "json").unwrap();
    }
}

#[test]
fn repeated_keys_have_one_value_per_occurrence() {
    for source in [
        "input payload: { order: { line: Array<{ qty: Number }> } } format application/xml",
        "input payload: { order: { line*: { qty: Number } } } format application/xml",
    ] {
        let source = format!(
            "{source}\noutput application/json indent=false\n---\n[payload.order.line.qty * 2, payload.order.*line map ($.qty * 2)]"
        );
        let script = Engine::new().compile(&source).unwrap();
        let xml = "<order><line><qty>2</qty></line><line><qty>3</qty></line></order>";
        assert_eq!(run(&script, xml, "application/xml").unwrap(), "[4,[4,6]]");
    }
}

#[test]
fn text_formats_are_read_as_the_declared_types() {
    let script = Engine::new()
        .compile(
            "%lina 0.1\ninput payload: Array<{ id: Number, active: Boolean }> format text/csv\noutput application/json indent=false\n---\npayload map ((row) -> {id: row.id + 1, on: !row.active})",
        )
        .unwrap();
    assert_eq!(
        run(&script, "id,active\n1,true\n", "text/csv").unwrap(),
        r#"[{"id":2,"on":false}]"#
    );
    let error = run(&script, "id,active\nx,true\n", "text/csv").unwrap_err();
    assert_eq!(error.code, "LI006");
    assert_eq!(error.data_path.as_deref(), Some("payload[0].id"));
    assert!(error.message.contains("`\"x\"`"), "{}", error.message);
    assert!(error.help.is_some());
}

#[test]
fn xml_attributes_and_repeated_elements() {
    let script = Engine::new()
        .compile(
            "%lina 0.1\ninput payload: { customer: { \"@id\": Number, tag: Array<String>, note: { \"@lang\": String, \"#text\": String } } } format application/xml\noutput application/json indent=false\n---\npayload.customer.note",
        )
        .unwrap();
    let valid = r#"<customer id="7"><tag>a</tag><tag>b</tag><note lang="en">hi</note></customer>"#;
    assert_eq!(run(&script, valid, "application/xml").unwrap(), r#""hi""#);
    let missing = r#"<customer><tag>a</tag><note lang="en">hi</note></customer>"#;
    let error = run(&script, missing, "application/xml").unwrap_err();
    assert!(
        error.message.contains("attribute `id`"),
        "{}",
        error.message
    );
}

#[test]
fn external_schemas_are_read_and_enforced() {
    let dir = scratch(
        "external",
        &[
            (
                "order.schema.json",
                r##"{"type": "object", "required": ["id", "lines"], "properties": {"id": {"type": "integer", "minimum": 1}, "lines": {"type": "array", "minItems": 1, "items": {"$ref": "#/$defs/Line"}}}, "$defs": {"Line": {"type": "object", "required": ["sku"], "properties": {"sku": {"type": "string", "pattern": "^[A-Z]+$"}, "children": {"type": "array", "items": {"$ref": "#/$defs/Line"}}}}}}"##,
            ),
            (
                "main.lina",
                "%lina 0.1\nschema Order from \"./order.schema.json\" format application/json\ninput payload schema Order\noutput application/json indent=false\n---\npayload.lines map ((line) -> line.sku)",
            ),
        ],
    );
    let script = Engine::new().compile_file(&dir.join("main.lina")).unwrap();
    let valid = r#"{"id": 1, "lines": [{"sku": "AB", "children": [{"sku": "C"}]}]}"#;
    assert_eq!(
        run(&script, valid, "application/json").unwrap(),
        r#"["AB"]"#
    );
    for (payload, expected) in [
        (r#"{"id": 0, "lines": [{"sku": "AB"}]}"#, "less than 1"),
        (r#"{"id": 1.5, "lines": [{"sku": "AB"}]}"#, "not an integer"),
        (r#"{"id": 1, "lines": []}"#, "at least 1 items"),
        (
            r#"{"id": 1, "lines": [{"sku": "AB", "children": [{"sku": "c"}]}]}"#,
            "does not match",
        ),
    ] {
        let error = run(&script, payload, "application/json").unwrap_err();
        assert!(
            error.message.contains(expected),
            "{payload}: {}",
            error.message
        );
    }
}

fn schema_script(id: &str, schema: &str) -> Result<lina::Script, lina::Error> {
    let dir = scratch(
        id,
        &[
            ("input.schema.json", schema),
            (
                "main.lina",
                "schema Input from \"./input.schema.json\" format application/json\ninput payload schema Input\n---\npayload",
            ),
        ],
    );
    let result = Engine::new().compile_file(&dir.join("main.lina"));
    fs::remove_dir_all(dir).unwrap();
    result
}

#[test]
fn schema_constraints_survive_composition_and_serialization() {
    let cases = [
        (
            "reference",
            r##"{"$defs":{"n":{"type":"number","minimum":2}},"$ref":"#/$defs/n","maximum":4}"##,
            "3",
            "5",
        ),
        (
            "all-of",
            r#"{"type":"integer","maximum":4,"allOf":[{"minimum":2}]}"#,
            "3",
            "1",
        ),
        (
            "any-of",
            r#"{"type":"string","maxLength":2,"anyOf":[{"const":"red"},{"const":"ok"}]}"#,
            r#""ok""#,
            r#""red""#,
        ),
        (
            "one-of",
            r#"{"oneOf":[{"type":"number"},{"type":"integer"}]}"#,
            "1.5",
            "1",
        ),
        (
            "one-of-nested",
            r#"{"oneOf":[{"anyOf":[{"const":"a"},{"const":"b"}]},{"type":"string"}]}"#,
            r#""c""#,
            r#""a""#,
        ),
        (
            "one-of-same",
            r#"{"oneOf":[{"type":"integer"},{"type":"integer"},{"type":"null"}]}"#,
            "null",
            "3",
        ),
        (
            "enumerated",
            r#"{"type":"string","enum":["a","abc"],"minLength":2}"#,
            r#""abc""#,
            r#""a""#,
        ),
        (
            "required",
            r#"{"type":"object","required":["id"]}"#,
            r#"{"id":null}"#,
            "{}",
        ),
        (
            "additional",
            r#"{"type":"object","properties":{"name":{"type":"string"}},"additionalProperties":{"type":"integer","minimum":1}}"#,
            r#"{"name":"a","count":1}"#,
            r#"{"name":"a","count":0}"#,
        ),
        (
            "closed",
            r#"{"allOf":[{"type":"object","properties":{"id":{"type":"integer"}},"additionalProperties":false},{"type":"object","properties":{"name":{"type":"string"}}}]}"#,
            r#"{"id":2}"#,
            r#"{"id":2,"name":"abc"}"#,
        ),
        (
            "multiple",
            r#"{"type":"number","multipleOf":0.05}"#,
            "1.15",
            "1.17",
        ),
        (
            "unique",
            r#"{"type":"array","uniqueItems":true}"#,
            "[1,2]",
            "[1,1.0]",
        ),
        (
            "objects",
            r#"{"type":"object","maxProperties":1}"#,
            r#"{"a":1}"#,
            r#"{"a":1,"b":2}"#,
        ),
    ];
    let mut failures = Vec::new();
    for (name, schema, valid, invalid) in cases {
        let script =
            schema_script(name, schema).unwrap_or_else(|e| panic!("{name}: {}", e.message));
        let restored = Engine::new().load(&script.to_bytes().unwrap()).unwrap();
        for script in [&script, &restored] {
            if let Err(error) = run(script, valid, "application/json") {
                failures.push(format!("{name}: rejected {valid} with {}", error.message));
            }
            if !matches!(run(script,invalid,"application/json"),Err(error) if error.code == "LI006")
            {
                failures.push(format!("{name}: accepted {invalid}"));
            }
        }
    }
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}

#[test]
fn invalid_schema_constraints_are_compile_errors() {
    for schema in [
        r#"{"pattern":"["}"#,
        r#"{"type":"string","maxLength":-2}"#,
        r#"{"type":"number","multipleOf":0}"#,
        r#"{"type":"money"}"#,
        r#"{"type":"object","required":"name"}"#,
        r#"{"type":"array","items":5}"#,
        r#"{"oneOf":[]}"#,
        r#"{"type":"object","patternProperties":{"x":{"type":"integer"}}}"#,
        r#"{"type":"integer","not":{"const":3}}"#,
    ] {
        let error = schema_script("invalid-constraint", schema)
            .err()
            .unwrap_or_else(|| panic!("accepted {schema}"));
        assert_eq!(error.code, "LC020", "{schema}: {}", error.message);
    }
}

fn xsd_script(id: &str, body: &str) -> Result<lina::Script, lina::Error> {
    let schema =
        format!(r#"<xs:schema xmlns:xs="http://www.w3.org/2001/XMLSchema">{body}</xs:schema>"#);
    let dir = scratch(
        id,
        &[
            ("input.xsd", &schema),
            (
                "main.lina",
                "schema Input from \"./input.xsd\" format application/xml\ninput payload schema Input\noutput application/json indent=false\n---\npayload",
            ),
        ],
    );
    let result = Engine::new().compile_file(&dir.join("main.lina"));
    fs::remove_dir_all(dir).unwrap();
    result
}

#[test]
fn xsd_restrictions_keep_their_base_and_their_occurrence_bounds() {
    let script = xsd_script(
        "xsd-bounds",
        r#"
    <xs:simpleType name="ByteCode">
      <xs:restriction base="xs:unsignedByte"><xs:minInclusive value="3"/></xs:restriction>
    </xs:simpleType>
    <xs:simpleType name="Code">
      <xs:restriction base="ByteCode"><xs:minInclusive value="2"/></xs:restriction>
    </xs:simpleType>
    <xs:element name="root"><xs:complexType><xs:sequence>
      <xs:element name="code" type="Code" minOccurs="2" maxOccurs="3"/>
    </xs:sequence></xs:complexType></xs:element>"#,
    )
    .unwrap();
    let script = Engine::new().load(&script.to_bytes().unwrap()).unwrap();
    assert_eq!(
        run(
            &script,
            "<root><code>3</code><code>255</code></root>",
            "xml"
        )
        .unwrap(),
        r#"{"root":{"code":3,"code":255}}"#
    );
    for codes in [&[2, 3][..], &[3, 256], &[5], &[1, 2, 3, 4], &[4, 5, 6, 7]] {
        let tags = codes
            .iter()
            .map(|n| format!("<code>{n}</code>"))
            .collect::<String>();
        let error = run(&script, &format!("<root>{tags}</root>"), "xml").unwrap_err();
        assert_eq!(error.code, "LI006", "{codes:?}");
    }
}

#[test]
fn xsd_choice_requires_one_branch() {
    let script = xsd_script(
        "choice",
        r#"
      <xs:element name="root"><xs:complexType><xs:choice>
        <xs:element name="a" type="xs:string"/>
        <xs:element name="b" type="xs:integer"/>
      </xs:choice></xs:complexType></xs:element>"#,
    )
    .unwrap();
    assert_eq!(
        run(&script, "<root><b>3</b></root>", "xml").unwrap(),
        r#"{"root":{"b":3}}"#
    );
    for xml in ["<root><x/></root>", "<root><a>ok</a><b>2</b></root>"] {
        assert_eq!(run(&script, xml, "xml").unwrap_err().code, "LI006");
    }
}

#[test]
fn xsd_invalid_bounds_types_and_facets_are_reported() {
    for schema in [
        r#"<xs:element name="x" type="BadType"/>"#,
        r#"<xs:element name="x" type="xs:int" minOccurs="3" maxOccurs="2"/>"#,
        r#"<xs:element name="x" type="xs:int" maxOccurs="bad"/>"#,
        r#"<xs:element name="x"><xs:simpleType><xs:restriction base="xs:int"><xs:maxInclusive value="x"/></xs:restriction></xs:simpleType></xs:element>"#,
        r#"<xs:element name="x"><xs:simpleType><xs:restriction base="xs:string"><xs:pattern value="["/></xs:restriction></xs:simpleType></xs:element>"#,
    ] {
        let error = xsd_script("invalid-xsd", schema)
            .err()
            .unwrap_or_else(|| panic!("accepted {schema}"));
        assert_eq!(error.code, "LC020", "{schema}: {}", error.message);
    }
}

#[test]
fn schemas_outside_the_script_directory_are_refused() {
    let dir = scratch(
        "outside",
        &[(
            "main.lina",
            "%lina 0.1\nschema Order from \"../../../../../etc/hosts.json\" format application/json\n---\nnull",
        )],
    );
    let error = Engine::new()
        .compile_file(&dir.join("main.lina"))
        .err()
        .unwrap();
    assert_eq!(error.code, "LC020");
    // Source text without a file may not read schemas at all.
    let error = Engine::new()
        .compile("%lina 0.1\nschema Order from \"./order.json\" format application/json\n---\nnull")
        .err()
        .unwrap();
    assert_eq!(error.code, "LC020");
}

#[test]
fn streamed_records_are_checked() {
    let dir = scratch(
        "stream",
        &[
            (
                "names.schema.json",
                r#"{"type": "array", "items": {"type": "object", "required": ["name"], "properties": {"name": {"type": "string", "minLength": 3}}}}"#,
            ),
            (
                "main.lina",
                "%lina 0.1\noutput application/x-ndjson\nschema Names from \"./names.schema.json\" format application/x-ndjson\ninput payload schema Names\n---\npayload map ((item) -> item.name)",
            ),
        ],
    );
    let script = Engine::new().compile_file(&dir.join("main.lina")).unwrap();
    let plan = script.stream_plan().unwrap();
    let mut out = Vec::new();
    let error = plan
        .run(
            None,
            "{\"name\":\"Ada\"}\n{\"name\":\"Al\"}\n".as_bytes(),
            &std::collections::HashMap::<String, lina::Value>::new(),
            &mut out,
            &RunOptions::default(),
        )
        .unwrap_err();
    assert!(error.message.contains("[1].name"), "{}", error.message);
}

/// The output, or the error's code, data path and message, of a run on
/// the streaming path and of the same run on the whole document.
fn both_paths(source: &str, payload: &str, mime: &str) -> (String, String) {
    let script = Engine::new().compile(source).unwrap();
    let plan = script.stream_plan().unwrap();
    let mut out = Vec::new();
    let streamed = plan.run(
        Some(mime),
        payload.as_bytes(),
        &std::collections::HashMap::<String, lina::Value>::new(),
        &mut out,
        &RunOptions::default(),
    );
    let streamed = match streamed {
        Ok(route) => {
            assert_eq!(route, lina::Route::Streamed, "{source}");
            String::from_utf8(out).unwrap()
        }
        Err(error) => format!("{} {:?} {}", error.code, error.data_path, error.message),
    };
    let materialized = match run(&script, payload, mime) {
        Ok(output) => output,
        Err(error) => format!("{} {:?} {}", error.code, error.data_path, error.message),
    };
    (streamed, materialized)
}

#[test]
fn streamed_and_materialized_runs_read_text_alike() {
    let csv = "%lina 0.1\ninput payload: Array<{ id: Number, active: Boolean, qty: Number | Null }> format application/csv\noutput application/json indent=false\n---\npayload filter ((row) -> row.active) map ((row) -> {id: row.id * 10, qty: row.qty})";
    let (streamed, materialized) = both_paths(
        csv,
        "id,active,qty\n1,true,3\n2,false,4\n3,true,\n",
        "application/csv",
    );
    assert_eq!(streamed, materialized);
    assert_eq!(streamed, r#"[{"id":10,"qty":3},{"id":30,"qty":null}]"#);

    let (streamed, materialized) = both_paths(
        csv,
        "id,active,qty\n1,true,3\n2,maybe,4\n",
        "application/csv",
    );
    assert_eq!(streamed, materialized);
    assert!(
        streamed.starts_with("LI006 Some(\"payload[1].active\")"),
        "{streamed}"
    );

    let fold = "%lina 0.1\ninput payload: Array<{ score: Number }> format application/csv\noutput application/json\n---\nsum(payload map ((row) -> row.score))";
    let (streamed, materialized) = both_paths(fold, "score\n4\n2.5\n", "application/csv");
    assert_eq!(streamed, materialized);
    assert_eq!(streamed, "6.5");
}

#[test]
fn xml_empty_text_and_explicit_nil_are_distinct() {
    let source = r#"input payload: { rows: { row: Array<{ label: String, note?: String, qty?: Number }> } } format application/xml
output application/json indent=false
---
payload.rows.*row map ((row) -> [row.label, row.note, row.qty])"#;
    let xml = r#"<rows>
  <row><label/><note></note><qty/></row>
  <row><label>abc</label><qty>12</qty></row>
</rows>"#;
    let (streamed, materialized) = both_paths(source, xml, "application/xml");
    assert_eq!(streamed, materialized);
    assert_eq!(streamed, r#"[["","",null],["abc",null,12]]"#);

    let nil = r#"<rows xmlns:xsi="http://www.w3.org/2001/XMLSchema-instance"><row><label xsi:nil="true"/></row></rows>"#;
    let (streamed, materialized) = both_paths(source, nil, "application/xml");
    assert_eq!(streamed, materialized);
    assert!(streamed.starts_with("LI006 "), "{streamed}");
}

#[test]
fn xml_space_is_inherited_from_ancestors_of_streamed_records() {
    let source = "input payload application/xml\noutput application/json indent=false\n---\npayload.rows.*row map ((row) -> row.name)";
    let xml = r#"<rows xml:space="preserve"><row><name>   </name></row><row xml:space="default"><name>   </name></row><row><name>  </name></row></rows>"#;
    let (streamed, materialized) = both_paths(source, xml, "application/xml");
    assert_eq!(streamed, materialized);
    assert_eq!(streamed, r#"["   ",null,"  "]"#);
}

#[test]
fn streamed_xml_records_read_attributes_and_text() {
    let source = "%lina 0.1\ninput payload: { orders: { order* @(id: Number): { qty: Number, rush?: Boolean } } } format application/xml\noutput application/json indent=false\n---\npayload.orders.*order map ((order) -> {id: order.@id + 1, qty: order.qty * 2, rush: order.rush})";
    let xml = r#"<orders><order id="1"><qty>2</qty><rush>true</rush></order><order id="2"><qty>5</qty><rush></rush></order></orders>"#;
    let (streamed, materialized) = both_paths(source, xml, "application/xml");
    assert_eq!(streamed, materialized);
    assert_eq!(
        streamed,
        r#"[{"id":2,"qty":4,"rush":true},{"id":3,"qty":10,"rush":null}]"#
    );
    let bad =
        r#"<orders><order id="1"><qty>2</qty></order><order id="x"><qty>5</qty></order></orders>"#;
    let (streamed, materialized) = both_paths(source, bad, "application/xml");
    assert_eq!(streamed, materialized);
    assert!(
        streamed.contains("payload.orders.order[1].@id"),
        "{streamed}"
    );
}

#[test]
fn declared_types_that_check_more_than_the_records_do_not_stream() {
    let script = Engine::new()
        .compile("%lina 0.1\ninput payload: { header: String, orders: { order: Array<{ qty: Number }> } } format application/xml\noutput application/json\n---\npayload.orders.*order map ((order) -> order.qty)")
        .unwrap();
    let reason = script.stream_plan().unwrap_err();
    assert!(reason.contains("checks more than the records"), "{reason}");
}

#[test]
fn optional_fields_beside_the_records_are_checked() {
    let source = |sibling: &str| {
        format!(
            "%lina 0.1\ninput payload: {{ orders: Array<{{ id: Number }}>, n?: {sibling} }} format application/json\noutput application/json indent=false\n---\npayload.orders map ((order) -> order.id)"
        )
    };
    // A streamed run would not read `n`, so its type keeps the run whole.
    let checked = Engine::new().compile(&source("String")).unwrap();
    let reason = checked.stream_plan().unwrap_err();
    assert!(reason.contains("checks more than the records"), "{reason}");
    let error = run(
        &checked,
        r#"{"orders": [{"id": 1}], "n": 2}"#,
        "application/json",
    )
    .unwrap_err();
    assert_eq!(error.code, "LI006");
    // A field of type `Any` checks nothing, so the run streams.
    let (streamed, materialized) = both_paths(
        &source("Any"),
        r#"{"orders": [{"id": 1}, {"id": 2}], "n": 2}"#,
        "application/json",
    );
    assert_eq!(streamed, materialized);
    assert_eq!(streamed, "[1,2]");
}

#[test]
fn host_values_must_have_the_declared_types() {
    let script = Engine::new()
        .compile(
            "%lina 0.1\ninput payload: { qty: Number }\noutput application/json\n---\npayload.qty",
        )
        .unwrap();
    let value = lina::Value::Object(lina::Object::from_entries(vec![(
        lina::Key::new("qty"),
        lina::Value::string("3"),
    )]));
    let error = script
        .run(
            Inputs::new().value("payload", value),
            &RunOptions::default(),
        )
        .unwrap_err();
    assert_eq!(error.code, "LI006");
}

#[test]
fn declared_text_inputs_check_cleanly_and_impossible_types_warn() {
    let script = Engine::new()
        .compile("%lina 0.1\ninput payload: Array<{ qty: Number, active: Boolean }> format application/csv\noutput application/json\n---\npayload filter ((row) -> row.active) map ((row) -> row.qty + 1)")
        .unwrap();
    assert!(script.warnings().is_empty(), "{:?}", script.warnings());

    for (source, expected) in [
        (
            "%lina 0.1\ninput payload: Array<{ id: Number, address: { city: String } }> format application/csv\n---\npayload",
            "the field `address` is declared as Object",
        ),
        (
            "%lina 0.1\ninput payload: { id: Number } format application/csv\n---\npayload",
            "CSV is read as an array of rows",
        ),
        (
            "%lina 0.1\ninput payload: Array<String> format application/xml\n---\npayload",
            "XML is read as an object of elements",
        ),
        (
            "%lina 0.1\ninput payload: { port: { value: Number } } format text/x-java-properties\n---\npayload",
            "the field `port` is declared as Object",
        ),
    ] {
        let script = Engine::new().compile(source).unwrap();
        let warnings = script.warnings();
        assert!(
            warnings
                .iter()
                .any(|warning| warning.code == "LC025" && warning.message.contains(expected)),
            "{source}: {warnings:?}"
        );
    }
    // JSON can hold any type.
    let script = Engine::new()
        .compile(
            "%lina 0.1\ninput payload: { a: { b: Number } } format application/json\n---\npayload",
        )
        .unwrap();
    assert!(script.warnings().is_empty());
}

#[test]
fn deeply_nested_input_checks_the_innermost_value() {
    let script = Engine::new()
        .compile("type Tree = Array<Tree> | Number\ninput payload: Tree\n---\n1")
        .unwrap();
    let run_nested = |mut value: lina::Value| {
        for _ in 0..700 {
            value = lina::Value::array(vec![value]);
        }
        script.run(
            Inputs::new().value("payload", value),
            &RunOptions::default(),
        )
    };
    run_nested(lina::Value::from(1i64)).unwrap();
    assert_eq!(
        run_nested(lina::Value::string("wrong")).unwrap_err().code,
        "LI006"
    );
}

#[test]
fn a_doubling_declared_type_is_rejected_before_it_is_copied() {
    let nested = format!("{}Number{}", "Pair<".repeat(32), ">".repeat(32));
    let source = format!("type Pair<T> = {{ a: T, b: T }}\nvar x: {nested} = payload\n---\nx");
    let Err(error) = Engine::new().compile(&source) else {
        panic!("accepted {nested}")
    };
    assert_eq!(error.code, "LC017");
    assert!(error.message.contains("expands"), "{error}");
}
