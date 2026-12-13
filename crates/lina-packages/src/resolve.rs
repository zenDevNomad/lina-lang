//! Choosing one version of a dependency that several packages ask for,
//! and finding dependency cycles. Neither touches the disk or the
//! network: the candidates come from a closure.

use std::collections::BTreeMap;

use crate::version::{Version, VersionReq};

/// What one dependent asks for.
#[derive(Clone, Debug)]
pub(crate) enum Want<P> {
    /// Exactly `pin` (a git tag, commit or branch, or a Maven version),
    /// written `label` (`tag:v1`, `1.0.0`); `version` is its semantic
    /// version, if it has one.
    Pin {
        pin: P,
        label: String,
        version: Option<Version>,
    },
    /// The highest candidate that satisfies the requirement.
    Range(VersionReq),
}

impl<P> Want<P> {
    pub(crate) fn label(&self) -> String {
        match self {
            Want::Pin { label, .. } => label.clone(),
            Want::Range(requirement) => requirement.to_string(),
        }
    }
}

/// Picks what to fetch for `wants`, each with who asked (`by`).
///
/// All pins must be the same, and it must satisfy every range. Without a
/// pin, `locked` is kept when it satisfies every range; else the highest
/// of `candidates()` that satisfies them all.
pub(crate) fn choose<P: Clone + PartialEq>(
    wants: &[(String, Want<P>)],
    locked: Option<(P, Version)>,
    candidates: impl FnOnce() -> Result<Vec<(P, Version)>, String>,
) -> Result<(P, Option<Version>), String> {
    let mut pin: Option<(&String, &P, &String, &Option<Version>)> = None;
    for (by, want) in wants {
        if let Want::Pin {
            pin: wanted,
            label,
            version,
        } = want
        {
            match pin {
                Some((first_by, first, first_label, _)) if first != wanted => {
                    return Err(format!(
                        "{first_by} requires `{first_label}` and {by} requires `{label}`"
                    ));
                }
                Some(_) => {}
                None => pin = Some((by, wanted, label, version)),
            }
        }
    }
    let ranges: Vec<(&String, &VersionReq)> = wants
        .iter()
        .filter_map(|(by, want)| match want {
            Want::Range(requirement) => Some((by, requirement)),
            Want::Pin { .. } => None,
        })
        .collect();
    let satisfies = |version: &Version| {
        ranges
            .iter()
            .all(|(_, requirement)| requirement.matches(version))
    };
    if let Some((by, pin, label, version)) = pin {
        for (range_by, requirement) in &ranges {
            let fits = version
                .as_ref()
                .is_some_and(|version| requirement.matches(version));
            if !fits {
                let why = if version.is_some() {
                    ""
                } else {
                    ", which names no version"
                };
                return Err(format!(
                    "{by} requires `{label}`{why}, but {range_by} requires `{requirement}`"
                ));
            }
        }
        return Ok((pin.clone(), version.clone()));
    }
    if let Some((pin, version)) = locked
        && satisfies(&version)
    {
        return Ok((pin, Some(version)));
    }
    let candidates = candidates()?;
    let best = candidates
        .iter()
        .filter(|(_, version)| satisfies(version))
        .max_by(|a, b| a.1.cmp(&b.1));
    match best {
        Some((pin, version)) => Ok((pin.clone(), Some(version.clone()))),
        None => {
            let wanted: Vec<String> = ranges
                .iter()
                .map(|(by, requirement)| format!("`{requirement}` ({by})"))
                .collect();
            let mut versions: Vec<&Version> = candidates.iter().map(|(_, v)| v).collect();
            versions.sort();
            versions.dedup();
            let available = if versions.is_empty() {
                "there are no versions".to_owned()
            } else {
                let shown: Vec<String> = versions
                    .iter()
                    .rev()
                    .take(10)
                    .map(|version| version.to_string())
                    .collect();
                format!("the latest versions are {}", shown.join(", "))
            };
            Err(format!(
                "no version satisfies {}; {available}",
                wanted.join(" and ")
            ))
        }
    }
}

