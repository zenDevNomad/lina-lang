//! `pluralize` and `singularize`.
//!
//! Only the last word of the text changes: the letters at its end, after
//! any trailing whitespace is set aside, and starting at a capital letter
//! that follows a small one (`salesPerson` inflects `Person`). A word that
//! is an uncountable noun stays as it is, an irregular noun is looked up as
//! a whole word, and otherwise the first suffix rule whose pattern matches
//! the end of the word rewrites it. The result takes the word's case: all
//! capitals stay all capitals (`CHILD` gives `CHILDREN`), a capital first
//! letter stays capital. Patterns match ASCII letters in either case and
//! other letters exactly.

use std::sync::OnceLock;

use regex::Regex;

/// Nouns with no separate plural form.
const UNCOUNTABLE: &[&str] = &[
    "equipment",
    "information",
    "rice",
    "money",
    "species",
    "series",
    "fish",
    "sheep",
    "deer",
    "aircraft",
    "news",
];

/// `(singular, plural)` pairs, matched as whole words.
const IRREGULAR: &[(&str, &str)] = &[
    ("person", "people"),
    ("man", "men"),
    ("woman", "women"),
    ("child", "children"),
    ("tooth", "teeth"),
    ("foot", "feet"),
    ("goose", "geese"),
    ("die", "dice"),
    ("quiz", "quizzes"),
    ("mouse", "mice"),
    ("louse", "lice"),
    ("ox", "oxen"),
    ("criterion", "criteria"),
    ("phenomenon", "phenomena"),
    ("leaf", "leaves"),
    ("loaf", "loaves"),
    ("thief", "thieves"),
    ("cookie", "cookies"),
    ("movie", "movies"),
    ("pie", "pies"),
    ("tie", "ties"),
    ("lie", "lies"),
    ("axis", "axes"),
];

/// Suffix rules for plurals, most specific first; each matches the end of
/// the word.
const PLURAL: &[(&str, &str)] = &[
    ("(matr|append)ix", "${1}ices"),
    ("(ind|vert)ex", "${1}ices"),
    ("(x|ch|ss|sh|zz)", "${1}es"),
    ("([^aeiouy]|qu)y", "${1}ies"),
    ("(kni|wi|li)fe", "${1}ves"),
    ("(wol|hal|cal|el|shel|sel|dwar|scar|whar)f", "${1}ves"),
    ("sis", "ses"),
    ("(dat|medi|bacteri|curricul|memorand|strat)um", "${1}a"),
    ("(buffal|tomat|potat|volcan|her|ech|torped|vet)o", "${1}oes"),
    ("(bu|len|alia|statu|campu|censu|bonu|viru)s", "${1}ses"),
    ("(octop|alumn|fung|cact|radi|stimul)us", "${1}i"),
    ("s", "s"),
    ("", "s"),
];

/// Suffix rules for singulars, most specific first; each matches the end
/// of the word.
const SINGULAR: &[(&str, &str)] = &[
    ("(matr|append)ices", "${1}ix"),
    ("(vert|ind)ices", "${1}ex"),
    ("(bu|len|alia|statu|campu|censu|bonu|viru)s(es)?", "${1}s"),
    ("(octop|alumn|fung|cact|radi|stimul)i", "${1}us"),
    ("(cri|analy|diagno|parenthe|progno|synop|the)ses", "${1}sis"),
    ("(shoe|toe|canoe)s", "${1}"),
    ("(buffal|tomat|potat|volcan|her|ech|torped|vet)oes", "${1}o"),
    ("(x|ch|ss|sh|zz)es", "${1}"),
    ("([^aeiouy]|qu)ies", "${1}y"),
    ("(kni|wi|li)ves", "${1}fe"),
    ("(wol|hal|cal|el|shel|sel|dwar|scar|whar)ves", "${1}f"),
    ("(dat|medi|bacteri|curricul|memorand|strat)a", "${1}um"),
    ("(ss)", "${1}"),
    ("s", ""),
];

struct Rule {
    regex: Regex,
    replacement: String,
}

struct Rules {
    plural: Vec<Rule>,
    singular: Vec<Rule>,
}

