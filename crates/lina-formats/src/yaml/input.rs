//! The text `granit-parser` reads, watched as it is read.
//!
//! The parser reads a scalar whole in one call, and a long one takes long:
//! [`Watched`] calls the host's watch every 64 KiB of input, also inside a
//! long scalar, and once the watch fails it ends the input there, as an
//! input whose source failed does: the parser finishes the token it is in
//! at once and reports a source error, and the reader fails with the
//! watch's error. Runs shorter than 64 KiB are read by `StrInput` itself,
//! at its speed.

use std::cell::RefCell;
use std::rc::Rc;

use granit_parser::input::{SkipTabs, WhitespaceResult};
use granit_parser::{BorrowedInput, ErrorKind, Input, InputIoError, StrInput};

use crate::error::FormatError;
use crate::watch::{Progress, char_floor};

/// The bytes read between two calls of the watch.
const WATCHED: usize = 64 * 1024;

pub(crate) struct Watched<'a> {
    /// The document, or once the watch failed, nothing.
    input: StrInput<'a>,
    text: &'a str,
    progress: Progress,
    /// Where the watch is called next.
    next: usize,
    /// Where the input ended when the watch failed.
    stopped_at: Option<usize>,
    /// The watch's error, for the reader.
    stop: Rc<RefCell<Option<FormatError>>>,
    /// The source error the parser takes once.
    reported: bool,
}

impl<'a> Watched<'a> {
    pub(crate) fn new(
        text: &'a str,
        progress: Progress,
        stop: Rc<RefCell<Option<FormatError>>>,
    ) -> Watched<'a> {
        Watched {
            input: StrInput::new(text),
            text,
            progress,
            next: WATCHED,
            stopped_at: None,
            stop,
            reported: false,
        }
    }

    fn offset(&self) -> usize {
        self.stopped_at
            .unwrap_or_else(|| self.input.byte_offset().unwrap_or(0))
    }

    /// Calls the watch once the input moved on by 64 KiB; when it fails,
    /// ends the input. Whether the input ended.
    #[inline]
    fn watch(&mut self) -> bool {
        if self.stopped_at.is_some() {
            return true;
        }
        let offset = self.offset();
        if offset < self.next {
            return false;
        }
        self.next = offset.saturating_add(WATCHED);
        match self.progress.check(offset) {
            Ok(()) => false,
            Err(error) => {
                *self.stop.borrow_mut() = Some(error);
                self.stopped_at = Some(offset);
                self.input = StrInput::new("");
                true
            }
        }
    }

    /// The next 64 KiB of the input, when more follows them: a run that
    /// does not end within them is read a window at a time.
    fn window(&self) -> Option<&'a str> {
        if self.stopped_at.is_some() {
            return None;
        }
        let rest = self.text.get(self.offset()..)?;
        if rest.len() <= WATCHED {
            return None;
        }
        rest.get(..char_floor(rest.as_bytes(), WATCHED))
    }

    /// Moves past `window`, a prefix of the rest of the input.
    fn pass(&mut self, window: &str) -> usize {
        let chars = window.chars().count();
        self.input.skip_n(chars);
        chars
    }
}

