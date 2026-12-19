//! Classed outcomes: the outcomes of a range and the classes of the same calls,
//! from one read of the ledger (REQ-13, REQ-20, REQ-22, REQ-27; ADR-27, ADR-81,
//! ADR-84).
//!
//! `outcomes --rules` (or `--rules-template`) needs the outcome account and the class account over the
//! same calls, and the counts and figures by kind that put the two together.
//! Reading the ledger once for each would let a write between the two reads move
//! one and not the other, and read a large ledger twice.
//!
//! ```text
//! store.all() + differing.received() ──observed──> every observation, once
//!     ├─ traits.agent_name(fact) ─────────────────> the names, by request id
//!     └─ calls_of(.., &Scope::All) ───────────────> every call, kind sources
//! sightings, corrections ──outcomes::judge──────────> OutcomeAccount  (range_calls)
//!                          (unit `work`: + the work facts, read once there; ADR-114)
//! labels ──read_labels──> Labels
//!                 ClassedOutcomes::of(account, names, labels, rules, pricing)
//!                       (classifies the range the account chose, and puts the
//!                        kinds and the states of the runs together)
//!                 ReadClassedOutcomes { classed, kind_sources, damaged }
//! ```
//!
//! Invariants:
//!
//! - The ledger is read once: the observations are read once, and the calls the
//!   outcomes are judged over are the calls the classes are made of. The range is
//!   chosen once, by the outcome account
//!   ([`OutcomeAccount::range_calls`](crate::domain::outcome::OutcomeAccount::range_calls)),
//!   and the classes are of that range.
//! - Nothing is decided here: the commits are judged by `outcomes::judge`, the
//!   calls classified and put together with the outcomes by [`ClassedOutcomes::of`];
//!   nothing is written (REQ-17, REQ-23).
//! - The files of the ledger that could not be read, of whichever read met them,
//!   are told beside ([`ReadClassedOutcomes::damaged`]), once each (ADR-85).
//!
//! # Errors
//!
//! [`ReadClassedError`] says which part failed: the reads and the judgement of
//! the outcomes, or the reads and the classification of the calls; each is as in
//! [`crate::app::outcomes`] and [`crate::app::classes`].

use crate::app::calls::calls_of;
use crate::app::classes::{ReadClassesError, observed};
use crate::app::label::read_labels;
use crate::app::outcomes::{
    CommitsPlaced, OutcomePorts, ReadOutcomesError, judge, refuse_session_under_work,
};
use crate::app::ports::{KindSource, LabelStore, Scope, TraitReader};
use crate::app::work::WorkFacts;
use crate::domain::classed::ClassedOutcomes;
use crate::domain::classify::ClassRules;
use crate::domain::link::links::KeptSightings;
use crate::domain::outcome::Definition;
use crate::domain::price::Pricing;
use crate::domain::totals::TotalsError;
use crate::domain::uncounted::Damaged;
use crate::domain::work_outcome::WorkOutcomes;

/// Why the outcomes and the classes could not be worked out.
#[derive(Debug, thiserror::Error)]
pub enum ReadClassedError {
    /// What `outcomes` reads could not be read or judged.
    #[error(transparent)]
    Outcomes(#[from] ReadOutcomesError),
    /// What `classes` reads could not be read or classified.
    #[error(transparent)]
    Classes(#[from] ReadClassesError),
}

/// The ports the outcomes and the classes are read through: those of `outcomes`,
/// the reader of the agents' names and the labels.
pub struct ClassedPorts<'a> {
    /// What `outcomes` reads (it holds the observations and the kinds too).
    pub outcomes: OutcomePorts<'a>,
    /// The agents' names the facts carry.
    pub traits: &'a dyn TraitReader,
    /// The session labels.
    pub labels: &'a dyn LabelStore,
}

/// The outcomes and the classes of a range, over the same calls.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ReadClassedOutcomes {
    classed: ClassedOutcomes,
    /// Every commit sighting of the ledger, read once for the account: what
    /// [`ReadClassedOutcomes::work`] tells `no_link` from `not_observed` by.
    sightings: KeptSightings,
    /// Under the unit `work`, what the ledger holds about work, read once by
    /// the judgement before the commits were judged; `None` under the unit
    /// `run` (ADR-114).
    work: Option<WorkFacts>,
    kind_sources: Vec<KindSource>,
    damaged: Damaged,
}

