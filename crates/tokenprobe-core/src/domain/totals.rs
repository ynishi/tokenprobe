//! Totals: sums over calls, each with what it rests on.
//!
//! A total is a [`Figure`]: the value, how many calls were added into it, how
//! many could not be, and how many calls carry each kind of finding. The number
//! and its evidence are one value that cannot be taken apart (REQ-27). Totals
//! are given for the whole range and for each run, and the per-run figures add
//! up to the whole (REQ-3), a run being a [`Run`].
//!
//! ```text
//! Calls --Totals::of--> Totals
//!                         |-- all()    RunTotals   every call
//!                         `-- by_run() { Run -> RunTotals }   the same calls, split
//!                                        Run = session + place (RunRef)
//!
//! RunTotals { calls, without_prompt,                     counts of the scope
//!             tokens, cache_write_split, reported_cost } each a Figure
//!
//! per call, per figure:
//!   value Present -> added into the value      counted += 1
//!   value Absent  -> not added                 absent  += 1
//!   findings of the call -> counted by kind (whether added or not)
//! ```
//!
//! Invariants:
//!
//! - A value that is absent is counted as absent and never added as zero
//!   (REQ-4). `counted + absent` is the number of calls in the scope.
//! - Every call is in the whole and in exactly one run, so the figures of the
//!   runs add up to the figure of the whole (REQ-3, REQ-8). The same holds for
//!   the number of calls and the number without a prompt id.
//! - A call without a prompt id is one whose prompt is absent
//!   ([`Measured::is_absent`]); it is counted here, once, so that nothing
//!   outside the domain counts calls (REQ-8, ADR-44).
//! - The token total and the cache-write split total are separate figures: the
//!   split is not folded into the tokens.
//! - Reported costs are summed exactly, with no float (REQ-6).
//!
//! # Errors
//!
//! [`TotalsError`] says why a total cannot be formed.
//!
//! - `Tokens`: a token or cache-write sum does not fit in a `u64`. Counts of
//!   that size are not real; look for a count read from the wrong field.
//! - `Cost`: a reported-cost sum does not fit the decimal type. Look for a
//!   cost read from the wrong field.

use std::collections::BTreeMap;

use super::call::{Call, Calls, FindingCounts, increment};
use super::cost::{Currency, Decimal, DecimalError, ReportedCost};
use super::measured::Measured;
use super::observation::Run;
use super::tokens::{CacheWriteSplit, TokenCounts, TokenError};

/// Why a total cannot be formed.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum TotalsError {
    /// A token or cache-write sum does not fit.
    #[error("a token sum failed")]
    Tokens(#[from] TokenError),
    /// A reported-cost sum does not fit.
    #[error("a cost sum failed")]
    Cost(#[from] DecimalError),
}

/// A number together with what it rests on (REQ-27).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Figure<T> {
    value: T,
    counted: u64,
    absent: u64,
    findings: FindingCounts,
}

impl<T> Figure<T> {
    /// The sum over the calls whose value was present.
    pub fn value(&self) -> &T {
        &self.value
    }

    /// How many calls were added into the value.
    pub fn counted(&self) -> u64 {
        self.counted
    }

    /// How many calls had no value and so were not added (REQ-4).
    pub fn absent(&self) -> u64 {
        self.absent
    }

    /// How many of the calls in range carry each kind of finding, whether they
    /// were added or not.
    pub fn findings(&self) -> &FindingCounts {
        &self.findings
    }
}

/// The figures of one scope: the whole range, or one run.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RunTotals {
    calls: u64,
    without_prompt: u64,
    tokens: Figure<TokenCounts>,
    cache_write_split: Figure<CacheWriteSplit>,
    reported_cost: Figure<ReportedCost>,
}

impl RunTotals {
    /// How many calls the scope holds.
    pub fn calls(&self) -> u64 {
        self.calls
    }

    /// How many of those calls have no prompt id (REQ-8, ADR-44).
    pub fn without_prompt(&self) -> u64 {
        self.without_prompt
    }

    /// The token counts, kind by kind.
    pub fn tokens(&self) -> &Figure<TokenCounts> {
        &self.tokens
    }

    /// The split of cache writes by lifetime, a figure of its own.
    pub fn cache_write_split(&self) -> &Figure<CacheWriteSplit> {
        &self.cache_write_split
    }

