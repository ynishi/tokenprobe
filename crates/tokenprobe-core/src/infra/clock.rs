//! The system clock as the ledger's [`Clock`].
//!
//! ```text
//! SystemTime::now() ──duration since the Unix epoch──> nanoseconds (i64) ──> Timestamp
//! ```
//!
//! Invariant: the time is converted with checked operations only, so a time
//! that cannot be counted is an error and never a wrapped or clipped number.
//!
//! # Errors
//!
//! - [`ClockError::BeforeEpoch`]: the system clock reads a time before 1970.
//!   Set the clock.
//! - [`ClockError::OutOfRange`]: the system clock reads a time more than about
//!   292 years after 1970, which a 64-bit count of nanoseconds cannot hold. Set
//!   the clock.

use std::time::{SystemTime, UNIX_EPOCH};

use crate::app::ports::{Clock, ClockError};
use crate::domain::time::Timestamp;

/// Reads the time of the operating system.
#[derive(Debug, Clone, Copy, Default)]
pub struct SystemClock;

impl Clock for SystemClock {
    fn now(&self) -> Result<Timestamp, ClockError> {
        let since_epoch = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map_err(|_| ClockError::BeforeEpoch)?;
        let nanos = i64::try_from(since_epoch.as_nanos()).map_err(|_| ClockError::OutOfRange)?;
        Ok(Timestamp::from_unix_nanos(nanos))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_time_read_is_after_2020() {
        // 2020-01-01T00:00:00Z in nanoseconds since the epoch.
        let floor = 1_577_836_800_000_000_000;
        let now = SystemClock.now().expect("the clock reads");
        assert!(now.as_unix_nanos() > floor);
    }
}
