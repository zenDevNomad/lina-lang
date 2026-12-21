//! Validate JSON already in the input buffer without building values.
//! This is an optional shortcut for data the stream plan will not observe.
//! On a split token, escape, uncommon spelling, or error the cursor commits
//! nothing. The full parser then handles the value, including its diagnostics.

use super::{Parser, Source, plain_string_byte, short_decimal};
use lina_value::{FieldRef, Value};

struct Window<'a, const SPACED: bool> {
    rest: &'a [u8],
    text: usize,
    values: u32,
}

impl<'a, const SPACED: bool> Window<'a, SPACED> {
    fn new(rest: &'a [u8], text: usize) -> Self {
        Self {
            rest,
            text,
            values: 0,
        }
    }

    #[inline(always)]
    fn space(&mut self) {
        if SPACED {
            // A single space after a colon is common in indented objects.
            if let [b' ', tail @ ..] = self.rest {
                self.rest = tail;
            }
            if self.rest.first().is_some_and(|&b| b <= b' ') {
                self.whitespace();
            }
        }
    }

    #[inline(never)]
    fn whitespace(&mut self) {
        while let [b' ' | b'\r' | b'\n' | b'\t', tail @ ..] = self.rest {
            self.rest = tail;
        }
    }

    fn byte(&mut self, byte: u8) -> Option<()> {
        self.rest = self.rest.strip_prefix(&[byte])?;
        Some(())
    }

    #[inline(always)]
    fn string(&mut self) -> Option<&'a [u8]> {
        self.byte(b'"')?;
        let n = self
            .rest
            .iter()
            .position(|&b| !b.is_ascii() || !plain_string_byte(b))?;
        let n = if self.rest[n] == b'"' {
            n
        } else {
            self.utf8_end(n)?
        };
        let (text, rest) = self.rest.split_at(n);
        self.rest = &rest[1..];
        self.text = self.text.saturating_add(n);
        Some(text)
    }

    #[inline(never)]
    fn utf8_end(&mut self, start: usize) -> Option<usize> {
        let tail = &self.rest[start..];
        let len = tail.iter().position(|&b| !plain_string_byte(b))?;
        if tail[len] != b'"' {
            return None;
        }
        std::str::from_utf8(&tail[..len]).ok()?;
        Some(start + len)
    }

    /// Avoid a recursive call for every scalar inside a discarded container.
    #[inline(always)]
    fn discard(&mut self, remaining: usize) -> Option<usize> {
        self.values += 1;
        match self.rest.first()? {
            b'"' => {
                self.string()?;
            }
            b'[' | b'{' => return self.container(remaining.checked_sub(1)?),
            b't' => self.rest = self.rest.strip_prefix(b"true")?,
            b'f' => self.rest = self.rest.strip_prefix(b"false")?,
            b'n' => self.rest = self.rest.strip_prefix(b"null")?,
            _ => {
                let (_, _, n) = short_decimal(self.rest, false)?;
                self.rest = &self.rest[n..];
            }
        }
        Some(0)
    }

    fn container(&mut self, depth: usize) -> Option<usize> {
        let object = self.rest[0] == b'{';
        let close = if object { b'}' } else { b']' };
        self.rest = &self.rest[1..];
        self.space();
        let mut count = 0;
        if self.rest.first() != Some(&close) {
            loop {
                if object {
                    self.string()?;
                    self.space();
                    self.byte(b':')?;
                    self.space();
                }
                self.discard(depth)?;
                count += 1;
                self.space();
                if self.rest.first() != Some(&b',') {
                    break;
                }
                self.rest = &self.rest[1..];
                self.space();
            }
        }
        self.byte(close)?;
        Some(count)
    }
}

impl<S: Source> Parser<S> {
    /// Called only on a direct array field whose elements cannot escape.
    pub(super) fn count_buffered(&mut self) -> Option<Value> {
        if self.spaced {
            self.count_array::<true>()
        } else {
            self.count_array::<false>()
        }
    }

    fn count_array<const SPACED: bool>(&mut self) -> Option<Value> {
        let bytes = self.source.buffered();
        let limit = bytes.len().min(4096);
        let mut window = Window::<SPACED>::new(&bytes[..limit], self.buffers.text_read);
        // Bounded recursion even if the configured depth limit is very high.
        let len = window.discard(self.max_depth.saturating_sub(self.enclosing + 1).min(8))?;
        // The enclosing loop checks the array itself. If a watch would be
        // due among its children, let the parser call it at that exact point.
        self.buffers
            .progress
            .try_batch(window.text, window.values - 1, || Some(()))?;
        let used = limit - window.rest.len();
        self.buffers.text_read = window.text;
        self.source.advance(used);
        Some(Value::Array((0..len).map(|_| Value::Null).collect()))
    }
}

