//! A `match` that leaves values of a known type without a
//! case gets the warning `LC023`.

use lina::Engine;

fn warnings(source: &str) -> Vec<String> {
    let script = Engine::new()
        .compile(source)
        .unwrap_or_else(|error| panic!("{error:?}"));
    script
        .warnings()
        .into_iter()
        .filter(|warning| warning.code == "LC023")
        .map(|warning| warning.message)
        .collect()
}

const HEADER: &str =
    "%lina 0.1\ninput payload: { status: \"open\" | \"closed\", ok: Boolean, n: Number }\n---\n";

#[test]
fn literal_cases_cover_literal_unions_and_booleans() {
    let all = format!("{HEADER}match (payload.status) {{ \"open\" -> 1, \"closed\" -> 2 }}");
    assert!(warnings(&all).is_empty(), "{:?}", warnings(&all));
    let some = format!("{HEADER}match (payload.status) {{ \"open\" -> 1 }}");
    let found = warnings(&some);
    assert_eq!(found.len(), 1, "{found:?}");
    assert!(found[0].contains("\"closed\""), "{found:?}");

    let both = format!("{HEADER}match (payload.ok) {{ true -> 1, false -> 0 }}");
    assert!(warnings(&both).is_empty(), "{:?}", warnings(&both));
    let one = format!("{HEADER}match (payload.ok) {{ true -> 1 }}");
    assert!(warnings(&one)[0].contains("false"), "{:?}", warnings(&one));
}

#[test]
fn types_and_catch_alls_cover_the_rest() {
    let typed = format!("{HEADER}match (payload.n) {{ 0 -> \"zero\", 1 -> \"one\" }}");
    assert!(
        warnings(&typed)[0].contains("Number"),
        "{:?}",
        warnings(&typed)
    );
    for complete in [
        format!("{HEADER}match (payload.n) {{ 0 -> \"zero\", _ -> \"other\" }}"),
        format!("{HEADER}match (payload.n) {{ 0 -> \"zero\", n -> \"other\" }}"),
        format!("{HEADER}match (payload.n) {{ n: Number -> n }}"),
    ] {
        assert!(
            warnings(&complete).is_empty(),
            "{complete}: {:?}",
            warnings(&complete)
        );
    }
    // A guard does not cover its values.
    let guarded = format!("{HEADER}match (payload.n) {{ n if n > 0 -> n }}");
    assert_eq!(warnings(&guarded).len(), 1);
    // A value whose type is not known gets no warning.
    let untyped = "%lina 0.1\n---\nmatch (payload.x) { 1 -> \"one\" }";
    assert!(warnings(untyped).is_empty());
    // The warning does not stop the script, not even with strict types.
    let strict = Engine::new().with_strict_types(true);
    assert!(
        strict
            .compile(&format!(
                "{HEADER}match (payload.status) {{ \"open\" -> 1 }}"
            ))
            .is_ok()
    );
}

#[test]
fn head_tail_and_empty_array_cases_cover_every_array() {
    let header = "%lina 0.1\ninput payload: { items: Array<Number> }\n---\n";
    let both = format!("{header}match (payload.items) {{ [h, ...t] -> h, [] -> 0 }}");
    assert!(warnings(&both).is_empty(), "{:?}", warnings(&both));
    let reversed = format!("{header}match (payload.items) {{ [] -> 0, [h, ...t] -> h }}");
    assert!(warnings(&reversed).is_empty(), "{:?}", warnings(&reversed));
    // Either case alone leaves arrays over.
    for half in [
        format!("{header}match (payload.items) {{ [h, ...t] -> h }}"),
        format!("{header}match (payload.items) {{ [] -> 0 }}"),
    ] {
        assert_eq!(warnings(&half).len(), 1, "{half}");
    }
}
