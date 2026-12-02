//! Reconciliation: how far the two paths agree.
//!
//! The event path and the transcript path both observe calls, and they should
//! tell the same story. [`Reconciliation`] counts the calls by where they stand
//! ([`Standing`]): those that agree, those seen by one path only, and those seen
//! by both with something found (REQ-30). The agreement is a ratio of calls, and
//! a range with no calls has no ratio instead of a made-up one (REQ-31).
//!
//! ```text
//! Calls --Reconciliation::of--> for each call:  Call::standing -> Standing
//!                                                counted in StandingCounts
//!                               findings of each call counted by kind
//!
//! calls     = the sum of the counts of Standing::ALL
//! agreement = Ratio::of(agreeing, calls)      None when there are no calls
//! verdict   = Disagree when a call stands where Standing::verdict says
//!             Disagree, Agree otherwise (also with no calls)
//! ```
//!
//! Invariants:
//!
//! - Where a call stands is [`Call::standing`](super::call::Call::standing) and
//!   whether that answers yes or no is [`Standing::verdict`]; to place a call
//!   in the counts this module asks nothing else of it.
//! - Every call is in exactly one standing, so the counts add up to the number
//!   of calls.
//! - A ratio has a denominator above zero: [`Ratio::of`] gives `None` for a
//!   zero denominator, the only case it has no value.

use super::call::{Calls, FindingCounts, Standing, StandingCounts, Verdict};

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
    standings: StandingCounts,
    findings: FindingCounts,
}

impl Reconciliation {
    /// Counts the calls by where they stand between the two paths (REQ-30).
    pub fn of(calls: &Calls) -> Reconciliation {
        let mut result = Reconciliation {
            standings: StandingCounts::default(),
            findings: FindingCounts::default(),
        };
        for call in calls.iter() {
            result.standings.tally(call.standing());
            result.findings.tally(call.findings());
        }
        result
    }

    /// What the range answers: [`Verdict::Disagree`] when a call stands where
    /// [`Standing::verdict`] says no, and [`Verdict::Agree`] otherwise, a range
    /// with no calls included.
    pub fn verdict(&self) -> Verdict {
        let disagrees = Standing::ALL.iter().any(|standing| {
            standing.verdict() == Verdict::Disagree && self.standings.get(*standing) > 0
        });
        if disagrees {
            Verdict::Disagree
        } else {
            Verdict::Agree
        }
    }

    /// How many calls stand in each [`Standing`].
    pub fn standings(&self) -> &StandingCounts {
        &self.standings
    }

    /// The number of calls.
    pub fn calls(&self) -> u64 {
        self.standings.total()
    }

    /// The calls both paths observed with nothing found.
    pub fn agreeing(&self) -> u64 {
        self.standings.get(Standing::Agrees)
    }

    /// The calls only the event path observed.
    pub fn event_only(&self) -> u64 {
        self.standings.get(Standing::EventOnly)
    }

    /// The calls only the transcript path observed.
    pub fn transcript_only(&self) -> u64 {
        self.standings.get(Standing::TranscriptOnly)
    }

    /// The calls both paths observed, with a finding.
    pub fn both_with_findings(&self) -> u64 {
        self.standings.get(Standing::BothWithFindings)
    }

    /// How many calls carry each kind of finding.
    pub fn findings(&self) -> &FindingCounts {
        &self.findings
    }

