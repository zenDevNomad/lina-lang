//! Compiled regular expressions with Lina's matching rules.
//!
//! A pattern runs on the `regex` crate, whose matching time is linear in
//! the input, whenever that crate accepts it. Patterns that need
//! backtracking (lookahead, lookbehind, backreferences, `\G`, atomic groups
//! and possessive quantifiers) run on `fancy-regex` instead, which gives up
//! after [`BACKTRACK_LIMIT`] backtracking steps in one search; the search
//! then fails with [`MatchLimit`].
//!
//! [`Pattern::matches`] finds successive matches: after an empty match the next search starts one character later,
//! an empty match directly after a non-empty one counts, and `\G` matches
//! where the previous match ended.

mod counted;
#[cfg(panic = "unwind")]
mod watched;

use std::fmt;
use std::sync::{Arc, OnceLock};

/// Backtracking steps one search of a backtracking pattern may take.
pub const BACKTRACK_LIMIT: usize = 1_000_000;

/// A search of a backtracking pattern exceeded [`BACKTRACK_LIMIT`] (or the
/// backtracking engine's stack).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct MatchLimit;

impl fmt::Display for MatchLimit {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "the regular expression needs more than {BACKTRACK_LIMIT} backtracking steps"
        )
    }
}

impl std::error::Error for MatchLimit {}

/// A pattern that neither engine accepts.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PatternError(String);

impl fmt::Display for PatternError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

impl std::error::Error for PatternError {}

#[derive(Clone)]
enum Engine {
    Linear(regex::Regex, Option<Arc<counted::Search>>),
    Backtracking(fancy_regex::Regex),
}

#[derive(Clone)]
struct Inner {
    /// The pattern as given.
    pattern: Box<str>,
    engine: Engine,
    /// `^(?:pattern)\z`, for whole-text matches.
    whole: OnceLock<Option<Engine>>,
    /// `(?!\G)(?:pattern)`: a search that may not start where it starts,
    /// for the search after an empty match of a backtracking pattern.
    skip_start: OnceLock<Option<fancy_regex::Regex>>,
}

/// A compiled regular expression. Cloning is cheap.
#[derive(Clone)]
pub struct Pattern(Arc<Inner>);

fn backtracking(pattern: &str) -> Result<fancy_regex::Regex, fancy_regex::Error> {
    // fancy-regex has no ASCII word boundary; its Unicode one is the
    // nearest it can run.
    let pattern = pattern
        .replace("(?-u:\\b)", "\\b")
        .replace("(?-u:\\B)", "\\B");
    fancy_regex::RegexBuilder::new(&guard_continue(&pattern))
        .backtrack_limit(BACKTRACK_LIMIT)
        .build()
}

/// Whether a quantifier in `pattern` is possessive (`a*+`, `a++`, `a?+`,
/// `a{2}+`).
fn has_possessive(pattern: &str) -> bool {
    let mut class_depth = 0usize;
    let mut after_quantifier = false;
    let mut previous = '\0';
    let mut chars = pattern.chars();
    while let Some(ch) = chars.next() {
        let quantifier = match ch {
            '\\' => {
                chars.next();
                false
            }
            '[' => {
                class_depth += 1;
                false
            }
            ']' if class_depth > 0 => {
                class_depth -= 1;
                false
            }
            _ if class_depth > 0 => false,
            '+' if after_quantifier => return true,
            // `?` after a quantifier makes it lazy, after `(` opens a group.
            '?' if after_quantifier || previous == '(' => false,
            '*' | '+' | '?' | '}' => true,
            _ => false,
        };
        after_quantifier = quantifier;
        previous = ch;
    }
    false
}

