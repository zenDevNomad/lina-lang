//! Module resolution through a host's resolver, and the allow-list.

#![allow(clippy::result_large_err)]

use std::sync::Arc;

use lina::{
    CallbackResolver, Engine, Inputs, ModuleAllowList, ModuleResolver, ResolvedModule, RunOptions,
};

fn run(script: &lina::Script) -> String {
    let output = script.run(Inputs::new(), &RunOptions::default()).unwrap();
    String::from_utf8(output.bytes).unwrap()
}

fn fees() -> Arc<dyn ModuleResolver> {
    Arc::new(CallbackResolver(|path: &str| match path {
        "acme::Fees" => Some("%lina 0.1\nexport var fee = (amount) -> amount * 0.02".to_owned()),
        "acme::Rates" => Some("%lina 0.1\nexport var vat = 0.2".to_owned()),
        _ => None,
    }))
}

const SCRIPT: &str = "%lina 0.1\nimport * from acme::Fees\noutput application/json\n---\nfee(100)";

#[test]
fn compile_resolves_imports_through_the_host() {
    let script = Engine::new().compile_with(SCRIPT, fees()).unwrap();
    assert_eq!(run(&script), "2");

    // An engine keeps its resolvers.
    let engine = Engine::new().with_resolver(fees());
    let script = engine
        .compile("%lina 0.1\nimport acme::Rates\n---\nRates::vat")
        .unwrap();
    assert_eq!(run(&script), "0.2");

    // A module no resolver has is not found.
    let error = engine
        .compile("%lina 0.1\nimport * from acme::Missing\n---\n1")
        .err()
        .unwrap();
    assert!(error.message.contains("acme::Missing"), "{error:?}");
}

#[test]
fn resolvers_give_lina_modules_and_errors() {
    struct Store;
    impl ModuleResolver for Store {
        fn resolve(&self, path: &str) -> Result<Option<ResolvedModule>, String> {
            match path {
                "acme::Labels" => Ok(Some(ResolvedModule::new(
                    "export var label = (name) -> upper(name)\n---\n{}",
                ))),
                "acme::Down" => Err("the module store is not reachable".to_owned()),
                _ => Ok(None),
            }
        }
    }
    let engine = Engine::new().with_resolver(Arc::new(Store));
    let script = engine
        .compile("%lina 0.1\nimport * from acme::Labels\n---\nlabel(\"ada\")")
        .unwrap();
    assert_eq!(run(&script), "\"ADA\"");
    let error = engine
        .compile("%lina 0.1\nimport * from acme::Down\n---\n1")
        .err()
        .unwrap();
    assert!(error.message.contains("not reachable"), "{error:?}");
}

#[test]
fn the_allow_list_limits_imports() {
    let engine = Engine::new()
        .with_resolver(fees())
        .with_allowed_modules(ModuleAllowList::new(["acme::Fees"]));
    assert_eq!(run(&engine.compile(SCRIPT).unwrap()), "2");
    let error = engine
        .compile("%lina 0.1\nimport acme::Rates\n---\nRates::vat")
        .err()
        .unwrap();
    assert!(
        error.message.contains("not on the engine's list"),
        "{error:?}"
    );
    // The standard library stays available.
    let script = engine
        .compile("%lina 0.1\nimport * from lina::core::Strings\n---\ncamelize(\"a_b\")")
        .unwrap();
    assert_eq!(run(&script), "\"aB\"");

    let list = ModuleAllowList::new(["acme::*"]);
    assert!(list.allows("acme::Fees"));
    assert!(list.allows("acme::billing::Fees"));
    assert!(!list.allows("acmeX::Fees"));
    assert!(!list.allows("other::Fees"));
    assert!(list.allows("lina::core::Strings"));
}

#[test]
fn the_standard_library_is_named_lina() {
    let engine = Engine::new();
    for script in [
        "%lina 0.1\nimport * from lina::core::Strings\n---\ncapitalize(\"ada\")",
        "%lina 0.1\nimport Strings from \"lina::core::Strings\"\n---\nStrings.capitalize(\"ada\")",
        "%lina 0.1\nimport capitalize from lina::core::Strings\n---\ncapitalize(\"ada\")",
        "%lina 0.1\nimport lina::core::Strings\n---\nStrings::capitalize(\"ada\")",
        "%lina 0.1\n---\nlina::core::Strings::capitalize(\"ada\")",
    ] {
        let compiled = engine
            .compile(script)
            .unwrap_or_else(|error| panic!("{script}: {error:?}"));
        assert_eq!(run(&compiled), "\"Ada\"", "{script}");
    }

    // Messages name the module as the script wrote it.
    let error = engine
        .compile("%lina 0.1\nimport * from acme::Textual\n---\n1")
        .err()
        .unwrap();
    assert!(
        error.message.contains("there is no module `acme::Textual`"),
        "{error:?}"
    );
}

