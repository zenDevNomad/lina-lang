//! Watching a reader or a writer as it works.
//!
//! A value whose parts are shared (`[acc, acc]` built in a loop) is small
//! in memory and can be exponentially large as text, and a large input
//! takes long to read. A host bounds reading and writing by setting a
//! [`ProgressWatch`] on the properties ([`crate::Properties::set_watch`]):
//! every reader calls it as it reads, every writer as its output grows, and
//! either stops with the watch's error. The watch decides what ends the
//! work: a size limit, a deadline, a cancellation.

use std::cell::Cell;
use std::sync::Arc;

use crate::error::Result;

/// Decides whether a reader or writer may go on. A host implements it to
/// stop at a size limit, at its deadline or on cancellation.
pub trait ProgressWatch: Send + Sync {
    /// A writer has produced `len` bytes so far (for a writer that passes
    /// its text on in chunks, the bytes passed on included), or a reader
    /// has read `len` bytes of its input. An error stops the reader or
    /// writer, which fails with it.
    fn check(&self, len: usize) -> Result<()>;

    /// A reader is about to grow a buffer by `additional` bytes. Hosts
    /// that track live allocations can refuse the growth before it happens.
    fn allocating(&self, _additional: usize) -> Result<()> {
        Ok(())
    }
}

/// The bytes between two calls of the watch.
const CHECK_BYTES: usize = 64 * 1024;
/// The values written or read between two calls of the watch, for output
/// that grows slowly or not at all (nulls a writer skips), and readers
/// that do not count bytes.
const CHECK_VALUES: u32 = 4096;

/// A reader's or writer's view of the host's [`ProgressWatch`]: it calls
/// the watch once the output has grown, or the reader has moved on, by
/// 64 KiB, or 4,096 values were written or read since the last call.
/// Without a watch it costs a branch.
#[derive(Clone, Default)]
pub(crate) struct Progress {
    watch: Option<Arc<dyn ProgressWatch>>,
    /// The length at which the watch is called next.
    next: Cell<usize>,
    /// Values written since the watch was last called.
    values: Cell<u32>,
}

impl std::fmt::Debug for Progress {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Progress")
            .field("watched", &self.watch.is_some())
            .finish()
    }
}

impl Progress {
    pub(crate) fn new(watch: Option<Arc<dyn ProgressWatch>>) -> Progress {
        Progress {
            watch,
            next: Cell::new(0),
            values: Cell::new(0),
        }
    }

    /// Advance over validated values only if no watch call can fall in
    /// the batch. The caller can replay the normal checks on failure.
    pub(crate) fn try_batch<T>(
        &self,
        len: usize,
        count: u32,
        accept: impl FnOnce() -> Option<T>,
    ) -> Option<T> {
        if self.watch.is_none() {
            return accept();
        }
        let values = self.values.get().saturating_add(count);
        if values >= CHECK_VALUES || len >= self.next.get() {
            return None;
        }
        let result = accept()?;
        self.values.set(values);
        Some(result)
    }

    /// Counts one value written, with `len` bytes of output so far.
    #[inline]
    pub(crate) fn check(&self, len: usize) -> Result<()> {
        let Some(watch) = &self.watch else {
            return Ok(());
        };
        let values = self.values.get() + 1;
        if values < CHECK_VALUES && len < self.next.get() {
            self.values.set(values);
            return Ok(());
        }
        self.values.set(0);
        self.next.set(len.saturating_add(CHECK_BYTES));
        watch.check(len)
    }

    /// Check time and memory after processing a part of an archive.
    /// Its uncompressed length is not the size of the output.
    #[cfg(feature = "xlsx")]
    pub(crate) fn checkpoint(&self) -> Result<()> {
        self.watch.as_ref().map_or(Ok(()), |watch| watch.check(0))
    }

    /// Grow as data arrive, never on the strength of a length in the
    /// file. A projected allocation is checked before reserving it.
    pub(crate) fn reserve(&self, out: &mut Vec<u8>, additional: usize) -> Result<()> {
        if additional <= out.capacity() - out.len() {
            return Ok(());
        }
        let needed = out.len().saturating_add(additional);
        let capacity = needed.max(out.capacity().saturating_mul(2)).max(8);
        if let Some(watch) = &self.watch {
            watch.allocating(capacity - out.capacity())?;
        }
        out.try_reserve_exact(capacity - out.len())
            .map_err(|_| crate::FormatError::new("there is not enough memory to read the input"))
    }

