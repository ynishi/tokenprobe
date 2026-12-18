//! Outcomes by kind of work: the calls of the range an outcome account chose,
//! sorted under a set of rules, and the commits it judged counted under the
//! kind of their run (REQ-26, TERM-10; ADR-27, ADR-81, ADR-89).
//!
//! ```text
//! ClassedOutcomes::of(outcomes, agents, labels, rules, pricing)
//!   outcomes.range_calls()                    the one range the outcomes chose
//!   Classified::of(range calls, agents, labels, rules, pricing)
//!                                             each call's places, the one map
//!   KindStates::of(classified, outcomes, pricing)
//!     each judged commit counted under the kind of its run
//!     Totals::split_calls by (Classified::kind_of(call),
//!                             OutcomeAccount::outcome_of_call(call).part())
//!                                             (adds up to the whole)
//! ```
//!
//! Outcome yield per kind of work (REQ-26, TERM-10) is read from
//! [`KindStates::figure`]: the figures of a kind in the part of yield, over the
//! figures of that kind in every part. A run's part is the one
//! [`OutcomeAccount::runs`] puts it in, because both are worked out by the one
//! rule of the account ([`OutcomeAccount::part_of`] reads the split, and each
//! call is given the part of its run by the same rule).
//!
//! Invariants:
//!
//! - The outcomes and the classification are of the same calls: the range the
//!   outcome account chose is the only one the calls are sorted from, and
//!   `KindStates::of` takes no calls of its own and is not public, so no way of
//!   putting together an account of one range with the classes of another is
//!   left open (ADR-77).
//! - The figures of all pairs of a kind and a part add up to the whole range's
//!   figures, and the counts of all kinds add up to the commits the outcomes
//!   judged: every call is put in exactly one pair, in one loop
//!   ([`crate::domain::totals::Totals::split_calls`]), and every judged commit
//!   in one kind. The place `NotObserved` of each axis is a pair of its own
//!   (REQ-13, REQ-25).
//!
//! # Errors
//!
//! [`TotalsError`]: a sum of the calls does not fit its type; see
//! [`crate::domain::totals`].

use std::collections::BTreeMap;

use crate::domain::classify::{
    AgentNames, ClassRules, Classified, KindPlace, KindSlot, NotAKind, RunKind,
};
use crate::domain::label::Labels;
use crate::domain::link::links::LinkedRun;
use crate::domain::outcome::{OutcomeAccount, OutcomePart, OutcomeState};
use crate::domain::price::Pricing;
use crate::domain::totals::{CallSplit, ScopeView, Totals, TotalsError};

/// Where a judged commit is counted on the axis of kinds: the kind of its run,
/// a run of several kinds, or a run with no call in range.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum UnitKind {
    /// The run's kind.
    Run(RunKind),
    /// The run has no call in range (a link to a run the ledger has no call of,
    /// or a run outside the range).
    NoCalls,
}

impl UnitKind {
    /// What the place of the commit is (exhaustive): its run's, or `NoCalls`.
    pub const fn place(self) -> KindPlace {
        match self {
            Self::Run(kind) => kind.place(),
            Self::NoCalls => KindPlace::NotAKind(NotAKind::NoCalls),
        }
    }

    /// Every place a judged commit can be counted in under `rules`, in order:
    /// each place of the axis of kinds ([`ClassRules::kind_slots`]), then a run
    /// of several kinds, then a run with no call in range.
    pub fn all(rules: &ClassRules) -> impl Iterator<Item = UnitKind> + '_ {
        rules
            .kind_slots()
            .map(|slot| UnitKind::Run(RunKind::One(slot)))
            .chain([UnitKind::Run(RunKind::Mixed), UnitKind::NoCalls])
    }
}

/// Outcomes by kind of work (REQ-26): the states of judged commits, counted
/// under the kind of their run, and the figures of the calls (tokens and cost)
/// split by the kind of each call and the outcome part of its run, so that the
/// outcome yield of a kind (TERM-10) is its figures in the part of yield over
/// its figures in all parts.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct KindStates {
    counts: BTreeMap<UnitKind, BTreeMap<OutcomeState, u64>>,
    figures: CallSplit<(KindSlot, OutcomePart)>,
}