impl Input for Watched<'_> {
    #[inline]
    fn lookahead(&mut self, count: usize) {
        self.input.lookahead(count);
    }

    #[inline]
    fn buflen(&self) -> usize {
        self.input.buflen()
    }

    #[inline]
    fn bufmaxlen(&self) -> usize {
        self.input.bufmaxlen()
    }

    #[inline]
    fn buf_is_empty(&self) -> bool {
        self.input.buf_is_empty()
    }

    #[inline]
    fn raw_read_ch(&mut self) -> char {
        let ch = self.input.raw_read_ch();
        self.watch();
        ch
    }

    #[inline]
    fn raw_read_non_breakz_ch(&mut self) -> Option<char> {
        let ch = self.input.raw_read_non_breakz_ch();
        self.watch();
        ch
    }

    #[inline]
    fn skip(&mut self) {
        self.input.skip();
        self.watch();
    }

    #[inline]
    fn skip_n(&mut self, count: usize) {
        self.input.skip_n(count);
        self.watch();
    }

    #[inline]
    fn peek(&self) -> char {
        self.input.peek()
    }

    #[inline]
    fn peek_nth(&self, n: usize) -> char {
        self.input.peek_nth(n)
    }

    #[inline]
    fn byte_offset(&self) -> Option<usize> {
        Some(self.offset())
    }

    #[inline]
    fn slice_bytes(&self, start: usize, end: usize) -> Option<&str> {
        match self.stopped_at {
            Some(_) => Some(""),
            None => self.input.slice_bytes(start, end),
        }
    }

    #[inline]
    fn may_contain_comments(&self) -> bool {
        self.input.may_contain_comments()
    }

    fn take_source_error(&mut self) -> Option<ErrorKind> {
        let stopped = self.stopped_at.is_some() && !self.reported;
        self.reported |= stopped;
        stopped.then(|| ErrorKind::InputIo {
            error: InputIoError::from_message("the watch stopped the reader"),
        })
    }

    #[inline]
    fn look_ch(&mut self) -> char {
        self.input.look_ch()
    }

    #[inline]
    fn next_char_is(&self, c: char) -> bool {
        self.input.next_char_is(c)
    }

    #[inline]
    fn nth_char_is(&self, n: usize, c: char) -> bool {
        self.input.nth_char_is(n, c)
    }

    #[inline]
    fn next_2_are(&self, c1: char, c2: char) -> bool {
        self.input.next_2_are(c1, c2)
    }

    #[inline]
    fn next_3_are(&self, c1: char, c2: char, c3: char) -> bool {
        self.input.next_3_are(c1, c2, c3)
    }

    #[inline]
    fn next_is_document_indicator(&self) -> bool {
        self.input.next_is_document_indicator()
    }

    #[inline]
    fn next_is_document_start(&self) -> bool {
        self.input.next_is_document_start()
    }

    #[inline]
    fn next_is_document_end(&self) -> bool {
        self.input.next_is_document_end()
    }

    fn skip_ws_to_eol(
        &mut self,
        skip_tabs: SkipTabs,
    ) -> (usize, Result<WhitespaceResult, ErrorKind>) {
        let skipped = self.input.skip_ws_to_eol(skip_tabs);
        self.watch();
        skipped
    }

    fn skip_ws_to_eol_blanks(&mut self, skip_tabs: SkipTabs) -> (usize, WhitespaceResult) {
        let skipped = self.input.skip_ws_to_eol_blanks(skip_tabs);
        self.watch();
        skipped
    }

    #[inline]
    fn next_can_be_plain_scalar(&self, in_flow: bool) -> bool {
        self.input.next_can_be_plain_scalar(in_flow)
    }

    #[inline]
    fn next_is_blank_or_break(&self) -> bool {
        self.input.next_is_blank_or_break()
    }

    #[inline]
    fn next_is_blank_or_breakz(&self) -> bool {
        self.input.next_is_blank_or_breakz()
    }

    #[inline]
    fn next_is_blank(&self) -> bool {
        self.input.next_is_blank()
    }

    #[inline]
    fn next_is_break(&self) -> bool {
        self.input.next_is_break()
    }

    #[inline]
    fn next_is_breakz(&self) -> bool {
        self.input.next_is_breakz()
    }

    #[inline]
    fn next_is_z(&self) -> bool {
        self.input.next_is_z()
    }

    #[inline]
    fn next_is_flow(&self) -> bool {
        self.input.next_is_flow()
    }

    #[inline]
    fn next_is_digit(&self) -> bool {
        self.input.next_is_digit()
    }

    #[inline]
    fn next_is_alpha(&self) -> bool {
        self.input.next_is_alpha()
    }

    fn skip_while_non_breakz(&mut self) -> usize {
        let mut skipped = 0;
        while let Some(window) = self.window() {
            if memchr::memchr3(b'\n', b'\r', 0, window.as_bytes()).is_some() {
                break;
            }
            skipped += self.pass(window);
            if self.watch() {
                return skipped;
            }
        }
        skipped += self.input.skip_while_non_breakz();
        self.watch();
        skipped
    }

    fn skip_while_blank(&mut self) -> usize {
        let skipped = self.input.skip_while_blank();
        self.watch();
        skipped
    }

    fn fetch_while_is_alpha(&mut self, out: &mut String) -> usize {
        let fetched = self.input.fetch_while_is_alpha(out);
        self.watch();
        fetched
    }

    fn fetch_while_is_yaml_non_space(&mut self, out: &mut String) -> usize {
        let fetched = self.input.fetch_while_is_yaml_non_space(out);
        self.watch();
        fetched
    }

    fn fetch_block_scalar_line(&mut self, out: &mut String) -> usize {
        let mut fetched = 0;
        while let Some(window) = self.window() {
            if memchr::memchr3(b'\n', b'\r', 0, window.as_bytes()).is_some() {
                break;
            }
            out.push_str(window);
            fetched += self.pass(window);
            if self.watch() {
                return stopped_in(out, fetched);
            }
        }
        fetched += self.input.fetch_block_scalar_line(out);
        if self.watch() {
            return stopped_in(out, fetched);
        }
        fetched
    }

    fn take_quoted_scalar_ascii_chunk(&mut self, single: bool) -> &str {
        let start = self.offset();
        let quote = if single { b'\'' } else { b'"' };
        while let Some(window) = self.window() {
            let ends = window.bytes().any(|byte| {
                !(b'!'..=b'~').contains(&byte) || byte == quote || (!single && byte == b'\\')
            });
            if ends {
                break;
            }
            // Printable ASCII: as many characters as bytes.
            self.input.skip_n(window.len());
            if self.watch() {
                return "";
            }
        }
        self.input.take_quoted_scalar_ascii_chunk(single);
        let end = self.offset();
        if self.watch() {
            return "";
        }
        self.text.get(start..end).unwrap_or("")
    }

    fn fetch_plain_scalar_chunk(
        &mut self,
        out: &mut String,
        count: usize,
        flow_level_gt_0: bool,
    ) -> (bool, usize) {
        let mut fetched = 0;
        while let Some(window) = self.plain_window(flow_level_gt_0) {
            out.push_str(window);
            fetched += self.pass(window);
            if self.watch() {
                return (true, stopped_in(out, fetched));
            }
        }
        let (stopped, more) = self
            .input
            .fetch_plain_scalar_chunk(out, count, flow_level_gt_0);
        if self.watch() {
            return (true, stopped_in(out, fetched + more));
        }
        (stopped, fetched + more)
    }

    fn skip_plain_scalar_chunk(&mut self, count: usize, flow_level_gt_0: bool) -> (bool, usize) {
        let mut skipped = 0;
        while let Some(window) = self.plain_window(flow_level_gt_0) {
            skipped += self.pass(window);
            if self.watch() {
                return (true, skipped);
            }
        }
        let (stopped, more) = self.input.skip_plain_scalar_chunk(count, flow_level_gt_0);
        self.watch();
        (stopped, skipped + more)
    }
}