fn rules() -> &'static Rules {
    static RULES: OnceLock<Rules> = OnceLock::new();
    RULES.get_or_init(|| {
        let build = |table: &[(&str, &str)]| {
            table
                .iter()
                .filter_map(|(pattern, replacement)| rule(pattern, replacement))
                .collect()
        };
        Rules {
            plural: build(PLURAL),
            singular: build(SINGULAR),
        }
    })
}

/// Compiles a table entry, anchored at the end of the word; the tables are
/// constants, so the tests check that every entry compiles.
fn rule(pattern: &str, replacement: &str) -> Option<Rule> {
    Some(Rule {
        regex: Regex::new(&format!("(?:{})\\z", ascii_case_insensitive(pattern))).ok()?,
        replacement: replacement.to_owned(),
    })
}

/// Rewrites ASCII letters as two-case classes, so that patterns match
/// either case of ASCII letters only (the regex crate's `(?i)` would also
/// fold `ſ` to `s`).
fn ascii_case_insensitive(pattern: &str) -> String {
    let mut out = String::with_capacity(pattern.len() * 3);
    let mut in_class = false;
    let mut chars = pattern.chars();
    while let Some(ch) = chars.next() {
        match ch {
            '\\' => {
                out.push(ch);
                if let Some(next) = chars.next() {
                    out.push(next);
                }
            }
            '[' if !in_class => {
                in_class = true;
                out.push(ch);
            }
            ']' if in_class => {
                in_class = false;
                out.push(ch);
            }
            _ if ch.is_ascii_alphabetic() => {
                let (lower, upper) = (ch.to_ascii_lowercase(), ch.to_ascii_uppercase());
                if in_class {
                    out.push(lower);
                    out.push(upper);
                } else {
                    out.push('[');
                    out.push(lower);
                    out.push(upper);
                    out.push(']');
                }
            }
            _ => out.push(ch),
        }
    }
    out
}

pub(super) fn pluralize(text: &str) -> String {
    inflect(text, &rules().plural, true)
}

pub(super) fn singularize(text: &str) -> String {
    inflect(text, &rules().singular, false)
}

/// Inflects the last word of `text`, keeping what comes before and after.
fn inflect(text: &str, rules: &[Rule], plural: bool) -> String {
    let body = text.trim_end_matches(super::unicode::is_whitespace);
    let tail = &text[body.len()..];
    let start = last_word_start(body);
    let (prefix, word) = body.split_at(start);
    if word.is_empty() || is_uncountable(word) {
        return text.to_owned();
    }
    let inflected = match irregular(word, plural) {
        Some(form) => form,
        None => match apply(rules, word) {
            // A word the rules reduce to nothing is kept (`s`).
            Some(result) if !result.is_empty() => result,
            _ => return text.to_owned(),
        },
    };
    format!("{prefix}{}{tail}", with_case_of(word, &inflected))
}

/// Where the last word of `text` starts: the letters at its end, from a
/// capital letter that follows a small one.
fn last_word_start(text: &str) -> usize {
    let mut start = text.len();
    let mut after: Option<char> = None;
    for (index, ch) in text.char_indices().rev() {
        if is_combining_mark(ch) {
            start = index;
            continue;
        }
        if !ch.is_alphabetic() {
            break;
        }
        // `salesPerson`: `P` starts the word when a small letter is before.
        if ch.is_lowercase() && after.is_some_and(char::is_uppercase) {
            break;
        }
        start = index;
        after = Some(ch);
    }
    start
}

/// A combining diacritical mark, which belongs to the letter before it.
fn is_combining_mark(ch: char) -> bool {
    matches!(
        ch,
        '\u{300}'..='\u{36F}'
            | '\u{1AB0}'..='\u{1AFF}'
            | '\u{1DC0}'..='\u{1DFF}'
            | '\u{20D0}'..='\u{20FF}'
            | '\u{FE20}'..='\u{FE2F}'
    )
}

fn is_uncountable(word: &str) -> bool {
    UNCOUNTABLE
        .iter()
        .any(|noun| noun.eq_ignore_ascii_case(word))
}

/// The other form of an irregular noun, in lower case.
fn irregular(word: &str, plural: bool) -> Option<String> {
    IRREGULAR.iter().find_map(|(singular, plural_form)| {
        let (from, to) = if plural {
            (singular, plural_form)
        } else {
            (plural_form, singular)
        };
        from.eq_ignore_ascii_case(word).then(|| (*to).to_owned())
    })
}