    /// The sum of the costs the provider reported. Calls without a reported
    /// cost are counted as absent (REQ-6).
    pub fn reported_cost(&self) -> &Figure<ReportedCost> {
        &self.reported_cost
    }
}

/// The totals of a range of calls.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Totals {
    all: RunTotals,
    by_run: BTreeMap<Run, RunTotals>,
}

/// A running sum for one scope.
struct Accumulator {
    calls: u64,
    without_prompt: u64,
    tokens: TokenCounts,
    tokens_counted: u64,
    tokens_absent: u64,
    split: CacheWriteSplit,
    split_counted: u64,
    split_absent: u64,
    cost: ReportedCost,
    cost_counted: u64,
    cost_absent: u64,
    findings: FindingCounts,
}

impl Accumulator {
    fn new() -> Self {
        Self {
            calls: 0,
            without_prompt: 0,
            tokens: TokenCounts::new(0, 0, 0, 0),
            tokens_counted: 0,
            tokens_absent: 0,
            split: CacheWriteSplit::new(0, 0),
            split_counted: 0,
            split_absent: 0,
            cost: ReportedCost::new(Currency::Usd, Decimal::zero()),
            cost_counted: 0,
            cost_absent: 0,
            findings: FindingCounts::default(),
        }
    }

    fn add(&mut self, call: &Call) -> Result<(), TotalsError> {
        increment(&mut self.calls);
        if call.prompt().is_absent() {
            increment(&mut self.without_prompt);
        }
        match call.tokens() {
            Measured::Present(tokens) => {
                self.tokens = self.tokens.checked_add(tokens)?;
                increment(&mut self.tokens_counted);
            }
            Measured::Absent(_) => increment(&mut self.tokens_absent),
        }
        match call.cache_write_split() {
            Measured::Present(split) => {
                self.split = self.split.checked_add(split)?;
                increment(&mut self.split_counted);
            }
            Measured::Absent(_) => increment(&mut self.split_absent),
        }
        match call.reported_cost() {
            Measured::Present(cost) => {
                self.cost = self.cost.checked_add(cost)?;
                increment(&mut self.cost_counted);
            }
            Measured::Absent(_) => increment(&mut self.cost_absent),
        }
        self.findings.tally(call.findings());
        Ok(())
    }

    fn finish(self) -> RunTotals {
        RunTotals {
            calls: self.calls,
            without_prompt: self.without_prompt,
            tokens: Figure {
                value: self.tokens,
                counted: self.tokens_counted,
                absent: self.tokens_absent,
                findings: self.findings.clone(),
            },
            cache_write_split: Figure {
                value: self.split,
                counted: self.split_counted,
                absent: self.split_absent,
                findings: self.findings.clone(),
            },
            reported_cost: Figure {
                value: self.cost,
                counted: self.cost_counted,
                absent: self.cost_absent,
                findings: self.findings,
            },
        }
    }
}

impl Totals {
    /// Sums the calls, for the whole range and for each run (REQ-3).
    pub fn of(calls: &Calls) -> Result<Totals, TotalsError> {
        let mut all = Accumulator::new();
        let mut by_run: BTreeMap<Run, Accumulator> = BTreeMap::new();
        for call in calls.iter() {
            all.add(call)?;
            by_run
                .entry(call.in_run())
                .or_insert_with(Accumulator::new)
                .add(call)?;
        }
        Ok(Totals {
            all: all.finish(),
            by_run: by_run
                .into_iter()
                .map(|(run, accumulator)| (run, accumulator.finish()))
                .collect(),
        })
    }

    /// The figures over every call in range.
    pub fn all(&self) -> &RunTotals {
        &self.all
    }

    /// The figures of each run, for every run that has a call, in the order of
    /// [`Run`]: by session id, as text, then by place. They add up to [`Totals::all`].
    pub fn by_run(&self) -> &BTreeMap<Run, RunTotals> {
        &self.by_run
    }
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeSet;

    use super::*;
    use crate::domain::call::FindingKind;
    use crate::domain::ids::SessionId;
    use crate::domain::measured::AbsentReason;
    use crate::domain::observation::RunRef;
    use crate::domain::observation::fixtures::{FactSpec, agent, request};
    use crate::domain::observation::{ObservationKey, Parent};