fn store() -> Arc<dyn ModuleResolver> {
    Arc::new(CallbackResolver(|path: &str| match path {
        "acme::Free" => Some("%lina 0.1\nexport var f = () -> payload".to_owned()),
        "acme::Bad" => Some("%lina 0.1\n\nexport var g = () ->\n   nope + 1".to_owned()),
        "acme::Broken" => Some("%lina 0.1\nexport var g = () -> 1 +".to_owned()),
        "acme::Fails" => Some("%lina 0.1\nexport var g = (x) ->\n  x + \"a\"".to_owned()),
        "acme::One" => Some("%lina 0.1\nexport var same = () -> \"one\"".to_owned()),
        "acme::Two" => Some("%lina 0.1\nexport var same = () -> \"two\"".to_owned()),
        "acme::Vars" => {
            Some("%lina 0.1\nexport var rate = 2\nexport var double = (x) -> x * rate".to_owned())
        }
        "acme::LinaFree" => Some("%lina 0.1\nexport var f = () -> payload".to_owned()),
        "acme::UsesBad" => {
            Some("%lina 0.1\nimport * from acme::Bad\nexport var h = () -> g()".to_owned())
        }
        _ => None,
    }))
}

fn compile_error(source: &str) -> lina::Error {
    Engine::new()
        .with_resolver(store())
        .compile(source)
        .err()
        .unwrap()
}

fn lina(engine: &Engine, source: &str) -> Result<lina::Script, lina::Error> {
    engine.compile_named(source, "main")
}

#[test]
fn a_module_does_not_read_the_scripts_inputs() {
    let error = compile_error("%lina 0.1\nimport * from acme::Free\n---\nf()");
    assert_eq!(error.message, "`payload` is not defined");
    assert_eq!(error.module, "acme::Free");
    let engine = Engine::new().with_resolver(store());
    let error = lina(&engine, "import * from \"acme::LinaFree\"\n---\nf()")
        .err()
        .unwrap();
    assert_eq!(error.module, "acme::LinaFree");
}

#[test]
fn errors_in_a_module_are_located_in_the_module() {
    let error = compile_error("%lina 0.1\nimport * from acme::Bad\n---\ng()");
    assert_eq!(error.module, "acme::Bad");
    let location = error.location.unwrap();
    assert_eq!((location.line, location.column), (4, 4));
    let rendered = lina::render(&error, Some("unrelated main text"));
    assert!(rendered.contains("4 |    nope + 1"), "{rendered}");

    // A syntax error too.
    let error = compile_error("%lina 0.1\nimport * from acme::Broken\n---\ng()");
    assert_eq!(error.module, "acme::Broken");
    assert_eq!(error.location.unwrap().line, 2);

    // And an error raised when the module's code runs.
    let script = Engine::new()
        .with_resolver(store())
        .compile("%lina 0.1\nimport * from acme::Fails\n---\ng(1)")
        .unwrap();
    let error = script
        .run(Inputs::new(), &RunOptions::default())
        .err()
        .unwrap();
    assert_eq!(error.module, "acme::Fails");
    let location = error.location.unwrap();
    assert_eq!((location.line, location.column), (3, 3));
}

#[test]
fn analysis_reports_errors_in_a_module_at_the_import_lc012() {
    let engine = Engine::new().with_resolver(store());
    // The error is in `acme::Bad`, which the script imports through
    // `acme::UsesBad`: it is reported at the script's import, with the
    // error itself as the help.
    let source = "%lina 0.1\nimport * from acme::UsesBad\n---\nh()";
    let diagnostics = engine.analyze(source, None);
    assert_eq!(diagnostics.len(), 1, "{diagnostics:?}");
    let diagnostic = &diagnostics[0];
    assert_eq!(diagnostic.code, "LC012");
    assert_eq!(diagnostic.severity, lina::Severity::Error);
    assert_eq!(
        diagnostic.message,
        "the imported module `acme::Bad` has errors"
    );
    let span = diagnostic.span.unwrap();
    assert_eq!(
        &source[span.start as usize..span.end as usize],
        "import * from acme::UsesBad"
    );
    assert_eq!(
        diagnostic.help.as_deref(),
        Some("error[LC003]: `nope` is not defined")
    );
    // Compiling still reports the error itself, in the module.
    let error = compile_error(source);
    assert_eq!((error.code, error.module.as_str()), ("LC003", "acme::Bad"));
}

#[test]
fn the_first_wildcard_import_of_a_name_wins() {
    let engine = Engine::new().with_resolver(store());
    let script = engine
        .compile("%lina 0.1\nimport * from acme::One\nimport * from acme::Two\n---\nsame()")
        .unwrap();
    assert_eq!(run(&script), "\"one\"");
    let script = lina(
        &engine,
        "import * from \"acme::Two\"\nimport * from \"acme::One\"\n---\nsame()",
    )
    .unwrap();
    assert_eq!(run(&script), "\"two\"");
    // A `do` block's import shadows the header's.
    let script = lina(
        &engine,
        "import * from \"acme::Two\"\n---\ndo {\n  import * from \"acme::One\"\n  ---\n  same()\n}",
    )
    .unwrap();
    assert_eq!(run(&script), "\"one\"");
}

#[test]
fn a_lina_module_needs_no_body() {
    let engine = Engine::new().with_resolver(store());
    let script = lina(&engine, "import * from \"acme::Vars\"\n---\ndouble(rate)").unwrap();
    assert_eq!(run(&script), "4");
    let script = lina(&engine, "import V from \"acme::Vars\"\n---\nV.double(3)").unwrap();
    assert_eq!(run(&script), "6");
}
