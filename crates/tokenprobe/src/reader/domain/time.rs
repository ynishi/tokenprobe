//! A point in time, as a value.
//!
//! The domain never reads a clock. A time it needs (when a call happened) is
//! carried in as a [`Timestamp`], counted in nanoseconds since the Unix epoch
//! so it orders and compares exactly, with no time zone and no calendar.
//!
//! Invariant: a `Timestamp` is whatever integer it was built from; there is no
//! way for it to be invalid, so this module has no error type.

/// A moment, in nanoseconds since the Unix epoch.
///
/// It is a plain count so that two moments compare exactly and the domain
/// stays free of a clock or a calendar.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Timestamp(i64);

impl Timestamp {
    /// Wraps a count of nanoseconds since the Unix epoch (negative before it).
    pub fn from_unix_nanos(nanos: i64) -> Self {
        Self(nanos)
    }

    /// The count of nanoseconds since the Unix epoch.
    pub fn as_unix_nanos(&self) -> i64 {
        self.0
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn nanos_read_back_as_given() {
        assert_eq!(
            Timestamp::from_unix_nanos(1_700_000_000_123_456_789).as_unix_nanos(),
            1_700_000_000_123_456_789
        );
    }

    #[test]
    fn negative_nanos_are_kept() {
        assert_eq!(Timestamp::from_unix_nanos(-5).as_unix_nanos(), -5);
    }

    #[test]
    fn earlier_moment_orders_before_later() {
        assert!(Timestamp::from_unix_nanos(1) < Timestamp::from_unix_nanos(2));
    }
}