    fn run_in(session: &str, place: &RunRef) -> Run {
        Run::new(
            SessionId::try_from(session).expect("valid session id"),
            place.clone(),
        )
    }

    fn calls_of(specs: &[FactSpec]) -> Calls {
        calls_with(specs, &BTreeSet::new())
    }

    fn calls_with(specs: &[FactSpec], differing: &BTreeSet<ObservationKey>) -> Calls {
        let observations = specs
            .iter()
            .zip(1u128..)
            .map(|(spec, n)| spec.observation(n));
        Calls::from_observations(observations, differing).expect("no duplicate key")
    }

    fn dec(text: &str) -> Decimal {
        text.parse().expect("valid decimal")
    }

    // ---- token sums -----------------------------------------------------

    #[test]
    fn a_total_over_no_calls_is_zero_with_nothing_counted() {
        let totals = Totals::of(&calls_of(&[])).expect("fits");
        assert_eq!(totals.all().tokens().value(), &TokenCounts::new(0, 0, 0, 0));
        assert_eq!(totals.all().tokens().counted(), 0);
        assert_eq!(totals.all().tokens().absent(), 0);
        assert!(totals.by_run().is_empty());
    }

    #[test]
    fn token_totals_add_kind_by_kind_and_never_fold_cache_into_input() {
        let calls = calls_of(&[
            FactSpec::event("r1").tokens(1, 2, 3, 4).split(2, 2),
            FactSpec::event("r2").tokens(10, 20, 30, 40).split(20, 20),
        ]);
        let totals = Totals::of(&calls).expect("fits");
        let tokens = totals.all().tokens();
        assert_eq!(tokens.value(), &TokenCounts::new(11, 22, 33, 44));
        assert_eq!(tokens.value().input(), 11);
        assert_eq!(tokens.counted(), 2);
    }

    #[test]
    fn a_token_sum_that_does_not_fit_is_an_error() {
        let calls = calls_of(&[
            FactSpec::event("r1").tokens(u64::MAX, 0, 0, 0).no_split(),
            FactSpec::event("r2").tokens(1, 0, 0, 0).no_split(),
        ]);
        assert_eq!(
            Totals::of(&calls),
            Err(TotalsError::Tokens(TokenError::Overflow))
        );
    }

    // ---- absent values and findings -------------------------------------

    #[test]
    fn an_absent_call_is_counted_as_absent_and_adds_nothing() {
        let calls = calls_of(&[
            FactSpec::event("r1").tokens(1, 1, 1, 2).split(1, 1),
            // two transcripts that disagree, no event: tokens are absent
            FactSpec::transcript("m1", "r2").tokens(5, 5, 5, 5),
            FactSpec::transcript("m2", "r2").tokens(6, 5, 5, 5),
        ]);
        let totals = Totals::of(&calls).expect("fits");
        let tokens = totals.all().tokens();
        assert_eq!(tokens.value(), &TokenCounts::new(1, 1, 1, 2));
        assert_eq!(tokens.counted(), 1);
        assert_eq!(tokens.absent(), 1);
        let split = totals.all().cache_write_split();
        assert_eq!(split.value(), &CacheWriteSplit::new(1, 1));
        assert_eq!(split.counted(), 1);
        assert_eq!(split.absent(), 1);
    }

    #[test]
    fn findings_are_counted_by_kind_over_added_and_not_added_calls_alike() {
        let differing: BTreeSet<ObservationKey> =
            [ObservationKey::Event(request("r1"))].into_iter().collect();
        let calls = calls_with(
            &[
                // r1: differing received
                FactSpec::event("r1").tokens(1, 1, 1, 2).split(1, 1),
                // r2: tokens differ across paths
                FactSpec::event("r2").tokens(1, 1, 1, 2).split(1, 1),
                FactSpec::transcript("m1", "r2").tokens(9, 1, 1, 2),
                // r3: ambiguous (absent tokens), several transcripts
                FactSpec::transcript("m1", "r3").tokens(5, 5, 5, 5),
                FactSpec::transcript("m2", "r3").tokens(6, 5, 5, 5),
                // r4: split mismatch
                FactSpec::event("r4").tokens(1, 1, 1, 2).split(1, 2),
                // r5: clean
                FactSpec::event("r5").tokens(1, 1, 1, 2).split(1, 1),
            ],
            &differing,
        );
        let totals = Totals::of(&calls).expect("fits");
        let findings = totals.all().tokens().findings();
        assert_eq!(findings.get(FindingKind::DifferingReceived), 1);
        assert_eq!(findings.get(FindingKind::TokensDiffer), 1);
        assert_eq!(findings.get(FindingKind::SeveralTranscriptObservations), 1);
        assert_eq!(findings.get(FindingKind::SplitMismatch), 1);
        assert_eq!(findings.get(FindingKind::FieldsDiffer), 0);
        // the absent call (r3) is counted in the findings too
        assert_eq!(totals.all().tokens().absent(), 1);
    }