impl KindStates {
    /// Counts each commit `outcomes` judged under the kind `classified` gives
    /// its run, and splits the calls of the range `outcomes` chose by the kind
    /// `classified` gives each call and the part `outcomes` gives its run. The
    /// counts of all kinds add up to the counts of `outcomes`, and the figures
    /// of all pairs add up to those of the calls.
    ///
    /// `classified` is made from the calls of the range of `outcomes`, which
    /// [`ClassedOutcomes::of`] alone ensures: a call `classified` did not
    /// classify is put in [`KindSlot::Unclassified`].
    ///
    /// # Errors
    ///
    /// [`TotalsError`]: a sum does not fit, as for [`Totals::of`].
    pub(crate) fn of(
        classified: &Classified,
        outcomes: &OutcomeAccount,
        pricing: &Pricing<'_>,
    ) -> Result<KindStates, TotalsError> {
        let figures = Totals::split_calls(outcomes.range_calls(), pricing, |call| {
            (
                classified.kind_of(call),
                outcomes.outcome_of_call(call).part(),
            )
        })?;
        let mut counts: BTreeMap<UnitKind, BTreeMap<OutcomeState, u64>> = BTreeMap::new();
        for unit in outcomes.units() {
            let kind = match unit.run() {
                LinkedRun::Ledger(run) => classified
                    .run_kind(run)
                    .map_or(UnitKind::NoCalls, UnitKind::Run),
                LinkedRun::NoCalls(_) => UnitKind::NoCalls,
            };
            *counts
                .entry(kind)
                .or_default()
                .entry(unit.verdict().state())
                .or_insert(0) += 1;
        }
        Ok(KindStates { counts, figures })
    }

    /// How many commits of `kind` are in `state`.
    pub fn count(&self, kind: UnitKind, state: OutcomeState) -> u64 {
        self.counts
            .get(&kind)
            .and_then(|states| states.get(&state))
            .copied()
            .unwrap_or(0)
    }

    /// The kinds that have a judged commit, in order.
    pub fn kinds(&self) -> impl Iterator<Item = UnitKind> + '_ {
        self.counts.keys().copied()
    }

    /// The figures of the calls split by kind of call and outcome part of its
    /// run; the pairs add up to the whole.
    pub fn figures(&self) -> &CallSplit<(KindSlot, OutcomePart)> {
        &self.figures
    }

    /// The figures of the calls of `kind` whose run is in `part`; a pair no
    /// call fell in is the scope of no call.
    pub fn figure(&self, kind: KindSlot, part: OutcomePart) -> ScopeView<'_> {
        self.figures.part((kind, part))
    }
}

/// What `outcomes --rules` gives: the outcomes, and the calls of their range
/// sorted under the rules, made from the one range the outcomes chose.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ClassedOutcomes {
    outcomes: OutcomeAccount,
    rules: ClassRules,
    classified: Classified,
    states: KindStates,
}

impl ClassedOutcomes {
    /// Sorts the calls of the range of `outcomes` under `rules`, reading the
    /// agent names of `agents` and the labels of `labels`, and counts the
    /// judged commits and the figures of the calls by kind.
    ///
    /// # Errors
    ///
    /// [`TotalsError`]: a sum does not fit, as for [`Totals::of`].
    pub fn of(
        outcomes: OutcomeAccount,
        agents: &AgentNames,
        labels: &Labels,
        rules: ClassRules,
        pricing: &Pricing<'_>,
    ) -> Result<ClassedOutcomes, TotalsError> {
        let classified = Classified::of(outcomes.range_calls(), agents, labels, &rules, pricing)?;
        let states = KindStates::of(&classified, &outcomes, pricing)?;
        Ok(ClassedOutcomes {
            outcomes,
            rules,
            classified,
            states,
        })
    }