/// Applies the first rule that matches the end of the word.
fn apply(rules: &[Rule], word: &str) -> Option<String> {
    rules.iter().find_map(|rule| {
        rule.regex.is_match(word).then(|| {
            rule.regex
                .replace(word, rule.replacement.as_str())
                .into_owned()
        })
    })
}

/// `inflected` in the case of `word`: all capitals when the word has
/// capitals and no small letters, a capital first letter when the word
/// starts with one, and as the rules give it otherwise.
fn with_case_of(word: &str, inflected: &str) -> String {
    let has_upper = word.chars().any(char::is_uppercase);
    let has_lower = word.chars().any(char::is_lowercase);
    if has_upper && !has_lower && word.chars().count() > 1 {
        return inflected.to_uppercase();
    }
    let mut chars = inflected.chars();
    match (word.chars().next(), chars.next()) {
        (Some(first), Some(own)) if first.is_uppercase() && own.is_lowercase() => {
            let mut out: String = own.to_uppercase().collect();
            out.push_str(chars.as_str());
            out
        }
        _ => inflected.to_owned(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_pattern_compiles() {
        let rules = rules();
        assert_eq!(rules.plural.len(), PLURAL.len());
        assert_eq!(rules.singular.len(), SINGULAR.len());
    }

    #[test]
    fn folds_ascii_only() {
        assert_eq!(ascii_case_insensitive("(?:a[^f])"), "(?:[aA][^fF])");
        assert_eq!(pluralize("ſ"), "ſs");
    }

    #[test]
    fn plurals() {
        let cases = [
            ("person", "people"),
            ("CHILD", "CHILDREN"),
            ("Child", "Children"),
            ("salesPerson", "salesPeople"),
            ("human", "humans"),
            ("woman", "women"),
            ("cow", "cows"),
            ("police", "polices"),
            ("ox", "oxen"),
            ("box", "boxes"),
            ("matrix paper", "matrix papers"),
            ("matrix", "matrices"),
            ("index", "indices"),
            ("city", "cities"),
            ("day", "days"),
            ("knife", "knives"),
            ("leaf", "leaves"),
            ("half", "halves"),
            ("golf", "golfs"),
            ("analysis", "analyses"),
            ("datum", "data"),
            ("tomato", "tomatoes"),
            ("potato", "potatoes"),
            ("photo", "photos"),
            ("bus", "buses"),
            ("octopus", "octopi"),
            ("INVOICE", "INVOICES"),
            ("NEWS", "NEWS"),
            ("Fish", "Fish"),
            ("the fish", "the fish"),
            ("order_item", "order_items"),
            ("", ""),
            (" ", " "),
            ("cat\n", "cats\n"),
            ("box\r\n", "boxes\r\n"),
            ("42", "42"),
            ("cafe\u{301}", "cafe\u{301}s"),
        ];
        for (word, plural) in cases {
            assert_eq!(pluralize(word), plural, "{word:?}");
        }
    }

    #[test]
    fn singulars() {
        let cases = [
            ("people", "person"),
            ("CHILDREN", "CHILD"),
            ("bus", "bus"),
            ("buses", "bus"),
            ("status", "status"),
            ("taxes", "tax"),
            ("axes", "axis"),
            ("criteria", "criterion"),
            ("analyses", "analysis"),
            ("autoanalyses", "autoanalysis"),
            ("crises", "crisis"),
            ("bases", "base"),
            ("databases", "database"),
            ("quotas", "quota"),
            ("data", "datum"),
            ("police", "police"),
            ("natives", "native"),
            ("drives", "drive"),
            ("wolves", "wolf"),
            ("knives", "knife"),
            ("valves", "valve"),
            ("curves", "curve"),
            ("movies", "movie"),
            ("cookies", "cookie"),
            ("cities", "city"),
            ("class", "class"),
            ("s", "s"),
            (" s", " s"),
            ("a s", "a s"),
            ("cats\n", "cat\n"),
            ("ORDERS", "ORDER"),
        ];
        for (word, singular) in cases {
            assert_eq!(singularize(word), singular, "{word:?}");
        }
    }
}