    #[test]
    fn a_call_with_a_finding_still_adds_its_value_to_the_total() {
        let differing: BTreeSet<ObservationKey> =
            [ObservationKey::Event(request("r1"))].into_iter().collect();
        let calls = calls_with(
            &[FactSpec::event("r1").tokens(4, 3, 2, 1).no_split()],
            &differing,
        );
        let totals = Totals::of(&calls).expect("fits");
        assert_eq!(totals.all().tokens().value(), &TokenCounts::new(4, 3, 2, 1));
        assert_eq!(totals.all().tokens().counted(), 1);
        assert_eq!(
            totals
                .all()
                .tokens()
                .findings()
                .get(FindingKind::DifferingReceived),
            1
        );
    }

    #[test]
    fn the_split_total_is_a_separate_figure_from_the_token_total() {
        let calls = calls_of(&[
            FactSpec::event("r1").tokens(1, 1, 1, 5).split(3, 2),
            FactSpec::event("r2").tokens(1, 1, 1, 7).split(4, 3),
        ]);
        let totals = Totals::of(&calls).expect("fits");
        assert_eq!(totals.all().tokens().value().cache_write(), 12);
        let split = totals.all().cache_write_split().value();
        assert_eq!((split.five_minutes(), split.one_hour()), (7, 5));
    }

    #[test]
    fn a_figure_carries_the_same_finding_counts_for_every_figure_of_the_scope() {
        let calls = calls_of(&[FactSpec::event("r1").tokens(1, 1, 1, 2).split(1, 2)]);
        let totals = Totals::of(&calls).expect("fits");
        let all = totals.all();
        assert_eq!(all.tokens().findings(), all.cache_write_split().findings());
        assert_eq!(all.tokens().findings(), all.reported_cost().findings());
        assert_eq!(all.tokens().findings().get(FindingKind::SplitMismatch), 1);
    }

    // ---- per run --------------------------------------------------------

