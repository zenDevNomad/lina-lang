//! Bounded writing: every writer a run uses, for its output and for
//! `write`, stops at a size limit, at the run's deadline and on
//! cancellation.
//!
//! A value whose parts are shared (`[acc, acc]` in a `reduce`) is small in
//! memory and can be exponentially large as text, so no limit on values
//! bounds what a writer produces. [`Bounds`] does: the writer calls it as
//! its text grows (an [`ProgressWatch`]), and the destination is wrapped in a
//! [`Bounded`] sink that counts every byte passed on.

use std::io::Write;
use std::sync::{Arc, Mutex};

use lina_formats::{FormatError, ProgressWatch, Properties};
use lina_runtime::{Limits, RuntimeError, Watch};

/// The size limit of one write, and the error that names it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Cap {
    /// The run's output, against `max_output_bytes`.
    Output(u64),
    /// The run's output, built as one string by a writer other than JSON,
    /// against `max_string_bytes`.
    WholeOutput(usize),
    /// The string `write` returns, against `max_string_bytes`.
    String(usize),
}

impl Cap {
    /// The cap of a run's output in `mime`: the output limit, and also the
    /// string size limit when the writer builds the whole text first. The
    /// smaller one applies; the output limit when they are equal.
    pub(crate) fn output(mime: &str, props: &Properties, limits: &Limits) -> Cap {
        let output = Cap::Output(limits.max_output_bytes);
        let whole = Cap::WholeOutput(limits.max_string_bytes);
        if lina_formats::writes_as_it_goes(mime, props) || output.max() <= whole.max() {
            output
        } else {
            whole
        }
    }

    fn max(self) -> u64 {
        match self {
            Cap::Output(max) => max,
            Cap::WholeOutput(max) | Cap::String(max) => u64::try_from(max).unwrap_or(u64::MAX),
        }
    }

    fn error(self) -> RuntimeError {
        match self {
            Cap::Output(max) => RuntimeError::output_limit(max),
            Cap::WholeOutput(max) => RuntimeError::whole_output_limit(max),
            Cap::String(max) => RuntimeError::string_limit(max),
        }
    }
}

/// What stops one write: its cap and the run's watch. It remembers why it
/// stopped the writer, as the writer itself fails with a [`FormatError`].
pub(crate) struct Bounds {
    cap: Cap,
    watch: Watch,
    stopped: Mutex<Option<RuntimeError>>,
}

impl Bounds {
    pub(crate) fn new(cap: Cap, watch: Watch) -> Arc<Bounds> {
        Arc::new(Bounds {
            cap,
            watch,
            stopped: Mutex::new(None),
        })
    }

    pub(crate) fn watch(&self) -> &Watch {
        &self.watch
    }

    /// Fails once `len` bytes exceed the cap, or the watch fires.
    fn check(&self, len: u64) -> Result<(), RuntimeError> {
        if len > self.cap.max() {
            return Err(self.cap.error());
        }
        self.watch.check()
    }

    /// Records why the write stopped and gives the message to fail with.
    fn stop(&self, error: RuntimeError) -> String {
        let message = error.message.clone();
        if let Ok(mut stopped) = self.stopped.lock() {
            stopped.get_or_insert(error);
        }
        message
    }

    /// Why the write stopped, if the bounds stopped it.
    pub(crate) fn stopped(&self) -> Option<RuntimeError> {
        self.stopped
            .lock()
            .ok()
            .and_then(|mut stopped| stopped.take())
    }
}

impl ProgressWatch for Bounds {
    fn allocating(&self, additional: usize) -> lina_formats::Result<()> {
        if let Some(memory) = &self.watch.memory {
            memory
                .check_allocation(additional as u64)
                .map_err(|error| FormatError::new(self.stop(error)))?;
        }
        Ok(())
    }

    fn check(&self, len: usize) -> lina_formats::Result<()> {
        Bounds::check(self, u64::try_from(len).unwrap_or(u64::MAX))
            .map_err(|error| FormatError::new(self.stop(error)))
    }
}

/// How a bounded write failed.
pub(crate) enum WriteError {
    /// The bounds stopped it: `LR010` or `LR011`.
    Stopped(RuntimeError),
    /// The writer failed.
    Format(FormatError),
}

/// Runs `write` with `props` watched by `bounds` and `out` wrapped in a
/// [`Bounded`] sink.
pub(crate) fn write_within(
    bounds: &Arc<Bounds>,
    mut props: Properties,
    out: &mut dyn Write,
    write: impl FnOnce(&Properties, &mut dyn Write) -> lina_formats::Result<()>,
) -> Result<(), WriteError> {
    props.set_watch(bounds.clone());
    let mut sink = Bounded::new(out, bounds.clone());
    let written = write(&props, &mut sink);
    if let Some(error) = bounds.stopped() {
        return Err(WriteError::Stopped(error));
    }
    written.map_err(WriteError::Format)
}

