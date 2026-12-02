//! Token counts: the four kinds the provider reports, kept apart.
//!
//! A call reports input, output, cache reads and cache writes. They are four
//! numbers, never folded into fewer: cache reads are not input (REQ-5), and no
//! function here adds cache into input. The sum of all four is
//! [`TokenCounts::total`].
//!
//! ```text
//! TokenCounts { input, output, cache_read, cache_write }
//!    |-- total()            -> Result<u64, TokenError>   sum of the four
//!    |-- checked_add(other) -> Result<TokenCounts, TokenError>
//!    `-- diff(other)        -> Option<TokenDiff>         None when equal
//!
//! CacheWriteSplit { five_minutes, one_hour }   how cache writes divide by lifetime
//!    |-- sum()              -> Result<u64, TokenError>
//!    `-- checked_add(other) -> Result<CacheWriteSplit, TokenError>
//! ```
//!
//! Invariants: every count is a `u64`, and every sum is checked: a sum that
//! does not fit is an error, never a wrapped or clipped number. [`TokenCounts::diff`]
//! is the one place two token counts are compared for sameness.
//!
//! # Errors
//!
//! [`TokenError::Overflow`] means a sum would not fit in a `u64`. Real token
//! counts are far below that, so it means a count read from the wrong field or
//! a total over an implausible range: check the inputs rather than retrying.

/// A sum of token counts that does not fit.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum TokenError {
    /// A sum would exceed `u64::MAX`.
    #[error("a token sum does not fit in 64 bits")]
    Overflow,
}

/// The four token counts one call reports.
///
/// Kept as four numbers so no reading can fold cache into input (REQ-5).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct TokenCounts {
    input: u64,
    output: u64,
    cache_read: u64,
    cache_write: u64,
}

impl TokenCounts {
    /// Builds the four counts as reported.
    pub fn new(input: u64, output: u64, cache_read: u64, cache_write: u64) -> Self {
        Self {
            input,
            output,
            cache_read,
            cache_write,
        }
    }

    /// Tokens sent as input, not counting cache reads (REQ-5).
    pub fn input(&self) -> u64 {
        self.input
    }

    /// Tokens the model produced.
    pub fn output(&self) -> u64 {
        self.output
    }

    /// Tokens served from the cache.
    pub fn cache_read(&self) -> u64 {
        self.cache_read
    }

    /// Tokens written to the cache.
    pub fn cache_write(&self) -> u64 {
        self.cache_write
    }

    /// The sum of all four counts: the single "all tokens" figure.
    pub fn total(&self) -> Result<u64, TokenError> {
        self.input
            .checked_add(self.output)
            .and_then(|sum| sum.checked_add(self.cache_read))
            .and_then(|sum| sum.checked_add(self.cache_write))
            .ok_or(TokenError::Overflow)
    }

    /// Adds two counts kind by kind, so totals over many calls cannot wrap.
    pub fn checked_add(&self, other: &TokenCounts) -> Result<TokenCounts, TokenError> {
        Ok(Self {
            input: self
                .input
                .checked_add(other.input)
                .ok_or(TokenError::Overflow)?,
            output: self
                .output
                .checked_add(other.output)
                .ok_or(TokenError::Overflow)?,
            cache_read: self
                .cache_read
                .checked_add(other.cache_read)
                .ok_or(TokenError::Overflow)?,
            cache_write: self
                .cache_write
                .checked_add(other.cache_write)
                .ok_or(TokenError::Overflow)?,
        })
    }

    /// Compares the event's counts (`self`) with the transcript's (`other`).
    ///
    /// It is the one place two token counts are judged the same. `None` means
    /// they are equal; otherwise the pair is returned so a report can show
    /// both values (ADR-41).
    pub fn diff(&self, other: &TokenCounts) -> Option<TokenDiff> {
        if self == other {
            None
        } else {
            Some(TokenDiff {
                event: *self,
                transcript: *other,
            })
        }
    }
}

/// The two token counts of a call whose paths disagree.
///
/// It keeps both values so the disagreement can be shown, not just flagged.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct TokenDiff {
    event: TokenCounts,
    transcript: TokenCounts,
}

impl TokenDiff {
    /// What the event reported; the value the call uses (ADR-41).
    pub fn event(&self) -> &TokenCounts {
        &self.event
    }

    /// What the transcript reported.
    pub fn transcript(&self) -> &TokenCounts {
        &self.transcript
    }
}

/// How cache writes divide by how long the cache entry lives.
///
/// The provider prices the two lifetimes differently, so the split is kept
/// beside the cache-write count.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct CacheWriteSplit {
    five_minutes: u64,
    one_hour: u64,
}

impl CacheWriteSplit {
    /// Builds the split as reported.
    pub fn new(five_minutes: u64, one_hour: u64) -> Self {
        Self {
            five_minutes,
            one_hour,
        }
    }