    #[test]
    fn totals_by_run_add_up_to_the_whole_with_grandchildren() {
        let child = RunRef::Agent {
            id: agent("child"),
            parent: Parent::Main,
        };
        let grandchild = RunRef::Agent {
            id: agent("grand"),
            parent: Parent::Agent(agent("child")),
        };
        let calls = calls_of(&[
            FactSpec::event("r1")
                .tokens(1, 2, 3, 4)
                .split(1, 3)
                .cost("0.1"),
            FactSpec::event("r2")
                .tokens(10, 20, 30, 40)
                .split(10, 30)
                .cost("0.02")
                .run(child.clone()),
            FactSpec::event("r3")
                .tokens(100, 200, 300, 400)
                .split(100, 300)
                .run(child.clone()),
            FactSpec::event("r4")
                .tokens(1000, 2000, 3000, 4000)
                .split(1000, 3000)
                .cost("0.003")
                .run(grandchild.clone()),
            // Two transcripts that disagree and no event: tokens and split are
            // absent. This call ran in the child run.
            FactSpec::transcript("m1", "r5")
                .tokens(5, 5, 5, 5)
                .run(child.clone()),
            FactSpec::transcript("m2", "r5")
                .tokens(6, 5, 5, 5)
                .run(child.clone()),
        ]);
        let totals = Totals::of(&calls).expect("fits");

        assert_eq!(totals.by_run().len(), 3);
        let per_run = |place: &RunRef| {
            totals
                .by_run()
                .get(&run_in("s1", place))
                .expect("run present")
        };
        assert_eq!(
            per_run(&RunRef::Main).tokens().value(),
            &TokenCounts::new(1, 2, 3, 4)
        );
        assert_eq!(
            per_run(&child).tokens().value(),
            &TokenCounts::new(110, 220, 330, 440)
        );
        assert_eq!(per_run(&child).tokens().counted(), 2);
        assert_eq!(per_run(&child).tokens().absent(), 1);
        assert_eq!(
            per_run(&grandchild).tokens().value(),
            &TokenCounts::new(1000, 2000, 3000, 4000)
        );

        // The runs add up to the whole, in every figure.
        let mut tokens = TokenCounts::new(0, 0, 0, 0);
        let mut split = CacheWriteSplit::new(0, 0);
        let mut cost = Decimal::zero();
        let (mut counted, mut absent) = (0, 0);
        let (mut split_counted, mut split_absent) = (0, 0);
        let (mut cost_counted, mut cost_absent) = (0, 0);
        for run_totals in totals.by_run().values() {
            tokens = tokens
                .checked_add(run_totals.tokens().value())
                .expect("fits");
            split = split
                .checked_add(run_totals.cache_write_split().value())
                .expect("fits");
            cost = cost
                .checked_add(run_totals.reported_cost().value().amount())
                .expect("fits");
            counted += run_totals.tokens().counted();
            absent += run_totals.tokens().absent();
            split_counted += run_totals.cache_write_split().counted();
            split_absent += run_totals.cache_write_split().absent();
            cost_counted += run_totals.reported_cost().counted();
            cost_absent += run_totals.reported_cost().absent();
        }
        let all = totals.all();
        assert_eq!(&tokens, all.tokens().value());
        assert_eq!(tokens, TokenCounts::new(1111, 2222, 3333, 4444));
        assert_eq!(&split, all.cache_write_split().value());
        assert_eq!(split, CacheWriteSplit::new(1111, 3333));
        assert_eq!(&cost, all.reported_cost().value().amount());
        assert_eq!(cost, dec("0.123"));
        assert_eq!(
            (counted, absent),
            (all.tokens().counted(), all.tokens().absent())
        );
        assert_eq!((counted, absent), (4, 1));
        assert_eq!(
            (split_counted, split_absent),
            (
                all.cache_write_split().counted(),
                all.cache_write_split().absent()
            )
        );
        assert_eq!(
            (cost_counted, cost_absent),
            (all.reported_cost().counted(), all.reported_cost().absent())
        );
        assert_eq!((cost_counted, cost_absent), (3, 2));
    }

    #[test]
    fn the_main_runs_of_two_sessions_are_two_runs_that_add_up_to_the_whole() {
        let child = RunRef::Agent {
            id: agent("child"),
            parent: Parent::Main,
        };
        let calls = calls_of(&[
            FactSpec::event("r1")
                .session("sa")
                .tokens(1, 2, 3, 4)
                .split(1, 3),
            FactSpec::event("r2")
                .session("sa")
                .tokens(10, 20, 30, 40)
                .split(10, 30),
            FactSpec::event("r3")
                .session("sa")
                .tokens(100, 200, 300, 400)
                .split(100, 300)
                .run(child.clone()),
            FactSpec::event("r4")
                .session("sb")
                .tokens(1000, 2000, 3000, 4000)
                .split(1000, 3000),
        ]);
        let totals = Totals::of(&calls).expect("fits");

        let runs: Vec<&Run> = totals.by_run().keys().collect();
        assert_eq!(
            runs,
            [
                &run_in("sa", &RunRef::Main),
                &run_in("sa", &child),
                &run_in("sb", &RunRef::Main),
            ]
        );
        let tokens_of = |session: &str, place: &RunRef| {
            *totals.by_run()[&run_in(session, place)].tokens().value()
        };
        assert_eq!(
            tokens_of("sa", &RunRef::Main),
            TokenCounts::new(11, 22, 33, 44)
        );
        assert_eq!(
            tokens_of("sa", &child),
            TokenCounts::new(100, 200, 300, 400)
        );
        assert_eq!(
            tokens_of("sb", &RunRef::Main),
            TokenCounts::new(1000, 2000, 3000, 4000)
        );
        assert_eq!(totals.by_run()[&run_in("sa", &RunRef::Main)].calls(), 2);
        assert_eq!(totals.by_run()[&run_in("sb", &RunRef::Main)].calls(), 1);

        // Every call of a scope is counted or absent in its token figure.
        for run_totals in totals.by_run().values().chain([totals.all()]) {
            assert_eq!(
                run_totals.tokens().counted() + run_totals.tokens().absent(),
                run_totals.calls()
            );
        }

        // The runs add up to the whole: tokens, calls and the figures' counts.
        let mut sum = TokenCounts::new(0, 0, 0, 0);
        let (mut counted, mut count) = (0, 0);
        for run_totals in totals.by_run().values() {
            sum = sum.checked_add(run_totals.tokens().value()).expect("fits");
            counted += run_totals.tokens().counted();
            count += run_totals.calls();
        }
        assert_eq!(&sum, totals.all().tokens().value());
        assert_eq!(sum, TokenCounts::new(1111, 2222, 3333, 4444));
        assert_eq!(counted, totals.all().tokens().counted());
        assert_eq!(count, totals.all().calls());
        assert_eq!(count, 4);
    }