    /// Agreeing calls over all calls, or `None` when there are no calls
    /// (REQ-31).
    pub fn agreement(&self) -> Option<Ratio> {
        Ratio::of(self.agreeing(), self.calls())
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

    /// The counts of the standings add up to `expected`, the number of calls
    /// the range was made from.
    fn assert_classes_add_up(r: &Reconciliation, expected: u64) {
        assert_eq!(
            r.agreeing() + r.event_only() + r.transcript_only() + r.both_with_findings(),
            expected
        );
        let by_standing: u64 = Standing::ALL
            .iter()
            .map(|standing| r.standings().get(*standing))
            .sum();
        assert_eq!(by_standing, expected);
        assert_eq!(r.calls(), expected);
    }

    fn calls_of(specs: &[FactSpec]) -> Calls {
        let observations = specs
            .iter()
            .zip(1u128..)
            .map(|(spec, n)| spec.observation(n));
        Calls::from_observations(observations, &BTreeSet::new()).expect("no duplicate key")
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
        assert_classes_add_up(&r, 7);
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

    // ---- standing and verdict -------------------------------------------

    #[test]
    fn all_lists_every_standing_in_the_order_of_the_declaration() {
        assert_eq!(
            Standing::ALL,
            [
                Standing::Agrees,
                Standing::EventOnly,
                Standing::TranscriptOnly,
                Standing::BothWithFindings,
            ]
        );
    }

    #[test]
    fn only_the_agreeing_standing_answers_agree() {
        assert_eq!(Standing::Agrees.verdict(), Verdict::Agree);
        for standing in [
            Standing::EventOnly,
            Standing::TranscriptOnly,
            Standing::BothWithFindings,
        ] {
            assert_eq!(standing.verdict(), Verdict::Disagree, "{standing:?}");
        }
    }

    #[test]
    fn a_range_with_no_calls_has_nothing_in_any_standing_and_agrees() {
        let r = reconcile(&[], &BTreeSet::new());
        for standing in Standing::ALL {
            assert_eq!(r.standings().get(standing), 0, "{standing:?}");
        }
        assert_eq!(r.standings().total(), 0);
        assert_eq!(r.verdict(), Verdict::Agree);
    }

    #[test]
    fn each_call_is_counted_in_the_standing_it_stands_in() {
        let calls = calls_of(&[
            FactSpec::event("r1"),
            FactSpec::transcript("m1", "r1"),
            FactSpec::event("r2"),
            FactSpec::transcript("m1", "r3"),
            FactSpec::event("r4").tokens(1, 1, 1, 1),
            FactSpec::transcript("m1", "r4").tokens(2, 1, 1, 1),
        ]);
        let r = Reconciliation::of(&calls);
        // r1 agrees, r2 is seen by the events only, r3 by the transcript only,
        // r4 by both with differing tokens: one call in each standing.
        assert_eq!(r.standings().get(Standing::Agrees), 1);
        assert_eq!(r.standings().get(Standing::EventOnly), 1);
        assert_eq!(r.standings().get(Standing::TranscriptOnly), 1);
        assert_eq!(r.standings().get(Standing::BothWithFindings), 1);
        assert_eq!(r.standings().total(), 4);
        assert_classes_add_up(&r, 4);
    }

    #[test]
    fn the_verdict_is_agree_exactly_when_every_call_agrees() {
        let ranges = [
            (vec![], Verdict::Agree),
            (
                vec![FactSpec::event("r1"), FactSpec::transcript("m1", "r1")],
                Verdict::Agree,
            ),
            (vec![FactSpec::event("r1")], Verdict::Disagree),
            (vec![FactSpec::transcript("m1", "r1")], Verdict::Disagree),
            (
                vec![FactSpec::event("r1").tokens(1, 1, 1, 2).split(1, 2)],
                Verdict::Disagree,
            ),
            (
                vec![
                    FactSpec::transcript("m1", "r1"),
                    FactSpec::transcript("m2", "r1"),
                ],
                Verdict::Disagree,
            ),
            (
                vec![
                    FactSpec::event("r1").tokens(1, 1, 1, 1),
                    FactSpec::transcript("m1", "r1").tokens(2, 1, 1, 1),
                ],
                Verdict::Disagree,
            ),
            (
                vec![
                    FactSpec::event("r1"),
                    FactSpec::transcript("m1", "r1"),
                    FactSpec::event("r2"),
                ],
                Verdict::Disagree,
            ),
        ];
        for (number, (specs, expected)) in ranges.iter().enumerate() {
            let r = reconcile(specs, &BTreeSet::new());
            assert_eq!(r.verdict(), *expected, "range {number}");
            // The condition the exit code used to be decided by.
            let all_agree = r.agreeing() == r.calls();
            assert_eq!(r.verdict() == Verdict::Agree, all_agree, "range {number}");
        }
    }

    #[test]
    fn a_one_path_call_with_a_finding_makes_the_verdict_disagree() {
        let r = reconcile(
            &[FactSpec::event("r1").tokens(1, 1, 1, 2).split(1, 2)],
            &BTreeSet::new(),
        );
        assert_eq!(r.verdict(), Verdict::Disagree);
    }

    #[test]
    fn a_differing_received_key_makes_the_verdict_disagree() {
        let differing: BTreeSet<ObservationKey> =
            [ObservationKey::Event(request("r1"))].into_iter().collect();
        let r = reconcile(
            &[FactSpec::event("r1"), FactSpec::transcript("m1", "r1")],
            &differing,
        );
        assert_eq!(r.verdict(), Verdict::Disagree);
    }
}
