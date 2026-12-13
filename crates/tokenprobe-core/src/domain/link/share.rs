//! The share of the commits linked (REQ-11, REQ-31, ADR-73).
//!
//! ```text
//! Links --LinkShare::of--> LinkShare { record, estimate, unlinked }   over commits
//!                            count(part) | by_correction(part) | total()
//!                            | ratio(part) -> Option<Ratio>
//!
//! what decided the commit (Settled::linked)      part
//!   linked, on a record                          -> Record
//!   linked, on an estimate                       -> Estimate  (only with estimates counted)
//!   not linked, whatever the reason              -> Unlinked
//!
//! by_correction(part): how many of the part's commits a correction decided
//!                      (Decision::Corrected), whichever part they are in
//! ```
//!
//! Invariants:
//!
//! - The share is over the commits judged, each once. A short hash that names
//!   no commit is not in it, and neither is a correction of a commit no
//!   sighting claims; they are counted apart (ADR-73, ADR-79).
//!   A short hash is counted by [`ShortCounts`](super::links::ShortCounts).
//! - The total is the three parts added; no field holds it, so it cannot differ
//!   from them.
//! - A part says how many of its commits a correction decided, and that count
//!   is never more than the part's.
//! - A share over no commit has no value: [`LinkShare::ratio`] is `None`, never
//!   zero (REQ-31).
//!
//! The functions here return no error.

use crate::domain::call::increment;
use crate::domain::reconcile::Ratio;

use super::correction::Decision;
use super::evidence::Strength;
use super::links::Links;

/// The share of REQ-11, over the commits judged, each once (ADR-73).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct LinkShare {
    record: Counted,
    estimate: Counted,
    unlinked: Counted,
}

/// The commits of one part, and how many of them a correction decided.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
struct Counted {
    count: u64,
    by_correction: u64,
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
    /// The share of the commits of `links`, each decision counted in one part
    /// (what [`Settled::linked`](super::correction::Settled::linked) says), and
    /// in the count of the corrected ones when a correction decided it.
    pub fn of(links: &Links) -> LinkShare {
        let mut share = LinkShare {
            record: Counted::default(),
            estimate: Counted::default(),
            unlinked: Counted::default(),
        };
        for settled in links.commits().values() {
            let part = match settled.linked() {
                Some((_, Strength::Record)) => SharePart::Record,
                Some((_, Strength::Estimate)) => SharePart::Estimate,
                None => SharePart::Unlinked,
            };
            let slot = share.slot(part);
            increment(&mut slot.count);
            if matches!(settled.decision(), Decision::Corrected { .. }) {
                increment(&mut slot.by_correction);
            }
        }
        share
    }

    /// The commits in one part.
    pub fn count(&self, part: SharePart) -> u64 {
        self.held(part).count
    }

    /// How many of the commits in one part a correction decided.
    pub fn by_correction(&self, part: SharePart) -> u64 {
        self.held(part).by_correction
    }

    /// The number of commits judged: the three parts added.
    pub fn total(&self) -> u64 {
        self.record
            .count
            .saturating_add(self.estimate.count)
            .saturating_add(self.unlinked.count)
    }

    /// The part over the total; `None` when no commit was judged (REQ-31).
    pub fn ratio(&self, part: SharePart) -> Option<Ratio> {
        Ratio::of(self.count(part), self.total())
    }

    fn held(&self, part: SharePart) -> &Counted {
        match part {
            SharePart::Record => &self.record,
            SharePart::Estimate => &self.estimate,
            SharePart::Unlinked => &self.unlinked,
        }
    }

    fn slot(&mut self, part: SharePart) -> &mut Counted {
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
    use crate::domain::commit::fixtures::commit;
    use crate::domain::commit::fixtures::{made, object, short_of};
    use crate::domain::link::correction::{
        Correction, CorrectionKey, Corrections, KeptCorrection, Says,
    };
    use crate::domain::link::links::EvidencePolicy;
    use crate::domain::link::links::fixtures::{
        adding, identified, kept_sightings, ledger, seen, succeeded, unidentified,
    };
    use crate::domain::link::sighting::{CallEnd, CallSpan, Printed, SightingContent};
    use crate::domain::observation::RunRef;
    use crate::domain::time::Timestamp;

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
        let links = Links::of(
            &calls,
            &kept_sightings(contents),
            &Corrections::default(),
            policy,
        );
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

    fn corrected(byte: u8, n: u8, run: &str, says: Says) -> KeptCorrection {
        let correction = Correction::new(
            commit(byte),
            None,
            seen(run),
            says,
            Timestamp::from_unix_nanos(1),
        );
        KeptCorrection::new(CorrectionKey::from_sha256(&[n; 32]), correction)
    }

    #[test]
    fn a_commit_is_counted_by_what_decides_it_and_a_part_says_how_many_a_correction_decided() {
        let contents = one_of_each();
        let calls = ledger(&[("s1", RunRef::Main), ("s2", RunRef::Main)]);
        // Commit 3 (a record of s1) is removed, and commit 4 (an estimate of s1) is
        // said to be s2's, which is an estimate too, so it counts only with
        // estimates. Commit 5, which two runs claim, no correction decides.
        let corrections = Corrections::new(vec![
            corrected(3, 1, "s1", Says::NotMade),
            corrected(4, 2, "s2", Says::Made),
        ])
        .expect("one chain each");
        for (policy, expected, by_correction) in [
            (EvidencePolicy::WithEstimates, [0, 1, 2], [0, 1, 1]),
            (EvidencePolicy::RecordsOnly, [0, 0, 3], [0, 0, 2]),
        ] {
            let sightings = kept_sightings(contents.clone());
            let links = Links::of(&calls, &sightings, &corrections, policy);
            let share = LinkShare::of(&links);
            assert_eq!(counts(&share), expected, "{policy:?}");
            assert_eq!(share.total(), 3, "{policy:?}");
            assert_eq!(
                PARTS.map(|part| share.by_correction(part)),
                by_correction,
                "{policy:?}"
            );
        }
    }
}
