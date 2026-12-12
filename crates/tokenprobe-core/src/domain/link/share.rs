//! The share of the commits linked (REQ-11, REQ-31, ADR-73).
//!
//! ```text
//! Links --LinkShare::of--> LinkShare { record, estimate, unlinked }   over commits
//!                            count(part) | total() | ratio(part) -> Option<Ratio>
//!
//! Judgement::Linked, evidence a record    -> Record
//! Judgement::Linked, evidence an estimate -> Estimate   (only with estimates counted)
//! Judgement::Unlinked(any reason)         -> Unlinked
//! ```
//!
//! Invariants:
//!
//! - The share is over the commits judged, each once. A short hash that names
//!   no commit is not in it; it is counted by
//!   [`ShortCounts`](super::links::ShortCounts) (ADR-73).
//! - The total is the three parts added; no field holds it, so it cannot differ
//!   from them.
//! - A share over no commit has no value: [`LinkShare::ratio`] is `None`, never
//!   zero (REQ-31).
//!
//! The functions here return no error.

use crate::domain::call::increment;
use crate::domain::reconcile::Ratio;

use super::evidence::Strength;
use super::links::{Judgement, Links};

/// The share of REQ-11, over the commits judged, each once (ADR-73).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct LinkShare {
    record: u64,
    estimate: u64,
    unlinked: u64,
}

/// One part of the share.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SharePart {
    /// Linked, on evidence that is a record.
    Record,
    /// Linked, on evidence that is an estimate.
    Estimate,
    /// Not linked, whatever the reason.
    Unlinked,
}

impl LinkShare {
    /// The share of the commits of `links`, each judgement counted in one part.
    pub fn of(links: &Links) -> LinkShare {
        let mut share = LinkShare {
            record: 0,
            estimate: 0,
            unlinked: 0,
        };
        for judgement in links.commits().values() {
            let part = match judgement {
                Judgement::Linked(link) => match link.evidence().strength() {
                    Strength::Record => SharePart::Record,
                    Strength::Estimate => SharePart::Estimate,
                },
                Judgement::Unlinked(_) => SharePart::Unlinked,
            };
            increment(share.slot(part));
        }
        share
    }

    /// The commits in one part.
    pub fn count(&self, part: SharePart) -> u64 {
        match part {
            SharePart::Record => self.record,
            SharePart::Estimate => self.estimate,
            SharePart::Unlinked => self.unlinked,
        }
    }

    /// The number of commits judged: the three parts added.
    pub fn total(&self) -> u64 {
        self.record
            .saturating_add(self.estimate)
            .saturating_add(self.unlinked)
    }

    /// The part over the total; `None` when no commit was judged (REQ-31).
    pub fn ratio(&self, part: SharePart) -> Option<Ratio> {
        Ratio::of(self.count(part), self.total())
    }

    fn slot(&mut self, part: SharePart) -> &mut u64 {
        match part {
            SharePart::Record => &mut self.record,
            SharePart::Estimate => &mut self.estimate,
            SharePart::Unlinked => &mut self.unlinked,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::domain::commit::HashLookup;
    use crate::domain::commit::fixtures::{made, object, short_of};
    use crate::domain::link::links::EvidencePolicy;
    use crate::domain::link::links::fixtures::{
        adding, identified, kept_sightings, ledger, seen, succeeded, unidentified,
    };
    use crate::domain::link::sighting::{CallEnd, CallSpan, Printed, SightingContent};
    use crate::domain::observation::RunRef;

    const PARTS: [SharePart; 3] = [SharePart::Record, SharePart::Estimate, SharePart::Unlinked];

    /// A record (commit 3), an estimate (commit 4) and a commit that two runs
    /// claim (commit 5).
    fn one_of_each() -> Vec<SightingContent> {
        let (s1, s2) = (seen("s1"), seen("s2"));
        vec![
            identified(&s1, "t1", succeeded(&[3]), adding(vec![made(Some(2), 3)])),
            identified(&s1, "t2", succeeded(&[4]), CallSpan::NoMark),
            identified(&s1, "t3", succeeded(&[5]), CallSpan::NoMark),
            identified(&s2, "t4", succeeded(&[5]), CallSpan::NoMark),
        ]
    }

    fn share_of(contents: Vec<SightingContent>, policy: EvidencePolicy) -> LinkShare {
        let calls = ledger(&[("s1", RunRef::Main), ("s2", RunRef::Main)]);
        let links = Links::of(&calls, &kept_sightings(contents), policy);
        LinkShare::of(&links)
    }

    fn counts(share: &LinkShare) -> [u64; 3] {
        PARTS.map(|part| share.count(part))
    }

    #[test]
    fn each_commit_is_counted_in_one_part() {
        let share = share_of(one_of_each(), EvidencePolicy::WithEstimates);
        assert_eq!(counts(&share), [1, 1, 1]);
        assert_eq!(share.total(), 3);
    }

    #[test]
    fn a_share_over_no_commit_has_no_value() {
        let share = share_of(vec![], EvidencePolicy::WithEstimates);
        assert_eq!(counts(&share), [0, 0, 0]);
        assert_eq!(share.total(), 0);
        for part in PARTS {
            assert_eq!(share.ratio(part), None, "{part:?}");
        }
    }

    #[test]
    fn a_ratio_is_a_part_over_the_commits_judged() {
        let share = share_of(one_of_each(), EvidencePolicy::WithEstimates);
        for part in PARTS {
            assert_eq!(share.ratio(part), Ratio::of(1, 3), "{part:?}");
        }
        let records_only = share_of(one_of_each(), EvidencePolicy::RecordsOnly);
        assert_eq!(records_only.ratio(SharePart::Unlinked), Ratio::of(2, 3));
    }

    #[test]
    fn with_records_only_an_estimate_is_counted_as_not_linked() {
        let share = share_of(one_of_each(), EvidencePolicy::RecordsOnly);
        assert_eq!(counts(&share), [1, 0, 2]);
    }

    #[test]
    fn a_short_hash_that_names_no_commit_is_not_in_the_share() {
        let none = HashLookup::new(short_of(&object(8), 7), vec![]).expect("a prefix");
        let end = CallEnd::Succeeded(vec![Printed::Answered(none)]);
        let mut contents = one_of_each();
        contents.push(unidentified(&seen("s1"), end));
        let share = share_of(contents, EvidencePolicy::WithEstimates);
        assert_eq!(counts(&share), [1, 1, 1]);
        assert_eq!(share.total(), 3);
    }
}
