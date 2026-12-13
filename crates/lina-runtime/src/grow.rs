//! Results that builtins build piece by piece, within the run's size
//! limits.
//!
//! A builtin whose result size is not known in advance (`filter`,
//! `groupBy`, `replace … with`) checks the limit as the result grows, so a
//! run over `1 to 1e12` stops at the limit instead of exhausting memory
//! first. The step counter, which the same loops tick, checks the deadline.
//! Both also check the run's memory limit as they grow, every 4,096 items
//! and every 64 KiB, so that one call that builds a large result from a
//! small argument stops there too.

use crate::error::{Result, RuntimeError};
use crate::eval::Interp;
use crate::memory::MemoryLimit;

/// The items added between two checks of the memory limit.
const CHECK_ITEMS: usize = 4096;
/// The bytes added between two checks of the memory limit.
const CHECK_BYTES: usize = 64 * 1024;

/// An array or object built item by item: it fails with `LR010` as soon
/// as one more item would exceed the collection size limit, or once the
/// run holds more than its memory limit. Left unfinished by a run that
/// stops, it is dropped at once on another thread
/// ([`lina_value::drop_later`]).
pub struct Items<T: Send + 'static> {
    items: Vec<T>,
    max: usize,
    memory: Option<MemoryLimit>,
}

impl<T: Send + 'static> Items<T> {
    pub fn new(interp: &Interp<'_>) -> Items<T> {
        Items::with_capacity(interp, 0)
    }

    pub fn with_capacity(interp: &Interp<'_>, capacity: usize) -> Items<T> {
        Items {
            items: Vec::with_capacity(capacity),
            max: interp.options().limits.max_collection_len,
            memory: interp.watch().memory,
        }
    }

    /// Adds one item.
    #[inline]
    pub fn push(&mut self, item: T) -> Result<()> {
        if self.items.len() >= self.max {
            return Err(RuntimeError::items_limit(self.max));
        }
        self.items.push(item);
        if self.items.len().is_multiple_of(CHECK_ITEMS) {
            self.check_memory()?;
        }
        Ok(())
    }

    fn check_memory(&self) -> Result<()> {
        match &self.memory {
            Some(memory) => memory.check(),
            None => Ok(()),
        }
    }

    /// Adds every item of `more`.
    pub fn extend<I>(&mut self, more: I) -> Result<()>
    where
        I: IntoIterator<Item = T>,
        I::IntoIter: ExactSizeIterator,
    {
        let more = more.into_iter();
        if self.items.len().saturating_add(more.len()) > self.max {
            return Err(RuntimeError::items_limit(self.max));
        }
        let before = self.items.len();
        self.items.extend(more);
        if before / CHECK_ITEMS != self.items.len() / CHECK_ITEMS {
            self.check_memory()?;
        }
        Ok(())
    }

    pub fn len(&self) -> usize {
        self.items.len()
    }

    pub fn get_mut(&mut self, index: usize) -> Option<&mut T> {
        self.items.get_mut(index)
    }

    pub fn is_empty(&self) -> bool {
        self.items.is_empty()
    }

    pub fn into_vec(mut self) -> Vec<T> {
        std::mem::take(&mut self.items)
    }

    /// Items built already, for a caller that checked the limit.
    pub fn from_vec(interp: &Interp<'_>, items: Vec<T>) -> Items<T> {
        Items {
            items,
            max: interp.options().limits.max_collection_len,
            memory: interp.watch().memory,
        }
    }

    /// The items, for a caller that checks the limit itself.
    pub fn vec_mut(&mut self) -> &mut Vec<T> {
        &mut self.items
    }
}

impl<T: Send + 'static> Drop for Items<T> {
    fn drop(&mut self) {
        if self.items.len() >= 4096 {
            lina_value::drop_later(std::mem::take(&mut self.items));
        }
    }
}

/// A string built piece by piece: it fails with `LR010` as soon as a piece
/// would take it past the string size limit, or once the run holds more
/// than its memory limit.
pub struct Text {
    text: String,
    max: usize,
    memory: Option<MemoryLimit>,
    /// The length at which the memory limit is checked next.
    next_check: usize,
}

impl Text {
    pub fn new(interp: &Interp<'_>) -> Text {
        Text::with_capacity(interp, 0)
    }

    pub fn with_capacity(interp: &Interp<'_>, capacity: usize) -> Text {
        let max = interp.options().limits.max_string_bytes;
        Text {
            text: String::with_capacity(capacity.min(max)),
            max,
            memory: interp.watch().memory,
            next_check: CHECK_BYTES,
        }
    }

    #[inline]
    pub fn push_str(&mut self, piece: &str) -> Result<()> {
        if self.text.len().saturating_add(piece.len()) > self.max {
            return Err(RuntimeError::string_limit(self.max));
        }
        self.text.push_str(piece);
        if self.text.len() >= self.next_check {
            self.next_check = self.text.len().saturating_add(CHECK_BYTES);
            if let Some(memory) = &self.memory {
                memory.check()?;
            }
        }
        Ok(())
    }

    pub fn len(&self) -> usize {
        self.text.len()
    }

    pub fn is_empty(&self) -> bool {
        self.text.is_empty()
    }

    pub fn as_str(&self) -> &str {
        &self.text
    }

    pub fn into_string(self) -> String {
        self.text
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ctx::{Limits, RunOptions};

    fn limited(items: usize, bytes: usize, test: impl FnOnce(&Interp<'_>)) {
        let parsed = lina_lower::parse("---\nnull");
        let program = crate::compile(
            &parsed.module,
            &crate::NoModules,
            &crate::CompileOptions::default(),
        )
        .unwrap_or_else(|errors| panic!("{errors:?}"));
        let options = RunOptions {
            limits: Limits {
                max_collection_len: items,
                max_string_bytes: bytes,
                ..Limits::default()
            },
            ..RunOptions::default()
        };
        let inputs = std::collections::HashMap::new();
        test(&Interp::new(&program, &options, &inputs));
    }

    #[test]
    fn items_fail_at_the_first_item_past_the_limit() {
        limited(3, 0, |interp| {
            let mut items = Items::new(interp);
            for item in 0..3 {
                items.push(item).unwrap();
            }
            let error = items.push(3).unwrap_err();
            assert_eq!(
                error.message,
                "a collection would exceed the limit of 3 items"
            );
            assert!(items.extend([3]).is_err());
            assert_eq!(items.into_vec(), [0, 1, 2]);
        });
    }

    #[test]
    fn text_fails_at_the_first_piece_past_the_limit() {
        limited(0, 5, |interp| {
            let mut text = Text::new(interp);
            text.push_str("abc").unwrap();
            let error = text.push_str("def").unwrap_err();
            assert_eq!(error.message, "a string would exceed the limit of 5 bytes");
            text.push_str("de").unwrap();
            assert_eq!(text.into_string(), "abcde");
        });
    }
}