/// Writes every `\G` as `(?:\G|(?!))`, which matches at the same places.
/// `fancy-regex` gives up the whole search when a `\G` that starts a
/// lookbehind fails at the first position it tries, so `(?<=\G.{4})` found
/// nothing after its first match; the alternative keeps it from doing so.
fn guard_continue(pattern: &str) -> String {
    if !pattern.contains("\\G") {
        return pattern.to_owned();
    }
    let mut out = String::with_capacity(pattern.len() + 16);
    let mut class_depth = 0usize;
    let mut chars = pattern.chars();
    while let Some(ch) = chars.next() {
        match ch {
            '\\' => match chars.next() {
                Some('G') if class_depth == 0 => out.push_str("(?:\\G|(?!))"),
                Some(next) => {
                    out.push('\\');
                    out.push(next);
                }
                None => out.push('\\'),
            },
            '[' => {
                class_depth += 1;
                out.push(ch);
            }
            ']' if class_depth > 0 => {
                class_depth -= 1;
                out.push(ch);
            }
            _ => out.push(ch),
        }
    }
    out
}

fn linear(regex: regex::Regex) -> Engine {
    let counted = counted::Search::for_pattern(regex.as_str());
    Engine::Linear(regex, counted)
}

fn compile(pattern: &str) -> Result<Engine, PatternError> {
    // The `regex` crate reads `a++` as `(?:a+)+`; in Lina it is possessive.
    if has_possessive(pattern) {
        return backtracking(pattern)
            .map(Engine::Backtracking)
            .map_err(|error| PatternError(error.to_string()));
    }
    match regex::Regex::new(pattern) {
        Ok(regex) => Ok(linear(regex)),
        // Only a pattern the linear engine cannot parse may need the
        // backtracking one; one that is too big stays an error.
        Err(error @ regex::Error::Syntax(_)) => backtracking(pattern)
            .map(Engine::Backtracking)
            .map_err(|_| PatternError(error.to_string())),
        Err(error) => Err(PatternError(error.to_string())),
    }
}

impl Pattern {
    /// Compiles a pattern in the `regex` crate's syntax, extended with the
    /// constructs that need backtracking.
    pub fn new(pattern: &str) -> Result<Pattern, PatternError> {
        Ok(Pattern(Arc::new(Inner {
            pattern: pattern.into(),
            engine: compile(pattern)?,
            whole: OnceLock::new(),
            skip_start: OnceLock::new(),
        })))
    }

    /// A pattern that matches `text` literally.
    /// Fails only when the text is too long to compile.
    pub fn literal(text: &str) -> Result<Pattern, PatternError> {
        Pattern::new(&regex::escape(text))
    }

    /// The pattern as given to [`Pattern::new`].
    pub fn as_str(&self) -> &str {
        &self.0.pattern
    }

    /// Whether the pattern runs on the backtracking engine.
    pub fn is_backtracking(&self) -> bool {
        matches!(self.0.engine, Engine::Backtracking(_))
    }

    /// Whether the pattern matches somewhere in `text`.
    pub fn is_match(&self, text: &str) -> Result<bool, MatchLimit> {
        match &self.0.engine {
            Engine::Linear(regex, counted) => {
                if let Some(search) = counted
                    && let Some(found) = search.find(regex, text, 0, true)?
                {
                    return Ok(found.is_some());
                }
                Ok(regex.is_match(text))
            }
            Engine::Backtracking(regex) => {
                Ok(backtracking_search(regex, text, 0, false)?.is_some())
            }
        }
    }

    /// The groups of a match of the whole of `text`.
    pub fn whole_match(&self, text: &str) -> Result<Option<Captures>, MatchLimit> {
        let whole = self.0.whole.get_or_init(|| {
            let anchored = format!("^(?:{})\\z", self.as_str());
            match &self.0.engine {
                Engine::Linear(..) => regex::Regex::new(&anchored).ok().map(linear),
                Engine::Backtracking(_) => backtracking(&anchored).ok().map(Engine::Backtracking),
            }
        });
        match whole {
            Some(engine) => search(engine, text, 0, true),
            // Too big once anchored: test the first match instead.
            None => Ok(self
                .matches(text)
                .next()
                .transpose()?
                .filter(|found| found.start() == 0 && found.end() == text.len())),
        }
    }

    /// Successive matches in `text` and their groups.
    pub fn matches<'p, 't>(&'p self, text: &'t str) -> Matches<'p, 't> {
        self.iter(text, true)
    }

