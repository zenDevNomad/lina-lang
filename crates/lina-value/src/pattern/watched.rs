//! Poll the run watch when the backtracking VM reads its input. Delegated
//! searches in `regex-automata` can still run to completion between polls.

use std::cell::Cell;
use std::panic::{catch_unwind, resume_unwind};

use fancy_regex::{Input, Match, Regex, RegexInput};

use super::{Captures, MatchLimit, backtracking_at};

struct Interrupted;

pub(super) fn search(
    regex: &Regex,
    text: &str,
    from: usize,
    groups: bool,
) -> Result<Option<Captures>, MatchLimit> {
    let result = catch_unwind(|| {
        let input = Watched {
            text,
            reads: Cell::new(0),
        };
        backtracking_at(regex, RegexInput::new(&input).from_pos(from), groups)
    });
    match result {
        Ok(found) => found,
        Err(payload) if payload.is::<Interrupted>() => Err(MatchLimit),
        Err(payload) => resume_unwind(payload),
    }
}

struct Watched<'a> {
    text: &'a str,
    reads: Cell<u8>,
}

impl Input for Watched<'_> {
    type Match<'t>
        = Match<'t>
    where
        Self: 't;

    fn as_bytes(&self) -> &[u8] {
        let reads = self.reads.get();
        self.reads.set(reads.wrapping_add(1));
        if reads.is_multiple_of(32) && crate::walk::walk_must_stop() {
            // Input has no fallible methods. Stop only this VM invocation,
            // without calling the host's panic hook. The run observes the
            // stopped walk as LR011. Only built on unwinding targets.
            resume_unwind(Box::new(Interrupted));
        }
        self.text.as_bytes()
    }

    fn len(&self) -> usize {
        self.text.len()
    }

    fn is_char_boundary(&self, ix: usize) -> bool {
        self.text.is_char_boundary(ix)
    }

    fn is_ascii(&self) -> bool {
        self.text.is_ascii()
    }

    fn prev_codepoint_ix(&self, i: usize) -> usize {
        self.text.prev_codepoint_ix(i)
    }

    fn make_match<'t>(&'t self, start: usize, end: usize) -> Match<'t> {
        self.text.make_match(start, end)
    }

    fn advance_position(&self, i: usize) -> usize {
        self.text.advance_position(i)
    }
}
