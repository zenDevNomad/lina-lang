//! `include/lina.h` is written by hand. This test fails when it falls out
//! of step with the Rust exports: a function or constant missing on either
//! side, or a constant with a different value.

use std::collections::BTreeSet;

const HEADER: &str = include_str!("../include/lina.h");
const SOURCE: &str = include_str!("../src/lib.rs");

/// Names of `extern "C"` functions exported with `#[unsafe(no_mangle)]`.
fn rust_exports() -> BTreeSet<String> {
    let mut names = BTreeSet::new();
    let mut exported = false;
    for line in SOURCE.lines().map(str::trim) {
        if line == "#[unsafe(no_mangle)]" {
            exported = true;
            continue;
        }
        if exported && let Some(rest) = line.split("extern \"C\" fn ").nth(1) {
            let name: String = rest
                .chars()
                .take_while(|c| c.is_alphanumeric() || *c == '_')
                .collect();
            names.insert(name);
            exported = false;
        }
    }
    names
}

/// Names of functions declared in the header: `lina_…(` at a declaration.
fn header_functions() -> BTreeSet<String> {
    let mut names = BTreeSet::new();
    for line in HEADER.lines() {
        let line = line.trim();
        if line.starts_with("/*") || line.starts_with('*') || line.starts_with("#") {
            continue;
        }
        for (index, _) in line.match_indices("lina_") {
            let name: String = line[index..]
                .chars()
                .take_while(|c| c.is_alphanumeric() || *c == '_')
                .collect();
            if line[index + name.len()..].starts_with('(') {
                names.insert(name);
            }
        }
    }
    names
}

#[test]
fn header_declares_every_export() {
    let rust = rust_exports();
    let header = header_functions();
    assert!(rust.len() > 20, "found only {rust:?}");
    let missing: Vec<_> = rust.difference(&header).collect();
    let stale: Vec<_> = header.difference(&rust).collect();
    assert!(
        missing.is_empty() && stale.is_empty(),
        "lina.h is stale. Missing from the header: {missing:?}; not exported by Rust: {stale:?}"
    );
}

#[test]
fn header_constants_match() {
    let constants = [
        ("LINA_ABI_VERSION", lina_capi::LINA_ABI_VERSION.to_string()),
        (
            "LINA_RUN_UNTRUSTED",
            format!("{}u", lina_capi::LINA_RUN_UNTRUSTED),
        ),
        (
            "LINA_RUN_FIXED_CLOCK",
            format!("{}u", lina_capi::LINA_RUN_FIXED_CLOCK),
        ),
        (
            "LINA_RUN_RANDOM_SEED",
            format!("{}u", lina_capi::LINA_RUN_RANDOM_SEED),
        ),
        (
            "LINA_RUN_STREAMED",
            lina_capi::LINA_RUN_STREAMED.to_string(),
        ),
        (
            "LINA_RUN_MATERIALIZED",
            lina_capi::LINA_RUN_MATERIALIZED.to_string(),
        ),
        (
            "LINA_VALUE_MEDIA_TYPE",
            format!("\"{}\"", lina_capi::LINA_VALUE_MEDIA_TYPE),
        ),
        ("LINA_LOG_DEBUG", lina_capi::LINA_LOG_DEBUG.to_string()),
        ("LINA_LOG_INFO", lina_capi::LINA_LOG_INFO.to_string()),
        ("LINA_LOG_WARN", lina_capi::LINA_LOG_WARN.to_string()),
        ("LINA_LOG_ERROR", lina_capi::LINA_LOG_ERROR.to_string()),
        (
            "LINA_MODULE_DEFAULT",
            lina_capi::LINA_MODULE_DEFAULT.to_string(),
        ),
        (
            "LINA_MODULE_ERROR",
            lina_capi::LINA_MODULE_ERROR.to_string(),
        ),
    ];
    for (name, value) in constants {
        let define = format!("#define {name} {value}");
        assert!(
            HEADER.lines().any(|line| line.starts_with(&define)),
            "lina.h should contain `{define}`"
        );
    }
    for code in [
        lina_capi::CODE_INVALID_ARGUMENT,
        lina_capi::CODE_INVALID_OPTION,
        lina_capi::CODE_PANIC,
    ] {
        assert!(HEADER.contains(code), "lina.h should document {code}");
    }
}
