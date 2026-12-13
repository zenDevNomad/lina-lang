//! Semantic versions and version requirements.
//!
//! A version is `MAJOR.MINOR.PATCH`, optionally followed by `-PRE` (dot
//! separated identifiers) and `+BUILD` (ignored). Git tags `vX.Y.Z` and
//! `X.Y.Z` are read with [`Version::parse_tag`]; Maven versions, which may
//! have fewer parts (`1.0`) and a qualifier (`1.0-RC1`), with
//! [`Version::parse_maven`].
//!
//! A requirement ([`VersionReq`]) is `*`, or comparators joined by commas,
//! all of which must match:
//!
//! - `1.2.3` or `=1.2.3`: exactly; `=1.2` is any `1.2.x`, `=1` any `1.x`.
//! - `^1.2.3`: `>=1.2.3, <2.0.0`; `^0.2.3`: `>=0.2.3, <0.3.0`; `^0.0.3`:
//!   `=0.0.3`; `^1.2` is `^1.2.0`, `^1` is `>=1.0.0, <2.0.0`, `^0` is
//!   `<1.0.0`, `^0.0` is `<0.1.0`.
//! - `~1.2.3`: `>=1.2.3, <1.3.0`; `~1.2` is `=1.2`, `~1` is `=1`.
//! - `>`, `>=`, `<`, `<=` with a full or partial version (`>1.2` is
//!   `>=1.3.0`, `<=1.2` is `<1.3.0`).
//!
//! A pre-release version (`1.3.0-beta.1`) matches only when a comparator
//! names a pre-release of the same `MAJOR.MINOR.PATCH` (`>=1.3.0-beta`).

use std::cmp::Ordering;

/// A semantic version. Build metadata is dropped when parsing.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct Version {
    pub major: u64,
    pub minor: u64,
    pub patch: u64,
    /// Pre-release identifiers; empty for a release.
    pub pre: Vec<Identifier>,
}

/// One pre-release identifier.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum Identifier {
    Numeric(u64),
    Alpha(String),
}

impl Ord for Identifier {
    fn cmp(&self, other: &Identifier) -> Ordering {
        match (self, other) {
            (Identifier::Numeric(a), Identifier::Numeric(b)) => a.cmp(b),
            (Identifier::Numeric(_), Identifier::Alpha(_)) => Ordering::Less,
            (Identifier::Alpha(_), Identifier::Numeric(_)) => Ordering::Greater,
            (Identifier::Alpha(a), Identifier::Alpha(b)) => a.cmp(b),
        }
    }
}

impl PartialOrd for Identifier {
    fn partial_cmp(&self, other: &Identifier) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}

/// Pre-release order: a release (no identifiers) is above every
/// pre-release; otherwise identifier by identifier, a prefix first.
fn cmp_pre(a: &[Identifier], b: &[Identifier]) -> Ordering {
    match (a.is_empty(), b.is_empty()) {
        (true, true) => Ordering::Equal,
        (true, false) => Ordering::Greater,
        (false, true) => Ordering::Less,
        (false, false) => a.cmp(b),
    }
}

impl Ord for Version {
    fn cmp(&self, other: &Version) -> Ordering {
        (self.major, self.minor, self.patch)
            .cmp(&(other.major, other.minor, other.patch))
            .then_with(|| cmp_pre(&self.pre, &other.pre))
    }
}

impl PartialOrd for Version {
    fn partial_cmp(&self, other: &Version) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}

impl std::fmt::Display for Version {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}.{}.{}", self.major, self.minor, self.patch)?;
        if !self.pre.is_empty() {
            f.write_str("-")?;
            write_pre(f, &self.pre)?;
        }
        Ok(())
    }
}

fn write_pre(f: &mut std::fmt::Formatter<'_>, pre: &[Identifier]) -> std::fmt::Result {
    for (index, identifier) in pre.iter().enumerate() {
        if index > 0 {
            f.write_str(".")?;
        }
        match identifier {
            Identifier::Numeric(n) => write!(f, "{n}")?,
            Identifier::Alpha(text) => f.write_str(text)?,
        }
    }
    Ok(())
}