impl<'a, const SPACED: bool> Window<'a, SPACED> {
    fn field(&mut self, count: bool, depth: usize) -> Option<FieldRef<'a>> {
        if count && self.rest.first() == Some(&b'[') {
            return Some(FieldRef::Count(self.discard(depth)?));
        }
        self.values += 1;
        Some(match self.rest.first()? {
            b'"' => FieldRef::Text(std::str::from_utf8(self.string()?).ok()?),
            b't' => {
                self.rest = self.rest.strip_prefix(b"true")?;
                FieldRef::Bool(true)
            }
            b'f' => {
                self.rest = self.rest.strip_prefix(b"false")?;
                FieldRef::Bool(false)
            }
            b'n' => {
                self.rest = self.rest.strip_prefix(b"null")?;
                FieldRef::Null
            }
            _ => {
                let (unscaled, scale, n) = short_decimal(self.rest, true)?;
                self.rest = &self.rest[n..];
                FieldRef::Decimal { unscaled, scale }
            }
        })
    }

    fn record(
        &mut self,
        fields: &[(String, bool)],
        depth: usize,
        out: &mut [FieldRef<'a>],
        buffers: &mut super::Buffers,
    ) -> Option<()> {
        self.byte(b'{')?;
        self.space();
        self.values += 1;
        let mut position = 0;
        let mut seen = 0u16;
        if self.rest.first() != Some(&b'}') {
            loop {
                // Match the entire, already validated key token before
                // trusting the slot from an earlier record.
                let slot = if let Some(&Some(i)) = buffers.slots.get(position)
                    && let Some(tail) = self
                        .rest
                        .strip_prefix(b"\"")
                        .and_then(|bytes| bytes.strip_prefix(fields[i].0.as_bytes()))
                        .and_then(|bytes| bytes.strip_prefix(b"\":"))
                {
                    self.text = self.text.saturating_add(fields[i].0.len());
                    self.rest = tail;
                    Some(i)
                } else {
                    let name = self.string()?;
                    self.space();
                    self.byte(b':')?;
                    // At most sixteen names. Equality can skip comparing
                    // the bytes of every name of a different length.
                    let slot = fields.iter().position(|(f, _)| f.as_bytes() == name);
                    // A plain ASCII match gives us a validated name in the
                    // projection itself. No copy of an input key is needed.
                    if let Some(cached) = buffers.slots.get_mut(position)
                        && name.is_ascii()
                    {
                        *cached = slot;
                    }
                    slot
                };
                self.space();
                position += 1;
                // Plain selectors return the first entry with this name.
                if let Some(i) = slot
                    && seen & (1 << i) == 0
                {
                    out[i] = self.field(fields[i].1, depth)?;
                    seen |= 1 << i;
                } else {
                    self.discard(depth)?;
                }
                self.space();
                if self.rest.first() != Some(&b',') {
                    break;
                }
                self.rest = &self.rest[1..];
                self.space();
            }
        }
        self.byte(b'}')
    }
}

impl<S: Source> super::RecordIter<S> {
    pub(crate) fn project<T>(
        &mut self,
        consume: impl FnOnce(&[FieldRef<'_>]) -> Option<T>,
    ) -> Option<T> {
        self.buffered_record(false, consume)
    }

    pub(crate) fn discard_buffered(&mut self) -> bool {
        self.buffered_record(true, |_| Some(())).is_some()
    }

    /// Confirm the first object is complete before releasing the bytes
    /// needed for whole-document replay. Leave it for project() or next().
    pub(crate) fn first_buffered(&mut self) -> crate::error::Result<bool> {
        use super::RecordState;
        if !matches!(self.state, RecordState::Start)
            || self.path.is_none()
            || self.parser.projection.is_none()
        {
            return Ok(false);
        }
        self.start()?;
        if !matches!(self.state, RecordState::InArray { .. })
            || self.parser.skip_whitespace()? != Some(b'{')
        {
            return Ok(false);
        }
        let parser = &self.parser;
        let bytes = parser.source.buffered();
        let mut window =
            Window::<true>::new(&bytes[..bytes.len().min(4096)], parser.buffers.text_read);
        if window
            .discard((parser.max_depth - parser.enclosing).min(9))
            .is_none()
        {
            return Ok(false);
        }
        // Check before the first batch. Later batches that would cross a
        // watch threshold still go through the full reader.
        parser.buffers.progress.check(parser.buffers.text_read)?;
        Ok(true)
    }

    fn buffered_record<T>(
        &mut self,
        discard: bool,
        consume: impl FnOnce(&[FieldRef<'_>]) -> Option<T>,
    ) -> Option<T> {
        if !matches!(self.state, super::RecordState::InArray { .. }) {
            return None;
        }
        if self.parser.spaced {
            self.scan::<true, T>(discard, consume)
        } else {
            self.scan::<false, T>(discard, consume)
        }
    }

    fn scan<const SPACED: bool, T>(
        &mut self,
        discard: bool,
        consume: impl FnOnce(&[FieldRef<'_>]) -> Option<T>,
    ) -> Option<T> {
        let parser = &mut self.parser;
        let bytes = parser.source.buffered();
        let limit = bytes.len().min(4096);
        let mut window = Window::<SPACED>::new(&bytes[..limit], parser.buffers.text_read);
        window.space();
        if matches!(
            self.state,
            super::RecordState::InArray { after_value: true }
        ) {
            window.byte(b',')?;
            window.space();
        }
        let depth = parser.max_depth.checked_sub(parser.enclosing)?;
        let mut slots = [FieldRef::Null; 16];
        let row: &[_] = if discard {
            window.discard(depth.min(8))?;
            &[]
        } else {
            let fields = parser.projection.as_deref()?;
            let row = slots.get_mut(..fields.len())?;
            window.record(
                fields,
                depth.checked_sub(1)?.min(8),
                row,
                &mut parser.buffers,
            )?;
            row
        };
        let result = parser
            .buffers
            .progress
            .try_batch(window.text, window.values, || consume(row))?;
        let used = limit - window.rest.len();
        parser.buffers.text_read = window.text;
        parser.source.advance(used);
        self.state = super::RecordState::InArray { after_value: true };
        Some(result)
    }
}
