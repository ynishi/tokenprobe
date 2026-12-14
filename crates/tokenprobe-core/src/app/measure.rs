//! Measure: read every call of the ledger once, reconcile the calls of the
//! range, judge the commits as `outcomes` does over the same calls, and hand the
//! account, the reconciliation and the number of unreadable records to the one
//! entrance of the domain that judges whether the figures can be trusted and
//! makes the measure (REQ-28, REQ-29, REQ-31, REQ-32; ADR-25, ADR-26, ADR-30).
//!
//! ```text
//! store, differing, kinds ──calls(.., &Scope::All)──> every call
//!                              │
//!         the range of `scope` ├──Reconciliation::of──> reconciliation
//!                              └──outcomes::judge(every call, scope, definition,
//!                                                 Pricing::NoTable)──> account
//! unreadable ──count──> unreadable records
//!                              │
//! MeasureReport::of(account, reconciliation, unreadable records)
//! ```
//!
//! Invariants:
//!
//! - The calls are read once: the reconciliation and the account are of the
//!   same calls, the range of a session chosen from them the way
//!   [`Calls::of_session`] chooses it, which is the range the account splits.
//! - No price table is read: the yield is over the reported cost (ADR-26), and
//!   a cost computed from a table is not a figure of the measure.
//! - No decision is made here: the commits are judged by
//!   [`OutcomeAccount::of`](crate::domain::outcome::OutcomeAccount::of)
//!   (through `outcomes::judge`) and trust by [`MeasureReport::of`]; nothing
//!   is written (REQ-17).
//!
//! # Errors
//!
//! [`ReadMeasureError`] says which step failed: the reads of `outcomes`
//! ([`ReadOutcomesError`]), the count of unreadable records, or a sum of the
//! measure.

use crate::app::calls::calls;
use crate::app::outcomes::{OutcomePorts, ReadOutcomesError, judge};
use crate::app::ports::{Scope, StoreError, UnreadableLog};
use crate::domain::call::Calls;
use crate::domain::measure::{MeasureError, MeasureReport};
use crate::domain::outcome::Definition;
use crate::domain::price::Pricing;
use crate::domain::reconcile::Reconciliation;