    #[test]
    fn the_calls_of_a_scope_and_those_without_a_prompt_id_are_counted_in_it() {
        let child = RunRef::Agent {
            id: agent("child"),
            parent: Parent::Main,
        };
        let calls = calls_of(&[
            FactSpec::event("r1").session("sa"),
            FactSpec::event("r2").session("sa").no_prompt(),
            FactSpec::event("r3").session("sb").no_prompt(),
            FactSpec::event("r4")
                .session("sb")
                .no_prompt()
                .run(child.clone()),
            FactSpec::event("r5").session("sb").run(child.clone()),
            FactSpec::event("r6").session("sb").run(child.clone()),
        ]);
        let totals = Totals::of(&calls).expect("fits");
        assert_eq!(totals.all().calls(), 6);
        assert_eq!(totals.all().without_prompt(), 3);
        let of = |session: &str, place: &RunRef| {
            let run_totals = &totals.by_run()[&run_in(session, place)];
            (run_totals.calls(), run_totals.without_prompt())
        };
        assert_eq!(of("sa", &RunRef::Main), (2, 1));
        assert_eq!(of("sb", &RunRef::Main), (1, 1));
        assert_eq!(of("sb", &child), (3, 1));
        let (calls_sum, without_sum) = totals
            .by_run()
            .values()
            .fold((0, 0), |(c, w), t| (c + t.calls(), w + t.without_prompt()));
        assert_eq!((calls_sum, without_sum), (6, 3));
    }

    #[test]
    fn a_total_over_no_calls_has_no_calls_and_none_without_a_prompt() {
        let totals = Totals::of(&calls_of(&[])).expect("fits");
        assert_eq!(totals.all().calls(), 0);
        assert_eq!(totals.all().without_prompt(), 0);
    }

    #[test]
    fn a_subagent_call_is_in_the_total() {
        let child = RunRef::Agent {
            id: agent("child"),
            parent: Parent::Main,
        };
        let calls = calls_of(&[
            FactSpec::event("r1").tokens(1, 0, 0, 0).no_split(),
            FactSpec::event("r2")
                .tokens(2, 0, 0, 0)
                .no_split()
                .run(child),
        ]);
        let totals = Totals::of(&calls).expect("fits");
        assert_eq!(totals.all().tokens().value().input(), 3);
        assert_eq!(totals.all().tokens().counted(), 2);
    }

    // ---- cost -----------------------------------------------------------

    #[test]
    fn reported_costs_are_summed_exactly_across_different_digit_counts() {
        let calls = calls_of(&[
            FactSpec::event("r1").no_split().cost("0.1"),
            FactSpec::event("r2").no_split().cost("0.02"),
        ]);
        let totals = Totals::of(&calls).expect("fits");
        let cost = totals.all().reported_cost();
        assert_eq!(cost.value().amount(), &dec("0.12"));
        assert_eq!(cost.value().currency(), Currency::Usd);
        assert_eq!(cost.counted(), 2);
        assert_eq!(cost.absent(), 0);
    }

    #[test]
    fn calls_without_a_reported_cost_are_counted_as_absent_in_the_cost_figure() {
        let calls = calls_of(&[
            FactSpec::event("r1").no_split().cost("0.5"),
            // transcript only: no reported cost, whatever the transcript says
            FactSpec::transcript("m1", "r2").no_split().cost("9"),
            // event with no cost
            FactSpec::event("r3").no_split(),
        ]);
        let totals = Totals::of(&calls).expect("fits");
        let cost = totals.all().reported_cost();
        assert_eq!(cost.value().amount(), &dec("0.5"));
        assert_eq!(cost.counted(), 1);
        assert_eq!(cost.absent(), 2);
    }