impl<'a> Watched<'a> {
    /// The next 64 KiB of the input when they, and the byte after them, are
    /// all inside a plain scalar: they have no blank, line break or NUL
    /// (which also end a `:`), and in a flow collection no flow indicator.
    fn plain_window(&self, flow_level_gt_0: bool) -> Option<&'a str> {
        let window = self.window()?;
        let bytes = self.text.as_bytes();
        let start = self.offset();
        let through = bytes.get(start..=start + window.len())?;
        // Compact flow sequences usually hit a comma within a few bytes.
        // Look for either kind of terminator in the same pass.
        let interrupted = if flow_level_gt_0 {
            through.iter().any(|byte| {
                matches!(
                    byte,
                    b',' | b'[' | b']' | b'{' | b'}' | b' ' | b'\n' | b'\t' | b'\r' | 0
                )
            })
        } else {
            memchr::memchr3(b' ', b'\n', b'\t', through).is_some()
                || memchr::memchr2(b'\r', 0, through).is_some()
        };
        (!interrupted).then_some(window)
    }
}

/// Empties the text of a scalar the watch stopped: the parser checks
/// every character of a scalar it ends, in one pass, and the scalar is
/// not used.
fn stopped_in(out: &mut String, fetched: usize) -> usize {
    out.clear();
    fetched
}

impl<'a> BorrowedInput<'a> for Watched<'a> {
    #[inline]
    fn slice_borrowed(&self, start: usize, end: usize) -> Option<&'a str> {
        match self.stopped_at {
            Some(_) => Some(""),
            None => self.text.get(start..end),
        }
    }
}