    /// Collect bytes from a decoder or a length-limited reader. In
    /// particular, `Read::read_to_end` on an archive entry can reserve its
    /// entire declared size before the first byte is decoded.
    pub(crate) fn read_into(
        &self,
        mut input: impl std::io::Read,
        out: &mut Vec<u8>,
        error: impl Fn(&std::io::Error) -> crate::FormatError,
    ) -> Result<()> {
        let mut bytes = [0; 8192];
        let mut next = 0;
        loop {
            if out.len() >= next
                && let Some(watch) = &self.watch
            {
                watch.check(out.len())?;
                next = out.len().saturating_add(CHECK_BYTES);
            }
            let n = match input.read(&mut bytes) {
                Ok(0) => return Ok(()),
                Ok(n) => n,
                Err(cause) if cause.kind() == std::io::ErrorKind::Interrupted => continue,
                Err(cause) => return Err(error(&cause)),
            };
            self.reserve(out, n)?;
            out.extend_from_slice(&bytes[..n]);
        }
    }

    /// Where `find` first finds what it looks for in `bytes`, searched
    /// 64 KiB at a time with the watch called in between, so that a long
    /// line or part stops it. `offset` is where `bytes` start in the
    /// input.
    pub(crate) fn search(
        &self,
        bytes: &[u8],
        offset: usize,
        find: impl Fn(&[u8]) -> Option<usize>,
    ) -> Result<Option<usize>> {
        let mut start = 0;
        loop {
            let end = bytes.len().min(start + CHECK_BYTES);
            if let Some(found) = find(&bytes[start..end]) {
                return Ok(Some(start + found));
            }
            if end == bytes.len() {
                return Ok(None);
            }
            start = end;
            self.check(offset.saturating_add(start))?;
        }
    }

    /// Checks that `bytes` are UTF-8, 64 KiB at a time with the watch
    /// called in between; `offset` is where they start in the input.
    /// Gives the length of the valid prefix when they are not.
    pub(crate) fn check_utf8(
        &self,
        bytes: &[u8],
        offset: usize,
    ) -> Result<std::result::Result<(), usize>> {
        let mut start = 0;
        while start < bytes.len() {
            let end = char_floor(bytes, start + CHECK_BYTES).max(start + 1);
            if let Err(error) = crate::encoding::utf8(&bytes[start..end]) {
                return Ok(Err(start + error.valid_up_to()));
            }
            start = end;
            if start < bytes.len() {
                self.check(offset.saturating_add(start))?;
            }
        }
        Ok(Ok(()))
    }
}

/// The largest index at most `index` (or the length of `bytes`) that is
/// not inside a UTF-8 character: a split there leaves whole characters on
/// both sides when `bytes` are UTF-8.
pub(crate) fn char_floor(bytes: &[u8], index: usize) -> usize {
    if index >= bytes.len() {
        return bytes.len();
    }
    let mut floor = index;
    while floor > index.saturating_sub(3) && bytes[floor] & 0xC0 == 0x80 {
        floor -= 1;
    }
    floor
}

/// Text read a chunk at a time: a reader that collects a long string or
/// field moves its bytes here every 64 KiB, so that they are checked as
/// UTF-8 as they grow instead of all at once at the end.
#[derive(Default)]
pub(crate) struct LongText {
    pub(crate) text: String,
}

impl LongText {
    /// Moves the complete characters at the start of `bytes` to the text,
    /// keeping a character cut at the end. `None` when `bytes` are not
    /// UTF-8.
    pub(crate) fn take(&mut self, bytes: &mut Vec<u8>) -> Option<()> {
        let mut cut = bytes.len();
        // A character cut at the end: its lead byte, and fewer bytes after
        // it than it needs.
        for back in 1..=3.min(bytes.len()) {
            let lead = bytes[bytes.len() - back];
            if lead & 0xC0 != 0x80 {
                let needs = match lead {
                    0xC0..=0xDF => 2,
                    0xE0..=0xEF => 3,
                    0xF0..=0xF7 => 4,
                    _ => 1,
                };
                if needs > back {
                    cut = bytes.len() - back;
                }
                break;
            }
        }
        self.text
            .push_str(crate::encoding::utf8(&bytes[..cut]).ok()?);
        bytes.drain(..cut);
        Some(())
    }

