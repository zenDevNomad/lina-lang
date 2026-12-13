//! Where a run's inputs come from.

use std::collections::HashMap;

use lina_value::{Object, Type, Value};

use crate::contract::Violation;
use crate::error::{Result, RuntimeError};

/// Why an input does not meet its declared type.
#[derive(Clone, Debug)]
pub enum ConformError {
    /// The input cannot be read.
    Read(RuntimeError),
    /// Its value does not meet the type.
    Violation(Violation),
}

/// The inputs of a run (`payload`, `vars`, ...). The interpreter asks for
/// an input when the script first uses its value, so a source may read an
/// input lazily: an input the script never uses is never read, and one
/// that cannot be read fails the run only once the script needs it. A map
/// of values is a source whose inputs are all read.
pub trait InputSource: Sync {
    /// The value of the input `name`, or `None` when there is no such
    /// input. A failure to read it is a catchable error, usually `LR007`.
    fn input(&self, name: &str) -> Option<Result<Value>>;

    /// Whether the source has the input `name`, without reading it.
    fn contains(&self, name: &str) -> bool {
        self.input(name).is_some()
    }

    /// The metadata of the input `name` that is known without reading its
    /// value: `raw`, `encoding` and `mediaType`. `None` when the source has
    /// nothing to add to the value's own metadata.
    fn input_schema(&self, name: &str) -> Option<Object> {
        let _ = name;
        None
    }

    /// Checks the input `name` against its declared type `ty` before the
    /// run; `None` when there is no such input. A source that knows the
    /// input's format reads text inputs as the declared type
    /// ([`crate::contract::conform`]) and gives the result as the input's
    /// value from then on. The default checks the value as it is
    /// ([`crate::contract::validate`]).
    fn conform(&self, name: &str, ty: &Type) -> Option<std::result::Result<(), ConformError>> {
        Some(match self.input(name)? {
            Ok(value) => crate::contract::validate(&value, ty).map_err(ConformError::Violation),
            Err(error) => Err(ConformError::Read(error)),
        })
    }

    /// When the run these inputs were read for must end: a host that reads
    /// the inputs of a run with a time limit starts the limit then, so the
    /// time spent reading counts. `None` (the default): the limit starts
    /// when the evaluation does.
    fn deadline(&self) -> Option<std::time::Instant> {
        None
    }
}

impl InputSource for HashMap<String, Value> {
    fn input(&self, name: &str) -> Option<Result<Value>> {
        self.get(name).cloned().map(Ok)
    }

    fn contains(&self, name: &str) -> bool {
        self.contains_key(name)
    }
}