impl Version {
    /// A strict semantic version: `1.2.3`, `1.2.3-rc.1`, `1.2.3+build`.
    pub fn parse(text: &str) -> Result<Version, String> {
        let error = || format!("`{text}` is not a semantic version (`MAJOR.MINOR.PATCH`)");
        let (core, pre) = split_core(text);
        let parts: Vec<&str> = core.split('.').collect();
        let [major, minor, patch] = parts.as_slice() else {
            return Err(error());
        };
        Ok(Version {
            major: number(major, true).ok_or_else(error)?,
            minor: number(minor, true).ok_or_else(error)?,
            patch: number(patch, true).ok_or_else(error)?,
            pre: pre
                .map(|pre| identifiers(pre, true))
                .transpose()
                .map_err(|_| error())?
                .unwrap_or_default(),
        })
    }

    /// The version a git tag names: `v1.2.3` or `1.2.3`; `None` for other
    /// tags.
    pub fn parse_tag(tag: &str) -> Option<Version> {
        Version::parse(tag.strip_prefix('v').unwrap_or(tag)).ok()
    }

    /// A Maven version read as a semantic version: one to three numeric
    /// parts (missing ones are 0) and an optional `-qualifier`, which makes
    /// it a pre-release (`1.0-SNAPSHOT`, `2.1.0-RC1`). `None` for versions
    /// that do not have this shape.
    pub fn parse_maven(text: &str) -> Option<Version> {
        let (core, pre) = split_core(text);
        let parts: Vec<&str> = core.split('.').collect();
        if parts.is_empty() || parts.len() > 3 {
            return None;
        }
        let mut numbers = [0u64; 3];
        for (slot, part) in numbers.iter_mut().zip(&parts) {
            *slot = number(part, false)?;
        }
        Some(Version {
            major: numbers[0],
            minor: numbers[1],
            patch: numbers[2],
            pre: match pre {
                Some(pre) => identifiers(pre, false).ok()?,
                None => Vec::new(),
            },
        })
    }
}

/// Splits `1.2.3-pre+build` into `1.2.3` and `pre`, dropping the build.
fn split_core(text: &str) -> (&str, Option<&str>) {
    let text = text.split_once('+').map_or(text, |(before, _)| before);
    match text.split_once('-') {
        Some((core, pre)) => (core, Some(pre)),
        None => (text, None),
    }
}

/// A numeric part; `strict` forbids leading zeros.
fn number(text: &str, strict: bool) -> Option<u64> {
    if text.is_empty() || !text.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    if strict && text.len() > 1 && text.starts_with('0') {
        return None;
    }
    text.parse().ok()
}

fn identifiers(text: &str, strict: bool) -> Result<Vec<Identifier>, ()> {
    text.split('.')
        .map(|part| {
            if part.is_empty() || !part.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-') {
                return Err(());
            }
            if part.bytes().all(|b| b.is_ascii_digit()) {
                number(part, strict).map(Identifier::Numeric).ok_or(())
            } else {
                Ok(Identifier::Alpha(part.to_owned()))
            }
        })
        .collect()
}

/// A version requirement, such as `^1.2` or `>=1.0, <2.0`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct VersionReq {
    /// As written, trimmed.
    text: String,
    /// All must match; none for `*`.
    comparators: Vec<Comparator>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Op {
    Exact,
    Greater,
    GreaterEq,
    Less,
    LessEq,
    Tilde,
    Caret,
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct Comparator {
    op: Op,
    major: u64,
    minor: Option<u64>,
    patch: Option<u64>,
    pre: Vec<Identifier>,
}

impl VersionReq {
    pub fn parse(text: &str) -> Result<VersionReq, String> {
        let text = text.trim();
        if text == "*" {
            return Ok(VersionReq {
                text: text.to_owned(),
                comparators: Vec::new(),
            });
        }
        let comparators = text
            .split(',')
            .map(|part| {
                Comparator::parse(part.trim())
                    .map_err(|message| format!("`{text}` is not a version requirement: {message}"))
            })
            .collect::<Result<_, _>>()?;
        Ok(VersionReq {
            text: text.to_owned(),
            comparators,
        })
    }

    /// Whether `version` satisfies every comparator. A pre-release must be
    /// named by a comparator with the same `MAJOR.MINOR.PATCH`.
    pub fn matches(&self, version: &Version) -> bool {
        self.comparators
            .iter()
            .all(|comparator| comparator.matches(version))
            && (version.pre.is_empty()
                || self.comparators.iter().any(|comparator| {
                    !comparator.pre.is_empty()
                        && comparator.major == version.major
                        && comparator.minor == Some(version.minor)
                        && comparator.patch == Some(version.patch)
                }))
    }

    /// The requirement as written.
    pub fn as_str(&self) -> &str {
        &self.text
    }
}

impl std::fmt::Display for VersionReq {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.text)
    }
}