/// A destination that counts the bytes passed on: it refuses the write
/// that would exceed the cap, and checks the watch every 64 KiB.
pub(crate) struct Bounded<'w> {
    inner: &'w mut dyn Write,
    bounds: Arc<Bounds>,
    written: u64,
    /// Bytes passed on since the watch was last checked.
    unchecked: usize,
}

impl<'w> Bounded<'w> {
    pub(crate) fn new(inner: &'w mut dyn Write, bounds: Arc<Bounds>) -> Bounded<'w> {
        Bounded {
            inner,
            bounds,
            written: 0,
            unchecked: 0,
        }
    }

    pub(crate) fn bounds(&self) -> &Arc<Bounds> {
        &self.bounds
    }

    /// Why the bounds stopped writing, if they did.
    pub(crate) fn stopped(&self) -> Option<RuntimeError> {
        self.bounds.stopped()
    }
}

impl Write for Bounded<'_> {
    fn write(&mut self, bytes: &[u8]) -> std::io::Result<usize> {
        let written = self
            .written
            .saturating_add(u64::try_from(bytes.len()).unwrap_or(u64::MAX));
        self.unchecked = self.unchecked.saturating_add(bytes.len());
        let checked = if written > self.bounds.cap.max() {
            Err(self.bounds.cap.error())
        } else if self.unchecked >= 1 << 16 {
            self.unchecked = 0;
            self.bounds.watch.check()
        } else {
            Ok(())
        };
        if let Err(error) = checked {
            return Err(std::io::Error::other(self.bounds.stop(error)));
        }
        self.inner.write_all(bytes)?;
        self.written = written;
        Ok(bytes.len())
    }

    fn flush(&mut self) -> std::io::Result<()> {
        self.inner.flush()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use lina_value::Value;

    /// 2^levels leaves "ab", as arrays, or as objects for XML.
    fn shared(levels: usize, objects: bool) -> Value {
        (0..levels).fold(Value::string("ab"), |acc, _| {
            if objects {
                Value::object(lina_value::Object::from_entries(vec![
                    ("a".into(), acc.clone()),
                    ("b".into(), acc),
                ]))
            } else {
                Value::array(vec![acc.clone(), acc])
            }
        })
    }

    fn write(value: &Value, mime: &str, cap: Cap, watch: Watch) -> (Result<(), WriteError>, usize) {
        let mut out = Vec::new();
        let result = write_within(
            &Bounds::new(cap, watch),
            Properties::new(),
            &mut out,
            |props, out| lina_formats::write_to(value, mime, props, out),
        );
        (result, out.len())
    }

    fn stopped(result: Result<(), WriteError>) -> RuntimeError {
        match result {
            Err(WriteError::Stopped(error)) => error,
            Err(WriteError::Format(error)) => panic!("a format error: {error}"),
            Ok(()) => panic!("not stopped"),
        }
    }

    #[test]
    fn every_writer_stops_at_its_cap() {
        // 2^40 leaves: no writer could finish.
        for mime in [
            "application/json",
            "application/xml",
            "application/yaml",
            "application/lina",
        ] {
            let value = if mime == "application/xml" {
                Value::object(lina_value::Object::from_entries(vec![(
                    "root".into(),
                    shared(40, true),
                )]))
            } else {
                shared(40, false)
            };
            let (result, len) = write(&value, mime, Cap::String(1 << 20), Watch::default());
            let error = stopped(result);
            assert_eq!(
                error.message, "a string would exceed the limit of 1048576 bytes",
                "{mime}"
            );
            assert!(len <= 1 << 20, "{mime}: {len}");
            let (result, _) = write(&value, mime, Cap::Output(1000), Watch::default());
            assert_eq!(
                stopped(result).message,
                "the output exceeds the limit of 1000 bytes (`max_output_bytes`)",
                "{mime}"
            );
        }
    }

    #[test]
    fn every_writer_stops_at_the_deadline() {
        let watch = Watch {
            deadline: Some(std::time::Instant::now()),
            cancel: None,
            memory: None,
        };
        let (result, _) = write(
            &shared(40, false),
            "application/yaml",
            Cap::String(usize::MAX),
            watch,
        );
        assert_eq!(stopped(result).message, "the run exceeded its time limit");
    }

    #[test]
    fn the_smaller_limit_caps_a_whole_output() {
        let limits = |output: u64, string: usize| Limits {
            max_output_bytes: output,
            max_string_bytes: string,
            ..Limits::default()
        };
        let props = Properties::new();
        let cap = |mime, output, string| Cap::output(mime, &props, &limits(output, string));
        assert_eq!(cap("application/xml", 1024, 4096), Cap::Output(1024));
        assert_eq!(
            cap("application/xml", u64::MAX, 4096),
            Cap::WholeOutput(4096)
        );
        assert_eq!(
            cap("application/json", u64::MAX, 4096),
            Cap::Output(u64::MAX)
        );
        let latin1 = Properties::new().with("encoding", "ISO-8859-1");
        assert_eq!(
            Cap::output("application/json", &latin1, &limits(u64::MAX, 4096)),
            Cap::WholeOutput(4096)
        );
    }
}
