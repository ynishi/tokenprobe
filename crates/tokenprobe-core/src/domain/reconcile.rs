//! Reconciliation: how far the two paths agree.
//!
//! The event path and the transcript path both observe calls, and they should
//! tell the same story. [`Reconciliation`] counts the calls by how they stand:
//! those that agree, those seen by one path only, and those seen by both with
//! something found (REQ-30). The agreement is a ratio of calls, and a range
//! with no calls has no ratio instead of a made-up one (REQ-31).
//!
//! ```text
//! Calls --Reconciliation::of--> for each call:
//!                                 agrees()                  -> agreeing
//!                                 else EventOnly            -> event_only
//!                                 else TranscriptOnly       -> transcript_only
//!                                 else (Both, with findings)-> both_with_findings
//!                               findings of each call counted by kind
//!
//! calls = agreeing + event_only + transcript_only + both_with_findings
//! agreement = Ratio::of(agreeing, calls)      None when there are no calls
//! ```
//!
//! Invariants:
//!
//! - Whether a call agrees is [`Call::agrees`](super::call::Call::agrees); this
//!   module counts it, with the call's presence.
//! - Every call is in exactly one of the four classes, so their counts add up
//!   to the number of calls.
//! - A ratio has a denominator above zero: [`Ratio::of`] gives `None` for a
//!   zero denominator, the only case it has no value.

use super::call::{Calls, FindingCounts, Presence, increment};

/// A count over a count, kept as the two numbers rather than a float.
///
/// Keeping both numbers lets a report show "7 of 9" and compute a percentage
/// at the edge.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Ratio {
    numerator: u64,
    denominator: u64,
}

impl Ratio {
    /// The ratio of `numerator` to `denominator`, or `None` when the
    /// denominator is zero.
    ///
    /// `None` has this one meaning (a ratio over nothing has no value), so a
    /// caller never has to read it as zero percent.
    pub fn of(numerator: u64, denominator: u64) -> Option<Ratio> {
        if denominator == 0 {
            None
        } else {
            Some(Self {
                numerator,
                denominator,
            })
        }
    }

    /// The part.
    pub fn numerator(&self) -> u64 {
        self.numerator
    }

    /// The whole; never zero.
    pub fn denominator(&self) -> u64 {
        self.denominator
    }
}

/// The agreement between the two paths over a range of calls (REQ-30).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Reconciliation {
    calls: u64,
    agreeing: u64,
    event_only: u64,
    transcript_only: u64,
    both_with_findings: u64,
    findings: FindingCounts,
}

impl Reconciliation {
    /// Counts the calls by how they stand between the two paths (REQ-30).
    pub fn of(calls: &Calls) -> Reconciliation {
        let mut result = Reconciliation {
            calls: 0,
            agreeing: 0,
            event_only: 0,
            transcript_only: 0,
            both_with_findings: 0,
            findings: FindingCounts::default(),
        };
        for call in calls.iter() {
            increment(&mut result.calls);
            let class = if call.agrees() {
                &mut result.agreeing
            } else {
                match call.presence() {
                    Presence::EventOnly => &mut result.event_only,
                    Presence::TranscriptOnly => &mut result.transcript_only,
                    Presence::Both => &mut result.both_with_findings,
                }
            };
            increment(class);
            result.findings.tally(call.findings());
        }
        result
    }

    /// The number of calls.
    pub fn calls(&self) -> u64 {
        self.calls
    }

    /// The calls both paths observed with nothing found.
    pub fn agreeing(&self) -> u64 {
        self.agreeing
    }

    /// The calls only the event path observed.
    pub fn event_only(&self) -> u64 {
        self.event_only
    }

    /// The calls only the transcript path observed.
    pub fn transcript_only(&self) -> u64 {
        self.transcript_only
    }

    /// The calls both paths observed, with a finding.
    pub fn both_with_findings(&self) -> u64 {
        self.both_with_findings
    }

    /// How many calls carry each kind of finding.
    pub fn findings(&self) -> &FindingCounts {
        &self.findings
    }

