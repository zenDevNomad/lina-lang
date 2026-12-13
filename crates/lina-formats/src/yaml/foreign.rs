//! Characters Lina accepts where `granit-parser` does not.
//!
//! Lina reads control characters (C0 except tab and line breaks, DEL,
//! C1 except NEL, U+FFFE, U+FFFF) inside quoted scalars, block scalars and
//! comments, and a byte order mark anywhere but at the start of a token
//! line; only plain scalars reject the control characters. `granit-parser`
//! rejects all of them. Before parsing, each such character is replaced by
//! a private-use character that occurs nowhere in the input (not even as an
//! escape), and scalar texts are mapped back afterwards. Every replacement
//! is one character for one character, so error columns stay right.

use std::borrow::Cow;
use std::collections::HashMap;

use crate::error::Result;
use crate::watch::{Progress, char_floor};

const PRIVATE_USE: std::ops::Range<u32> = 0xE000..0xF900;

/// Whether `ch` needs a stand-in for `granit-parser`.
fn is_foreign(ch: char) -> bool {
    matches!(ch,
        '\u{0}'..='\u{8}'
            | '\u{b}'
            | '\u{c}'
            | '\u{e}'..='\u{1f}'
            | '\u{7f}'..='\u{84}'
            | '\u{86}'..='\u{9f}'
            | '\u{feff}'
            | '\u{fffe}'
            | '\u{ffff}')
}

/// Whether `ch` is rejected in a plain scalar.
pub(crate) fn rejected_in_plain(text: &str) -> bool {
    text.chars().any(|ch| is_foreign(ch) && ch != '\u{feff}')
}

/// The stand-ins used for one input.
pub(crate) struct Substitution {
    originals: HashMap<char, char>,
}

impl Substitution {
    /// Replaces the stand-ins in a scalar's text by the original characters.
    pub(crate) fn restore<'a>(&self, text: &'a str) -> Cow<'a, str> {
        if !text.chars().any(|ch| self.originals.contains_key(&ch)) {
            return Cow::Borrowed(text);
        }
        Cow::Owned(
            text.chars()
                .map(|ch| self.originals.get(&ch).copied().unwrap_or(ch))
                .collect(),
        )
    }
}

/// Whether `text` has a character that needs a stand-in, looked for 64
/// KiB at a time with the watch called in between. Bytes that start no
/// such character are passed over without decoding.
fn has_foreign(text: &str, progress: &Progress) -> Result<bool> {
    let bytes = text.as_bytes();
    let mut start = 0;
    while start < bytes.len() {
        let end = char_floor(bytes, start + 64 * 1024).max(start + 1);
        let window = &bytes[start..end];
        let candidate = window.iter().any(|byte| {
            (*byte < 0x20 && !matches!(byte, b'\t' | b'\n' | b'\r'))
                || matches!(byte, 0x7F | 0xC2 | 0xEF)
        });
        if candidate && text[start..end].chars().any(is_foreign) {
            return Ok(true);
        }
        start = end;
        progress.check(start)?;
    }
    Ok(false)
}

/// The input to parse, with stand-ins where needed.
pub(crate) fn prepare<'t>(
    text: &'t str,
    progress: &Progress,
) -> Result<(Cow<'t, str>, Option<Substitution>)> {
    if !has_foreign(text, progress)? {
        return Ok((Cow::Borrowed(text), None));
    }
    Ok(substitute(text))
}

/// The input with a private-use stand-in for each character that needs
/// one.
fn substitute(text: &str) -> (Cow<'_, str>, Option<Substitution>) {
    let size = (PRIVATE_USE.end - PRIVATE_USE.start) as usize;
    let mut used = vec![false; size];
    let mut mark = |code: u32| {
        if PRIVATE_USE.contains(&code)
            && let Some(slot) = used.get_mut((code - PRIVATE_USE.start) as usize)
        {
            *slot = true;
        }
    };
    let mut chars = text.char_indices().peekable();
    while let Some((index, ch)) = chars.next() {
        mark(u32::from(ch));
        // `\uXXXX` and `\UXXXXXXXX` escapes can produce private-use
        // characters too.
        if ch == '\\' {
            let rest = text.get(index + 1..).unwrap_or("");
            let digits = match rest.as_bytes().first() {
                Some(b'u') => rest.get(1..5),
                Some(b'U') => rest.get(1..9),
                _ => None,
            };
            if let Some(code) = digits.and_then(|digits| u32::from_str_radix(digits, 16).ok()) {
                mark(code);
            }
            chars.next_if(|(_, next)| *next == '\\');
        }
    }
    let mut free = used
        .iter()
        .enumerate()
        .filter(|(_, used)| !**used)
        .filter_map(|(offset, _)| char::from_u32(PRIVATE_USE.start + offset as u32));
    let mut stand_ins: HashMap<char, char> = HashMap::new();
    let mut out = String::with_capacity(text.len() + 16);
    for ch in text.chars() {
        if !is_foreign(ch) {
            out.push(ch);
            continue;
        }
        let stand_in = match stand_ins.get(&ch) {
            Some(stand_in) => *stand_in,
            None => match free.next() {
                Some(stand_in) => {
                    stand_ins.insert(ch, stand_in);
                    stand_in
                }
                // No private-use character left: let the parser report it.
                None => return (Cow::Borrowed(text), None),
            },
        };
        out.push(stand_in);
    }
    let originals = stand_ins
        .into_iter()
        .map(|(original, stand_in)| (stand_in, original))
        .collect();
    (Cow::Owned(out), Some(Substitution { originals }))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn substitutes_and_restores() {
        let progress = Progress::default();
        let (text, substitution) =
            prepare("a: \"x\u{1}y\" # \u{feff}\nb: '\u{e000}'\n", &progress).unwrap();
        let substitution = substitution.unwrap();
        assert!(!text.contains('\u{1}'));
        assert_eq!(
            text.chars().count(),
            substitution.restore(&text).chars().count()
        );
        let restored = substitution.restore(&text);
        assert_eq!(restored, "a: \"x\u{1}y\" # \u{feff}\nb: '\u{e000}'\n");
        assert!(prepare("plain", &progress).unwrap().1.is_none());
    }
}
