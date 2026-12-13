use lina_ast::{ExprKind, TransformOp};
use lina_parser::parse;

#[test]
fn parses_if_expression() {
    let parsed = parse("if (true) 1 else 2");
    assert!(parsed.diagnostics.is_empty(), "{:#?}", parsed.diagnostics);
    match parsed.module.body.unwrap().kind {
        ExprKind::IfElse { .. } => {}
        other => panic!("unexpected body: {other:#?}"),
    }
}

#[test]
fn parses_group_by_transform() {
    let parsed = parse("payload groupBy ((item) -> item.region)");
    assert!(parsed.diagnostics.is_empty(), "{:#?}", parsed.diagnostics);
    match parsed.module.body.unwrap().kind {
        ExprKind::Transform { op, .. } => assert_eq!(op, TransformOp::GroupBy),
        other => panic!("unexpected body: {other:#?}"),
    }
}

#[test]
fn a_body_after_declarations_needs_the_separator() {
    for source in [
        "output application/json\n\npayload",
        "%lina 0.1\nimport Strings from \"lina::core::Strings\"\n{ a: 1 }",
        "%lina 0.1\n[1, 2]",
    ] {
        let parsed = parse(source);
        let messages: Vec<&str> = parsed
            .diagnostics
            .iter()
            .map(|d| d.message.as_str())
            .collect();
        assert!(
            messages
                .first()
                .is_some_and(|message| message.starts_with("expected a declaration or `---`")),
            "{source:?}: {messages:?}"
        );
    }
    // Declarations alone make a library module.
    for source in ["%lina 0.1\n", "%lina 0.1\nvar a = 1\n"] {
        let parsed = parse(source);
        assert!(
            parsed.diagnostics.is_empty(),
            "{source:?}: {:#?}",
            parsed.diagnostics
        );
        assert!(parsed.module.body.is_none());
    }
}

#[test]
fn a_line_break_in_the_body_is_whitespace() {
    // lexical.md 1.1: outside the header a newline is whitespace, also
    // before the `->` of a lambda, a match arm or an update case and after
    // `if` and `match`.
    for source in [
        "---\nxs map ((item)\n  -> item * 2)",
        "---\nxs map ((item): Number\n  -> item * 2)",
        "---\nmatch (1) {\n  n: Number\n    -> n + 1,\n  m\n    if m > 1\n    -> 0\n}",
        "---\n{ a: 1 } update {\n  .a\n    -> 2,\n  .b if true\n    -> 3\n}",
        "---\nmatch\n  (1) { _ -> 2 }",
        "---\nif\n  (true) 1 else 2",
        "---\n{ a: 1 } update\n  { .a -> 2 }",
        "---\n{ a: 1 } with\n  { a: 2 }",
        "---\npayload.\n  name",
        "---\n{ room\n  @(floor: 2): \"201\" }",
        "var f = (x)\n  -> x\n---\nf(1)",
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
fn a_selector_without_a_name_is_reported_on_its_line() {
    let parsed = parse("---\npayload.\n");
    let error = parsed.diagnostics.first().expect("an error");
    assert_eq!(error.span.start, "---\npayload.".len());
}