impl Comparator {
    fn parse(text: &str) -> Result<Comparator, String> {
        let (op, rest) = [
            (">=", Op::GreaterEq),
            ("<=", Op::LessEq),
            (">", Op::Greater),
            ("<", Op::Less),
            ("=", Op::Exact),
            ("~", Op::Tilde),
            ("^", Op::Caret),
        ]
        .into_iter()
        .find_map(|(prefix, op)| text.strip_prefix(prefix).map(|rest| (op, rest)))
        .unwrap_or((Op::Exact, text));
        let rest = rest.trim_start();
        if rest.is_empty() {
            return Err(if text.is_empty() {
                "an empty comparator".to_owned()
            } else {
                format!("`{text}` has no version")
            });
        }
        if rest.contains('+') {
            return Err(format!("`{text}` has build metadata"));
        }
        let (core, pre) = split_core(rest);
        let parts: Vec<&str> = core.split('.').collect();
        if parts.len() > 3 {
            return Err(format!("`{rest}` has more than three parts"));
        }
        let mut numbers = Vec::new();
        for part in &parts {
            match number(part, true) {
                Some(n) => numbers.push(n),
                None if *part == "*" || *part == "x" => {
                    return Err(format!("wildcards such as `{rest}` are not supported"));
                }
                None => return Err(format!("`{part}` in `{rest}` is not a number")),
            }
        }
        let pre = match pre {
            None => Vec::new(),
            Some(_) if numbers.len() < 3 => {
                return Err(format!(
                    "`{rest}` names a pre-release without `MAJOR.MINOR.PATCH`"
                ));
            }
            Some(pre) => {
                identifiers(pre, true).map_err(|_| format!("`{pre}` is not a valid pre-release"))?
            }
        };
        Ok(Comparator {
            op,
            major: numbers[0],
            minor: numbers.get(1).copied(),
            patch: numbers.get(2).copied(),
            pre,
        })
    }

    fn matches(&self, v: &Version) -> bool {
        match self.op {
            Op::Exact => self.exact(v),
            Op::Greater => self.greater(v),
            Op::GreaterEq => self.exact(v) || self.greater(v),
            Op::Less => self.less(v),
            Op::LessEq => self.exact(v) || self.less(v),
            Op::Tilde => self.tilde(v),
            Op::Caret => self.caret(v),
        }
    }

    fn exact(&self, v: &Version) -> bool {
        v.major == self.major
            && self.minor.is_none_or(|minor| v.minor == minor)
            && self
                .patch
                .is_none_or(|patch| v.patch == patch && v.pre == self.pre)
    }

    fn greater(&self, v: &Version) -> bool {
        if v.major != self.major {
            return v.major > self.major;
        }
        let Some(minor) = self.minor else {
            return false;
        };
        if v.minor != minor {
            return v.minor > minor;
        }
        let Some(patch) = self.patch else {
            return false;
        };
        if v.patch != patch {
            return v.patch > patch;
        }
        cmp_pre(&v.pre, &self.pre) == Ordering::Greater
    }

