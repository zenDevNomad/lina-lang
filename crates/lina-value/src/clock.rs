//! The system clock. `wasm32-unknown-unknown`, the target of the
//! playground's engine, has none: there std's clocks panic, so Lina reads
//! the time only through these functions, and what needs a clock fails
//! with an error that says so.

use std::time::{Instant, SystemTime};

/// Whether this build can read the system clock.
pub const AVAILABLE: bool = !cfg!(all(target_arch = "wasm32", target_os = "unknown"));

/// The current time, or `None` without a clock.
pub fn now() -> Option<SystemTime> {
    AVAILABLE.then(SystemTime::now)
}

/// The current instant of the monotonic clock, or `None` without a clock.
pub fn instant() -> Option<Instant> {
    AVAILABLE.then(Instant::now)
}

#[cfg(test)]
mod tests {
    #[test]
    fn this_build_reads_the_clock() {
        const { assert!(super::AVAILABLE) };
        assert!(super::now().is_some_and(|now| now > std::time::UNIX_EPOCH));
        assert!(super::instant().is_some());
    }
}
