use super::{parse, parse_cst};
use lina_ast::{BinaryOp, ExprKind, ObjectTypeKey, TransformOp, TypeExprKind};
use proptest::prelude::*;

#[test]
fn parses_module_headers() {
    let parsed = parse(
        "%lina 0.1\noutput application/json\ntype Customer = { id: Number }\nschema CustomerXml = { customer: { id: Number } } format application/xml\ninput payload: Customer format application/json\nimport util from \"./util.lina\"\nvar enabled: Boolean = true\n---\npayload",
    );
    assert!(parsed.diagnostics.is_empty(), "{:#?}", parsed.diagnostics);
    assert_eq!(parsed.module.version.as_deref(), Some("0.1"));
    assert_eq!(parsed.module.output.as_deref(), Some("application/json"));
    assert_eq!(parsed.module.types.len(), 1);
    assert_eq!(parsed.module.schemas.len(), 1);
    assert_eq!(parsed.module.inputs.len(), 1);
    assert_eq!(
        parsed.module.inputs[0].format.as_deref(),
        Some("application/json")
    );
    assert_eq!(parsed.module.imports.len(), 1);
    assert_eq!(parsed.module.vars.len(), 1);
    assert!(parsed.module.vars[0].annotation.is_some());
}

#[test]
fn continues_declaration_values_across_lines() {
    let parsed = parse(
        "var names = payload\n  map ((item) -> item.name)\n  filter ((name) -> name != null)\nvar profile = {\n  name: payload.name\n}\n---\nnames",
    );
    assert!(parsed.diagnostics.is_empty(), "{:#?}", parsed.diagnostics);
    assert_eq!(parsed.module.vars.len(), 2);
    match &parsed.module.vars[0].value.kind {
        ExprKind::Transform { op, .. } => assert_eq!(*op, TransformOp::Filter),
        other => panic!("unexpected expr: {other:#?}"),
    }
    assert!(matches!(
        parsed.module.vars[1].value.kind,
        ExprKind::Object(_)
    ));
}

#[test]
fn parses_transform_expression() {
    let parsed = parse("payload map ((item) -> item.name)");
    assert!(parsed.diagnostics.is_empty(), "{:#?}", parsed.diagnostics);
    match &parsed.module.body.as_ref().unwrap().kind {
        ExprKind::Transform { op, .. } => assert_eq!(*op, TransformOp::Map),
        other => panic!("unexpected expr: {other:#?}"),
    }
}

#[test]
fn parses_flat_map_expression() {
    let parsed = parse("payload flatMap ((item) -> item.tags)");
    assert!(parsed.diagnostics.is_empty(), "{:#?}", parsed.diagnostics);
    match &parsed.module.body.as_ref().unwrap().kind {
        ExprKind::Transform { op, .. } => assert_eq!(*op, TransformOp::FlatMap),
        other => panic!("unexpected expr: {other:#?}"),
    }
}

#[test]
fn parses_take_while_expression() {
    let parsed = parse("payload takeWhile ((item) -> item.active)");
    assert!(parsed.diagnostics.is_empty(), "{:#?}", parsed.diagnostics);
    match &parsed.module.body.as_ref().unwrap().kind {
        ExprKind::Transform { op, .. } => assert_eq!(*op, TransformOp::TakeWhile),
        other => panic!("expected transform expression, found {other:?}"),
    }
}

#[test]
fn parses_drop_while_expression() {
    let parsed = parse("payload dropWhile ((item) -> item.active)");
    assert!(parsed.diagnostics.is_empty(), "{:#?}", parsed.diagnostics);
    match &parsed.module.body.as_ref().unwrap().kind {
        ExprKind::Transform { op, .. } => assert_eq!(*op, TransformOp::DropWhile),
        other => panic!("expected transform expression, found {other:?}"),
    }
}

#[test]
fn parses_order_by_expression() {
    let parsed = parse("payload orderBy ((item) -> item.priority)");
    assert!(parsed.diagnostics.is_empty(), "{:#?}", parsed.diagnostics);
    match &parsed.module.body.as_ref().unwrap().kind {
        ExprKind::Transform { op, .. } => assert_eq!(*op, TransformOp::OrderBy),
        other => panic!("unexpected expr: {other:#?}"),
    }
}

#[test]
fn parses_distinct_by_expression() {
    let parsed = parse("payload.items distinctBy ((item) -> item.region)");
    assert!(parsed.diagnostics.is_empty(), "{:#?}", parsed.diagnostics);
    match &parsed.module.body.as_ref().unwrap().kind {
        ExprKind::Transform { op, .. } => assert_eq!(*op, TransformOp::DistinctBy),
        other => panic!("unexpected expr: {other:#?}"),
    }
}

#[test]
fn parses_terminal_transform_expressions() {
    for (source, expected) in [
        ("payload some ((item) -> item.active)", TransformOp::Some),
        ("payload every ((item) -> item.active)", TransformOp::Every),
        ("payload find ((item) -> item.active)", TransformOp::Find),
    ] {
        let parsed = parse(source);
        assert!(parsed.diagnostics.is_empty(), "{:#?}", parsed.diagnostics);
        match &parsed.module.body.as_ref().unwrap().kind {
            ExprKind::Transform { op, .. } => assert_eq!(*op, expected),
            other => panic!("unexpected expr: {other:#?}"),
        }
    }
}

#[test]
fn parses_range_index_expression() {
    let parsed = parse("payload.items[-3 to -1]");
    assert!(parsed.diagnostics.is_empty(), "{:#?}", parsed.diagnostics);
    match &parsed.module.body.as_ref().unwrap().kind {
        ExprKind::RangeIndex { .. } => {}
        other => panic!("unexpected expr: {other:#?}"),
    }
}

#[test]
fn parses_map_object_expression() {
    let parsed = parse("payload.meta mapObject ((value, key) -> { key: key, value: value })");
    assert!(parsed.diagnostics.is_empty(), "{:#?}", parsed.diagnostics);
    match &parsed.module.body.as_ref().unwrap().kind {
        ExprKind::Transform { op, .. } => assert_eq!(*op, TransformOp::MapObject),
        other => panic!("unexpected expr: {other:#?}"),
    }
}

#[test]
fn parses_filter_object_expression() {
    let parsed = parse("payload.meta filterObject ((value, key) -> key != \"secret\")");
    assert!(parsed.diagnostics.is_empty(), "{:#?}", parsed.diagnostics);
    match &parsed.module.body.as_ref().unwrap().kind {
        ExprKind::Transform { op, .. } => assert_eq!(*op, TransformOp::FilterObject),
        other => panic!("unexpected expr: {other:#?}"),
    }
}

#[test]
fn names_the_infix_form_for_match_and_with_called_with_parentheses() {
    for source in [r#"match("abc", /b/)"#, r#"with(replace("a-b", /-/), "+")"#] {
        let parsed = parse(source);
        let help = parsed.diagnostics[0].help.as_deref().unwrap_or_default();
        assert!(help.contains("infix"), "{source}: {help}");
        assert!(help.contains("lina::Core::"), "{source}: {help}");
    }
}

#[test]
fn rejects_pathological_expression_nesting_without_panicking() {
    let source = format!("--{}>>", "(".repeat(600));
    let parsed = parse(&source);
    assert_eq!(
        messages(&parsed),
        [
            "expected expression, found `--`",
            "nesting limit of 64 levels exceeded",
            "expected `)`",
        ]
    );
}

fn messages(parsed: &super::Parse) -> Vec<&str> {
    parsed
        .diagnostics
        .iter()
        .map(|diagnostic| diagnostic.message.as_str())
        .collect()
}

#[test]
fn reports_deep_nesting_once_and_skips_to_the_matching_delimiter() {
    let depth = 50_000;
    let source = format!("---\n{}1{}\n", "(".repeat(depth), ")".repeat(depth));
    let parsed = parse(&source);
    assert_eq!(messages(&parsed), ["nesting limit of 64 levels exceeded"]);
    assert_eq!(parsed.diagnostics[0].code.as_deref(), Some("LP001"));

    // Parsing resumes after the skipped construct.
    let source = format!("[{}1{}, 2 +]", "[".repeat(100), "]".repeat(100));
    let parsed = parse(&source);
    assert_eq!(
        messages(&parsed),
        [
            "nesting limit of 64 levels exceeded",
            "expected expression, found `]`",
        ]
    );
}