impl ReadClassedOutcomes {
    /// Under the unit `work`, what the ledger holds about work, as
    /// [`crate::app::outcomes::ReadOutcomes::work_facts`] gives it; `None`
    /// under the unit `run`.
    pub fn work_facts(&self) -> Option<&WorkFacts> {
        self.work.as_ref()
    }

    /// What came of each piece of work (ADR-111, ADR-114), as
    /// [`crate::app::outcomes::ReadOutcomes::work`] tells it, from the same
    /// account the classes were put together with, the same sightings and the
    /// place facts the commits were judged with: the core's one entrance to
    /// [`WorkOutcomes`] (`WorkOutcomes::of`) alone works it out. `None` under
    /// the unit `run`.
    ///
    /// # Errors
    ///
    /// [`TotalsError`]: the calls of the range cannot be summed.
    pub fn work(&self, pricing: &Pricing<'_>) -> Result<Option<WorkOutcomes<'_>>, TotalsError> {
        self.work
            .as_ref()
            .map(|facts| {
                WorkOutcomes::of(
                    self.classed.outcomes(),
                    facts.placed(),
                    &self.sightings,
                    pricing,
                )
            })
            .transpose()
    }

    /// The outcomes of the range (each commit linked to a run judged, and the
    /// calls of the range split by the state of their run), the calls of the
    /// same range sorted under the rules, and the figures by kind and state.
    pub fn classed(&self) -> &ClassedOutcomes {
        &self.classed
    }

    /// What the kinds of the calls were read with: one for each list that was
    /// used (REQ-27).
    pub fn kind_sources(&self) -> &[KindSource] {
        &self.kind_sources
    }

    /// The files of the ledger that could not be read, whatever the range. Each
    /// cost what it held, and which session that was cannot be told (ADR-85).
    pub fn damaged(&self) -> &Damaged {
        &self.damaged
    }
}

/// The outcomes of `scope` under `definition` and the calls of the same range
/// classified under `rules`, priced as `pricing` says, from one read of the
/// ledger.
pub fn classed_outcomes(
    ports: &ClassedPorts<'_>,
    scope: &Scope,
    definition: &Definition,
    rules: ClassRules,
    pricing: &Pricing<'_>,
) -> Result<ReadClassedOutcomes, ReadClassedError> {
    // One session under the unit `work` is refused as `outcomes` refuses it,
    // before anything is read (ADR-111).
    refuse_session_under_work(scope, definition)?;
    let outcome_ports = &ports.outcomes;
    let observed = observed(outcome_ports.store, outcome_ports.differing, ports.traits)
        .map_err(ReadClassesError::from)?;
    let (every_call, kind_sources, damaged) = calls_of(
        observed.stored,
        observed.set_apart,
        observed.damaged,
        outcome_ports.kinds,
        &Scope::All,
    )
    .map_err(ReadClassesError::from)?
    .into_parts();
    let (outcomes, sightings, work, mut damaged) = judge(
        outcome_ports,
        every_call,
        damaged,
        scope,
        definition,
        pricing,
        CommitsPlaced::Placed,
    )?
    .into_judged();
    let (labels, damaged_labels) = read_labels(ports.labels).map_err(ReadClassesError::from)?;
    damaged.absorb(damaged_labels);
    let classed = ClassedOutcomes::of(outcomes, &observed.names, &labels, rules, pricing)
        .map_err(ReadClassesError::from)?;
    Ok(ReadClassedOutcomes {
        classed,
        sightings,
        work,
        kind_sources,
        damaged,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::app::fakes::{
        FakeCorrectionStore, FakeDiffering, FakeKinds, FakeLabelStore, FakeSightingStore,
        FakeStore, FakeTraits, FixedClock,
    };
    use crate::app::ports::outcome::RepositoryEvidence;
    use crate::app::ports::{AdapterId, Envelope, ProviderVersion};
    use crate::domain::classify::{
        AgentName, Axis, Condition, ConditionParts, KindName, KindRule, KindSlot, RulesDigest,
        RulesId, RulesRef, RulesVersion,
    };
    use crate::domain::commit::CommitHash;
    use crate::domain::ids::SessionId;
    use crate::domain::link::evidence::Strength;
    use crate::domain::link::links::EvidencePolicy;
    use crate::domain::observation::fixtures::{FactSpec, agent};
    use crate::domain::observation::{Parent, RunRef};
    use crate::domain::outcome::{
        Answer, Condition as OutcomeCondition, DefinitionDigest, DefinitionId, DefinitionRef,
        DefinitionVersion, OutcomeState, Presence, RefName, RefTarget, Rule, Unit,
    };
    use crate::domain::price::TableDate;
    use crate::domain::time::Timestamp;

    /// A repository where every commit is present and reachable from main.
    struct OnMain;

    impl RepositoryEvidence for OnMain {
        fn presence(&self, _: &CommitHash) -> Presence {
            Presence::Present
        }
        fn reachable(&self, _: &CommitHash, _: &RefTarget) -> Answer {
            Answer::Holds(Strength::Record)
        }
        fn reverted(&self, _: &CommitHash, _: &RefName) -> Answer {
            Answer::DoesNotHold
        }
    }

    fn definition(unit: Unit) -> Definition {
        Definition::new(
            DefinitionRef::new(
                DefinitionId::try_from("t").expect("valid"),
                DefinitionVersion::try_from("1").expect("valid"),
                TableDate::new(20_800).expect("in range"),
                DefinitionDigest::from_sha256(&[1; 32]),
            ),
            unit,
            EvidencePolicy::RecordsOnly,
            vec![Rule::new(
                OutcomeCondition::Reachable(RefTarget::Exact(
                    RefName::try_from("refs/heads/main").expect("valid"),
                )),
                OutcomeState::Yield,
            )],
            OutcomeState::Pending,
        )
        .expect("rows")
    }

    fn explore() -> AgentName {
        AgentName::try_from("Explore").expect("valid")
    }

    fn rules() -> ClassRules {
        let condition = Condition::new(
            ConditionParts {
                agent: Some(explore()),
                ..ConditionParts::default()
            },
            Axis::Kind,
            0,
        )
        .expect("a condition");
        ClassRules::new(
            RulesRef::new(
                RulesId::try_from("t").expect("valid"),
                RulesVersion::try_from("1").expect("valid"),
                TableDate::new(20_800).expect("in range"),
                RulesDigest::from_sha256(&[0; 32]),
            ),
            vec![KindName::try_from("research").expect("valid")],
            vec![KindRule::new(
                condition,
                KindName::try_from("research").expect("valid"),
            )],
            vec![],
        )
        .expect("rules")
    }

    fn adapter() -> AdapterId {
        AdapterId::new("fake", "1").expect("valid")
    }

    fn envelope() -> Envelope {
        Envelope::new(Timestamp::from_unix_nanos(1), adapter())
    }

    fn agent_run() -> RunRef {
        RunRef::Agent {
            id: agent("a1"),
            parent: Parent::Main,
        }
    }

    /// Two events of two sessions, the first of an agent run the traits name.
    fn read_with(
        store: &FakeStore,
        kinds: &FakeKinds,
        scope: &Scope,
    ) -> Result<ReadClassedOutcomes, ReadClassedError> {
        read_over(store, &FakeDiffering::default(), kinds, scope, Unit::Run)
    }

    /// As [`read_with`], with the records set apart in `differing`, under a
    /// definition of `unit`.
    fn read_over(
        store: &FakeStore,
        differing: &FakeDiffering,
        kinds: &FakeKinds,
        scope: &Scope,
        unit: Unit,
    ) -> Result<ReadClassedOutcomes, ReadClassedError> {
        let named = FactSpec::event("r1").session("s1").run(agent_run());
        store.insert(named.observation(1), envelope());
        store.insert(
            FactSpec::event("r2").session("s2").observation(2),
            envelope(),
        );
        let traits = FakeTraits::default().naming(named.build(), explore());
        let clock = FixedClock(Ok(Timestamp::from_unix_nanos(42)));
        let no_work = crate::app::fakes::NoWorkFacts::default();
        let ports = ClassedPorts {
            outcomes: OutcomePorts {
                store,
                differing,
                kinds,
                sightings: &FakeSightingStore::default(),
                corrections: &FakeCorrectionStore::default(),
                clock: &clock,
                repository: &OnMain,
                pull_requests: None,
                work: no_work.ports(),
            },
            traits: &traits,
            labels: &FakeLabelStore::default(),
        };
        classed_outcomes(&ports, scope, &definition(unit), rules(), &Pricing::NoTable)
    }

    fn kinds() -> FakeKinds {
        FakeKinds::new(KindSource::new(
            adapter(),
            ProviderVersion::new("fake-provider 1").expect("valid"),
        ))
    }

    #[test]
    fn the_ledger_is_read_once_for_the_outcomes_and_the_classes() {
        let kinds = kinds();
        let store = FakeStore::default();
        let differing = FakeDiffering::default();
        let read = read_over(&store, &differing, &kinds, &Scope::All, Unit::Run).expect("read");
        // The observations and the records set apart are read once each.
        assert_eq!(store.reads(), 1);
        assert_eq!(differing.reads(), 1);
        // One question of the kind for each of the two events, not two.
        assert_eq!(kinds.asked(), 2);
        let classified = read.classed().classified();
        assert_eq!(read.classed().outcomes().range_calls().len(), 2);
        assert_eq!(classified.kind_count(KindSlot::Kind(0)), 1);
        assert_eq!(classified.kind_count(KindSlot::Unclassified), 1);
        assert_eq!(read.kind_sources().len(), 1);
    }

    #[test]
    fn the_classes_are_of_the_range_the_outcomes_chose() {
        let session = SessionId::try_from("s1").expect("valid");
        let read =
            read_with(&FakeStore::default(), &kinds(), &Scope::Session(session)).expect("read");
        let classed = read.classed();
        let classified = classed.classified();
        assert_eq!(classed.outcomes().range_calls().len(), 1);
        assert_eq!(classified.totals().totals().calls(), 1);
        assert_eq!(classified.kind_count(KindSlot::Kind(0)), 1);
        assert_eq!(classified.kind_count(KindSlot::Unclassified), 0);
        // The figures by kind and part are of the same one call; no sighting or
        // correction was given, so no commit was judged.
        assert_eq!(classed.states().figures().all().totals().calls(), 1);
        assert_eq!(classed.states().kinds().count(), 0);
    }

    #[test]
    fn one_session_under_a_definition_of_unit_work_is_refused_before_anything_is_read() {
        let store = FakeStore::default();
        let differing = FakeDiffering::default();
        let session = SessionId::try_from("s1").expect("valid");
        let refused = read_over(
            &store,
            &differing,
            &kinds(),
            &Scope::Session(session),
            Unit::Work,
        );
        assert!(matches!(
            refused,
            Err(ReadClassedError::Outcomes(
                ReadOutcomesError::SessionUnderWorkUnit
            ))
        ));
        assert_eq!(store.reads(), 0);
        assert_eq!(differing.reads(), 0);
    }

    #[test]
    fn the_files_that_could_not_be_read_are_told_once_each() {
        let store = FakeStore::with_damaged(&["facts/v1/event/ab/ab.json"]);
        let read = read_with(&store, &kinds(), &Scope::All).expect("read");
        assert_eq!(read.damaged().count(), 1);
    }
}
