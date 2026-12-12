//! What one commit sighting claims, and whether each claim is a record or an
//! estimate (ADR-10, ADR-61, ADR-63; TERM-6).
//!
//! The claims are worked out by
//! [`SightingContent::claims`](super::sighting::SightingContent::claims), and
//! this module holds the values it returns: a [`SightingClaims`] has one
//! [`Evidence`] per commit and one [`ShortClaim`] per printed short hash that
//! names no commit.
//!
//! ```text
//! Evidence (the kind of evidence, with the entries it rests on)
//!   NamedAndAdded(entries)      named in the output and among the entries added
//!   NamedOnly                   named in the output, not among the entries added
//!   AddedOnly(entries)          among the entries added, not named
//!   AddedInFailedCall(entries)  among the entries added of a call that failed
//!
//! Evidence::strength:  NamedAndAdded -> Record
//!                      NamedOnly | AddedOnly | AddedInFailedCall -> Estimate
//! ```
//!
//! Invariants:
//!
//! - Each kind of evidence holds the entries it rests on, at least one where it
//!   rests on any, so a kind and its entries cannot disagree.
//! - Whether evidence is a record or an estimate is [`Evidence::strength`]
//!   alone. `Record` here means a record as far as one sighting can say: that no
//!   other call's span holds the entry is worked out over all the sightings
//!   (ADR-61, ADR-66).
//!
//! The functions here return no error.

use std::collections::BTreeMap;

use crate::domain::commit::{CommitHash, ShortHash, UnresolvedReason};
use crate::domain::journal::PlacedEntry;
use crate::domain::nonempty::NonEmpty;

/// What one sighting claims (ADR-66: worked out from the sighting, in one place).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SightingClaims {
    commits: BTreeMap<CommitHash, Evidence>,
    shorts: Vec<ShortClaim>,
}

impl SightingClaims {
    /// The claims of one sighting. Made by
    /// [`SightingContent::claims`](super::sighting::SightingContent::claims) alone.
    pub(super) fn new(commits: BTreeMap<CommitHash, Evidence>, shorts: Vec<ShortClaim>) -> Self {
        Self { commits, shorts }
    }

    /// One claim per commit, in the order of the commits.
    pub fn commits(&self) -> &BTreeMap<CommitHash, Evidence> {
        &self.commits
    }

    /// The printed short hashes that name no commit, in the order printed.
    pub fn shorts(&self) -> &[ShortClaim] {
        &self.shorts
    }
}

/// The kind of evidence a call has that it made a commit, with the entries it
/// rests on (REQ-10: each pair keeps the kind of evidence it rests on).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Evidence {
    /// Named in the output and among the entries read as added (ADR-61).
    NamedAndAdded(NonEmpty<PlacedEntry>),
    /// Named in the output and not among the entries read as added (ADR-61:
    /// "named in the output and not among the entries added").
    NamedOnly,
    /// Among the entries read as added and not named (ADR-63).
    AddedOnly(NonEmpty<PlacedEntry>),
    /// Among the entries read as added for a call that failed, whose output is
    /// not read (ADR-61).
    AddedInFailedCall(NonEmpty<PlacedEntry>),
}

impl Evidence {
    /// Record or estimate: the one rule (ADR-10, ADR-61, ADR-63).
    ///
    /// Named in the output and among the entries added is a record; every other
    /// kind is an estimate. The rest of ADR-61's condition for a record, that no
    /// other call's span holds the entry, cannot be told from one sighting and is
    /// not said here.
    pub fn strength(&self) -> Strength {
        match self {
            Self::NamedAndAdded(_) => Strength::Record,
            Self::NamedOnly | Self::AddedOnly(_) | Self::AddedInFailedCall(_) => Strength::Estimate,
        }
    }

    /// The entries the evidence rests on, in the order they were read; none for
    /// [`Evidence::NamedOnly`].
    pub fn held(&self) -> &[PlacedEntry] {
        match self {
            Self::NamedAndAdded(held) | Self::AddedOnly(held) | Self::AddedInFailedCall(held) => {
                held.as_slice()
            }
            Self::NamedOnly => &[],
        }
    }
}

/// Whether evidence is a record or an estimate (TERM-6). Ordered: an estimate is
/// weaker than a record.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Strength {
    /// Evidence that is an estimate.
    Estimate,
    /// Evidence that is a record.
    Record,
}

/// A printed short hash that names no commit (ADR-60): not linked. One per short
/// hash in a sighting, the first printed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ShortClaim {
    /// The repository answered, and the answer names no one commit.
    Unresolved {
        /// The short hash that was printed.
        short: ShortHash,
        /// Why the answer names no one commit.
        why: UnresolvedReason,
    },
    /// The answer could not be read.
    Unanswered(ShortHash),
}

impl ShortClaim {
    /// The short hash that was printed.
    pub(super) fn short(&self) -> &ShortHash {
        match self {
            Self::Unresolved { short, .. } | Self::Unanswered(short) => short,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::domain::commit::fixtures::made;
    use crate::domain::journal::fixtures::placed;
    use crate::domain::journal::{JournalId, JournalPlace};
    use std::num::NonZeroU64;

    fn one_entry() -> NonEmpty<PlacedEntry> {
        let journal = JournalId::from_sha256(&[1; 32]);
        let place = JournalPlace::new(NonZeroU64::new(4).expect("a place is 1 or more"));
        NonEmpty::with_head(placed(journal, place, made(Some(1), 2)), vec![])
    }

    #[test]
    fn evidence_is_a_record_or_an_estimate_by_its_kind() {
        let cases = [
            (Evidence::NamedAndAdded(one_entry()), Strength::Record),
            (Evidence::NamedOnly, Strength::Estimate),
            (Evidence::AddedOnly(one_entry()), Strength::Estimate),
            (Evidence::AddedInFailedCall(one_entry()), Strength::Estimate),
        ];
        assert_eq!(cases.len(), 4);
        for (evidence, strength) in cases {
            assert_eq!(evidence.strength(), strength, "{evidence:?}");
        }
        assert!(Strength::Estimate < Strength::Record);
    }
}
