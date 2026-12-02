//! A value that may be absent, with the reason.
//!
//! A value that could not be counted is held as absent, never as 0 (REQ-4):
//! a zero is a measurement, an absence is the lack of one. [`Measured`] keeps
//! the two apart and says why a value is missing, so a report can tell "this
//! source does not carry it" from "there were several answers and none was
//! chosen".
//!
//! ```text
//! Measured<T> = Present(T)
//!             | Absent(NotCarried)          the path has no such field
//!             | Absent(AmbiguousTranscript) several transcript answers differ
//! ```
//!
//! Invariant: an absent value always has a reason. There is no error type; an
//! absence is data, not a failure.

/// Why a value is absent.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum AbsentReason {
    /// The path the value would come from does not carry that field.
    NotCarried,
    /// Several transcript observations of one call disagreed and none was
    /// chosen (ADR-41).
    AmbiguousTranscript,
}

/// A value that is either there or absent for a stated reason.
///
/// It stops an unknown from being read as zero (REQ-4).
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum Measured<T> {
    /// The value was reported.
    Present(T),
    /// The value is not known, and this is why.
    Absent(AbsentReason),
}

impl<T> Measured<T> {
    /// Whether the value is absent, whatever the reason.
    pub fn is_absent(&self) -> bool {
        matches!(self, Self::Absent(_))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_value_is_absent_whatever_the_reason_and_a_present_zero_is_not() {
        assert!(Measured::<u64>::Absent(AbsentReason::NotCarried).is_absent());
        assert!(Measured::<u64>::Absent(AbsentReason::AmbiguousTranscript).is_absent());
        assert!(!Measured::Present(0u64).is_absent());
    }

    #[test]
    fn present_values_are_equal_when_their_contents_are() {
        assert_eq!(Measured::Present(4), Measured::Present(4));
        assert_ne!(Measured::Present(4), Measured::Present(5));
    }

    #[test]
    fn present_is_not_equal_to_absent_whatever_the_reason() {
        assert_ne!(
            Measured::Present(4),
            Measured::Absent(AbsentReason::NotCarried)
        );
        assert_ne!(
            Measured::Present(4),
            Measured::Absent(AbsentReason::AmbiguousTranscript)
        );
    }

    #[test]
    fn absent_is_not_equal_to_present_zero() {
        assert_ne!(
            Measured::<u64>::Absent(AbsentReason::NotCarried),
            Measured::Present(0)
        );
    }

    #[test]
    fn absences_with_different_reasons_differ() {
        assert_ne!(
            Measured::<u8>::Absent(AbsentReason::NotCarried),
            Measured::<u8>::Absent(AbsentReason::AmbiguousTranscript)
        );
    }
}