    /// The whole text, with the bytes left: `None` when they are not
    /// UTF-8.
    pub(crate) fn finish(mut self, bytes: &[u8]) -> Option<String> {
        self.text.push_str(crate::encoding::utf8(bytes).ok()?);
        Some(self.text)
    }

    pub(crate) fn len(&self) -> usize {
        self.text.len()
    }

    pub(crate) fn is_empty(&self) -> bool {
        self.text.is_empty()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::FormatError;
    use std::sync::Mutex;

    struct Max(usize, Mutex<Vec<usize>>);

    impl ProgressWatch for Max {
        fn check(&self, len: usize) -> Result<()> {
            self.1.lock().unwrap().push(len);
            if len > self.0 {
                Err(FormatError::new("too long"))
            } else {
                Ok(())
            }
        }
    }

    #[cfg(any(feature = "avro", feature = "xlsx"))]
    #[test]
    fn readers_consult_the_host_before_growing_a_buffer() {
        struct StopGrowth;
        impl ProgressWatch for StopGrowth {
            fn check(&self, _: usize) -> Result<()> {
                Ok(())
            }

            fn allocating(&self, additional: usize) -> Result<()> {
                assert!(additional <= 8192);
                Err(FormatError::new("memory limit"))
            }
        }
        let mut props = crate::Properties::new();
        props.set_watch(Arc::new(StopGrowth));
        #[cfg(feature = "xlsx")]
        {
            use std::io::{Cursor, Write};
            let mut zip = zip::ZipWriter::new(Cursor::new(Vec::new()));
            zip.start_file("xl/workbook.xml", zip::write::SimpleFileOptions::default())
                .unwrap();
            zip.write_all(&vec![b' '; 256 * 1024]).unwrap();
            let bytes = zip.finish().unwrap().into_inner();
            let err = crate::read("application/xlsx", &bytes, &props).unwrap_err();
            assert_eq!(err.message, "memory limit");
        }
        #[cfg(feature = "avro")]
        {
            let bytes = b"Obj\x01\x02\x16avro.schema\x0e\"bytes\"\x00";
            let err = crate::read("application/avro", bytes, &props).unwrap_err();
            assert_eq!(err.message, "memory limit");
        }
    }

    #[test]
    fn calls_the_watch_as_the_output_grows() {
        let watch = Arc::new(Max(200_000, Mutex::new(Vec::new())));
        let growth = Progress::new(Some(watch.clone()));
        let mut len = 0;
        let error = loop {
            len += 100;
            if let Err(error) = growth.check(len) {
                break error;
            }
        };
        assert_eq!(error.message, "too long");
        // Called first at once, then every 64 KiB, so it stops past the
        // limit by less than that.
        let calls = watch.1.lock().unwrap().clone();
        assert_eq!(calls[0], 100);
        assert!(len > 200_000 && len <= 200_000 + CHECK_BYTES + 100, "{len}");
    }

    #[test]
    fn calls_the_watch_every_4096_values_without_growth() {
        let watch = Arc::new(Max(10, Mutex::new(Vec::new())));
        let growth = Progress::new(Some(watch.clone()));
        for _ in 0..10_000 {
            growth.check(0).unwrap();
        }
        assert_eq!(watch.1.lock().unwrap().len(), 3);
        assert!(Progress::default().check(usize::MAX).is_ok());
    }

    /// Stops at its second call: a reader calls it first at once.
    struct Second(std::sync::atomic::AtomicUsize);

    impl ProgressWatch for Second {
        fn check(&self, _len: usize) -> Result<()> {
            match self.0.fetch_add(1, std::sync::atomic::Ordering::Relaxed) {
                0 => Ok(()),
                _ => Err(FormatError::new("stopped")),
            }
        }
    }

    #[test]
    fn streaming_checks_progress_even_when_no_record_matches() {
        let path = ["r".to_owned(), "p".to_owned()];
        let xml = format!("<r>{}</r>", "<a/>".repeat(9000));
        for (mime, doc, fields) in [
            ("application/x-ndjson", "\n".repeat(9000), &[][..]),
            ("application/xml", xml, &path[..]),
        ] {
            let mut props = crate::Properties::new();
            props.set_watch(Arc::new(Second(std::sync::atomic::AtomicUsize::new(0))));
            let result = crate::read_records_at(mime, doc.as_bytes(), &props, fields)
                .and_then(|records| records.collect::<crate::Result<Vec<_>>>());
            assert_eq!(result.unwrap_err().message, "stopped", "{mime}");
        }
    }

    #[test]
    fn watches_the_root_json_value_even_without_children() {
        let mut props = crate::Properties::new();
        props.set_watch(Arc::new(Max(1, Mutex::new(Vec::new()))));
        for value in [crate::Value::from("large"), crate::Value::array(Vec::new())] {
            let error = crate::write(&value, "application/json", &props).unwrap_err();
            assert_eq!(error.message, "too long");
        }
    }

    #[test]
    fn readers_stop_when_the_watch_fires() {
        let many = |item: &dyn Fn(usize) -> String, separator: &str| {
            (0..10_000).map(item).collect::<Vec<_>>().join(separator)
        };
        let documents = [
            (
                "application/json",
                format!("[{}]", many(&|i| i.to_string(), ",")),
            ),
            // One long string, plain and escaped.
            ("application/json", format!("\"{}\"", "a".repeat(1 << 20))),
            (
                "application/json",
                format!("\"{}\"", "\\u00e9".repeat(1 << 18)),
            ),
            (
                "application/x-ndjson",
                many(&|i| format!("{{\"n\": {i}}}"), "\n"),
            ),
            (
                "application/csv",
                format!("n\n{}", many(&|i| i.to_string(), "\n")),
            ),
            // One long field, plain and quoted.
            ("application/csv", format!("n\n{}", "a".repeat(1 << 20))),
            (
                "application/csv",
                format!("n\n\"{}\"", "a\"\"".repeat(1 << 18)),
            ),
            (
                "application/xml",
                format!("<a>{}</a>", many(&|i| format!("<n>{i}</n>"), "")),
            ),
            ("application/yaml", many(&|i| format!("- {i}"), "\n")),
            // One long scalar: plain, quoted and block.
            (
                "application/yaml",
                format!("a: {}", "ab cd ".repeat(1 << 17)),
            ),
            (
                "application/yaml",
                format!("a: \"{}\"", "ab é ".repeat(1 << 17)),
            ),
            (
                "application/yaml",
                format!("a: |\n  {}\n", "ab cd ".repeat(1 << 17)),
            ),
            (
                "application/lina",
                format!("[{}]", many(&|i| i.to_string(), ",")),
            ),
            (
                "application/x-www-form-urlencoded",
                many(&|i| format!("k{i}={i}"), "&"),
            ),
            (
                "text/x-java-properties",
                many(&|i| format!("k{i}={i}"), "\n"),
            ),
            (
                "multipart/form-data",
                format!(
                    "{}--b--\r\n",
                    many(
                        &|i| format!(
                            "--b\r\nContent-Disposition: form-data; name=\"p{i}\"\r\n\r\n{i}\r\n"
                        ),
                        ""
                    )
                ),
            ),
        ];
        for (mime, document) in documents {
            let mut props = crate::Properties::new();
            if mime.starts_with("multipart/") {
                props = props.with("boundary", "b");
            }
            assert!(
                crate::read(mime, document.as_bytes(), &props).is_ok(),
                "{mime}"
            );
            let watch = Arc::new(Second(std::sync::atomic::AtomicUsize::new(0)));
            props.set_watch(watch.clone());
            let error = crate::read(mime, document.as_bytes(), &props).unwrap_err();
            assert_eq!(error.message, "stopped", "{mime}");
        }
    }
}