#[test]
fn limits_nesting_of_types_patterns_and_prefix_operators() {
    let depth = 20_000;
    let sources = [
        format!(
            "type T = {}Number{}\n---\n1",
            "{ a: ".repeat(depth),
            " }".repeat(depth)
        ),
        format!(
            "---\nmatch (1) {{ {}x{} -> 1, _ -> 2 }}",
            "[".repeat(depth),
            "]".repeat(depth)
        ),
        format!("---\n{}true", "!".repeat(depth)),
        format!("---\n{}1", "- ".repeat(depth)),
    ];
    for source in sources {
        let parsed = parse(&source);
        assert_eq!(
            messages(&parsed),
            ["nesting limit of 64 levels exceeded"],
            "{}",
            &source[..40]
        );
    }

    // The lambda lookahead gives up at the limit, so this parses as a
    // parenthesized expression and fails there.
    let source = format!(
        "---\n(x: {}Number{}) -> x",
        "{ a: ".repeat(depth),
        " }".repeat(depth)
    );
    let parsed = parse(&source);
    assert_eq!(messages(&parsed), ["expected `)`"]);
}

#[test]
fn caps_diagnostics_per_file() {
    let source = format!("[{}]", ",".repeat(5_000));
    let parsed = parse(&source);
    assert_eq!(parsed.diagnostics.len(), super::MAX_DIAGNOSTICS + 1);
    let note = parsed.diagnostics.last().unwrap();
    assert_eq!(note.severity, lina_diagnostics::Severity::Note);
    assert!(
        note.message.starts_with("too many errors: "),
        "{}",
        note.message
    );

    let source = "~".repeat(5_000);
    let parsed = parse(&source);
    assert_eq!(parsed.diagnostics.len(), super::MAX_DIAGNOSTICS + 1);
    assert_eq!(
        parsed.diagnostics.last().unwrap().message,
        "too many errors: 4900 more not shown"
    );
}

