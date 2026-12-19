//! Reconciliation: how far the two paths agree.
//!
//! The event path and the transcript path both observe calls, and they should
//! tell the same story. [`Reconciliation`] counts the calls by where they stand
//! ([`Standing`]): those that agree, those that agree with something to tell,
//! those the events alone observed and the record does not carry, those seen by
//! one path only that the other should have, and those with a finding that
//! points to a disagreement (REQ-30). The share that agree is a ratio of the
//! calls both paths can be asked about, and a range with none to ask about has
//! no ratio instead of a made-up one (REQ-31).
//!
//! ```text
//! Calls --Reconciliation::of--> for each call:  Call::standing -> Standing
//!                                                counted in StandingCounts
//!                               findings of each call counted by kind
//!
//! calls      = the sum of the counts of Standing::ALL
//! comparable = the calls in a standing with Standing::is_comparable
//!              (the calls outside the record are not)
//! comparable_agreement
//!            = Ratio::of(agreeing + agreeing_marked, comparable)
//!                                        None when there are none to ask about
//! verdict    = Disagree when a call stands where Standing::verdict says
//!              Disagree, Agree otherwise (also with no calls)
//! events     = Received when a call was observed by the event path
//!              (Call::observed_by), NoneReceived otherwise (also with no calls)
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

use super::call::{Calls, FindingCounts, ObservedBy, Standing, StandingCounts, Verdict};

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

/// Whether the event path holds any call of a range: when it holds none, the
/// calls of the range were not received as events (none was listened to, or
/// every one was lost; ADR-59 tells no cause apart), and every call of it is
/// one the two paths disagree on.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RangeEvents {
    /// The events hold at least one call of the range.
    Received,
    /// The events hold no call of the range.
    NoneReceived,
}

/// The agreement between the two paths over a range of calls (REQ-30).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Reconciliation {
    standings: StandingCounts,
    findings: FindingCounts,
    events: RangeEvents,
}

impl Reconciliation {
    /// Counts the calls by where they stand between the two paths (REQ-30).
    pub fn of(calls: &Calls) -> Reconciliation {
        let mut result = Reconciliation {
            standings: StandingCounts::default(),
            findings: FindingCounts::default(),
            events: RangeEvents::NoneReceived,
        };
        for call in calls.iter() {
            result.standings.tally(call.standing());
            result.findings.tally(call.findings());
            if matches!(call.observed_by(), ObservedBy::EventOnly | ObservedBy::Both) {
                result.events = RangeEvents::Received;
            }
        }
        result
    }