    /// Agreeing calls over all calls, or `None` when there are no calls
    /// (REQ-31).
    pub fn agreement(&self) -> Option<Ratio> {
        Ratio::of(self.agreeing, self.calls)
    }
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeSet;

    use super::*;
    use crate::domain::call::FindingKind;
    use crate::domain::observation::ObservationKey;
    use crate::domain::observation::fixtures::{FactSpec, request};

    fn reconcile(specs: &[FactSpec], differing: &BTreeSet<ObservationKey>) -> Reconciliation {
        let observations = specs
            .iter()
            .zip(1u128..)
            .map(|(spec, n)| spec.observation(n));
        let calls = Calls::from_observations(observations, differing).expect("no duplicate key");
        Reconciliation::of(&calls)
    }

    fn assert_classes_add_up(r: &Reconciliation) {
        assert_eq!(
            r.calls(),
            r.agreeing() + r.event_only() + r.transcript_only() + r.both_with_findings()
        );
    }

    // ---- the ratio ------------------------------------------------------

    #[test]
    fn ratio_over_zero_is_none() {
        assert_eq!(Ratio::of(0, 0), None);
        assert_eq!(Ratio::of(5, 0), None);
    }

    #[test]
    fn ratio_keeps_both_numbers() {
        let ratio = Ratio::of(3, 4).expect("denominator is not zero");
        assert_eq!((ratio.numerator(), ratio.denominator()), (3, 4));
    }

    #[test]
    fn zero_over_a_positive_denominator_is_a_ratio_not_none() {
        assert_eq!(Ratio::of(0, 5).map(|r| r.numerator()), Some(0));
    }

    #[test]
    fn no_calls_give_zero_everywhere_and_no_agreement() {
        let r = reconcile(&[], &BTreeSet::new());
        assert_eq!(
            (
                r.calls(),
                r.agreeing(),
                r.event_only(),
                r.transcript_only(),
                r.both_with_findings()
            ),
            (0, 0, 0, 0, 0)
        );
        assert_eq!(r.agreement(), None);
    }

    // ---- one fixture per presence and finding combination ---------------

    #[test]
    fn a_call_in_both_paths_with_no_finding_is_agreeing() {
        let r = reconcile(
            &[FactSpec::event("r1"), FactSpec::transcript("m1", "r1")],
            &BTreeSet::new(),
        );
        assert_eq!((r.calls(), r.agreeing(), r.both_with_findings()), (1, 1, 0));
        assert_eq!(r.agreement(), Ratio::of(1, 1));
    }

    #[test]
    fn an_event_only_call_is_event_only_and_not_agreeing() {
        let r = reconcile(&[FactSpec::event("r1")], &BTreeSet::new());
        assert_eq!(
            (r.calls(), r.agreeing(), r.event_only(), r.transcript_only()),
            (1, 0, 1, 0)
        );
        assert_eq!(r.agreement(), Ratio::of(0, 1));
    }

    #[test]
    fn a_transcript_only_call_is_transcript_only_and_not_agreeing() {
        let r = reconcile(&[FactSpec::transcript("m1", "r1")], &BTreeSet::new());
        assert_eq!(
            (r.calls(), r.agreeing(), r.event_only(), r.transcript_only()),
            (1, 0, 0, 1)
        );
    }

    #[test]
    fn a_call_in_both_paths_with_differing_tokens_is_both_with_findings() {
        let r = reconcile(
            &[
                FactSpec::event("r1").tokens(1, 1, 1, 2),
                FactSpec::transcript("m1", "r1").tokens(2, 1, 1, 2),
            ],
            &BTreeSet::new(),
        );
        assert_eq!((r.calls(), r.agreeing(), r.both_with_findings()), (1, 0, 1));
        assert_eq!(r.findings().get(FindingKind::TokensDiffer), 1);
    }

    #[test]
    fn a_differing_received_key_makes_an_otherwise_agreeing_call_not_agree() {
        let differing: BTreeSet<ObservationKey> =
            [ObservationKey::Event(request("r1"))].into_iter().collect();
        let r = reconcile(
            &[FactSpec::event("r1"), FactSpec::transcript("m1", "r1")],
            &differing,
        );
        assert_eq!((r.calls(), r.agreeing(), r.both_with_findings()), (1, 0, 1));
        assert_eq!(r.findings().get(FindingKind::DifferingReceived), 1);
    }