    #[test]
    fn a_cost_sum_that_does_not_fit_is_an_error() {
        // 2 * 10^38 fits in a cost; the sum of two does not.
        let big = format!("2{}", "0".repeat(38));
        let calls = calls_of(&[
            FactSpec::event("r1").no_split().cost(&big),
            FactSpec::event("r2").no_split().cost(&big),
        ]);
        assert_eq!(
            Totals::of(&calls),
            Err(TotalsError::Cost(DecimalError::Overflow))
        );
    }

    #[test]
    fn a_range_with_no_reported_cost_has_a_zero_value_and_every_call_absent() {
        let calls = calls_of(&[FactSpec::event("r1").no_split()]);
        let totals = Totals::of(&calls).expect("fits");
        let cost = totals.all().reported_cost();
        assert_eq!(cost.value().amount(), &Decimal::zero());
        assert_eq!(cost.counted(), 0);
        assert_eq!(cost.absent(), 1);
    }

    // ---- what a call carries --------------------------------------------

    #[test]
    fn totals_add_the_value_a_call_carries_not_the_other_paths() {
        // The call carries the event's tokens (ADR-41); the total adds those.
        let calls = calls_of(&[
            FactSpec::event("r1").tokens(10, 0, 0, 0).no_split(),
            FactSpec::transcript("m1", "r1")
                .tokens(999, 0, 0, 0)
                .no_split(),
        ]);
        let totals = Totals::of(&calls).expect("fits");
        assert_eq!(totals.all().tokens().value().input(), 10);
        assert_eq!(
            totals
                .all()
                .tokens()
                .findings()
                .get(FindingKind::TokensDiffer),
            1
        );
    }

    #[test]
    fn absent_values_are_counted_as_absent_whatever_the_reason() {
        // r1: split NotCarried; r2: split AmbiguousTranscript.
        let calls = calls_of(&[
            FactSpec::event("r1").tokens(1, 0, 0, 0).no_split(),
            FactSpec::transcript("m1", "r2")
                .tokens(1, 0, 0, 0)
                .split(1, 1),
            FactSpec::transcript("m2", "r2")
                .tokens(1, 0, 0, 0)
                .split(2, 2),
        ]);
        let first = calls.iter().next().expect("first call");
        assert_eq!(
            first.cache_write_split(),
            &Measured::Absent(AbsentReason::NotCarried)
        );
        let totals = Totals::of(&calls).expect("fits");
        assert_eq!(totals.all().cache_write_split().absent(), 2);
        assert_eq!(totals.all().cache_write_split().counted(), 0);
    }

    // ---- findings of the fields and the split ---------------------------

    #[test]
    fn calls_whose_paths_disagree_about_a_field_are_counted_as_fields_differ() {
        let calls = calls_of(&[
            FactSpec::event("r1").no_split().model("a"),
            FactSpec::transcript("m1", "r1").no_split().model("b"),
            FactSpec::event("r2").no_split().session("x"),
            FactSpec::transcript("m1", "r2").no_split().session("y"),
            FactSpec::event("r3").no_split(),
            FactSpec::transcript("m1", "r3").no_split(),
        ]);
        let totals = Totals::of(&calls).expect("fits");
        assert_eq!(
            totals
                .all()
                .tokens()
                .findings()
                .get(FindingKind::FieldsDiffer),
            2
        );
    }

    #[test]
    fn calls_whose_splits_differ_across_paths_are_counted_as_split_differs() {
        let calls = calls_of(&[
            FactSpec::event("r1").split(1, 1),
            FactSpec::transcript("m1", "r1").split(2, 0),
            FactSpec::event("r2").split(1, 1),
            FactSpec::transcript("m1", "r2").split(1, 1),
        ]);
        let totals = Totals::of(&calls).expect("fits");
        let all = totals.all();
        assert_eq!(
            all.cache_write_split()
                .findings()
                .get(FindingKind::SplitDiffers),
            1
        );
        assert_eq!(all.tokens().findings().get(FindingKind::TokensDiffer), 0);
        // The call keeps the event's split in the total.
        assert_eq!(all.cache_write_split().value(), &CacheWriteSplit::new(2, 2));
    }
}