    fn less(&self, v: &Version) -> bool {
        if v.major != self.major {
            return v.major < self.major;
        }
        let Some(minor) = self.minor else {
            return false;
        };
        if v.minor != minor {
            return v.minor < minor;
        }
        let Some(patch) = self.patch else {
            return false;
        };
        if v.patch != patch {
            return v.patch < patch;
        }
        cmp_pre(&v.pre, &self.pre) == Ordering::Less
    }

    fn tilde(&self, v: &Version) -> bool {
        if v.major != self.major {
            return false;
        }
        let Some(minor) = self.minor else {
            return true;
        };
        if v.minor != minor {
            return false;
        }
        let Some(patch) = self.patch else {
            return true;
        };
        if v.patch != patch {
            return v.patch > patch;
        }
        cmp_pre(&v.pre, &self.pre) != Ordering::Less
    }

    fn caret(&self, v: &Version) -> bool {
        if v.major != self.major {
            return false;
        }
        let Some(minor) = self.minor else {
            return true;
        };
        let Some(patch) = self.patch else {
            return if self.major > 0 {
                v.minor >= minor
            } else {
                v.minor == minor
            };
        };
        if self.major > 0 {
            if v.minor != minor {
                return v.minor > minor;
            }
        } else if minor > 0 {
            if v.minor != minor {
                return false;
            }
        } else if v.minor != minor || v.patch != patch {
            return false;
        }
        if v.patch != patch {
            return v.patch > patch;
        }
        cmp_pre(&v.pre, &self.pre) != Ordering::Less
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn v(text: &str) -> Version {
        Version::parse(text).unwrap()
    }

    fn check(requirement: &str, matching: &[&str], not_matching: &[&str]) {
        let req = VersionReq::parse(requirement).unwrap();
        for version in matching {
            assert!(
                req.matches(&v(version)),
                "{requirement} should match {version}"
            );
        }
        for version in not_matching {
            assert!(
                !req.matches(&v(version)),
                "{requirement} should not match {version}"
            );
        }
    }

    #[test]
    fn parses_and_orders_versions() {
        assert_eq!(
            v("1.2.3-rc.1+build.5"),
            Version {
                major: 1,
                minor: 2,
                patch: 3,
                pre: vec![Identifier::Alpha("rc".into()), Identifier::Numeric(1)],
            }
        );
        assert_eq!(v("1.2.3+build").to_string(), "1.2.3");
        assert_eq!(v("1.0.0-alpha.1").to_string(), "1.0.0-alpha.1");
        let ordered = [
            "1.0.0-alpha",
            "1.0.0-alpha.1",
            "1.0.0-alpha.beta",
            "1.0.0-beta",
            "1.0.0-beta.2",
            "1.0.0-beta.11",
            "1.0.0-rc.1",
            "1.0.0",
            "1.0.1",
            "1.1.0",
            "1.10.0",
            "2.0.0",
        ];
        for pair in ordered.windows(2) {
            assert!(v(pair[0]) < v(pair[1]), "{} < {}", pair[0], pair[1]);
        }
        for bad in [
            "1",
            "1.2",
            "1.2.3.4",
            "01.2.3",
            "1.2.x",
            "a.b.c",
            "1.2.3-",
            "1.2.3-a..b",
            "",
        ] {
            assert!(Version::parse(bad).is_err(), "{bad}");
        }
    }

    #[test]
    fn reads_tags_and_maven_versions() {
        assert_eq!(Version::parse_tag("v1.2.3"), Some(v("1.2.3")));
        assert_eq!(Version::parse_tag("1.2.3-rc.1"), Some(v("1.2.3-rc.1")));
        assert_eq!(Version::parse_tag("release-1"), None);
        assert_eq!(Version::parse_tag("v1.2"), None);
        assert_eq!(Version::parse_maven("1.0"), Some(v("1.0.0")));
        assert_eq!(Version::parse_maven("2"), Some(v("2.0.0")));
        assert_eq!(
            Version::parse_maven("1.0-SNAPSHOT"),
            Some(v("1.0.0-SNAPSHOT"))
        );
        assert_eq!(Version::parse_maven("1.2.3-RC1"), Some(v("1.2.3-RC1")));
        assert_eq!(Version::parse_maven("1.2.3.4"), None);
        assert_eq!(Version::parse_maven("2020a"), None);
    }

    #[test]
    fn exact_requirements() {
        check("1.2.3", &["1.2.3"], &["1.2.4", "1.2.3-rc.1", "1.3.0"]);
        check("=1.2.3", &["1.2.3"], &["1.2.2"]);
        check("=1.2", &["1.2.0", "1.2.9"], &["1.3.0", "1.1.9"]);
        check("=1", &["1.0.0", "1.9.9"], &["2.0.0", "0.9.0"]);
        check("=1.2.3-rc.1", &["1.2.3-rc.1"], &["1.2.3-rc.2", "1.2.3"]);
    }

    #[test]
    fn caret_requirements() {
        check(
            "^1.2.3",
            &["1.2.3", "1.2.9", "1.9.0"],
            &["1.2.2", "2.0.0", "2.0.0-rc.1"],
        );
        check("^1.2", &["1.2.0", "1.99.0"], &["1.1.9", "2.0.0"]);
        check("^1", &["1.0.0", "1.9.9"], &["0.9.0", "2.0.0"]);
        check("^0.2.3", &["0.2.3", "0.2.9"], &["0.3.0", "0.2.2"]);
        check("^0.0.3", &["0.0.3"], &["0.0.4", "0.1.0"]);
        check("^0.0", &["0.0.0", "0.0.9"], &["0.1.0"]);
        check("^0", &["0.0.1", "0.9.9"], &["1.0.0"]);
        check(
            "^1.2.3-beta.2",
            &["1.2.3-beta.2", "1.2.3-beta.10", "1.2.3", "1.5.0"],
            &["1.2.3-beta.1", "1.2.4-beta.1", "2.0.0"],
        );
    }

    #[test]
    fn tilde_requirements() {
        check("~1.2.3", &["1.2.3", "1.2.9"], &["1.3.0", "1.2.2"]);
        check("~1.2", &["1.2.0", "1.2.9"], &["1.3.0"]);
        check("~1", &["1.0.0", "1.9.0"], &["2.0.0"]);
    }

    #[test]
    fn comparison_requirements() {
        check(
            ">=1.0, <2.0",
            &["1.0.0", "1.9.9"],
            &["0.9.9", "2.0.0", "2.0.0-alpha"],
        );
        check(">1.2.3", &["1.2.4", "2.0.0"], &["1.2.3"]);
        check(">1.2", &["1.3.0"], &["1.2.9"]);
        check(">1", &["2.0.0"], &["1.9.9"]);
        check("<1.2.3", &["1.2.2", "0.1.0"], &["1.2.3"]);
        check("<1.2", &["1.1.9"], &["1.2.0"]);
        check("<=1.2", &["1.2.9"], &["1.3.0"]);
        check("<=1.2.3", &["1.2.3"], &["1.2.4"]);
        check(">= 1.2.0 , < 1.4.0", &["1.3.5"], &["1.4.0"]);
        check("*", &["0.0.1", "99.0.0"], &["1.0.0-rc.1"]);
    }

    #[test]
    fn pre_releases_match_only_when_named() {
        check("^1.0", &["1.0.0"], &["1.1.0-beta.1"]);
        check(
            ">=1.1.0-beta",
            &["1.1.0-beta", "1.1.0-rc.1", "1.1.0", "1.2.0"],
            &["1.2.0-rc.1"],
        );
        check(
            ">=1.0.0-rc.1, <1.0.0",
            &["1.0.0-rc.1", "1.0.0-rc.2"],
            &["1.0.0", "1.0.0-beta"],
        );
    }

    #[test]
    fn rejects_bad_requirements() {
        for bad in [
            "", ",", "^", ">=", "1.2.3.4", "^1.x", "1.*", "^1.2-rc", "a", "1.2.3+b", ">=1,",
        ] {
            assert!(VersionReq::parse(bad).is_err(), "{bad}");
        }
        assert_eq!(VersionReq::parse(" ^1.2 ").unwrap().as_str(), "^1.2");
    }
}