#[test]
fn parses_long_else_if_chains_without_nesting() {
    let mut source = String::from("---\n");
    for index in 0..1_000 {
        let keyword = if index == 0 { "if" } else { "else if" };
        source.push_str(&format!("{keyword} (payload == {index}) \"b{index}\"\n"));
    }
    source.push_str("else \"none\"\n");
    let parsed = parse(&source);
    assert!(parsed.diagnostics.is_empty(), "{:#?}", parsed.diagnostics);

    let mut branches = 0;
    let mut expr = parsed.module.body.as_ref().unwrap();
    while let ExprKind::IfElse { else_branch, .. } = &expr.kind {
        assert_eq!(expr.span.end, parsed.module.body.as_ref().unwrap().span.end);
        branches += 1;
        expr = else_branch;
    }
    assert_eq!(branches, 1_000);
    assert!(matches!(&expr.kind, ExprKind::String(literal) if literal.raw() == r#""none""#));
}

#[test]
fn reports_lexer_errors_together_with_later_syntax_errors() {
    let parsed = parse("---\n{\n  a: \"ok\",\n  b: 1 ~ 2,\n  c: (1 + ,\n  d: 3\n}\n");
    assert_eq!(
        messages(&parsed),
        ["unexpected character `~`", "expected expression, found `,`"]
    );

    let parsed = parse("var a = 1 ~ 2\n---\n[a, a b]");
    assert_eq!(
        messages(&parsed),
        [
            "unexpected character `~`",
            "expected `,` or `]` after array item",
        ]
    );

    let parsed = parse("---\n[\"open, 1 + ]");
    assert_eq!(messages(&parsed), ["unterminated string literal"]);
}

#[test]
fn recovers_list_items_and_declarations_after_syntax_errors() {
    let parsed = parse("var a = 1 2\n---\n{ a: 1 b: 2, c: [1 2], d: f(1,) }");
    assert_eq!(
        messages(&parsed),
        [
            "expected a line break after the declaration",
            "expected `,` or `}` after object field",
            "expected `,` or `]` after array item",
            "expected expression, found `)`",
        ]
    );

    let parsed = parse("if (true) else 2");
    assert_eq!(messages(&parsed), ["expected expression, found `else`"]);
}

#[test]
fn parses_default_operator() {
    let parsed = parse("payload.name default \"n/a\"");
    assert!(parsed.diagnostics.is_empty(), "{:#?}", parsed.diagnostics);
    match &parsed.module.body.as_ref().unwrap().kind {
        ExprKind::Binary { op, .. } => assert_eq!(*op, BinaryOp::NullishCoalesce),
        other => panic!("unexpected expr: {other:#?}"),
    }
}

#[test]
fn parses_match_expression() {
    let parsed = parse("match (payload.kind) { \"vip\" -> 1, _ -> 0 }");
    assert!(parsed.diagnostics.is_empty(), "{:#?}", parsed.diagnostics);
    match &parsed.module.body.as_ref().unwrap().kind {
        ExprKind::Match { arms, .. } => assert_eq!(arms.len(), 2),
        other => panic!("unexpected expr: {other:#?}"),
    }
}

#[test]
fn parses_do_blocks_with_local_declarations() {
    let parsed = parse(
        "do {\n  var x = 1\n  var f = (n) -> n + x\n  type T = Number\n  import S from \"lina::core::Strings\"\n  ns h http://h\n  ---\n  f(2) as T\n}",
    );
    assert!(parsed.diagnostics.is_empty(), "{:#?}", parsed.diagnostics);
    let ExprKind::Do(block) = &parsed.module.body.as_ref().unwrap().kind else {
        panic!(
            "unexpected expr: {:#?}",
            parsed.module.body.as_ref().unwrap().kind
        );
    };
    assert_eq!(block.vars.len(), 2);
    assert_eq!(block.types.len(), 1);
    assert_eq!(block.imports.len(), 1);
    assert_eq!(block.namespaces.len(), 1);
    assert!(matches!(block.body.kind, ExprKind::As { .. }));

    let one_line = parse("do { var a = 1 var b = 2 --- a + b }");
    assert!(
        one_line.diagnostics.is_empty(),
        "{:#?}",
        one_line.diagnostics
    );
    let bare = parse("do { 1 }");
    assert!(bare.diagnostics.is_empty(), "{:#?}", bare.diagnostics);
}

#[test]
fn keeps_do_as_a_name_without_a_brace() {
    let parsed = parse("var do = 1\n---\n[do + 1, f(do), x do 2]");
    assert!(parsed.diagnostics.is_empty(), "{:#?}", parsed.diagnostics);
}

#[test]
fn rejects_header_declarations_in_do_blocks() {
    for source in [
        "do { input x: Number --- 1 }",
        "do { output json --- 1 }",
        "do { export var a = 1 --- a }",
        "do { var a = 1 a }",
    ] {
        let parsed = parse(source);
        assert!(!parsed.diagnostics.is_empty(), "{source}");
    }
}

#[test]
fn parses_is_as_a_comparison() {
    let parsed = parse("1 + 1 is Number == true");
    assert!(parsed.diagnostics.is_empty(), "{:#?}", parsed.diagnostics);
    let ExprKind::Binary { left, op, .. } = &parsed.module.body.as_ref().unwrap().kind else {
        panic!(
            "unexpected expr: {:#?}",
            parsed.module.body.as_ref().unwrap().kind
        );
    };
    assert_eq!(*op, BinaryOp::Equal);
    let ExprKind::Is { expr, .. } = &left.kind else {
        panic!("unexpected expr: {left:#?}");
    };
    assert!(matches!(expr.kind, ExprKind::Binary { .. }));
    for source in [
        "x is \"a\"",
        "x is 1",
        "x is true",
        "x is { a: Number }",
        "x is (Number) -> String",
        "x is util.Item",
        "x is String | Null",
        // A line break after `is` is whitespace, with a comment too.
        "x is\n  Number",
        "x is // a number\n  -1",
        "x is\n  util::Item",
    ] {
        let parsed = parse(source);
        assert!(
            parsed.diagnostics.is_empty(),
            "{source}: {:#?}",
            parsed.diagnostics
        );
        assert!(
            matches!(
                parsed.module.body.as_ref().unwrap().kind,
                ExprKind::Is { .. }
            ),
            "{source}"
        );
    }
    // Without a type after it, `is` is an infix call.
    for source in ["a is b", "a is // b\n  b", "a is - 1"] {
        let call = parse(source);
        assert!(
            matches!(
                call.module.body.as_ref().unwrap().kind,
                ExprKind::InfixCall { .. }
            ),
            "{source}"
        );
    }
}

#[test]
fn parses_similar_conditional_items_and_head_tail_patterns() {
    let parsed = parse("\"1\" ~= 1");
    assert!(matches!(
        parsed.module.body.as_ref().unwrap().kind,
        ExprKind::Binary {
            op: BinaryOp::Similar,
            ..
        }
    ));
    let parsed = parse("[1, (2) if c, (x) -> x]");
    assert!(parsed.diagnostics.is_empty(), "{:#?}", parsed.diagnostics);
    let ExprKind::Array(items) = &parsed.module.body.as_ref().unwrap().kind else {
        panic!();
    };
    assert!(matches!(items[1].kind, ExprKind::ConditionalItem { .. }));
    assert!(matches!(items[2].kind, ExprKind::Lambda(_)));

    let parsed = parse(
        "match (x) { [h, ...t] -> 1, {(k): v, ...rest} -> 2, f: (Number) -> String -> 3, _ -> 4 }",
    );
    assert!(parsed.diagnostics.is_empty(), "{:#?}", parsed.diagnostics);
    let ExprKind::Match { arms, .. } = &parsed.module.body.as_ref().unwrap().kind else {
        panic!();
    };
    assert_eq!(
        arms[0].pattern.kind,
        lina_ast::PatternKind::ArrayHeadTail {
            head: "h".to_owned(),
            tail: "t".to_owned()
        }
    );
    assert!(matches!(
        arms[1].pattern.kind,
        lina_ast::PatternKind::ObjectHeadTail { .. }
    ));
    assert!(matches!(
        arms[2].pattern.kind,
        lina_ast::PatternKind::Bound { .. }
    ));
    for source in [
        "match (x) { [a, b, ...t] -> 1 }",
        "match (x) { {a, ...rest} -> 1 }",
    ] {
        assert!(!parse(source).diagnostics.is_empty(), "{source}");
    }
}

#[test]
fn names_lina_spellings_of_other_keywords() {
    for (source, word) in [
        ("fun f(x) = x\n---\nf(1)", "Lina declares functions"),
        ("unless (true) 1 else 2", "Lina has no `unless`"),
        ("not true", "Lina negates"),
        ("using (x = 1) x", "Lina declares local names"),
        ("1 match { case 1 -> 2 }", "Lina puts the value first"),
        (
            "match (1) { case 1 -> 2 }",
            "Lina match arms have no `case`",
        ),
    ] {
        let parsed = parse(source);
        let help = parsed
            .diagnostics
            .first()
            .and_then(|diagnostic| diagnostic.help.clone())
            .unwrap_or_default();
        assert!(help.starts_with(word), "{source}: {help}");
        assert_eq!(parsed.diagnostics[0].code.as_deref(), Some("LP001"));
    }
}

#[test]
fn parses_merge_operator() {
    let parsed = parse("{ a: 1 } ++ { b: 2 }");
    assert!(parsed.diagnostics.is_empty(), "{:#?}", parsed.diagnostics);
    match &parsed.module.body.as_ref().unwrap().kind {
        ExprKind::Binary { op, .. } => assert_eq!(*op, BinaryOp::Merge),
        other => panic!("unexpected expr: {other:#?}"),
    }
}

#[test]
fn parses_object_subtract_operator() {
    let parsed = parse("{ a: 1, b: 2 } -- \"b\"");
    assert!(parsed.diagnostics.is_empty(), "{:#?}", parsed.diagnostics);
    match &parsed.module.body.as_ref().unwrap().kind {
        ExprKind::Binary { op, .. } => assert_eq!(*op, BinaryOp::ObjectSubtract),
        other => panic!("unexpected expr: {other:#?}"),
    }
}

#[test]
fn parses_update_expression() {
    let parsed = parse("payload with { meta.region: \"eu\", active: true }");
    assert!(parsed.diagnostics.is_empty(), "{:#?}", parsed.diagnostics);
    match &parsed.module.body.as_ref().unwrap().kind {
        ExprKind::Update { fields, .. } => assert_eq!(fields.len(), 2),
        other => panic!("unexpected expr: {other:#?}"),
    }
}

#[test]
fn parses_selector_variants() {
    let parsed = parse("payload.orders.*id ++ payload..code");
    assert!(parsed.diagnostics.is_empty(), "{:#?}", parsed.diagnostics);
    match &parsed.module.body.as_ref().unwrap().kind {
        ExprKind::Binary { left, right, .. } => {
            assert!(matches!(left.kind, ExprKind::ImmediateSelect { .. }));
            assert!(matches!(right.kind, ExprKind::DescendantSelect { .. }));
        }
        other => panic!("unexpected expr: {other:#?}"),
    }
}

#[test]
fn parses_wildcard_selectors() {
    let parsed = parse("payload.meta.* ++ payload..*");
    assert!(parsed.diagnostics.is_empty(), "{:#?}", parsed.diagnostics);
    match &parsed.module.body.as_ref().unwrap().kind {
        ExprKind::Binary { left, right, .. } => {
            match &left.kind {
                ExprKind::ImmediateSelect { property, .. } => assert_eq!(property, "*"),
                other => panic!("unexpected left expr: {other:#?}"),
            }
            match &right.kind {
                ExprKind::DescendantSelect { property, .. } => assert_eq!(property, "*"),
                other => panic!("unexpected right expr: {other:#?}"),
            }
        }
        other => panic!("unexpected expr: {other:#?}"),
    }
}

#[test]
fn parses_filter_selectors() {
    let parsed = parse("payload.items[? ((item) -> item.active)]");
    assert!(parsed.diagnostics.is_empty(), "{:#?}", parsed.diagnostics);
    match &parsed.module.body.as_ref().unwrap().kind {
        ExprKind::FilterSelect { object, predicate } => {
            assert!(matches!(object.kind, ExprKind::Member { .. }));
            assert!(matches!(predicate.kind, ExprKind::Lambda(_)));
        }
        other => panic!("unexpected expr: {other:#?}"),
    }
}

#[test]
fn parses_key_value_selectors() {
    let parsed = parse(r#"payload.&"customer-name" ++ payload..&code"#);
    assert!(parsed.diagnostics.is_empty(), "{:#?}", parsed.diagnostics);
    match &parsed.module.body.as_ref().unwrap().kind {
        ExprKind::Binary { left, right, .. } => {
            assert!(matches!(
                left.kind,
                ExprKind::ImmediateKeyValueSelect { .. }
            ));
            assert!(matches!(
                right.kind,
                ExprKind::ImmediateKeyValueSelect { .. }
            ));
        }
        other => panic!("unexpected expr: {other:#?}"),
    }
}

#[test]
fn parses_attribute_selectors() {
    let parsed =
        parse(r#"payload.customer.@id ++ payload.customer?.@"data-id" ++ payload.customer.@"#);
    assert!(parsed.diagnostics.is_empty(), "{:#?}", parsed.diagnostics);
    match &parsed.module.body.as_ref().unwrap().kind {
        ExprKind::Binary { left, right, .. } => {
            match &right.kind {
                ExprKind::Attributes { optional, .. } => {
                    assert!(!optional);
                }
                other => panic!("unexpected right expr: {other:#?}"),
            }
            let ExprKind::Binary { left, right, .. } = &left.kind else {
                panic!("expected nested binary");
            };
            match &left.kind {
                ExprKind::Member {
                    property, optional, ..
                } => {
                    assert_eq!(property, "@id");
                    assert!(!optional);
                }
                other => panic!("unexpected left expr: {other:#?}"),
            }
            match &right.kind {
                ExprKind::Member {
                    property, optional, ..
                } => {
                    assert_eq!(property, "@data-id");
                    assert!(*optional);
                }
                other => panic!("unexpected nested right expr: {other:#?}"),
            }
        }
        other => panic!("unexpected expr: {other:#?}"),
    }
}

#[test]
fn parses_metadata_selectors() {
    let parsed = parse(r#"[x.^, x.^class, x.^"content-type", x.^ map (m) -> m, x.^.a]"#);
    assert!(parsed.diagnostics.is_empty(), "{:#?}", parsed.diagnostics);
    let ExprKind::Array(items) = &parsed.module.body.as_ref().unwrap().kind else {
        panic!("expected an array");
    };
    let names: Vec<Option<&str>> = items
        .iter()
        .map(|item| {
            let mut expr = item;
            loop {
                match &expr.kind {
                    ExprKind::MetadataSelect { name, .. } => return name.as_deref(),
                    ExprKind::Transform { input, .. } => expr = input,
                    ExprKind::Member { object, .. } => expr = object,
                    other => panic!("unexpected expr: {other:#?}"),
                }
            }
        })
        .collect();
    // A name must follow `^` directly: `x.^ map f` maps over all metadata.
    assert_eq!(
        names,
        [None, Some("class"), Some("content-type"), None, None]
    );
}

#[test]
fn parses_metadata_assignment_at_the_transform_level() {
    let parsed = parse(r#"[1] ++ [2] <~ { a: 1 } <~ { b: 2 } map (x) -> x"#);
    assert!(parsed.diagnostics.is_empty(), "{:#?}", parsed.diagnostics);
    let ExprKind::Transform { input, .. } = &parsed.module.body.as_ref().unwrap().kind else {
        panic!("expected `map` outermost: {:#?}", parsed.module.body);
    };
    let ExprKind::Metadata { value, metadata } = &input.kind else {
        panic!("expected `<~`: {input:#?}");
    };
    assert!(matches!(metadata.kind, ExprKind::Object(_)));
    let ExprKind::Metadata { value, .. } = &value.kind else {
        panic!("expected `<~` to be left-associative: {value:#?}");
    };
    assert!(matches!(value.kind, ExprKind::Binary { .. }));
    let cst = parse_cst("x <~ {a: 1}");
    assert!(
        cst.descendants()
            .any(|node| node.kind() == lina_syntax::SyntaxKind::MetadataExpr)
    );
}

#[test]
fn parses_namespace_selectors() {
    let parsed =
        parse(r#"payload.root.h#table.@h#id ++ payload..f#table ++ payload.root.*h#table"#);
    assert!(parsed.diagnostics.is_empty(), "{:#?}", parsed.diagnostics);
    match &parsed.module.body.as_ref().unwrap().kind {
        ExprKind::Binary { left, right, .. } => {
            assert!(matches!(right.kind, ExprKind::ImmediateSelect { .. }));
            let ExprKind::Binary { left, right, .. } = &left.kind else {
                panic!("expected nested binary");
            };
            assert!(matches!(right.kind, ExprKind::DescendantSelect { .. }));
            match &left.kind {
                ExprKind::Member { property, .. } => assert_eq!(property, "@h#id"),
                other => panic!("unexpected left expr: {other:#?}"),
            }
        }
        other => panic!("unexpected expr: {other:#?}"),
    }
}

#[test]
fn parses_default_namespace_selectors() {
    let parsed = parse(
        r##"payload.#root.#table.@id ++ payload..#table ++ payload.*#table ++ payload.#root.#table["#text"]"##,
    );
    assert!(parsed.diagnostics.is_empty(), "{:#?}", parsed.diagnostics);
}

#[test]
fn parses_dynamic_selectors() {
    let parsed =
        parse(r#"payload[(name)] ++ payload[*(name)] ++ payload[@(name)] ++ payload[&(name)]"#);
    assert!(parsed.diagnostics.is_empty(), "{:#?}", parsed.diagnostics);
    match &parsed.module.body.as_ref().unwrap().kind {
        ExprKind::Binary { left, right, .. } => {
            assert!(matches!(right.kind, ExprKind::DynamicKeyValueSelect { .. }));
            let ExprKind::Binary { left, right, .. } = &left.kind else {
                panic!("expected nested binary");
            };
            assert!(matches!(
                right.kind,
                ExprKind::DynamicAttributeSelect { .. }
            ));
            let ExprKind::Binary { left, right, .. } = &left.kind else {
                panic!("expected nested binary");
            };
            assert!(matches!(right.kind, ExprKind::DynamicMultiSelect { .. }));
            assert!(matches!(left.kind, ExprKind::DynamicSelect { .. }));
        }
        other => panic!("unexpected expr: {other:#?}"),
    }
}

#[test]
fn parses_selector_modifiers() {
    let parsed = parse(r#"payload.name? ++ payload.lastName! ++ payload.note.@lang?"#);
    assert!(parsed.diagnostics.is_empty(), "{:#?}", parsed.diagnostics);
    match &parsed.module.body.as_ref().unwrap().kind {
        ExprKind::Binary { left, right, .. } => {
            assert!(matches!(right.kind, ExprKind::Present { .. }));
            let ExprKind::Binary { left, right, .. } = &left.kind else {
                panic!("expected nested binary");
            };
            assert!(matches!(left.kind, ExprKind::Present { .. }));
            assert!(matches!(right.kind, ExprKind::AssertPresent { .. }));
        }
        other => panic!("unexpected expr: {other:#?}"),
    }
}

#[test]
fn parses_quoted_selector_properties() {
    let parsed =
        parse(r#"payload."customer-name" ++ payload.orders.*"line-id" ++ payload.."error-code""#);
    assert!(parsed.diagnostics.is_empty(), "{:#?}", parsed.diagnostics);
    match &parsed.module.body.as_ref().unwrap().kind {
        ExprKind::Binary { left, right, .. } => {
            match &left.kind {
                ExprKind::Binary { left, right, .. } => {
                    match &left.kind {
                        ExprKind::Member { property, .. } => {
                            assert_eq!(property, "customer-name")
                        }
                        other => panic!("unexpected left expr: {other:#?}"),
                    }
                    match &right.kind {
                        ExprKind::ImmediateSelect { property, .. } => {
                            assert_eq!(property, "line-id")
                        }
                        other => panic!("unexpected right expr: {other:#?}"),
                    }
                }
                other => panic!("unexpected left branch: {other:#?}"),
            }
            match &right.kind {
                ExprKind::DescendantSelect { property, .. } => {
                    assert_eq!(property, "error-code")
                }
                other => panic!("unexpected right expr: {other:#?}"),
            }
        }
        other => panic!("unexpected expr: {other:#?}"),
    }
}

fn body_of(source: &str) -> ExprKind {
    let parsed = parse(source);
    assert!(
        parsed.diagnostics.is_empty(),
        "{source}: {:#?}",
        parsed.diagnostics
    );
    parsed.module.body.unwrap().kind
}

#[test]
fn parses_quoted_names_literally_and_the_selectors() {
    let property = |source: &str| match body_of(source) {
        ExprKind::Member { property, .. }
        | ExprKind::ImmediateSelect { property, .. }
        | ExprKind::DescendantSelect { property, .. } => property,
        other => panic!("{source}: {other:#?}"),
    };
    assert_eq!(property(r#"x."a#b""#), r#""a#b""#);
    assert_eq!(property(r#"x."@a""#), r#""@a""#);
    assert_eq!(property(r#"x.h#"a#b""#), r#"h#"a#b""#);
    assert_eq!(property("x.#"), "#");
    assert_eq!(property("x.#a"), "#a");
    assert_eq!(property("x..*name"), "*name");
    assert_eq!(property("x..*"), "*");
    assert_eq!(property("x.*@id"), "@id");
    // `..@id` and `..#`: the selector on every descendant.
    for source in ["x..@id", "x..#", "x..^k", "x..&k"] {
        let (ExprKind::Member { object, .. }
        | ExprKind::MetadataSelect { object, .. }
        | ExprKind::ImmediateKeyValueSelect { object, .. }) = body_of(source)
        else {
            panic!("{source}");
        };
        assert!(
            matches!(&object.kind, ExprKind::DescendantSelect { property, .. } if property.is_empty()),
            "{source}"
        );
    }
    // Parentheses before `[` or `..` end null-safe navigation.
    assert!(
        matches!(body_of("(x.a)[0]"), ExprKind::Index { object, .. } if matches!(object.kind, ExprKind::Group(_)))
    );
    assert!(
        matches!(body_of("(x.a)..b"), ExprKind::DescendantSelect { object, .. } if matches!(object.kind, ExprKind::Group(_)))
    );
    assert!(
        matches!(body_of("(x.a).b"), ExprKind::Member { object, .. } if matches!(object.kind, ExprKind::Member { .. }))
    );
}

#[test]
fn parses_xml_attribute_spreads_and_attributes_of_dynamic_keys() {
    let ExprKind::Object(fields) = body_of("{ k @((attrs), (b: 2) if c): 1, (key) @(x: 1): 2 }")
    else {
        panic!();
    };
    assert!(fields[0].attributes[0].spread);
    assert!(fields[0].attributes[1].condition.is_some());
    assert!(fields[1].dynamic_key.is_some());
    assert_eq!(fields[1].attributes[0].key, "x");
}

#[test]
fn parses_regex_literals_exponents_and_division() {
    assert_eq!(body_of(r"/a\/b+/"), ExprKind::Regex("a/b+".to_owned()));
    assert!(matches!(
        body_of("a / b"),
        ExprKind::Binary {
            op: BinaryOp::Divide,
            ..
        }
    ));
    assert!(matches!(
        body_of("x.a / 2 / y"),
        ExprKind::Binary {
            op: BinaryOp::Divide,
            ..
        }
    ));
    assert!(matches!(
        body_of("(a + b) / 2"),
        ExprKind::Binary {
            op: BinaryOp::Divide,
            ..
        }
    ));
    assert!(
        matches!(body_of("a contains b / 2"), ExprKind::InfixCall { right, .. } if matches!(right.kind, ExprKind::Binary { .. }))
    );
    assert!(matches!(
        body_of("if (c) a / 2 else b"),
        ExprKind::IfElse { .. }
    ));
    let ExprKind::InfixCall {
        function, right, ..
    } = body_of("text replace /[0-9]+/")
    else {
        panic!();
    };
    assert_eq!(function, "replace");
    assert_eq!(right.kind, ExprKind::Regex("[0-9]+".to_owned()));
    assert!(matches!(
        body_of("if (c) /a/ else /b/"),
        ExprKind::IfElse { .. }
    ));
    assert!(matches!(
        body_of("f(/a/, x matches /b/)"),
        ExprKind::Call { .. }
    ));
    for (source, number) in [("1e3", "1e3"), ("1.5E-2", "1.5E-2"), ("2e+2", "2e+2")] {
        assert_eq!(body_of(source), ExprKind::Number(number.to_owned()));
    }
    assert!(!parse("/abc").diagnostics.is_empty());
}

#[test]
fn reads_with_match_and_find_as_functions_where_they_are_not_operators() {
    let ExprKind::InfixCall { left, function, .. } = body_of(r#"t replace /a/ with "b""#) else {
        panic!();
    };
    assert_eq!(function, "with");
    assert!(matches!(left.kind, ExprKind::InfixCall { .. }));
    assert!(matches!(
        body_of("x with { a: 1 }"),
        ExprKind::Update { .. }
    ));
    assert!(
        matches!(body_of("\"abc\" match /b/"), ExprKind::InfixCall { function, .. } if function == "match")
    );
    // `match (value) {` after an operand is no infix call.
    assert!(!parse("x match (y) { _ -> 1 }").diagnostics.is_empty());
    assert!(
        matches!(body_of("\"banana\" find \"an\""), ExprKind::InfixCall { function, .. } if function == "find")
    );
    assert!(matches!(
        body_of("xs find (x) -> x > 1"),
        ExprKind::Transform {
            op: TransformOp::Find,
            ..
        }
    ));
    assert!(matches!(
        body_of("xs find f"),
        ExprKind::Transform {
            op: TransformOp::Find,
            ..
        }
    ));
}

#[test]
fn parses_wildcard_imports_library_modules_and_annotations() {
    let parsed = parse("import * from \"acme::Utils\"\nexport var a = 1");
    assert!(parsed.diagnostics.is_empty(), "{:#?}", parsed.diagnostics);
    assert!(parsed.module.imports[0].is_wildcard());
    assert!(parsed.module.body.is_none());
    // A script still needs a body after `---`.
    assert!(!parse("var a = 1\n---\n").diagnostics.is_empty());
    let parsed = parse(
        "@TailRec\nvar f = (n) -> if (n == 0) 0 else f(n - 1)\n@Since(version = \"1\") @Experimental()\nvar x = 1\n---\nf(x)",
    );
    assert!(parsed.diagnostics.is_empty(), "{:#?}", parsed.diagnostics);
    assert_eq!(parsed.module.vars[0].annotations[0].name, "TailRec");
    let since = &parsed.module.vars[1].annotations[0];
    assert_eq!(since.name, "Since");
    assert_eq!(since.args[0].0.as_ref().unwrap().0, "version");
    assert_eq!(parsed.module.vars[1].annotations[1].name, "Experimental");
    let parsed = parse("do {\n  @TailRec\n  var f = (n) -> f(n)\n  ---\n  1\n}");
    assert!(parsed.diagnostics.is_empty(), "{:#?}", parsed.diagnostics);
    assert!(
        !parse("@TailRec\ntype T = Number\n---\n1")
            .diagnostics
            .is_empty()
    );
}

#[test]
fn parses_named_imports() {
    let parsed = parse(
        "import { camelize, capitalize as cap } from \"lina::core::Strings\"\nimport {\n  a,\n  b\n} from \"./m.lina\"\n---\n1",
    );
    assert!(parsed.diagnostics.is_empty(), "{:#?}", parsed.diagnostics);
    let import = &parsed.module.imports[0];
    assert!(import.is_named() && import.alias().is_none());
    assert_eq!(import.names[0].name, "camelize");
    assert_eq!(import.names[1].name, "capitalize");
    assert_eq!(import.names[1].alias.as_deref(), Some("cap"));
    assert_eq!(parsed.module.imports[1].names.len(), 2);
    assert_eq!(
        parse("import S from \"m\"\n---\n1").module.imports[0].alias(),
        Some("S")
    );
    assert!(!parse("import {} from \"m\"\n---\n1").diagnostics.is_empty());
    assert!(
        !parse("import { a as } from \"m\"\n---\n1")
            .diagnostics
            .is_empty()
    );
}

#[test]
fn parses_unquoted_module_paths() {
    let parsed = parse(
        "import camelize, capitalize as cap from lina::core::Strings\nimport pluralize from lina::core::Strings\nimport { a } from lina::core::Strings\nimport lina::core::Arrays\nimport lina::core::Objects as O\nimport S from \"lina::core::Strings\"\n---\n[Strings::camelize(\"a\"), lina::core::Strings::camelize(\"b\")]",
    );
    assert!(parsed.diagnostics.is_empty(), "{:#?}", parsed.diagnostics);
    let imports = &parsed.module.imports;
    assert!(imports[0].is_named() && !imports[0].quoted && !imports[0].braced);
    assert_eq!(imports[0].path, "lina::core::Strings");
    assert_eq!(imports[0].names[1].alias.as_deref(), Some("cap"));
    // Unquoted, a bare name imports the name.
    assert!(imports[1].is_named() && imports[1].names[0].name == "pluralize");
    assert!(imports[2].is_named() && imports[2].braced);
    assert_eq!(imports[3].alias(), Some("Arrays"));
    assert_eq!(imports[4].alias(), Some("O"));
    assert_eq!(imports[4].path, "lina::core::Objects");
    // Quoted, it binds the module.
    assert!(imports[5].quoted && imports[5].alias() == Some("S"));
    let Some(body) = &parsed.module.body else {
        panic!("no body");
    };
    let ExprKind::Array(items) = &body.kind else {
        panic!("{body:?}");
    };
    let ExprKind::Call { callee, .. } = &items[1].kind else {
        panic!("{:?}", items[1]);
    };
    assert_eq!(
        callee.kind,
        ExprKind::Identifier("lina::core::Strings::camelize".to_owned())
    );
    assert!(
        !parse("import a, b from \"m\"\n---\n1")
            .diagnostics
            .is_empty()
    );
    let parsed = parse("type T = Strings::Pair\n---\n1");
    assert!(parsed.diagnostics.is_empty(), "{:#?}", parsed.diagnostics);
    assert_eq!(
        parsed.module.types[0].target.kind,
        TypeExprKind::Named("Strings::Pair".to_owned())
    );
}

#[test]
fn parses_implicit_parameters_and_braceless_fields() {
    assert!(matches!(
        body_of("payload map $.name"),
        ExprKind::Transform { function, .. }
            if matches!(&function.kind, ExprKind::Member { object, .. }
                if object.kind == ExprKind::Identifier("$".to_owned()))
    ));
    assert!(matches!(
        body_of("[1, 2] reduce ($$ + $)"),
        ExprKind::InfixCall { right, .. } if matches!(right.kind, ExprKind::Binary { .. })
    ));
    assert!(matches!(
        body_of("1 then $ + 1"),
        ExprKind::InfixCall { function, .. } if function == "then"
    ));
    assert!(matches!(
        body_of("o mapObject ($$): $ + 1"),
        ExprKind::Transform { function, .. }
            if matches!(&function.kind, ExprKind::BareField(field) if field.dynamic_key.is_some())
    ));
    assert!(matches!(
        body_of("o pluck k: $"),
        ExprKind::InfixCall { right, .. }
            if matches!(&right.kind, ExprKind::BareField(field) if field.key == "k")
    ));
    // A lambda with a return type is no field.
    assert!(matches!(
        body_of("xs map (x): Number -> x"),
        ExprKind::Transform { function, .. } if matches!(function.kind, ExprKind::Lambda(_))
    ));
    assert!(matches!(
        body_of("xs[?($.a > 1)]"),
        ExprKind::FilterSelect { .. }
    ));
}

#[test]
fn parses_temporal_literals_beside_pipes() {
    assert_eq!(
        body_of("|2024-01-15|"),
        ExprKind::Temporal("2024-01-15".to_owned())
    );
    assert!(matches!(
        body_of("|2024-01-15T10:00:00Z| >> |+02:00|"),
        ExprKind::InfixCall { left, right, .. }
            if left.kind == ExprKind::Temporal("2024-01-15T10:00:00Z".to_owned())
                && right.kind == ExprKind::Temporal("+02:00".to_owned())
    ));
    assert!(matches!(
        body_of("|P1D| == x || y"),
        ExprKind::Binary {
            op: BinaryOp::Or,
            ..
        }
    ));
    for source in [
        "type T = String | Number\n---\n1",
        "input payload: Array<String> | Null\n---\n1",
        "var x: Array<Number> | Null = null\n---\nx",
        "type C = {| a: String |}\n---\n1",
    ] {
        let parsed = parse(source);
        assert!(
            parsed.diagnostics.is_empty(),
            "{source}: {:#?}",
            parsed.diagnostics
        );
    }
}

#[test]
fn parses_inputs_with_a_format() {
    let parsed = parse(
        "input payload application/csv separator=\";\", header=false\ninput config: Object format application/json\n---\npayload",
    );
    assert!(parsed.diagnostics.is_empty(), "{:#?}", parsed.diagnostics);
    let input = &parsed.module.inputs[0];
    assert!(!input.typed);
    assert_eq!(
        input.format.as_deref(),
        Some("application/csv separator=\";\", header=false")
    );
    assert!(parsed.module.inputs[1].typed);
}

#[test]
fn lexes_interpolations_in_every_string() {
    for source in [
        "\"id=$(payload.id)\"",
        "'id=$(f(\")\"))'",
        "\"$n and $$\"",
        "`${a} $(b)`",
        "\"cost \\$5\"",
    ] {
        let parsed = parse(source);
        assert!(
            parsed.diagnostics.is_empty(),
            "{source}: {:#?}",
            parsed.diagnostics
        );
        assert!(matches!(body_of(source), ExprKind::String(_)), "{source}");
    }
    assert!(matches!(
        body_of("{ \"k$(i)\": 1 }"),
        ExprKind::Object(fields) if fields[0].dynamic_key.is_some()
    ));
    assert!(matches!(
        body_of("{ \"k\\$\": 1 }"),
        ExprKind::Object(fields) if fields[0].dynamic_key.is_none() && fields[0].key == "k$"
    ));
}

#[test]
fn parses_annotation_declarations_and_parameter_annotations() {
    let parsed = parse(
        "@AnnotationTarget(targets = [\"Parameter\"])\nannotation Info(text: String, level: Number = 1)\nannotation Marker\nvar f = (@Info(text = \"a\") a, @Marker() @Experimental b) -> a\n---\n((@Marker x) -> x)(1)",
    );
    assert!(parsed.diagnostics.is_empty(), "{:#?}", parsed.diagnostics);
    let decls = &parsed.module.annotation_decls;
    assert_eq!(decls[0].name, "Info");
    assert_eq!(decls[0].annotations[0].name, "AnnotationTarget");
    assert_eq!(decls[0].params.len(), 2);
    assert!(decls[0].params[1].default.is_some());
    assert_eq!(decls[1].name, "Marker");
    let ExprKind::Lambda(lambda) = &parsed.module.vars[0].value.kind else {
        panic!("not a lambda");
    };
    assert_eq!(lambda.params[0].annotations[0].name, "Info");
    assert_eq!(lambda.params[1].annotations.len(), 2);
    // `annotation` is no keyword: a body may use it as a name.
    let parsed = parse("var annotation = 1\n---\nannotation + 1");
    assert!(parsed.diagnostics.is_empty(), "{:#?}", parsed.diagnostics);
}

#[test]
fn builds_structural_cst() {
    let cst = parse_cst("payload map ((item) -> item.name)");
    let debug = format!("{cst:#?}");
    assert!(debug.contains("SourceFile"), "{debug}");
    assert!(debug.contains("TransformExpr"), "{debug}");
    assert!(debug.contains("LambdaExpr"), "{debug}");
}

#[test]
fn cst_keeps_the_lexers_token_after_a_type_parameter() {
    // The parser reads the closing angle and assignment separately.
    let source = "type Box<T>={ value: T }\n---\n{ value: 1 }";
    assert!(parse(source).diagnostics.is_empty());
    let cst = parse_cst(source);
    assert_eq!(cst.to_string(), source);
    assert!(
        cst.descendants_with_tokens()
            .filter_map(|element| element.into_token())
            .any(|token| token.kind() == lina_syntax::SyntaxKind::GtEq && token.text() == ">=")
    );
}

#[test]
fn cst_preserves_original_trivia_losslessly() {
    let source = "// hello\n%lina 0.1\noutput application/json\n---\npayload.meta mapObject ((value, key) -> { key: key, value: value })\n";
    let cst = parse_cst(source);
    let roundtrip = cst
        .descendants_with_tokens()
        .filter_map(|element| element.into_token())
        .map(|token| token.text().to_string())
        .collect::<String>();
    assert_eq!(roundtrip, source);
}

#[test]
fn parses_typed_lambda_params() {
    let parsed = parse("(item: { id: Number }, index: Number): String -> item.name");
    assert!(parsed.diagnostics.is_empty(), "{:#?}", parsed.diagnostics);
    match &parsed.module.body.as_ref().unwrap().kind {
        ExprKind::Lambda(lambda) => {
            assert_eq!(lambda.params.len(), 2);
            assert!(lambda.params[0].annotation.is_some());
            assert!(lambda.params[1].annotation.is_some());
            assert!(lambda.return_annotation.is_some());
        }
        other => panic!("unexpected expr: {other:#?}"),
    }
}

#[test]
fn parses_union_optional_and_function_types() {
    let parsed = parse(
        "input payload: { id: Number, alias?: String | Null, format: (String, Number) -> String }\n---\npayload",
    );
    assert!(parsed.diagnostics.is_empty(), "{:#?}", parsed.diagnostics);
    let field_types = match &parsed.module.inputs[0].annotation.kind {
        TypeExprKind::Object { fields, .. } => fields,
        other => panic!("unexpected type: {other:#?}"),
    };
    assert!(field_types[1].optional);
    assert!(matches!(field_types[1].ty.kind, TypeExprKind::Union(_)));
    assert!(matches!(
        field_types[2].ty.kind,
        TypeExprKind::Function { .. }
    ));
}

#[test]
fn parses_the_full_type_grammar() {
    let parsed = parse(
        r##"ns h http://h
type Box<T, N <: Number> = { value: T, n?: N }
type Pair = { a: Number } & { b: String } | Null
type Strict = {| a: Number |}
type Ordered = {- a: Number -}
type Both = {-| a: Number |-}
type Empty = {||}
type Fields = { _: Number, a*: String, h#b?: Number, c @(id: String, n?: Number): String, (String): Boolean, "_": Null }
type Fn = (Number, label?: String, count: Number) -> Boolean
type Small = -1 | 2.5 | "x" | true
type Euro = Number { format: "#.00" }
type City = User.address.city
type Inner = Box<String>.value
type Spaced = User."a b"
type Arrays = Array | Array<Number> | Type<String> | Dictionary<Number>
var id = <T>(x: T): T -> x
---
[1 is Array, x is -1, 2 as Euro, 3 as Number { format: "0" }, [1] is Array < 2]"##,
    );
    assert!(parsed.diagnostics.is_empty(), "{:#?}", parsed.diagnostics);
    let types = &parsed.module.types;
    let target = |name: &str| {
        &types
            .iter()
            .find(|decl| decl.name == name)
            .unwrap()
            .target
            .kind
    };
    assert_eq!(types[0].type_params.len(), 2);
    assert!(types[0].type_params[1].bound.is_some());
    // `&` binds tighter than `|`.
    match target("Pair") {
        TypeExprKind::Union(members) => {
            assert!(matches!(members[0].kind, TypeExprKind::Intersection(_)));
        }
        other => panic!("unexpected type: {other:#?}"),
    }
    assert!(matches!(
        target("Strict"),
        TypeExprKind::Object {
            closed: true,
            ordered: false,
            ..
        }
    ));
    assert!(matches!(
        target("Ordered"),
        TypeExprKind::Object {
            closed: false,
            ordered: true,
            ..
        }
    ));
    assert!(matches!(
        target("Both"),
        TypeExprKind::Object {
            closed: true,
            ordered: true,
            ..
        }
    ));
    assert!(matches!(
        target("Empty"),
        TypeExprKind::Object { closed: true, fields, .. } if fields.is_empty()
    ));
    let TypeExprKind::Object { fields, .. } = target("Fields") else {
        panic!("not an object type");
    };
    assert_eq!(fields[0].key, ObjectTypeKey::Any);
    assert!(fields[1].repeated);
    assert!(matches!(
        &fields[2].key,
        ObjectTypeKey::Namespaced { prefix, name } if prefix == "h" && name == "b"
    ));
    assert!(fields[2].optional);
    assert_eq!(fields[3].attributes.len(), 2);
    assert!(matches!(fields[4].key, ObjectTypeKey::Type(_)));
    assert_eq!(fields[5].key, ObjectTypeKey::Name("_".to_owned()));
    let TypeExprKind::Function { params, .. } = target("Fn") else {
        panic!("not a function type");
    };
    assert_eq!(params[0].name, None);
    assert_eq!(params[1].name.as_deref(), Some("label"));
    assert!(params[1].optional && !params[2].optional);
    let TypeExprKind::Union(literals) = target("Small") else {
        panic!("not a union");
    };
    assert!(matches!(&literals[0].kind, TypeExprKind::NumberLiteral(text) if text == "-1"));
    assert!(matches!(target("Euro"), TypeExprKind::Metadata { .. }));
    assert!(matches!(target("City"), TypeExprKind::Named(name) if name == "User.address.city"));
    assert!(matches!(target("Inner"), TypeExprKind::Select { field, .. } if field == "value"));
    assert!(matches!(target("Spaced"), TypeExprKind::Select { field, .. } if field == "a b"));
    let TypeExprKind::Union(arrays) = target("Arrays") else {
        panic!("not a union");
    };
    assert!(matches!(&arrays[0].kind, TypeExprKind::Named(name) if name == "Array"));
    assert!(matches!(arrays[1].kind, TypeExprKind::Array(_)));
    assert!(matches!(&arrays[2].kind, TypeExprKind::Applied { name, .. } if name == "Type"));
    let ExprKind::Lambda(lambda) = &parsed.module.vars[0].value.kind else {
        panic!("not a lambda");
    };
    assert_eq!(lambda.type_params.len(), 1);
    // The braces after the type of `as` are its options.
    let ExprKind::Array(items) = &parsed.module.body.as_ref().unwrap().kind else {
        panic!("not an array");
    };
    assert!(matches!(
        &items[3].kind,
        ExprKind::As { options: Some(_), ty, .. } if matches!(ty.kind, TypeExprKind::Number)
    ));
    // `Array < 2` is a comparison: no type arguments follow.
    assert!(matches!(
        items[4].kind,
        ExprKind::Binary {
            op: BinaryOp::Less,
            ..
        }
    ));
}

#[test]
fn rejects_malformed_types() {
    for (source, message) in [
        (
            "type T = {| a: Number }
---
1",
            "expected `|}` after object type",
        ),
        (
            "type T = null
---
1",
            "`null` is not a type; use `Null`",
        ),
        (
            "type T = Array<A, B>
---
1",
            "`Array` takes one type argument",
        ),
        (
            "var f = <T> 1
---
1",
            "expected a lambda after the type parameters: `<T>(x: T) -> x`",
        ),
    ] {
        let parsed = parse(source);
        assert!(
            parsed
                .diagnostics
                .iter()
                .any(|diagnostic| diagnostic.message == message),
            "{source}: {:#?}",
            parsed.diagnostics
        );
    }
}

#[test]
fn parses_destructuring_match_patterns() {
    let parsed = parse(
        r#"match (payload) { { id, meta: { region } } -> region, [first, second] -> first, _ -> "n/a" }"#,
    );
    assert!(parsed.diagnostics.is_empty(), "{:#?}", parsed.diagnostics);
    match &parsed.module.body.as_ref().unwrap().kind {
        ExprKind::Match { arms, .. } => assert_eq!(arms.len(), 3),
        other => panic!("unexpected expr: {other:#?}"),
    }
}

#[test]
fn parses_as_expression() {
    let parsed = parse("payload.items as Array<String>");
    assert!(parsed.diagnostics.is_empty(), "{:#?}", parsed.diagnostics);
    match &parsed.module.body.as_ref().unwrap().kind {
        ExprKind::As { ty, .. } => match &ty.kind {
            TypeExprKind::Array(inner) => {
                assert!(matches!(inner.kind, TypeExprKind::String));
            }
            other => panic!("unexpected target type: {other:#?}"),
        },
        other => panic!("unexpected expr: {other:#?}"),
    }
}

#[test]
fn accepts_keywords_as_names_outside_expression_starts() {
    let sources = [
        "payload.type",
        "payload.as",
        "payload?.default",
        "payload..from",
        "payload.*input",
        "payload.&output",
        "payload.@type",
        "payload.h#map",
        "{ if: 1, else: 2, null: 3, var: 4 }",
        "payload with { type: 1, map.filter: 2 }",
        "match (payload) { { type: t } -> t, _ -> null }",
        "type Event = { input: String, output?: String }\n---\nnull",
    ];
    for source in sources {
        let parsed = parse(source);
        assert!(
            parsed.diagnostics.is_empty(),
            "{source}: {:#?}",
            parsed.diagnostics
        );
    }

    let parsed = parse("payload.map");
    match &parsed.module.body.as_ref().unwrap().kind {
        ExprKind::Member { property, .. } => assert_eq!(property, "map"),
        other => panic!("unexpected expr: {other:#?}"),
    }
}

#[test]
fn unescapes_quoted_object_keys_like_selectors() {
    let parsed = parse(r#"{ "x\"y": 1, 'a\'b\\c': 2, `t`: 3, "é": 4 }."x\"y""#);
    assert!(parsed.diagnostics.is_empty(), "{:#?}", parsed.diagnostics);
    let ExprKind::Member {
        object, property, ..
    } = &parsed.module.body.as_ref().unwrap().kind
    else {
        panic!(
            "unexpected expr: {:#?}",
            parsed.module.body.as_ref().unwrap().kind
        );
    };
    let ExprKind::Object(fields) = &object.kind else {
        panic!("unexpected object: {:#?}", object.kind);
    };
    let keys = fields
        .iter()
        .map(|field| field.key.as_str())
        .collect::<Vec<_>>();
    assert_eq!(keys, ["x\"y", "a'b\\c", "t", "é"]);
    assert_eq!(property, "x\"y");
}

#[test]
fn parses_template_keys_as_dynamic_keys() {
    let parsed = parse("{ `x${1}`: 2, ok: 3 }");
    assert!(parsed.diagnostics.is_empty(), "{:#?}", parsed.diagnostics);
    let ExprKind::Object(fields) = &parsed.module.body.as_ref().unwrap().kind else {
        panic!("expected an object");
    };
    assert!(matches!(
        fields[0].dynamic_key.as_deref().map(|key| &key.kind),
        Some(ExprKind::String(_))
    ));
    assert_eq!(fields[1].key, "ok");

    let parsed = parse(r#"{ "x${1}": 2 }"#);
    assert!(parsed.diagnostics.is_empty(), "{:#?}", parsed.diagnostics);
}

#[test]
fn result_type_in_dynamic_key_is_not_a_conditional_field() {
    for source in [
        "{ (<T>(x: T): T -> x): 1 }",
        "{ ((x: String): String -> x) @(id: 1): 2 }",
    ] {
        let parsed = parse(source);
        assert!(parsed.diagnostics.is_empty(), "{:#?}", parsed.diagnostics);
        let ExprKind::Object(fields) = &parsed.module.body.as_ref().unwrap().kind else {
            panic!("expected an object");
        };
        assert!(fields[0].dynamic_key.is_some());
    }
}

#[test]
fn parses_dynamic_conditional_and_namespaced_fields() {
    let parsed = parse("{ (k): 1, (a: 2) if c, ((k ++ \"x\"): 3) if d, h#t: 4, (f(x)): 5 }");
    assert!(parsed.diagnostics.is_empty(), "{:#?}", parsed.diagnostics);
    let ExprKind::Object(fields) = &parsed.module.body.as_ref().unwrap().kind else {
        panic!("expected an object");
    };
    assert_eq!(fields.len(), 5);
    assert!(fields[0].dynamic_key.is_some() && fields[0].condition.is_none());
    assert_eq!(fields[1].key, "a");
    assert!(fields[1].condition.is_some());
    assert!(fields[2].dynamic_key.is_some() && fields[2].condition.is_some());
    assert_eq!(fields[3].namespace.as_deref(), Some("h"));
    assert_eq!(fields[3].key, "t");
    assert!(fields[4].dynamic_key.is_some());

    let parsed = parse("{ (a: 1) }");
    assert!(!parsed.diagnostics.is_empty());

    let parsed = parse("{ (other), a: 1 }");
    assert!(parsed.diagnostics.is_empty(), "{:#?}", parsed.diagnostics);
    let ExprKind::Object(fields) = &parsed.module.body.as_ref().unwrap().kind else {
        panic!("expected an object");
    };
    assert!(fields[0].spread && !fields[1].spread);
    // A spread cannot be conditional.
    let parsed = parse("{ ((other)) if c }");
    assert_eq!(parsed.diagnostics.len(), 1, "{:#?}", parsed.diagnostics);
}

#[test]
fn parses_namespace_declarations() {
    let parsed =
        parse("%lina 0.1\nns h http://example.com/html\nns f \"urn:f\"\nvar ns = 1\n---\nns + 1");
    assert!(parsed.diagnostics.is_empty(), "{:#?}", parsed.diagnostics);
    let namespaces = &parsed.module.namespaces;
    assert_eq!(namespaces.len(), 2);
    assert_eq!(namespaces[0].prefix, "h");
    assert_eq!(namespaces[0].uri, "http://example.com/html");
    assert_eq!(namespaces[1].uri, "urn:f");
    assert_eq!(parsed.module.vars.len(), 1);
}

#[test]
fn parses_the_compact_forms() {
    let source = r#"var f = (a, b = 1) -> a
---
{ a: 1 as String { format: "0.0" }, b: t >> "UTC" << "Z", c @(id: 1): 2, d: match (x) { n if n > 1 -> 1, s: String -> 2, _ -> 3 } }"#;
    let parsed = parse(source);
    assert!(parsed.diagnostics.is_empty(), "{:#?}", parsed.diagnostics);
    let ExprKind::Lambda(lambda) = &parsed.module.vars[0].value.kind else {
        panic!("expected a lambda");
    };
    assert!(lambda.params[1].default.is_some());
    let ExprKind::Object(fields) = &parsed.module.body.as_ref().unwrap().kind else {
        panic!("expected an object");
    };
    assert!(matches!(
        &fields[0].value.kind,
        ExprKind::As {
            options: Some(_),
            ..
        }
    ));
    assert!(
        matches!(&fields[1].value.kind, ExprKind::InfixCall { function, .. } if function == "<<")
    );
    assert_eq!(fields[2].attributes.len(), 1);
    let ExprKind::Match { arms, .. } = &fields[3].value.kind else {
        panic!("expected a match");
    };
    assert!(arms[0].guard.is_some());
    assert!(matches!(
        arms[1].pattern.kind,
        lina_ast::PatternKind::Bound { .. }
    ));
    // Options must start on the line of the type.
    let parsed = parse("var a = 1 as Number\n---\n{ b: a }");
    assert!(parsed.diagnostics.is_empty(), "{:#?}", parsed.diagnostics);
    assert!(matches!(
        parsed.module.body.as_ref().unwrap().kind,
        ExprKind::Object(_)
    ));
}

#[test]
fn parses_infix_calls() {
    let parsed = parse("xs joinBy \",\" splitBy \",\"");
    assert!(parsed.diagnostics.is_empty(), "{:#?}", parsed.diagnostics);
    let ExprKind::InfixCall { left, function, .. } = &parsed.module.body.as_ref().unwrap().kind
    else {
        panic!("expected an infix call: {:#?}", parsed.module.body);
    };
    assert_eq!(function, "splitBy");
    assert!(matches!(&left.kind, ExprKind::InfixCall { function, .. } if function == "joinBy"));

    // `to` stays the range keyword; a following line may continue the chain.
    let parsed = parse("[xs[1 to 2], xs\n  joinBy \"-\"]");
    assert!(parsed.diagnostics.is_empty(), "{:#?}", parsed.diagnostics);
    // A word followed by `:` or `,` is not an infix call.
    let parsed = parse("{ a: x b: 1 }");
    assert!(!parsed.diagnostics.is_empty());
}

#[test]
fn keywords_still_start_expressions() {
    let parsed = parse("[1, 2] map ((x) -> x) filter ((x) -> x > 1)");
    assert!(parsed.diagnostics.is_empty(), "{:#?}", parsed.diagnostics);
    assert!(matches!(
        parsed.module.body.as_ref().unwrap().kind,
        ExprKind::Transform { .. }
    ));
}

#[test]
fn parses_typed_match_patterns() {
    let parsed = parse(r#"match (payload) { Array<String> -> "strings", _ -> "other" }"#);
    assert!(parsed.diagnostics.is_empty(), "{:#?}", parsed.diagnostics);
    match &parsed.module.body.as_ref().unwrap().kind {
        ExprKind::Match { arms, .. } => {
            assert!(matches!(
                arms[0].pattern.kind,
                lina_ast::PatternKind::Type(_)
            ));
        }
        other => panic!("unexpected expr: {other:#?}"),
    }
}

#[test]
fn parses_named_type_alias_usage() {
    let parsed = parse(
        "type Customer = { id: Number, alias?: String | Null }\ninput payload: Customer\n---\npayload",
    );
    assert!(parsed.diagnostics.is_empty(), "{:#?}", parsed.diagnostics);
    assert_eq!(parsed.module.types.len(), 1);
    assert!(matches!(
        parsed.module.inputs[0].annotation.kind,
        TypeExprKind::Named(ref name) if name == "Customer"
    ));
}

#[test]
fn parses_qualified_named_types() {
    let parsed = parse("input payload: util.Customer\n---\npayload");
    assert!(parsed.diagnostics.is_empty(), "{:#?}", parsed.diagnostics);
    assert!(matches!(
        parsed.module.inputs[0].annotation.kind,
        TypeExprKind::Named(ref name) if name == "util.Customer"
    ));
}

#[test]
fn parses_explicit_exports() {
    let parsed = parse(
        "export type Customer = { id: Number }\nexport schema CustomerXml = { customer: { id: Number } } format application/xml\nexport var prefix: String = \"VIP\"\nvar hidden = 1\n---\nprefix",
    );
    assert!(parsed.diagnostics.is_empty(), "{:#?}", parsed.diagnostics);
    assert!(parsed.module.types[0].exported);
    assert!(parsed.module.schemas[0].exported);
    assert!(parsed.module.vars[0].exported);
    assert!(!parsed.module.vars[1].exported);
}

#[test]
fn parses_schema_input_refs() {
    let parsed = parse(
        "schema CustomerXml = { customer: { id: Number } } format application/xml\ninput payload schema CustomerXml\n---\npayload",
    );
    assert!(parsed.diagnostics.is_empty(), "{:#?}", parsed.diagnostics);
    assert_eq!(parsed.module.schemas[0].format, "application/xml");
    assert!(parsed.module.schemas[0].source_path.is_none());
    assert_eq!(
        parsed.module.inputs[0].schema_ref.as_deref(),
        Some("CustomerXml")
    );
    assert!(matches!(
        parsed.module.inputs[0].annotation.kind,
        TypeExprKind::Named(ref name) if name == "CustomerXml"
    ));
}

#[test]
fn parses_external_schema_decls() {
    let parsed = parse(
        "schema CustomerJson from \"./customer.schema.json\" format application/json\ninput payload schema CustomerJson\n---\npayload",
    );
    assert!(parsed.diagnostics.is_empty(), "{:#?}", parsed.diagnostics);
    assert_eq!(
        parsed.module.schemas[0].source_path.as_deref(),
        Some("./customer.schema.json")
    );
    assert_eq!(parsed.module.schemas[0].format, "application/json");
    assert!(matches!(
        parsed.module.schemas[0].target.kind,
        TypeExprKind::Any
    ));
}

#[test]
fn parses_literal_type_exprs() {
    let parsed = parse(
        r#"type CustomerKind = "vip" | "standard"
type Status = true | false
input payload: { kind: CustomerKind, version: 1 }
---
payload"#,
    );
    assert!(parsed.diagnostics.is_empty(), "{:#?}", parsed.diagnostics);
    assert!(matches!(
        parsed.module.types[0].target.kind,
        TypeExprKind::Union(_)
    ));
    let fields = match &parsed.module.inputs[0].annotation.kind {
        TypeExprKind::Object { fields, .. } => fields,
        other => panic!("unexpected input type: {other:#?}"),
    };
    assert!(matches!(
        fields[0].ty.kind,
        TypeExprKind::Named(ref name) if name == "CustomerKind"
    ));
    assert!(matches!(
        fields[1].ty.kind,
        TypeExprKind::NumberLiteral(ref value) if value == "1"
    ));
}

#[test]
fn parses_temporal_type_exprs() {
    let parsed =
        parse("input payload: { created: DateTime, birthday: Date, start: Time }\n---\npayload");
    assert!(parsed.diagnostics.is_empty(), "{:#?}", parsed.diagnostics);
    let fields = match &parsed.module.inputs[0].annotation.kind {
        TypeExprKind::Object { fields, .. } => fields,
        other => panic!("unexpected type: {other:#?}"),
    };
    assert!(matches!(fields[0].ty.kind, TypeExprKind::DateTime));
    assert!(matches!(fields[1].ty.kind, TypeExprKind::Date));
    assert!(matches!(fields[2].ty.kind, TypeExprKind::Time));
}

#[test]
fn suppresses_parser_cascades_after_lex_errors() {
    let parsed = parse(
        "%lina 0.1
output application/json
input payload: { customer: { name: String, active: Boolean, tags: Array<String> } }
---
{
  customer: \",
  active: \"?\",
  tagCount: \"?\"
}",
    );
    assert_eq!(parsed.diagnostics.len(), 1, "{:#?}", parsed.diagnostics);
    assert_eq!(parsed.diagnostics[0].message, "unterminated string literal");
}

#[test]
fn reports_invalid_object_key_once_and_recovers() {
    let parsed = parse(
        "%lina 0.1
output application/json
input payload: { customer: { name: String, active: Boolean, tags: Array<String> } }
---
{
  3active: \"?\",
  tagCount: \"?\"
}",
    );
    assert_eq!(parsed.diagnostics.len(), 1, "{:#?}", parsed.diagnostics);
    assert_eq!(
        parsed.diagnostics[0].message,
        "invalid object key `3active`"
    );
    assert_eq!(parsed.diagnostics[0].code.as_deref(), Some("LP001"));
}

proptest! {
    #[test]
    fn parser_never_panics_on_arbitrary_input(chars in proptest::collection::vec(any::<char>(), 0..256)) {
        let input = chars.into_iter().collect::<String>();
        let _ = parse(&input);
    }
}