    #[test]
    fn a_one_path_call_with_a_finding_is_counted_by_its_presence_and_by_its_finding() {
        let r = reconcile(
            &[FactSpec::event("r1").tokens(1, 1, 1, 2).split(1, 2)],
            &BTreeSet::new(),
        );
        assert_eq!((r.event_only(), r.both_with_findings()), (1, 0));
        assert_eq!(r.findings().get(FindingKind::SplitMismatch), 1);
    }

    #[test]
    fn a_mixed_range_counts_each_class_and_the_classes_add_up_to_the_calls() {
        let differing: BTreeSet<ObservationKey> =
            [ObservationKey::Event(request("r6"))].into_iter().collect();
        let r = reconcile(
            &[
                // r1, r2: agree
                FactSpec::event("r1"),
                FactSpec::transcript("m1", "r1"),
                FactSpec::event("r2"),
                FactSpec::transcript("m1", "r2"),
                // r3: event only
                FactSpec::event("r3"),
                // r4, r5: transcript only (r5 has several transcripts)
                FactSpec::transcript("m1", "r4"),
                FactSpec::transcript("m1", "r5"),
                FactSpec::transcript("m2", "r5"),
                // r6: both, differing received
                FactSpec::event("r6"),
                FactSpec::transcript("m1", "r6"),
                // r7: both, tokens differ
                FactSpec::event("r7").tokens(1, 1, 1, 2),
                FactSpec::transcript("m1", "r7").tokens(9, 1, 1, 2),
            ],
            &differing,
        );
        assert_eq!(r.calls(), 7);
        assert_eq!(r.agreeing(), 2);
        assert_eq!(r.event_only(), 1);
        assert_eq!(r.transcript_only(), 2);
        assert_eq!(r.both_with_findings(), 2);
        assert_classes_add_up(&r);
        assert_eq!(r.agreement(), Ratio::of(2, 7));
        assert_eq!(
            r.findings().get(FindingKind::SeveralTranscriptObservations),
            1
        );
        assert_eq!(r.findings().get(FindingKind::DifferingReceived), 1);
        assert_eq!(r.findings().get(FindingKind::TokensDiffer), 1);
    }

    #[test]
    fn agreement_of_a_range_where_every_call_agrees_is_all_of_them() {
        let r = reconcile(
            &[
                FactSpec::event("r1"),
                FactSpec::transcript("m1", "r1"),
                FactSpec::event("r2"),
                FactSpec::transcript("m1", "r2"),
            ],
            &BTreeSet::new(),
        );
        assert_eq!(r.agreeing(), r.calls());
        assert_eq!(r.agreement(), Ratio::of(2, 2));
    }

    #[test]
    fn calls_whose_paths_disagree_about_a_field_are_counted_by_that_finding() {
        let r = reconcile(
            &[
                FactSpec::event("r1").model("a"),
                FactSpec::transcript("m1", "r1").model("b"),
                FactSpec::event("r2").session("x"),
                FactSpec::transcript("m1", "r2").session("y"),
                FactSpec::event("r3"),
                FactSpec::transcript("m1", "r3"),
            ],
            &BTreeSet::new(),
        );
        assert_eq!(r.findings().get(FindingKind::FieldsDiffer), 2);
        assert_eq!((r.agreeing(), r.both_with_findings()), (1, 2));
    }

    #[test]
    fn a_call_whose_splits_differ_across_paths_does_not_agree() {
        let r = reconcile(
            &[
                FactSpec::event("r1").split(1, 1),
                FactSpec::transcript("m1", "r1").split(2, 0),
            ],
            &BTreeSet::new(),
        );
        assert_eq!(r.findings().get(FindingKind::SplitDiffers), 1);
        assert_eq!(r.findings().get(FindingKind::TokensDiffer), 0);
        assert_eq!((r.agreeing(), r.both_with_findings()), (0, 1));
    }
}