    /// As [`Pattern::matches`], reporting only where each match is.
    pub fn find_iter<'p, 't>(&'p self, text: &'t str) -> Matches<'p, 't> {
        self.iter(text, false)
    }

    fn iter<'p, 't>(&'p self, text: &'t str, groups: bool) -> Matches<'p, 't> {
        Matches {
            pattern: self,
            text,
            from: 0,
            last_end: 0,
            groups,
            done: false,
        }
    }

    fn skip_start(&self) -> Option<&fancy_regex::Regex> {
        self.0
            .skip_start
            .get_or_init(|| backtracking(&format!("(?!\\G)(?:{})", self.as_str())).ok())
            .as_ref()
    }
}

/// Searches from `from`; `\G` matches at `from`.
fn search(
    engine: &Engine,
    text: &str,
    from: usize,
    groups: bool,
) -> Result<Option<Captures>, MatchLimit> {
    match engine {
        Engine::Linear(regex, counted) => {
            let from = if let Some(search) = counted
                && let Some(found) = search.find(regex, text, from, false)?
            {
                let Some(whole) = found else { return Ok(None) };
                if !groups || regex.captures_len() == 1 {
                    return Ok(Some(Captures {
                        whole,
                        groups: Vec::new(),
                    }));
                }
                // The DFA located the match. Only extract groups at that
                // position, with the original haystack for assertions.
                whole.0
            } else {
                from
            };
            if groups {
                Ok(regex.captures_at(text, from).map(|found| {
                    let mut spans = found
                        .iter()
                        .map(|group| group.map(|m| (m.start(), m.end())));
                    let whole = spans.next().flatten().unwrap_or((from, from));
                    Captures {
                        whole,
                        groups: spans.collect(),
                    }
                }))
            } else {
                Ok(regex.find_at(text, from).map(|found| Captures {
                    whole: (found.start(), found.end()),
                    groups: Vec::new(),
                }))
            }
        }
        Engine::Backtracking(regex) => backtracking_search(regex, text, from, groups),
    }
}

fn backtracking_search(
    regex: &fancy_regex::Regex,
    text: &str,
    from: usize,
    groups: bool,
) -> Result<Option<Captures>, MatchLimit> {
    // Use one engine search for the entire input. Restarting at each
    // character would reset the backtracking budget and the `\G` anchor.
    #[cfg(panic = "unwind")]
    if crate::walk::watched() {
        return watched::search(regex, text, from, groups);
    }
    backtracking_at(
        regex,
        fancy_regex::RegexInput::new(text).from_pos(from),
        groups,
    )
}

fn backtracking_at<'t, S: fancy_regex::Input<Match<'t> = fancy_regex::Match<'t>> + ?Sized>(
    regex: &fancy_regex::Regex,
    input: fancy_regex::RegexInput<'t, S>,
    groups: bool,
) -> Result<Option<Captures>, MatchLimit> {
    if groups {
        let from = input.start();
        let found = regex.captures_input(input).map_err(|_| MatchLimit)?;
        Ok(found.map(|found| {
            let mut spans = found
                .iter()
                .map(|group| group.map(|m| (m.start(), m.end())));
            let whole = spans.next().flatten().unwrap_or((from, from));
            Captures {
                whole,
                groups: spans.collect(),
            }
        }))
    } else {
        let found = regex.find_input(input).map_err(|_| MatchLimit)?;
        Ok(found.map(|found| Captures {
            whole: (found.start(), found.end()),
            groups: Vec::new(),
        }))
    }
}

impl fmt::Debug for Pattern {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "Pattern({:?})", self.as_str())
    }
}

/// Where a match and its groups are, as byte offsets.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Captures {
    whole: (usize, usize),
    /// Groups 1 and up; `None` for a group that did not take part.
    groups: Vec<Option<(usize, usize)>>,
}

impl Captures {
    pub fn start(&self) -> usize {
        self.whole.0
    }

    pub fn end(&self) -> usize {
        self.whole.1
    }

    /// Group `index`; 0 is the whole match.
    pub fn get(&self, index: usize) -> Option<(usize, usize)> {
        match index {
            0 => Some(self.whole),
            _ => self.groups.get(index - 1).copied().flatten(),
        }
    }

