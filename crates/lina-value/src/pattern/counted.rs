//! A large counted repetition can visit thousands of NFA states per
//! byte. Use the same engine as `regex`, stepping its lazy DFA directly
//! to check the run deadline without slicing the input at chunk boundaries.

use std::sync::{Arc, OnceLock};

use regex_automata::{
    Anchored, Input,
    hybrid::{dfa::DFA, regex::Regex},
};

use super::MatchLimit;

#[derive(Default)]
pub(super) struct Search(OnceLock<Option<Regex>>);

type Span = (usize, usize);

impl Search {
    pub(super) fn for_pattern(pattern: &str) -> Option<Arc<Self>> {
        // Only counts of at least three digits warrant a separate
        // automaton. It is built lazily, only in a watched run.
        (pattern.contains('{')
            && pattern
                .as_bytes()
                .windows(4)
                .any(|w| matches!(w[0], b'{' | b',') && w[1..].iter().all(u8::is_ascii_digit)))
        .then(Arc::default)
    }

    /// The outer option indicates whether the lazy DFA supports this
    /// search. The inner option is the result, including a definite miss.
    pub(super) fn find(
        &self,
        original: &regex::Regex,
        text: &str,
        from: usize,
        existence_only: bool,
    ) -> Result<Option<Option<Span>>, MatchLimit> {
        if text.len().saturating_sub(from) < 4096 || !crate::walk::watched() {
            return Ok(None);
        }
        let Some(regex) = self.0.get_or_init(|| Regex::new(original.as_str()).ok()) else {
            return Ok(None);
        };
        let input = Input::new(text).span(from..text.len());
        let Some(end) = scan(regex.forward(), &input, false, existence_only)? else {
            return Ok(None);
        };
        let Some(end) = end else {
            return Ok(Some(None));
        };
        if existence_only || end == from {
            return Ok(Some(Some((from, end))));
        }
        let input = input.span(from..end).anchored(Anchored::Yes);
        let start = scan(regex.reverse(), &input, true, false)?.flatten();
        Ok(start.map(|start| Some((start, end))))
    }
}

/// A DFA reports matches one byte late. At the end of the search,
/// transition on the adjacent byte if present, or the end-of-input
/// marker. This preserves word and line boundaries in both directions.
fn scan(
    dfa: &DFA,
    input: &Input<'_>,
    reverse: bool,
    earliest: bool,
) -> Result<Option<Option<usize>>, MatchLimit> {
    let mut cache = dfa.create_cache();
    let state = if reverse {
        dfa.start_state_reverse(&mut cache, input)
    } else {
        dfa.start_state_forward(&mut cache, input)
    };
    let Ok(mut state) = state else {
        return Ok(None);
    };
    let mut found = None;
    for offset in 0..=input.get_span().len() {
        if offset % 128 == 0 && crate::walk::walk_must_stop() {
            return Err(MatchLimit);
        }
        let at = if reverse {
            input.end() - offset
        } else {
            input.start() + offset
        };
        let byte = if reverse { at.checked_sub(1) } else { Some(at) };
        let next = match byte.and_then(|i| input.haystack().get(i)) {
            Some(&byte) => dfa.next_state(&mut cache, state, byte),
            None => dfa.next_eoi_state(&mut cache, state),
        };
        let Ok(next) = next else { return Ok(None) };
        state = next;
        if state.is_match() {
            found = Some(at);
            if earliest {
                break;
            }
        } else if state.is_dead() {
            break;
        } else if state.is_quit() {
            return Ok(None);
        }
    }
    Ok(Some(found))
}
