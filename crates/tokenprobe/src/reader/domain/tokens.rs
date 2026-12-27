//! Token counts: the four kinds the provider reports, kept apart.
//!
//! A call reports input, output, cache reads and cache writes. They are four
//! numbers, never folded into fewer: cache reads are not input (REQ-5), and no
//! function here adds one kind into another, or one call's counts to another's.
//!
//! ```text
//! TokenCounts { input, output, cache_read, cache_write }
//! CacheWriteSplit { five_minutes, one_hour }   how cache writes divide by lifetime
//! ```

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
}

/// How cache writes divide by how long the cache entry lives.
///
/// The provider charges the two lifetimes differently, so the split is kept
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
}
