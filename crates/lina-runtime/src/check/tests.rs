//! The type checker on small scripts.

use crate::{CompileError, CompileOptions, NoModules, Program, compile};

fn lina(source: &str) -> Result<Program, Vec<CompileError>> {
    let parsed = lina_lower::parse(source);
    assert!(parsed.errors.is_empty(), "{:?}", parsed.errors);
    compile(&parsed.module, &NoModules, &CompileOptions::default())
}

fn first_error(result: Result<Program, Vec<CompileError>>) -> String {
    match result {
        Ok(_) => panic!("expected a type error"),
        Err(errors) => format!("{}: {}", errors[0].code, errors[0].message),
    }
}

fn accepted(result: Result<Program, Vec<CompileError>>) -> Program {
    result.unwrap_or_else(|errors| panic!("{errors:?}"))
}

#[test]
fn arity_is_checked() {
    assert_eq!(
        first_error(lina("%lina 0.1\n---\nupper(\"a\", \"b\")")),
        "LC018: `upper` takes 1 argument, but was called with 2"
    );
    accepted(lina("%lina 0.1\n---\nupper(1)"));
    accepted(lina("%lina 0.1\n---\nupper(null)"));
    accepted(lina("%lina 0.1\n---\n\"kind:\" ++ typeOf(1)"));
}

#[test]
fn lina_reports_typed_code_as_errors_and_the_rest_as_warnings() {
    assert!(
        first_error(lina(
            "%lina 0.1\ninput payload: { a?: Number }\n---\npayload.a + 1"
        ))
        .contains("`+` cannot be applied to `Number | Null` and `1`")
    );
    accepted(lina(
        "%lina 0.1\ninput payload: { a?: Number }\n---\nif (payload.a != null) payload.a + 1 else 0",
    ));
    accepted(lina(
        "%lina 0.1\ninput payload: { a?: Number }\n---\nmatch (payload.a) { null -> 0, n -> n + 1 }",
    ));
    let program = accepted(lina("%lina 0.1\n---\n\"a\" * 2"));
    assert_eq!(program.warnings().len(), 1, "{:?}", program.warnings());
    assert_eq!(program.warnings()[0].code, "LC017");
    let strict = lina_lower::parse("%lina 0.1\n---\n\"a\" * 2");
    let options = CompileOptions {
        strict: true,
        ..CompileOptions::default()
    };
    assert!(compile(&strict.module, &NoModules, &options).is_err());
}

#[test]
fn the_type_of_a_lambda_result_reaches_its_callers() {
    for source in [
        "var f = (): String -> 'text'\n---\nf() * 2",
        "var f = () -> ('text' as String)\n---\nf() * 2",
        "input payload: String\nvar f = () -> payload\n---\nf() * 2",
        "((): String -> 'text')() * 2",
    ] {
        assert!(first_error(lina(source)).starts_with("LC017:"), "{source}");
    }
    let program = accepted(lina("var f = () -> 'text'\n---\nf() * 2"));
    assert_eq!(program.warnings()[0].code, "LC017");
}

/// The LC017 warnings of an untyped script.
fn type_warnings(source: &str) -> usize {
    accepted(lina(source))
        .warnings()
        .iter()
        .filter(|warning| warning.code == "LC017")
        .count()
}

#[test]
fn builtins_take_what_their_signatures_declare() {
    // Each of these fails when it runs (`tests.rs` in the crate root).
    for source in [
        "onNull(\"a\", (x) -> x)",
        "onNull(null, 2)",
        "then(null, null)",
        "maxBy([3, 1], (x, y, z) -> x)",
        "null replace \"a\" with 1",
        "Timer::toMilliseconds(|2024-01-15T10:00:00|)",
        "Dates::dateTime({year: 2024, month: 1, day: 1, hour: 0, minutes: 0, seconds: 0, timeZone: \"Europe/Berlin\"})",
    ] {
        let source =
            format!("%lina 0.1\nimport lina::util::Timer\nimport lina::core::Dates\n---\n{source}");
        assert_eq!(type_warnings(&source), 1, "{source}");
    }
    // And these run.
    for source in [
        "\"a-b\" replace \"-\" with \"+\"",
        "((x) -> x) with 2",
        "maxBy([3, 1], (x, index) -> index)",
        "[3, 1] maxBy $$",
        "null orderBy (x) -> 1",
        "then(null, (x) -> 1)",
        "Coercions::toTimeZone(|2024-01-15T10:00:00+02:00|)",
        "Diff::diff(1, 1, null)",
        "read(\"[1]\", \"application/json\", null)",
    ] {
        let source = format!(
            "%lina 0.1\nimport lina::util::Coercions\nimport lina::util::Diff\n---\n{source}"
        );
        assert_eq!(type_warnings(&source), 0, "{source}");
    }
}

#[test]
fn lina_checks_declared_shapes() {
    assert!(
        first_error(lina(
            "%lina 0.1\ninput payload: { id: Number }\nvar shape: { id: String } = payload\n---\nshape"
        ))
        .contains("expected `{id: String}` for the variable")
    );
    assert!(
        first_error(lina("%lina 0.1\ninput payload: String\n---\npayload.*id"))
            .starts_with("LC019")
    );
    assert!(
        first_error(lina(
            "%lina 0.1\ninput payload: { count: Number }\n---\npayload.count[0 to 1]"
        ))
        .starts_with("LC019")
    );
    // A Binary takes index and range selectors, also through a `do` block.
    accepted(lina(
        "%lina 0.1\n---\ndo {\n  var b = \"hey\" as Binary\n  ---\n  [b[0], b[0 to 1]]\n}",
    ));
    assert!(
        first_error(lina(
            "%lina 0.1\ninput payload: Array<{ name: String }>\n---\npayload flatMap ((item) -> item.name)"
        ))
        .contains("must return `Array")
    );
    // Object types are open: an undeclared field is a warning.
    let pets = accepted(lina(
        "%lina 0.1\ntype Pet = { name: String, lives: Number } | { name: String, code: String }\ninput payload: Pet\n---\npayload.code",
    ));
    assert!(
        pets.warnings()[0]
            .message
            .contains("not declared on every member")
    );
    accepted(lina(
        "%lina 0.1\ninput payload: { items: Array<{ id: Number }> }\n---\npayload.items map ((item) -> item.id + 1)",
    ));
}

#[test]
fn the_same_mismatch_in_several_arguments_is_said_once() {
    let program = accepted(lina(
        "%lina 0.1\n---\ndaysBetween(|2024-01-01T00:00:00Z|, |2024-02-01T00:00:00Z|)",
    ));
    assert_eq!(
        program.warnings()[0].message,
        "the 1st and 2nd arguments: expected `Date`, got `DateTime`"
    );
}

#[test]
fn period_literals_have_fields() {
    let program = accepted(lina(
        "%lina 0.1\n---\n{ y: |P1Y2M|.years, h: |PT5H|.hours, d: |P1DT2H|.days }",
    ));
    assert!(program.warnings().is_empty(), "{:?}", program.warnings());
    let program = accepted(lina("%lina 0.1\n---\n\"P1D\".days"));
    assert_eq!(program.warnings()[0].code, "LC019");
}

#[test]
fn negating_number_literals_is_no_warning() {
    let program = accepted(lina("%lina 0.1\n---\n[42, -3, 7.5] orderBy -$"));
    assert!(program.warnings().is_empty(), "{:?}", program.warnings());
    let program = accepted(lina("%lina 0.1\n---\n-\"a\""));
    assert_eq!(program.warnings()[0].code, "LC017");
}