    /// Cache-write tokens whose entry lives five minutes.
    pub fn five_minutes(&self) -> u64 {
        self.five_minutes
    }

    /// Cache-write tokens whose entry lives one hour.
    pub fn one_hour(&self) -> u64 {
        self.one_hour
    }

    /// The two lifetimes added, to be checked against the cache-write count.
    pub fn sum(&self) -> Result<u64, TokenError> {
        self.five_minutes
            .checked_add(self.one_hour)
            .ok_or(TokenError::Overflow)
    }

    /// Adds two splits lifetime by lifetime, so totals cannot wrap.
    pub fn checked_add(&self, other: &CacheWriteSplit) -> Result<CacheWriteSplit, TokenError> {
        Ok(Self {
            five_minutes: self
                .five_minutes
                .checked_add(other.five_minutes)
                .ok_or(TokenError::Overflow)?,
            one_hour: self
                .one_hour
                .checked_add(other.one_hour)
                .ok_or(TokenError::Overflow)?,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn getters_return_each_kind_as_given() {
        let counts = TokenCounts::new(1, 2, 3, 4);
        assert_eq!(
            (
                counts.input(),
                counts.output(),
                counts.cache_read(),
                counts.cache_write()
            ),
            (1, 2, 3, 4)
        );
    }

    #[test]
    fn total_is_the_sum_of_the_four_kinds() {
        assert_eq!(TokenCounts::new(1, 20, 300, 4000).total(), Ok(4321));
    }

    #[test]
    fn total_of_zeros_is_zero() {
        assert_eq!(TokenCounts::new(0, 0, 0, 0).total(), Ok(0));
    }

    #[test]
    fn total_overflow_is_an_error() {
        assert_eq!(
            TokenCounts::new(u64::MAX, 1, 0, 0).total(),
            Err(TokenError::Overflow)
        );
        assert_eq!(
            TokenCounts::new(0, 0, 0, u64::MAX).total(),
            Ok(u64::MAX),
            "the largest value that still fits is not an overflow"
        );
    }

    #[test]
    fn checked_add_adds_kind_by_kind_and_does_not_mix_kinds() {
        let sum = TokenCounts::new(1, 2, 3, 4)
            .checked_add(&TokenCounts::new(10, 20, 30, 40))
            .expect("fits");
        assert_eq!(sum, TokenCounts::new(11, 22, 33, 44));
    }

    #[test]
    fn checked_add_overflow_in_any_kind_is_an_error() {
        let max = TokenCounts::new(u64::MAX, u64::MAX, u64::MAX, u64::MAX);
        for one in [
            TokenCounts::new(1, 0, 0, 0),
            TokenCounts::new(0, 1, 0, 0),
            TokenCounts::new(0, 0, 1, 0),
            TokenCounts::new(0, 0, 0, 1),
        ] {
            assert_eq!(max.checked_add(&one), Err(TokenError::Overflow));
        }
    }

    #[test]
    fn diff_of_equal_counts_is_none() {
        let a = TokenCounts::new(1, 2, 3, 4);
        assert_eq!(a.diff(&a), None);
    }

    #[test]
    fn diff_keeps_both_values_with_event_first() {
        let event = TokenCounts::new(1, 2, 3, 4);
        let transcript = TokenCounts::new(1, 2, 3, 5);
        let diff = event.diff(&transcript).expect("they differ");
        assert_eq!(diff.event(), &event);
        assert_eq!(diff.transcript(), &transcript);
    }

    #[test]
    fn diff_sees_a_difference_in_each_single_kind() {
        let base = TokenCounts::new(1, 1, 1, 1);
        for other in [
            TokenCounts::new(2, 1, 1, 1),
            TokenCounts::new(1, 2, 1, 1),
            TokenCounts::new(1, 1, 2, 1),
            TokenCounts::new(1, 1, 1, 2),
        ] {
            assert!(base.diff(&other).is_some());
        }
    }

    #[test]
    fn split_sum_adds_the_two_lifetimes() {
        assert_eq!(CacheWriteSplit::new(30, 12).sum(), Ok(42));
    }

    #[test]
    fn split_sum_overflow_is_an_error() {
        assert_eq!(
            CacheWriteSplit::new(u64::MAX, 1).sum(),
            Err(TokenError::Overflow)
        );
    }

    #[test]
    fn split_checked_add_adds_lifetime_by_lifetime() {
        let sum = CacheWriteSplit::new(1, 2)
            .checked_add(&CacheWriteSplit::new(10, 20))
            .expect("fits");
        assert_eq!((sum.five_minutes(), sum.one_hour()), (11, 22));
    }

    #[test]
    fn split_checked_add_overflow_is_an_error() {
        assert_eq!(
            CacheWriteSplit::new(0, u64::MAX).checked_add(&CacheWriteSplit::new(0, 1)),
            Err(TokenError::Overflow)
        );
    }
}