    /// The number of groups, counting the whole match.
    pub fn len(&self) -> usize {
        self.groups.len() + 1
    }

    pub fn is_empty(&self) -> bool {
        false
    }

    /// Every group, the whole match first.
    pub fn iter(&self) -> impl Iterator<Item = Option<(usize, usize)>> + '_ {
        std::iter::once(Some(self.whole)).chain(self.groups.iter().copied())
    }
}

/// The matches of [`Pattern::matches`]. A search that exceeds the
/// backtracking limit yields one error and ends the iteration.
pub struct Matches<'p, 't> {
    pattern: &'p Pattern,
    text: &'t str,
    /// Where the next search starts.
    from: usize,
    /// Where the previous match ended (`\G`).
    last_end: usize,
    groups: bool,
    done: bool,
}

impl Iterator for Matches<'_, '_> {
    type Item = Result<Captures, MatchLimit>;

    fn next(&mut self) -> Option<Self::Item> {
        if self.done || self.from > self.text.len() {
            return None;
        }
        let found = if self.from == self.last_end || !self.pattern.as_str().contains("\\G") {
            search(&self.pattern.0.engine, self.text, self.from, self.groups)
        } else {
            match &self.pattern.0.engine {
                // No `\G`: searching from the next character is the same.
                Engine::Linear(..) => {
                    search(&self.pattern.0.engine, self.text, self.from, self.groups)
                }
                // After an empty match, the search goes on from the next
                // character while `\G` stays where the match was.
                Engine::Backtracking(regex) => match self.pattern.skip_start() {
                    Some(skip) => backtracking_search(skip, self.text, self.last_end, self.groups),
                    None => backtracking_search(regex, self.text, self.from, self.groups),
                },
            }
        };
        match found {
            Err(limit) => {
                self.done = true;
                Some(Err(limit))
            }
            Ok(None) => {
                self.done = true;
                None
            }
            Ok(Some(found)) => {
                let (start, end) = found.whole;
                self.last_end = end;
                self.from = if start == end {
                    end + self.text[end..].chars().next().map_or(1, char::len_utf8)
                } else {
                    end
                };
                Some(Ok(found))
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn spans(pattern: &str, text: &str) -> Vec<(usize, usize)> {
        Pattern::new(pattern)
            .unwrap()
            .find_iter(text)
            .map(|found| {
                let found = found.unwrap();
                (found.start(), found.end())
            })
            .collect()
    }

    #[test]
    fn picks_the_engine() {
        assert!(!Pattern::new("a+b").unwrap().is_backtracking());
        assert!(Pattern::new(r"(a)\1").unwrap().is_backtracking());
        assert!(Pattern::new(r"(?<=a)b").unwrap().is_backtracking());
        assert!(Pattern::new(r"\Ga").unwrap().is_backtracking());
        assert!(Pattern::new("(").is_err());
    }

    #[test]
    fn finds_successive_matches() {
        // An empty match right after a non-empty one counts.
        assert_eq!(spans("a*", "aab"), vec![(0, 2), (2, 2), (3, 3)]);
        assert_eq!(spans("(?=a)a*", "aab"), vec![(0, 2)]);
        // `\G` is where the previous match ended, also after an empty one.
        assert_eq!(
            spans(r"(?<=\G.{2})", "abcdef"),
            vec![(2, 2), (4, 4), (6, 6)]
        );
        assert_eq!(spans(r"\Ga", "aaba"), vec![(0, 1), (1, 2)]);
    }

    #[test]
    fn possessive_quantifiers_backtrack() {
        assert!(has_possessive("a++"));
        assert!(has_possessive("a*+b"));
        assert!(has_possessive("a{2,3}+"));
        assert!(!has_possessive("a+?b+"));
        assert!(!has_possessive(r"(?:a)+\++[+]+"));
        let pattern = Pattern::new("a++a").unwrap();
        assert!(pattern.is_backtracking());
        assert_eq!(pattern.whole_match("aaa"), Ok(None));
    }

    #[test]
    fn guards_continue_outside_classes() {
        assert_eq!(guard_continue(r"(?<=\G.{4})"), r"(?<=(?:\G|(?!)).{4})");
        assert_eq!(guard_continue(r"[\G]\\G"), r"[\G]\\G");
    }

    #[test]
    fn whole_matches() {
        let pattern = Pattern::new(r"(ab)\1").unwrap();
        assert!(pattern.whole_match("abab").unwrap().is_some());
        assert!(pattern.whole_match("ababx").unwrap().is_none());
    }

    #[test]
    fn watched_searches_keep_the_same_offsets_groups_and_assertions() {
        let input = format!(
            "{}abc!{}aa!{}",
            "z".repeat(4200),
            "١".repeat(110),
            "a".repeat(4300)
        );
        for pattern in [
            r"(?<=ab)(c)(?=!)",
            r"(?=abc)|(?<=aa)!",
            r"\A(z+)(?=abc)",
            r"(?<=\G.{4000})",
            r"(?:z{100,}|a{111,})!",
            r"(?:z{123}|z{104})b",
            r"[0-9]{3000}",
            r"(\d{100,})(a+)",
            r"(?m)^[za]{100,}",
            r"z{100,}?|a{110,}",
            r"(?:z{120})?\z",
            r"z{100}abc|a{100}!",
        ] {
            let regex = Pattern::new(pattern).unwrap();
            let expected = regex
                .matches(&input)
                .collect::<Result<Vec<_>, _>>()
                .unwrap();
            let expected_whole = regex.whole_match(&input).unwrap();
            let _scope = crate::DropScope::enter(
                None,
                Some(Arc::new(std::sync::atomic::AtomicBool::new(false))),
            );
            let actual = regex
                .matches(&input)
                .collect::<Result<Vec<_>, _>>()
                .unwrap();
            assert_eq!(actual, expected, "{pattern}");
            assert_eq!(
                regex.is_match(&input).unwrap(),
                !expected.is_empty(),
                "{pattern}"
            );
            assert_eq!(
                regex.whole_match(&input).unwrap(),
                expected_whole,
                "{pattern}"
            );
            let offsets: Vec<_> = regex.find_iter(&input).map(|m| m.unwrap().whole).collect();
            assert_eq!(
                offsets,
                expected.iter().map(|m| m.whole).collect::<Vec<_>>(),
                "{pattern}"
            );
        }
    }

    #[test]
    fn backtracking_respects_group_boundaries() {
        // A successful lookahead commits to its first match. Later
        // backreferences cannot change the path it took.
        let look = Pattern::new(r"(?=x|(x))\1x").unwrap();
        assert!(!look.is_match("xx").unwrap());
        // Flags inside one group do not affect what follows the group.
        let flags = Pattern::new(r"(?=a)(a(?i)b)c").unwrap();
        assert!(!flags.is_match("aBC").unwrap());
        assert!(flags.is_match("aBc").unwrap());
    }

    #[test]
    fn watching_a_search_does_not_restart_the_backtracking_budget() {
        // Each candidate position fits in the budget on its own. Searching
        // all of them exceeds it before the end of the fifth run.
        let pattern = Pattern::new(r"(?=(a*)\1b)").unwrap();
        let text = ("a".repeat(1024) + "c").repeat(5);
        assert_eq!(pattern.is_match(&text), Err(MatchLimit));
        let _scope = crate::DropScope::enter(
            None,
            Some(Arc::new(std::sync::atomic::AtomicBool::new(false))),
        );
        assert_eq!(pattern.is_match(&text), Err(MatchLimit));
        assert_eq!(pattern.matches(&text).next(), Some(Err(MatchLimit)));
    }

    #[test]
    fn stops_catastrophic_backtracking() {
        let pattern = Pattern::new(r"(x+)(x+x+)+\1y").unwrap();
        let text = "x".repeat(64);
        let started = std::time::Instant::now();
        assert_eq!(pattern.is_match(&text), Err(MatchLimit));
        assert!(started.elapsed() < std::time::Duration::from_secs(5));
    }
}
