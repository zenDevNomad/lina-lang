//! Language levels (`%lina <level>`) and deprecation diagnostics.
//!
//! A module may declare the language level it was written
//! for. This release knows the levels in [`LINA_LEVELS`]; any other level,
//! including one newer than [`CURRENT_LINA_LEVEL`], is a compile error
//! (`LC021`), so a script never silently runs with semantics it was not
//! written for. A module without the directive gets the current level.
//!
//! Constructs that still work but are on their way out produce an `LC022`
//! warning naming the replacement ([`DEPRECATIONS`]). The policy is in
//! `docs/stability.md`.

use lina_tree::{self as tree, Span};

use crate::error::CompileError;

/// The Lina language levels this release accepts, oldest first.
pub const LINA_LEVELS: &[&str] = &["0.1"];

/// The newest level; modules without `%lina` get it.
pub const CURRENT_LINA_LEVEL: &str = "0.1";

/// A deprecated construct: still accepted, reported as an `LC022` warning.
#[derive(Clone, Copy, Debug)]
pub struct Deprecation {
    /// A stable key for the construct.
    pub key: &'static str,
    /// The first level at which the construct warns.
    pub since: &'static str,
    /// What is deprecated.
    pub what: &'static str,
    /// What to write instead.
    pub replacement: &'static str,
}

/// Every deprecated construct of the language.
pub const DEPRECATIONS: &[Deprecation] = &[Deprecation {
    key: "quoted-level",
    since: "0.1",
    what: "a quoted language level (`%lina \"0.1\"`)",
    replacement: "an unquoted level such as `%lina 0.1`",
}];

/// Checks the module's language level. Returns errors and warnings.
pub(crate) fn check(module: &tree::Module) -> (Vec<CompileError>, Vec<CompileError>) {
    let mut errors = Vec::new();
    let mut warnings = Vec::new();
    let Some(raw) = module.version.as_deref() else {
        return (errors, warnings);
    };
    let span = module.version_span.unwrap_or(Span {
        end: module.span.start,
        ..module.span
    });
    let level = raw.trim_matches(['"', '\'', '`']);
    if level.len() != raw.len()
        && let Some(quoted) = DEPRECATIONS.first()
    {
        warnings.push(deprecated(quoted, span));
    }
    if LINA_LEVELS.contains(&level) {
        return (errors, warnings);
    }
    let supported = LINA_LEVELS.join(", ");
    let error = match (parse_level(level), parse_level(CURRENT_LINA_LEVEL)) {
        (Some(wanted), Some(current)) if wanted > current => CompileError::new(
            "LC021",
            format!(
                "language level `{level}` is newer than this Lina release supports (newest: {CURRENT_LINA_LEVEL})"
            ),
            span,
        )
        .with_help("upgrade Lina, or declare a level it supports"),
        (Some(_), _) => CompileError::new(
            "LC021",
            format!("unknown language level `{level}`: the supported levels are {supported}"),
            span,
        ),
        (None, _) => CompileError::new(
            "LC021",
            format!("invalid language level `{level}`: write it as `%lina {CURRENT_LINA_LEVEL}`"),
            span,
        ),
    };
    errors.push(error);
    (errors, warnings)
}

fn deprecated(deprecation: &Deprecation, span: Span) -> CompileError {
    CompileError::new(
        "LC022",
        format!(
            "{} is deprecated since level {}",
            deprecation.what, deprecation.since
        ),
        span,
    )
    .with_help(format!("write {}", deprecation.replacement))
}

/// `major.minor` with integer parts and no leading zeros in the minor part.
fn parse_level(text: &str) -> Option<(u32, u32)> {
    let (major, minor) = text.split_once('.')?;
    if minor.len() > 1 && minor.starts_with('0') {
        return None;
    }
    Some((major.parse().ok()?, minor.parse().ok()?))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn lina(source: &str) -> (Vec<CompileError>, Vec<CompileError>) {
        let parsed = lina_lower::parse(source);
        assert!(parsed.errors.is_empty(), "{:?}", parsed.errors);
        check(&parsed.module)
    }

    #[test]
    fn accepts_known_and_missing_levels() {
        let (errors, warnings) = lina("%lina 0.1\n---\n1");
        assert!(errors.is_empty() && warnings.is_empty());
        let (errors, warnings) = lina("1 + 1");
        assert!(errors.is_empty() && warnings.is_empty());
    }

    #[test]
    fn rejects_newer_unknown_and_invalid_levels() {
        let (errors, _) = lina("%lina 0.2\n---\n1");
        assert_eq!(errors[0].code, "LC021");
        assert!(errors[0].message.contains("newer"), "{}", errors[0].message);
        assert_eq!(errors[0].span, Span::new(0, 9));
        let (errors, _) = lina("%lina 1.0\n---\n1");
        assert!(errors[0].message.contains("newer"));
        let (errors, _) = lina("%lina 0.0\n---\n1");
        assert!(
            errors[0].message.contains("unknown"),
            "{}",
            errors[0].message
        );
        let (errors, _) = lina("%lina latest\n---\n1");
        assert!(
            errors[0].message.contains("invalid"),
            "{}",
            errors[0].message
        );
    }

    #[test]
    fn warns_on_a_quoted_level() {
        let (errors, warnings) = lina("%lina \"0.1\"\n---\n1");
        assert!(errors.is_empty());
        assert_eq!(warnings[0].code, "LC022");
        assert!(warnings[0].help.as_deref().unwrap().contains("%lina 0.1"));
    }
}