/// Why what `measure` reports could not be worked out.
#[derive(Debug, thiserror::Error)]
pub enum ReadMeasureError {
    /// What `outcomes` reads could not be read or judged.
    #[error(transparent)]
    Outcomes(#[from] ReadOutcomesError),
    /// The unreadable records could not be counted.
    #[error("the unreadable records cannot be counted")]
    Unreadable(#[source] StoreError),
    /// A sum of the measure does not fit.
    #[error(transparent)]
    Measure(#[from] MeasureError),
}

/// The ports `measure` reads: those of `outcomes`, and the log of unreadable
/// inputs.
pub struct MeasurePorts<'a> {
    /// What `outcomes` reads.
    pub outcomes: OutcomePorts<'a>,
    /// The inputs that could not be read.
    pub unreadable: &'a dyn UnreadableLog,
}

/// The measure of `scope` under `definition`.
pub fn measure(
    ports: &MeasurePorts<'_>,
    scope: &Scope,
    definition: &Definition,
) -> Result<MeasureReport, ReadMeasureError> {
    let outcomes = &ports.outcomes;
    let every_call = calls(
        outcomes.store,
        outcomes.differing,
        outcomes.kinds,
        &Scope::All,
    )
    .map_err(ReadOutcomesError::from)?
    .into_calls();
    let reconciliation = reconciled(&every_call, scope);
    let account = judge(outcomes, every_call, scope, definition, &Pricing::NoTable)?;
    let unreadable = ports
        .unreadable
        .count()
        .map_err(ReadMeasureError::Unreadable)?;
    Ok(MeasureReport::of(&account, &reconciliation, unreadable)?)
}

/// The reconciliation of the calls of `scope` among `every_call`.
fn reconciled(every_call: &Calls, scope: &Scope) -> Reconciliation {
    match scope {
        Scope::All => Reconciliation::of(every_call),
        Scope::Session(session) => Reconciliation::of(&every_call.clone().of_session(session)),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::app::fakes::{
        FakeCorrectionStore, FakeDiffering, FakeKinds, FakeSightingStore, FakeStore,
        FakeUnreadable, FixedClock,
    };
    use crate::app::ports::hook::SightingRecord;
    use crate::app::ports::outcome::RepositoryEvidence;
    use crate::app::ports::{
        AdapterId, ClockError, Envelope, InputDigest, KindSource, ProviderVersion, UnreadableInput,
    };
    use crate::domain::commit::CommitHash;
    use crate::domain::commit::fixtures::made;
    use crate::domain::ids::SessionId;
    use crate::domain::link::evidence::Strength;
    use crate::domain::link::links::EvidencePolicy;
    use crate::domain::link::links::fixtures::{adding, identified, seen, sighting_at, succeeded};
    use crate::domain::measure::{Baseline, CostShare, Distrust, Offered};
    use crate::domain::observation::RunRef;
    use crate::domain::observation::fixtures::FactSpec;
    use crate::domain::outcome::{
        Answer, Condition, DefinitionDigest, DefinitionId, DefinitionRef, DefinitionVersion,
        OutcomeState, Presence, RefName, RefTarget, Rule,
    };
    use crate::domain::price::TableDate;
    use crate::domain::reconcile::Ratio;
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

    fn definition() -> Definition {
        Definition::new(
            DefinitionRef::new(
                DefinitionId::try_from("t").expect("valid"),
                DefinitionVersion::try_from("1").expect("valid"),
                TableDate::new(20_800).expect("in range"),
                DefinitionDigest::from_sha256(&[1; 32]),
            ),
            EvidencePolicy::RecordsOnly,
            vec![Rule::new(
                Condition::Reachable(RefTarget::Exact(
                    RefName::try_from("refs/heads/main").expect("valid"),
                )),
                OutcomeState::Yield,
            )],
            OutcomeState::Pending,
        )
        .expect("rows")
    }

    fn envelope() -> Envelope {
        Envelope::new(
            Timestamp::from_unix_nanos(1),
            AdapterId::new("test-adapter", "1").expect("valid"),
        )
    }

    /// Call `r1` of session `s1`'s main run, by the events with a cost and,
    /// when `both`, by the transcript too; and, with `other`, a call `r2` of
    /// session `s2` seen by the transcript alone.
    fn store(both: bool, other: bool) -> FakeStore {
        let store = FakeStore::default();
        let event = FactSpec::event("r1")
            .session("s1")
            .run(RunRef::Main)
            .cost("0.5");
        store.insert(event.observation(1), envelope());
        if both {
            let transcript = FactSpec::transcript("m1", "r1")
                .session("s1")
                .run(RunRef::Main);
            store.insert(transcript.observation(2), envelope());
        }
        if other {
            let alone = FactSpec::transcript("m2", "r2")
                .session("s2")
                .run(RunRef::Main);
            store.insert(alone.observation(3), envelope());
        }
        store
    }

    /// A sighting that links `s1`'s main run to commit 3.
    fn sightings() -> FakeSightingStore {
        let content = identified(
            &seen("s1"),
            "t1",
            succeeded(&[3]),
            adding(vec![made(Some(2), 3)]),
        );
        FakeSightingStore::holding(vec![SightingRecord::new(sighting_at(1, content), vec![])])
    }

    fn read(
        store: &FakeStore,
        unreadable: &FakeUnreadable,
        scope: &Scope,
    ) -> Result<MeasureReport, ReadMeasureError> {
        let clock = FixedClock(Ok(Timestamp::from_unix_nanos(42)));
        read_at(store, unreadable, scope, &clock)
    }

    fn read_at(
        store: &FakeStore,
        unreadable: &FakeUnreadable,
        scope: &Scope,
        clock: &FixedClock,
    ) -> Result<MeasureReport, ReadMeasureError> {
        let kinds = FakeKinds::new(KindSource::new(
            AdapterId::new("fake-kinds", "1").expect("valid"),
            ProviderVersion::new("fake-provider 1").expect("valid"),
        ));
        let sightings = sightings();
        let ports = MeasurePorts {
            outcomes: OutcomePorts {
                store,
                differing: &FakeDiffering::default(),
                kinds: &kinds,
                sightings: &sightings,
                corrections: &FakeCorrectionStore::default(),
                clock,
                repository: &OnMain,
                pull_requests: None,
            },
            unreadable,
        };
        measure(&ports, scope, &definition())
    }

    #[test]
    fn a_call_both_paths_agree_on_gives_the_measure_as_a_set() {
        let report =
            read(&store(true, false), &FakeUnreadable::default(), &Scope::All).expect("measured");
        assert_eq!(report.definition().id().as_str(), "t");
        assert_eq!(report.judged_at(), Timestamp::from_unix_nanos(42));
        assert_eq!(report.checks().agreement(), Ratio::of(1, 1));
        let Offered::Measure(set) = report.offered() else {
            panic!("the checks pass: {:?}", report.offered());
        };
        let half: crate::domain::cost::Decimal = "0.5".parse().expect("a decimal");
        assert_eq!(
            set.cost_yield(),
            &CostShare::of(half.clone(), half).expect("a whole")
        );
        assert_eq!(set.baseline(), Baseline::NotKept);
        assert_eq!(set.counts().commits(), 1);
        assert_eq!(set.counts().sessions(), 1);
        assert_eq!(set.counts().calls(), 1);
        assert_eq!(set.spread().with_share(), 1);
    }

    #[test]
    fn a_call_the_events_did_not_see_withholds_the_measure() {
        let report =
            read(&store(true, true), &FakeUnreadable::default(), &Scope::All).expect("measured");
        let Offered::Withheld(reasons) = report.offered() else {
            panic!("the checks fail: {:?}", report.offered());
        };
        assert!(
            reasons
                .as_slice()
                .contains(&Distrust::PathsDisagree { calls: 1 })
        );
        assert!(
            reasons
                .as_slice()
                .contains(&Distrust::CostAbsent { calls: 1 })
        );
    }

    #[test]
    fn a_session_is_reconciled_over_its_own_calls_only() {
        let session = SessionId::try_from("s1").expect("valid");
        let report = read(
            &store(true, true),
            &FakeUnreadable::default(),
            &Scope::Session(session),
        )
        .expect("measured");
        assert_eq!(report.checks().calls(), 1);
        assert_eq!(report.checks().disagreeing(), 0);
        assert!(matches!(report.offered(), Offered::Measure(_)));
    }

    #[test]
    fn a_log_of_unreadable_inputs_that_fails_is_an_error() {
        let error = read(&store(true, false), &FakeUnreadable::failing(), &Scope::All)
            .expect_err("the count fails");
        assert!(matches!(error, ReadMeasureError::Unreadable(_)));
    }

    #[test]
    fn an_unreadable_record_in_the_ledger_withholds_the_measure() {
        let unreadable = FakeUnreadable::default();
        let digest = InputDigest::from_hex(&"0".repeat(64)).expect("valid");
        unreadable
            .record(
                &UnreadableInput::new(digest, 12, "why".to_owned()),
                &envelope(),
            )
            .expect("recorded");
        let report = read(&store(true, false), &unreadable, &Scope::All).expect("measured");
        let Offered::Withheld(reasons) = report.offered() else {
            panic!("the checks fail: {:?}", report.offered());
        };
        assert!(
            reasons
                .as_slice()
                .contains(&Distrust::UnreadableRecords { count: 1 })
        );
    }

    #[test]
    fn a_read_of_outcomes_that_fails_is_an_error() {
        let clock = FixedClock(Err(ClockError::BeforeEpoch));
        let error = read_at(
            &store(true, false),
            &FakeUnreadable::default(),
            &Scope::All,
            &clock,
        )
        .expect_err("the clock fails");
        assert!(matches!(
            error,
            ReadMeasureError::Outcomes(ReadOutcomesError::Clock(_))
        ));
    }
}