    /// The outcomes, with the range they chose.
    pub fn outcomes(&self) -> &OutcomeAccount {
        &self.outcomes
    }

    /// The rules.
    pub fn rules(&self) -> &ClassRules {
        &self.rules
    }

    /// How the calls of the range were sorted: the one map the figures of
    /// [`ClassedOutcomes::states`] and the lines of the calls as they were sorted
    /// are read from.
    pub(crate) fn classified(&self) -> &Classified {
        &self.classified
    }

    /// The judged commits and the figures of the calls, by kind of work.
    pub fn states(&self) -> &KindStates {
        &self.states
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::domain::classify::{
        Axis, Condition, ConditionParts, KindName, KindRule, RulesDigest, RulesId, RulesRef,
        RulesVersion, RunPlace,
    };
    use crate::domain::commit::fixtures::{commit, made};
    use crate::domain::label::{KeptLabel, LabelKey, LabelText, SessionLabel};
    use crate::domain::link::correction::Corrections;
    use crate::domain::link::evidence::Strength;
    use crate::domain::link::links::EvidencePolicy;
    use crate::domain::link::links::fixtures::{
        adding, agent_run as link_agent_run, identified, kept_sightings, ledger, seen, succeeded,
    };
    use crate::domain::link::sighting::SightingContent;
    use crate::domain::link_account::UnlinkedRun;
    use crate::domain::observation::RunRef;
    use crate::domain::outcome::{
        self, Answer, Definition, DefinitionDigest, DefinitionId, DefinitionRef, DefinitionVersion,
        Presence, RefName, RefTarget, Rule, Unit,
    };
    use crate::domain::price::TableDate;
    use crate::domain::time::Timestamp;

    fn reference() -> RulesRef {
        RulesRef::new(
            RulesId::try_from("test-rules").expect("valid"),
            RulesVersion::try_from("1").expect("valid"),
            TableDate::new(20_800).expect("in range"),
            RulesDigest::from_sha256(&[7; 32]),
        )
    }

    fn kind(name: &str) -> KindName {
        KindName::try_from(name).expect("valid")
    }

    fn when(parts: ConditionParts) -> Condition {
        Condition::new(parts, Axis::Kind, 0).expect("a condition")
    }

    fn labelled(session: &str, word: &str) -> Labels {
        Labels::new(vec![KeptLabel::new(
            LabelKey::from_sha256(&[1; 32]),
            SessionLabel::new(
                crate::domain::ids::SessionId::try_from(session).expect("valid"),
                None,
                LabelText::try_from(word).expect("valid"),
                Timestamp::from_unix_nanos(1),
            ),
        )])
        .expect("a chain")
    }

    fn reachable_main() -> Definition {
        Definition::new(
            DefinitionRef::new(
                DefinitionId::try_from("test").expect("valid"),
                DefinitionVersion::try_from("1").expect("valid"),
                TableDate::new(20_800).expect("in range"),
                DefinitionDigest::from_sha256(&[7; 32]),
            ),
            Unit::Run,
            EvidencePolicy::RecordsOnly,
            vec![Rule::new(
                outcome::Condition::Reachable(RefTarget::Exact(
                    RefName::try_from("refs/heads/main").expect("valid"),
                )),
                OutcomeState::Yield,
            )],
            OutcomeState::Pending,
        )
        .expect("rows")
    }

    fn record(byte: u8, run: &str, id: &str) -> SightingContent {
        identified(
            &seen(run),
            id,
            succeeded(&[byte]),
            adding(vec![made(Some(2), byte)]),
        )
    }

    #[test]
    fn the_figures_of_each_kind_and_part_add_up_to_the_whole_and_follow_the_outcome_of_the_run() {
        // r1 s1 main, r2 s2 main, r3 s2 agent a1, r4 s3 main.
        let calls = ledger(&[
            ("s1", RunRef::Main),
            ("s2", RunRef::Main),
            ("s2", link_agent_run("a1", None)),
            ("s3", RunRef::Main),
        ]);
        let rules = ClassRules::new(
            reference(),
            vec![kind("fix"), kind("delegated")],
            vec![
                KindRule::new(
                    when(ConditionParts {
                        label: Some(LabelText::try_from("fix").expect("valid")),
                        ..ConditionParts::default()
                    }),
                    kind("fix"),
                ),
                KindRule::new(
                    when(ConditionParts {
                        run: Some(RunPlace::Agent),
                        ..ConditionParts::default()
                    }),
                    kind("delegated"),
                ),
            ],
            vec![],
        )
        .expect("rules");
        // Commit 3 of s1 reaches main (yield); commit 4 of s2 does not (pending).
        // The hook was seen in s1 and s2 and not in s3.
        let sightings = kept_sightings(vec![record(3, "s1", "t1"), record(4, "s2", "t2")]);
        let outcomes = OutcomeAccount::of(
            calls,
            &sightings,
            &Corrections::default(),
            &reachable_main(),
            None,
            &Pricing::NoTable,
            Timestamp::from_unix_nanos(9),
            |_| Presence::Present,
            |hash, _| {
                if *hash == commit(3) {
                    Answer::Holds(Strength::Record)
                } else {
                    Answer::DoesNotHold
                }
            },
        )
        .expect("fits");
        let classed = ClassedOutcomes::of(
            outcomes,
            &AgentNames::new(),
            &labelled("s1", "fix"),
            rules,
            &Pricing::NoTable,
        )
        .expect("sums");
        let states = classed.states();
        let classified = classed.classified();
        let outcomes = classed.outcomes();

        let calls_in = |kind, part| states.figure(kind, part).totals().calls();
        let sum: u64 = classed
            .rules()
            .kind_slots()
            .flat_map(|kind| OutcomePart::ALL.into_iter().map(move |part| (kind, part)))
            .map(|(kind, part)| calls_in(kind, part))
            .sum();
        assert_eq!(sum, states.figures().all().totals().calls());
        assert_eq!(sum, 4);
        assert_eq!(sum, classified.totals().totals().calls());
        let yielded = OutcomePart::State(OutcomeState::Yield);
        let pending = OutcomePart::State(OutcomeState::Pending);
        assert_eq!(calls_in(KindSlot::Kind(0), yielded), 1);
        assert_eq!(calls_in(KindSlot::Unclassified, pending), 1);
        // r3 is in s2, where the hook was seen: no commit is linked to its run.
        assert_eq!(
            calls_in(
                KindSlot::Kind(1),
                OutcomePart::Unlinked(UnlinkedRun::Sighted)
            ),
            1
        );
        // r4 is in s3, where it was not: whether it made a commit is not observed.
        assert_eq!(
            calls_in(
                KindSlot::Unclassified,
                OutcomePart::Unlinked(UnlinkedRun::NotObserved)
            ),
            1
        );
        assert_eq!(
            calls_in(
                KindSlot::Unclassified,
                OutcomePart::Unlinked(UnlinkedRun::Sighted)
            ),
            0
        );
        assert_eq!(calls_in(KindSlot::Kind(1), yielded), 0);
        // Each call lands where its kind and the part of its run say.
        for call in outcomes.range_calls().iter() {
            let part = outcomes
                .part_of(&call.in_run())
                .expect("a run of the range has a part");
            assert_eq!(outcomes.outcome_of_call(call).part(), part);
            assert!(calls_in(classified.kind_of(call), part) >= 1);
        }
        // The commit counts are kept beside the figures.
        let s1_main = UnitKind::Run(RunKind::One(KindSlot::Kind(0)));
        assert_eq!(states.count(s1_main, OutcomeState::Yield), 1);
        let s2_main = UnitKind::Run(RunKind::One(KindSlot::Unclassified));
        assert_eq!(states.count(s2_main, OutcomeState::Pending), 1);
    }

    fn rules_of_kinds(names: &[&str]) -> ClassRules {
        ClassRules::new(
            reference(),
            names.iter().map(|name| kind(name)).collect(),
            vec![],
            vec![],
        )
        .expect("rules")
    }

    #[test]
    fn the_places_a_judged_commit_is_counted_in_reach_each_place_that_is_not_a_kind_once_in_the_order_of_the_list()
     {
        for names in [&["a"][..], &["a", "b", "c"][..]] {
            let rules = rules_of_kinds(names);
            // The places that are not a kind, reached by the compiler's match of
            // each place type, are the places of the list, in its order, each once.
            assert_eq!(
                UnitKind::all(&rules)
                    .filter_map(|kind| match kind.place() {
                        KindPlace::NotAKind(place) => Some(place),
                        KindPlace::Kind(_) => None,
                    })
                    .collect::<Vec<_>>(),
                NotAKind::ALL
            );
            // Each kind of the rules first, in order, then the places that are
            // not a kind, and nothing else.
            let places: Vec<KindPlace> = UnitKind::all(&rules).map(UnitKind::place).collect();
            let expected: Vec<KindPlace> = (0..names.len())
                .map(KindPlace::Kind)
                .chain(NotAKind::ALL.map(KindPlace::NotAKind))
                .collect();
            assert_eq!(places, expected);
        }
    }

    #[test]
    fn a_unit_kind_is_a_kind_or_a_place_that_is_not_a_kind() {
        assert_eq!(
            UnitKind::Run(RunKind::One(KindSlot::Kind(2))).place(),
            KindPlace::Kind(2)
        );
        assert_eq!(
            UnitKind::Run(RunKind::One(KindSlot::Unclassified)).place(),
            KindPlace::NotAKind(NotAKind::Unclassified)
        );
        assert_eq!(
            UnitKind::Run(RunKind::One(KindSlot::NotObserved)).place(),
            KindPlace::NotAKind(NotAKind::NotObserved)
        );
        assert_eq!(
            UnitKind::Run(RunKind::Mixed).place(),
            KindPlace::NotAKind(NotAKind::Mixed)
        );
        assert_eq!(
            UnitKind::NoCalls.place(),
            KindPlace::NotAKind(NotAKind::NoCalls)
        );
        assert_eq!(
            UnitKind::Run(RunKind::One(KindSlot::Kind(0))).place(),
            KindPlace::Kind(0)
        );
    }

    #[test]
    fn the_classes_are_made_from_the_range_the_outcomes_chose() {
        let calls = ledger(&[
            ("s1", RunRef::Main),
            ("s2", RunRef::Main),
            ("s2", link_agent_run("a1", None)),
        ]);
        let rules = ClassRules::new(
            reference(),
            vec![kind("conversation")],
            vec![KindRule::new(
                when(ConditionParts {
                    run: Some(RunPlace::Main),
                    ..ConditionParts::default()
                }),
                kind("conversation"),
            )],
            vec![],
        )
        .expect("rules");
        let session = crate::domain::ids::SessionId::try_from("s2").expect("valid");
        let outcomes = OutcomeAccount::of(
            calls,
            &kept_sightings(vec![]),
            &Corrections::default(),
            &reachable_main(),
            Some(&session),
            &Pricing::NoTable,
            Timestamp::from_unix_nanos(9),
            |_| Presence::Present,
            |_, _| Answer::DoesNotHold,
        )
        .expect("fits");
        let classed = ClassedOutcomes::of(
            outcomes,
            &AgentNames::new(),
            &Labels::default(),
            rules,
            &Pricing::NoTable,
        )
        .expect("sums");
        // Only the two calls of s2, and the kind and the part count the same.
        assert_eq!(classed.classified().totals().totals().calls(), 2);
        assert_eq!(classed.states().figures().all().totals().calls(), 2);
        assert_eq!(classed.outcomes().range_calls().len(), 2);
        assert_eq!(
            classed.classified().kind_count(KindSlot::Kind(0)),
            1,
            "the main run of s2"
        );
        assert_eq!(classed.classified().kind_count(KindSlot::Unclassified), 1);
    }
}