/// A cycle among the dependencies reachable from `start`, as the names
/// along it with the first repeated at the end; `None` when there is none.
pub(crate) fn find_cycle(
    start: &[String],
    edges: &BTreeMap<String, Vec<String>>,
) -> Option<Vec<String>> {
    #[derive(Clone, Copy, PartialEq)]
    enum State {
        Open,
        Done,
    }
    fn visit(
        name: &String,
        edges: &BTreeMap<String, Vec<String>>,
        states: &mut BTreeMap<String, State>,
        path: &mut Vec<String>,
    ) -> Option<Vec<String>> {
        match states.get(name) {
            Some(State::Done) => return None,
            Some(State::Open) => {
                let from = path.iter().position(|step| step == name).unwrap_or(0);
                let mut cycle = path[from..].to_vec();
                cycle.push(name.clone());
                return Some(cycle);
            }
            None => {}
        }
        states.insert(name.clone(), State::Open);
        path.push(name.clone());
        for next in edges.get(name).into_iter().flatten() {
            if let Some(cycle) = visit(next, edges, states, path) {
                return Some(cycle);
            }
        }
        path.pop();
        states.insert(name.clone(), State::Done);
        None
    }
    let mut states = BTreeMap::new();
    let mut path = Vec::new();
    start
        .iter()
        .find_map(|name| visit(name, edges, &mut states, &mut path))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn range(text: &str) -> Want<String> {
        Want::Range(VersionReq::parse(text).unwrap())
    }

    fn pin(tag: &str) -> Want<String> {
        Want::Pin {
            pin: tag.to_owned(),
            label: format!("tag:{tag}"),
            version: Version::parse_tag(tag),
        }
    }

    fn tags(names: &[&str]) -> Vec<(String, Version)> {
        names
            .iter()
            .filter_map(|name| Version::parse_tag(name).map(|v| ((*name).to_owned(), v)))
            .collect()
    }

    fn wants(list: Vec<(&str, Want<String>)>) -> Vec<(String, Want<String>)> {
        list.into_iter()
            .map(|(by, want)| (by.to_owned(), want))
            .collect()
    }

    const TAGS: &[&str] = &[
        "v1.0.0",
        "v1.2.0",
        "v1.4.1",
        "v1.5.0-rc.1",
        "v2.0.0",
        "2.1.0",
        "nightly",
    ];

    #[test]
    fn picks_the_highest_satisfying_every_requirement() {
        let all = wants(vec![("app", range("^1.0"))]);
        let (tag, version) = choose(&all, None, || Ok(tags(TAGS))).unwrap();
        assert_eq!(tag, "v1.4.1");
        assert_eq!(version.unwrap().to_string(), "1.4.1");

        let all = wants(vec![("app", range(">=1.0")), ("lib", range("<1.3"))]);
        assert_eq!(choose(&all, None, || Ok(tags(TAGS))).unwrap().0, "v1.2.0");

        let all = wants(vec![("app", range("*"))]);
        assert_eq!(choose(&all, None, || Ok(tags(TAGS))).unwrap().0, "2.1.0");

        let all = wants(vec![("app", range("^1.5.0-rc"))]);
        assert_eq!(
            choose(&all, None, || Ok(tags(TAGS))).unwrap().0,
            "v1.5.0-rc.1"
        );
    }

    #[test]
    fn keeps_the_locked_version_while_it_satisfies() {
        let locked = || Some(("v1.2.0".to_owned(), Version::parse("1.2.0").unwrap()));
        let all = wants(vec![("app", range("^1.0"))]);
        // The candidates are not even listed.
        let picked = choose(&all, locked(), || Err("offline".into())).unwrap();
        assert_eq!(picked.0, "v1.2.0");
        // A new requirement the locked version misses moves it.
        let all = wants(vec![("app", range("^1.0")), ("lib", range(">=1.4"))]);
        assert_eq!(
            choose(&all, locked(), || Ok(tags(TAGS))).unwrap().0,
            "v1.4.1"
        );
    }

    #[test]
    fn a_pin_wins_when_it_satisfies_the_others() {
        let all = wants(vec![("app", pin("v1.2.0")), ("lib", range("^1.0"))]);
        let picked = choose(&all, None, || Err("not listed".into())).unwrap();
        assert_eq!(picked.0, "v1.2.0");

        let all = wants(vec![("app", pin("v1.2.0")), ("lib", range("^1.4"))]);
        let error = choose(&all, None, || Ok(tags(TAGS))).unwrap_err();
        assert!(
            error.contains("app requires `tag:v1.2.0`, but lib requires `^1.4`"),
            "{error}"
        );

        let all = wants(vec![("app", pin("nightly")), ("lib", range("^1"))]);
        let error = choose(&all, None, || Ok(tags(TAGS))).unwrap_err();
        assert!(error.contains("names no version"), "{error}");

        // The same pin twice is fine; two different pins are not.
        let all = wants(vec![("app", pin("v1.0.0")), ("lib", pin("v1.0.0"))]);
        assert_eq!(choose(&all, None, || Ok(Vec::new())).unwrap().0, "v1.0.0");
        let all = wants(vec![("app", pin("v1.0.0")), ("lib", pin("v2.0.0"))]);
        let error = choose(&all, None, || Ok(Vec::new())).unwrap_err();
        assert!(
            error.contains("app requires `tag:v1.0.0` and lib requires `tag:v2.0.0`"),
            "{error}"
        );
    }

    #[test]
    fn reports_requirements_nothing_satisfies() {
        let all = wants(vec![("app", range("^1.0")), ("lib", range("^2.0"))]);
        let error = choose(&all, None, || Ok(tags(TAGS))).unwrap_err();
        assert!(
            error.contains("no version satisfies `^1.0` (app) and `^2.0` (lib)"),
            "{error}"
        );
        assert!(error.contains("2.1.0, 2.0.0"), "{error}");
        let error = choose(&all, None, || Ok(Vec::new())).unwrap_err();
        assert!(error.contains("there are no versions"), "{error}");
        let error = choose(&all, None, || Err("cannot list tags".into())).unwrap_err();
        assert_eq!(error, "cannot list tags");
    }

    #[test]
    fn finds_cycles() {
        let edges = |list: &[(&str, &[&str])]| -> BTreeMap<String, Vec<String>> {
            list.iter()
                .map(|(name, to)| {
                    (
                        (*name).to_owned(),
                        to.iter().map(|to| (*to).to_owned()).collect(),
                    )
                })
                .collect()
        };
        let start = vec!["a".to_owned(), "d".to_owned()];
        // A diamond is not a cycle.
        let diamond = edges(&[("a", &["b", "c"]), ("b", &["e"]), ("c", &["e"]), ("d", &[])]);
        assert_eq!(find_cycle(&start, &diamond), None);
        let cycle = edges(&[("a", &["b"]), ("b", &["c"]), ("c", &["b"])]);
        assert_eq!(
            find_cycle(&start, &cycle).unwrap(),
            vec!["b".to_owned(), "c".to_owned(), "b".to_owned()]
        );
        let itself = edges(&[("a", &[]), ("d", &["d"])]);
        assert_eq!(
            find_cycle(&start, &itself).unwrap(),
            vec!["d".to_owned(), "d".to_owned()]
        );
    }
}