    /// Whether the events hold any call of the range ([`ObservedBy::EventOnly`]
    /// or [`ObservedBy::Both`]). A range with no calls is
    /// [`RangeEvents::NoneReceived`].
    pub fn events(&self) -> RangeEvents {
        self.events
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

    /// How many calls carry each kind of finding.
    pub fn findings(&self) -> &FindingCounts {
        &self.findings
    }

    /// The calls both paths can be asked about: those in a standing with
    /// [`Standing::is_comparable`].
    pub fn comparable(&self) -> u64 {
        Standing::ALL
            .iter()
            .filter(|standing| standing.is_comparable())
            .fold(0u64, |sum, standing| {
                sum.saturating_add(self.standings.get(*standing))
            })
    }

    /// The calls that agree (the standings whose answer is [`Verdict::Agree`],
    /// marked or not) over the calls that can be asked, or `None` when there
    /// are none to ask about (REQ-31).
    pub fn comparable_agreement(&self) -> Option<Ratio> {
        let agreeing = Standing::ALL
            .iter()
            .filter(|standing| standing.is_comparable() && standing.verdict() == Verdict::Agree)
            .fold(0u64, |sum, standing| {
                sum.saturating_add(self.standings.get(*standing))
            });
        Ratio::of(agreeing, self.comparable())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::domain::call::{FindingKind, Received};
    use crate::domain::kind::{EventKind, KindLabel};
    use crate::domain::observation::fixtures::FactSpec;

    /// The count of one standing, by the name the tests use for it.
    trait Counted {
        fn agreeing(&self) -> u64;
        fn agreeing_marked(&self) -> u64;
        fn outside_record(&self) -> u64;
        fn missing_from_record(&self) -> u64;
        fn missing_from_events(&self) -> u64;
        fn in_disagreement(&self) -> u64;
    }

    impl Counted for Reconciliation {
        fn agreeing(&self) -> u64 {
            self.standings().get(Standing::Agrees)
        }
        fn agreeing_marked(&self) -> u64 {
            self.standings().get(Standing::AgreesMarked)
        }
        fn outside_record(&self) -> u64 {
            self.standings().get(Standing::OutsideRecord)
        }
        fn missing_from_record(&self) -> u64 {
            self.standings().get(Standing::MissingFromRecord)
        }
        fn missing_from_events(&self) -> u64 {
            self.standings().get(Standing::MissingFromEvents)
        }
        fn in_disagreement(&self) -> u64 {
            self.standings().get(Standing::Disagrees)
        }
    }

    /// The calls of the stored `specs`, numbered from 1, with the `set_apart`
    /// specs, numbered from 1000. An event says no kind.
    fn calls_with(specs: &[FactSpec], set_apart: &[FactSpec]) -> Calls {
        calls_of_kind(specs, set_apart, &EventKind::NotStated)
    }

    /// As [`calls_with`], where every event says the kind `kind`.
    fn calls_of_kind(specs: &[FactSpec], set_apart: &[FactSpec], kind: &EventKind) -> Calls {
        let stored = specs
            .iter()
            .zip(1u128..)
            .map(|(spec, n)| Received::new(spec.observation(n), |_| kind.clone()));
        let apart = set_apart
            .iter()
            .zip(1000u128..)
            .map(|(spec, n)| spec.observation(n));
        Calls::from_evidence(stored, apart).expect("no duplicate key")
    }

    fn reconcile(specs: &[FactSpec], set_apart: &[FactSpec]) -> Reconciliation {
        Reconciliation::of(&calls_with(specs, set_apart))
    }

    /// The reconciliation of `specs` where every event says it is a kind the
    /// record does not carry.
    fn reconcile_outside(specs: &[FactSpec], set_apart: &[FactSpec]) -> Reconciliation {
        let kind = EventKind::Unrecorded(KindLabel::new("upkeep"));
        Reconciliation::of(&calls_of_kind(specs, set_apart, &kind))
    }

    /// The counts of the standings add up to `expected`, the number of calls
    /// the range was made from.
    fn assert_classes_add_up(r: &Reconciliation, expected: u64) {
        assert_eq!(
            r.agreeing()
                + r.agreeing_marked()
                + r.outside_record()
                + r.missing_from_record()
                + r.missing_from_events()
                + r.in_disagreement(),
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
        calls_with(specs, &[])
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
        let r = reconcile(&[], &[]);
        assert_eq!(
            (
                r.calls(),
                r.agreeing(),
                r.agreeing_marked(),
                r.missing_from_record(),
                r.missing_from_events(),
                r.in_disagreement(),
                r.comparable()
            ),
            (0, 0, 0, 0, 0, 0, 0)
        );
        assert_eq!(r.comparable_agreement(), None);
    }

    // ---- one fixture per presence and finding combination ---------------

    #[test]
    fn a_call_in_both_paths_with_no_finding_is_agreeing() {
        let r = reconcile(
            &[FactSpec::event("r1"), FactSpec::transcript("m1", "r1")],
            &[],
        );
        assert_eq!((r.calls(), r.agreeing(), r.in_disagreement()), (1, 1, 0));
        assert_eq!(r.comparable_agreement(), Ratio::of(1, 1));
    }

    #[test]
    fn an_event_only_call_is_missing_from_the_record_and_not_agreeing() {
        let r = reconcile(&[FactSpec::event("r1")], &[]);
        assert_eq!(
            (
                r.calls(),
                r.agreeing(),
                r.missing_from_record(),
                r.missing_from_events()
            ),
            (1, 0, 1, 0)
        );
        assert_eq!(r.comparable_agreement(), Ratio::of(0, 1));
    }

    #[test]
    fn a_transcript_only_call_is_missing_from_the_events_and_not_agreeing() {
        let r = reconcile(&[FactSpec::transcript("m1", "r1")], &[]);
        assert_eq!(
            (
                r.calls(),
                r.agreeing(),
                r.missing_from_record(),
                r.missing_from_events()
            ),
            (1, 0, 0, 1)
        );
    }

    #[test]
    fn a_call_in_both_paths_with_differing_tokens_is_in_disagreement() {
        let r = reconcile(
            &[
                FactSpec::event("r1").tokens(1, 1, 1, 2),
                FactSpec::transcript("m1", "r1").tokens(2, 1, 1, 2),
            ],
            &[],
        );
        assert_eq!((r.calls(), r.agreeing(), r.in_disagreement()), (1, 0, 1));
        assert_eq!(r.findings().get(FindingKind::TokensDiffer), 1);
    }

    #[test]
    fn a_set_apart_observation_that_is_a_difference_makes_an_agreeing_call_disagree() {
        let r = reconcile(
            &[FactSpec::event("r1"), FactSpec::transcript("m1", "r1")],
            &[FactSpec::event("r1").tokens(99, 1, 1, 1)],
        );
        assert_eq!((r.calls(), r.agreeing(), r.in_disagreement()), (1, 0, 1));
        assert_eq!(r.findings().get(FindingKind::DifferingReceived), 1);
    }

    #[test]
    fn a_copy_marks_the_call_without_making_it_disagree_and_is_counted_once() {
        let r = reconcile(
            &[
                FactSpec::event("r1").session("sa"),
                FactSpec::transcript("m1", "r1").session("sa"),
            ],
            &[FactSpec::transcript("m1", "r1").session("sb")],
        );
        assert_eq!(
            (
                r.calls(),
                r.agreeing(),
                r.agreeing_marked(),
                r.in_disagreement()
            ),
            (1, 0, 1, 0)
        );
        assert_eq!(r.findings().get(FindingKind::Copied), 1);
        assert_eq!(r.findings().get(FindingKind::DifferingReceived), 0);
        assert_eq!(r.comparable_agreement(), Ratio::of(1, 1));
        assert_eq!(r.verdict(), Verdict::Agree);
    }

    #[test]
    fn a_one_path_call_with_a_disagreement_is_in_disagreement_and_counted_by_its_finding() {
        let r = reconcile(&[FactSpec::event("r1").tokens(1, 1, 1, 2).split(1, 2)], &[]);
        assert_eq!(
            (r.missing_from_record(), r.in_disagreement()),
            (0, 1),
            "the finding decides before the path does"
        );
        assert_eq!(r.findings().get(FindingKind::SplitMismatch), 1);
    }

    #[test]
    fn a_mixed_range_counts_each_class_and_the_classes_add_up_to_the_calls() {
        let r = reconcile(
            &[
                // r1, r2: agree
                FactSpec::event("r1"),
                FactSpec::transcript("m1", "r1"),
                FactSpec::event("r2"),
                FactSpec::transcript("m1", "r2"),
                // r3: event only
                FactSpec::event("r3"),
                // r4: transcript only; r5: transcript only with several
                // transcripts, which is a disagreement
                FactSpec::transcript("m1", "r4"),
                FactSpec::transcript("m1", "r5"),
                FactSpec::transcript("m2", "r5"),
                // r6: both, a different observation set apart
                FactSpec::event("r6"),
                FactSpec::transcript("m1", "r6"),
                // r7: both, tokens differ
                FactSpec::event("r7").tokens(1, 1, 1, 2),
                FactSpec::transcript("m1", "r7").tokens(9, 1, 1, 2),
                // r8: both, copied into another session
                FactSpec::event("r8").session("sa"),
                FactSpec::transcript("m1", "r8").session("sa"),
            ],
            &[
                FactSpec::event("r6").tokens(99, 1, 1, 1),
                FactSpec::transcript("m1", "r8").session("sb"),
            ],
        );
        assert_eq!(r.calls(), 8);
        assert_eq!(r.agreeing(), 2);
        assert_eq!(r.agreeing_marked(), 1);
        assert_eq!(r.missing_from_record(), 1);
        assert_eq!(r.missing_from_events(), 1);
        assert_eq!(r.in_disagreement(), 3);
        assert_classes_add_up(&r, 8);
        assert_eq!(r.comparable(), 8);
        assert_eq!(r.comparable_agreement(), Ratio::of(3, 8));
        assert_eq!(
            r.findings().get(FindingKind::SeveralTranscriptObservations),
            1
        );
        assert_eq!(r.findings().get(FindingKind::DifferingReceived), 1);
        assert_eq!(r.findings().get(FindingKind::TokensDiffer), 1);
        assert_eq!(r.findings().get(FindingKind::Copied), 1);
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
            &[],
        );
        assert_eq!(r.agreeing(), r.calls());
        assert_eq!(r.comparable_agreement(), Ratio::of(2, 2));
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
            &[],
        );
        assert_eq!(r.findings().get(FindingKind::FieldsDiffer), 2);
        assert_eq!((r.agreeing(), r.in_disagreement()), (1, 2));
    }

    #[test]
    fn a_call_whose_splits_differ_across_paths_does_not_agree() {
        let r = reconcile(
            &[
                FactSpec::event("r1").split(1, 1),
                FactSpec::transcript("m1", "r1").split(2, 0),
            ],
            &[],
        );
        assert_eq!(r.findings().get(FindingKind::SplitDiffers), 1);
        assert_eq!(r.findings().get(FindingKind::TokensDiffer), 0);
        assert_eq!((r.agreeing(), r.in_disagreement()), (0, 1));
    }

    // ---- standing and verdict -------------------------------------------

    #[test]
    fn all_lists_every_standing_in_the_order_of_the_declaration() {
        assert_eq!(
            Standing::ALL,
            [
                Standing::Agrees,
                Standing::AgreesMarked,
                Standing::OutsideRecord,
                Standing::MissingFromRecord,
                Standing::MissingFromEvents,
                Standing::Disagrees,
            ]
        );
    }

    #[test]
    fn only_the_standings_that_agree_answer_agree() {
        assert_eq!(Standing::Agrees.verdict(), Verdict::Agree);
        assert_eq!(Standing::AgreesMarked.verdict(), Verdict::Agree);
        assert_eq!(Standing::OutsideRecord.verdict(), Verdict::Agree);
        for standing in [
            Standing::MissingFromRecord,
            Standing::MissingFromEvents,
            Standing::Disagrees,
        ] {
            assert_eq!(standing.verdict(), Verdict::Disagree, "{standing:?}");
        }
    }

    #[test]
    fn a_range_with_no_calls_has_nothing_in_any_standing_and_agrees() {
        let r = reconcile(&[], &[]);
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
        // r4 by both with differing tokens. None has a note, so none stands in
        // `AgreesMarked`.
        assert_eq!(r.standings().get(Standing::Agrees), 1);
        assert_eq!(r.standings().get(Standing::AgreesMarked), 0);
        assert_eq!(r.standings().get(Standing::MissingFromRecord), 1);
        assert_eq!(r.standings().get(Standing::MissingFromEvents), 1);
        assert_eq!(r.standings().get(Standing::Disagrees), 1);
        assert_eq!(r.standings().total(), 4);
        assert_classes_add_up(&r, 4);
    }

    #[test]
    fn the_verdict_is_agree_exactly_when_no_call_stands_where_it_answers_disagree() {
        let copy_pair = || {
            (
                vec![
                    FactSpec::event("r1").session("sa"),
                    FactSpec::transcript("m1", "r1").session("sa"),
                ],
                vec![FactSpec::transcript("m1", "r1").session("sb")],
            )
        };
        let (copy_stored, copy_apart) = copy_pair();
        let ranges: Vec<(Vec<FactSpec>, Vec<FactSpec>, Verdict)> = vec![
            (vec![], vec![], Verdict::Agree),
            (
                vec![FactSpec::event("r1"), FactSpec::transcript("m1", "r1")],
                vec![],
                Verdict::Agree,
            ),
            // a copy is a note, which does not make the range answer no
            (copy_stored, copy_apart, Verdict::Agree),
            (vec![FactSpec::event("r1")], vec![], Verdict::Disagree),
            (
                vec![FactSpec::transcript("m1", "r1")],
                vec![],
                Verdict::Disagree,
            ),
            (
                vec![FactSpec::event("r1").tokens(1, 1, 1, 2).split(1, 2)],
                vec![],
                Verdict::Disagree,
            ),
            (
                vec![
                    FactSpec::transcript("m1", "r1"),
                    FactSpec::transcript("m2", "r1"),
                ],
                vec![],
                Verdict::Disagree,
            ),
            (
                vec![
                    FactSpec::event("r1").tokens(1, 1, 1, 1),
                    FactSpec::transcript("m1", "r1").tokens(2, 1, 1, 1),
                ],
                vec![],
                Verdict::Disagree,
            ),
            (
                vec![
                    FactSpec::event("r1"),
                    FactSpec::transcript("m1", "r1"),
                    FactSpec::event("r2"),
                ],
                vec![],
                Verdict::Disagree,
            ),
        ];
        for (number, (stored, apart, expected)) in ranges.iter().enumerate() {
            let r = reconcile(stored, apart);
            assert_eq!(r.verdict(), *expected, "range {number}");
        }
    }

    #[test]
    fn a_one_path_call_with_a_disagreement_makes_the_verdict_disagree() {
        let r = reconcile(&[FactSpec::event("r1").tokens(1, 1, 1, 2).split(1, 2)], &[]);
        assert_eq!(r.verdict(), Verdict::Disagree);
    }

    #[test]
    fn a_set_apart_difference_makes_the_verdict_disagree() {
        let r = reconcile(
            &[FactSpec::event("r1"), FactSpec::transcript("m1", "r1")],
            &[FactSpec::event("r1").tokens(99, 1, 1, 1)],
        );
        assert_eq!(r.verdict(), Verdict::Disagree);
    }

    #[test]
    fn the_totals_do_not_change_when_a_response_is_copied() {
        // A copy is one call, so the number of calls and of every figure is
        // the same with the copy as without it.
        let stored = [
            FactSpec::event("r1").session("sa"),
            FactSpec::transcript("m1", "r1").session("sa"),
        ];
        let without = reconcile(&stored, &[]);
        let with = reconcile(
            &stored,
            &[FactSpec::transcript("m1", "r1").session("sb").prompt("pb")],
        );
        assert_eq!(without.calls(), with.calls());
        assert_eq!(with.calls(), 1);
    }

    // ---- whether the events hold a call of the range --------------------

    #[test]
    fn a_range_the_events_hold_no_call_of_has_none_received() {
        let r = reconcile(
            &[
                FactSpec::transcript("m1", "r1"),
                FactSpec::transcript("m1", "r2"),
            ],
            &[],
        );
        assert_eq!(r.events(), RangeEvents::NoneReceived);
    }

    #[test]
    fn one_call_only_the_events_hold_makes_the_range_received() {
        let r = reconcile(
            &[
                FactSpec::transcript("m1", "r1"),
                FactSpec::transcript("m1", "r2"),
                FactSpec::event("r3"),
            ],
            &[],
        );
        assert_eq!(r.events(), RangeEvents::Received);
    }

    #[test]
    fn one_call_both_paths_hold_makes_the_range_received() {
        let r = reconcile(
            &[
                FactSpec::transcript("m1", "r1"),
                FactSpec::event("r2"),
                FactSpec::transcript("m1", "r2"),
            ],
            &[],
        );
        assert_eq!(r.events(), RangeEvents::Received);
    }

    #[test]
    fn a_range_with_no_calls_has_none_received() {
        assert_eq!(reconcile(&[], &[]).events(), RangeEvents::NoneReceived);
    }

    // ---- calls outside the record ---------------------------------------

    #[test]
    fn a_call_outside_the_record_is_counted_apart_and_is_not_a_disagreement_or_a_gap() {
        let r = reconcile_outside(&[FactSpec::event("r1")], &[]);
        assert_eq!(
            (
                r.calls(),
                r.outside_record(),
                r.agreeing(),
                r.missing_from_record(),
                r.missing_from_events(),
                r.in_disagreement()
            ),
            (1, 1, 0, 0, 0, 0)
        );
        assert_eq!(r.verdict(), Verdict::Agree);
        assert_classes_add_up(&r, 1);
    }

    #[test]
    fn a_call_outside_the_record_is_not_one_to_compare() {
        let r = reconcile_outside(&[FactSpec::event("r1")], &[]);
        assert_eq!(r.comparable(), 0);
        assert_eq!(r.comparable_agreement(), None);
    }

    #[test]
    fn the_agreement_is_over_the_calls_that_can_be_compared() {
        // r1, r2: agree. r3: only the events, a kind the record carries. r4:
        // outside the record. Four calls, three to compare, two agree.
        let kind = EventKind::Unrecorded(KindLabel::new("upkeep"));
        let stored = [
            Received::new(FactSpec::event("r1").observation(1), |_| {
                EventKind::NotStated
            }),
            Received::new(FactSpec::transcript("m1", "r1").observation(2), |_| {
                EventKind::NotStated
            }),
            Received::new(FactSpec::event("r2").observation(3), |_| {
                EventKind::NotStated
            }),
            Received::new(FactSpec::transcript("m1", "r2").observation(4), |_| {
                EventKind::NotStated
            }),
            Received::new(FactSpec::event("r3").observation(5), |_| {
                EventKind::NotStated
            }),
            Received::new(FactSpec::event("r4").observation(6), |_| kind.clone()),
        ];
        let r = Reconciliation::of(&Calls::from_evidence(stored, Vec::new()).expect("calls"));
        assert_eq!(r.calls(), 4);
        assert_eq!(
            (r.agreeing(), r.missing_from_record(), r.outside_record()),
            (2, 1, 1)
        );
        assert_eq!(r.comparable(), 3);
        assert_eq!(r.comparable_agreement(), Ratio::of(2, 3));
        assert_eq!(r.verdict(), Verdict::Disagree);
        assert_classes_add_up(&r, 4);
    }

    #[test]
    fn calls_outside_the_record_do_not_change_the_agreement_of_the_others() {
        let kind = EventKind::Unrecorded(KindLabel::new("upkeep"));
        let specs = [FactSpec::event("r1"), FactSpec::transcript("m1", "r1")];
        let alone = reconcile(&specs, &[]);
        let stored = specs
            .iter()
            .zip(1u128..)
            .map(|(spec, n)| Received::new(spec.observation(n), |_| EventKind::NotStated))
            .chain([Received::new(FactSpec::event("r9").observation(9), |_| {
                kind.clone()
            })]);
        let with = Reconciliation::of(&Calls::from_evidence(stored, Vec::new()).expect("calls"));
        assert_eq!(with.calls(), alone.calls() + 1);
        assert_eq!(with.comparable_agreement(), alone.comparable_agreement());
        assert_eq!(with.verdict(), alone.verdict());
    }

    #[test]
    fn a_call_outside_the_record_with_a_split_that_does_not_add_up_makes_the_range_disagree() {
        let r = reconcile_outside(&[FactSpec::event("r1").tokens(1, 1, 1, 2).split(1, 2)], &[]);
        assert_eq!((r.outside_record(), r.in_disagreement()), (0, 1));
        assert_eq!(r.verdict(), Verdict::Disagree);
    }

    #[test]
    fn calls_that_both_paths_saw_are_compared_whatever_their_kind() {
        let r = reconcile_outside(
            &[
                FactSpec::event("r1"),
                FactSpec::transcript("m1", "r1"),
                FactSpec::event("r2").tokens(1, 1, 1, 1),
                FactSpec::transcript("m1", "r2").tokens(2, 1, 1, 1),
            ],
            &[],
        );
        assert_eq!(
            (r.agreeing(), r.in_disagreement(), r.outside_record()),
            (1, 1, 0)
        );
        assert_eq!(r.comparable_agreement(), Ratio::of(1, 2));
    }

    #[test]
    fn a_range_of_nothing_but_calls_outside_the_record_agrees_and_has_no_ratio() {
        let r = reconcile_outside(&[FactSpec::event("r1"), FactSpec::event("r2")], &[]);
        assert_eq!((r.calls(), r.outside_record()), (2, 2));
        assert_eq!(r.comparable(), 0);
        assert_eq!(r.comparable_agreement(), None);
        assert_eq!(r.verdict(), Verdict::Agree);
    }

    #[test]
    fn the_counts_of_every_standing_add_up_to_the_calls_of_a_mixed_range() {
        let kind = EventKind::Unrecorded(KindLabel::new("upkeep"));
        let stored = [
            // agrees
            Received::new(FactSpec::event("r1").observation(1), |_| kind.clone()),
            Received::new(FactSpec::transcript("m1", "r1").observation(2), |_| {
                kind.clone()
            }),
            // outside the record
            Received::new(FactSpec::event("r2").observation(3), |_| kind.clone()),
            // missing from the record
            Received::new(FactSpec::event("r3").observation(4), |_| {
                EventKind::Unlisted(KindLabel::new("new"))
            }),
            // missing from the events
            Received::new(FactSpec::transcript("m1", "r4").observation(5), |_| {
                kind.clone()
            }),
            // in disagreement
            Received::new(
                FactSpec::event("r5")
                    .tokens(1, 1, 1, 2)
                    .split(1, 2)
                    .observation(6),
                |_| kind.clone(),
            ),
        ];
        let r = Reconciliation::of(&Calls::from_evidence(stored, Vec::new()).expect("calls"));
        assert_eq!(
            (
                r.agreeing(),
                r.agreeing_marked(),
                r.outside_record(),
                r.missing_from_record(),
                r.missing_from_events(),
                r.in_disagreement()
            ),
            (1, 0, 1, 1, 1, 1)
        );
        assert_classes_add_up(&r, 5);
        assert_eq!(r.comparable(), r.calls() - r.outside_record());
        assert_eq!(r.comparable_agreement(), Ratio::of(1, 4));
    }
}
