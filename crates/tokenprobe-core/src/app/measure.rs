//! Measure: read every call of the ledger once, judge the commits as `outcomes`
//! does over the same calls, count what could not be read, and hand the account
//! and what counts against the range to the one entrance of the domain that
//! judges whether the figures can be trusted and makes the measure (REQ-28,
//! REQ-29, REQ-31, REQ-32; ADR-25, ADR-26, ADR-30, ADR-84).
//!
//! ```text
//! store, differing, kinds ──calls(.., &Scope::All)──> every call, damaged files
//!                              │
//!                              └──outcomes::judge(every call, scope, definition,
//!                                   Pricing::NoTable,
//!                                   CommitsPlaced::NotPlaced)──> account, and the
//!                                                        damaged files of the
//!                                                        three reads
//! unreadable ──count──> records by session, and with none
//!                              │
//! counts.against(session of the scope, damaged files)  ──> what counts against
//!                              │                           the range, and what is
//!                              │                           told beside it
//! MeasureReport::of(account, that)    (the paths are reconciled over the
//!                                      account's own calls of the range)
//! ```
//!
//! Invariants:
//!
//! - The calls are read once, and the range is chosen once, by the account
//!   ([`OutcomeAccount::range_calls`](crate::domain::outcome::OutcomeAccount::range_calls)):
//!   the checks are of the calls the account split, with no second range to
//!   choose.
//! - A measure of a session is withheld by the unreadable records of that
//!   session only; the records of no session that could be told, and the damaged
//!   files, are told beside it. A measure of the whole ledger is withheld by all
//!   of them (ADR-84).
//! - A measure places no commit in a piece of work: nothing about work is read
//!   (no work mark, placement or record of a tool call) and no repository is
//!   asked of a commit placed with no link, whatever the definition's unit
//!   (ADR-114).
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
use crate::app::outcomes::{CommitsPlaced, OutcomePorts, ReadOutcomesError, judge};
use crate::app::ports::{Scope, StoreError, UnreadableLog};
use crate::domain::measure::{MeasureError, MeasureReport};
use crate::domain::outcome::Definition;
use crate::domain::price::Pricing;
use crate::domain::uncounted::Damaged;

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

/// The measure of a range, with the files of the ledger that could not be read
/// while it was worked out (ADR-85).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ReadMeasure {
    report: MeasureReport,
    damaged: Damaged,
}

impl ReadMeasure {
    /// The report: whether the figures can be trusted, and the measure when they
    /// can.
    pub fn report(&self) -> &MeasureReport {
        &self.report
    }

    /// The files that could not be read. Each cost what it held, and which
    /// session that was cannot be told; they count against a measure of the whole
    /// ledger and are told beside a measure of a session (ADR-84).
    pub fn damaged(&self) -> &Damaged {
        &self.damaged
    }

    /// The report and the damaged files, apart.
    pub fn into_parts(self) -> (MeasureReport, Damaged) {
        (self.report, self.damaged)
    }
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
) -> Result<ReadMeasure, ReadMeasureError> {
    let outcomes = &ports.outcomes;
    let (every_call, _, damaged) = calls(
        outcomes.store,
        outcomes.differing,
        outcomes.kinds,
        &Scope::All,
    )
    .map_err(ReadOutcomesError::from)?
    .into_parts();
    let (account, damaged) = judge(
        outcomes,
        every_call,
        damaged,
        scope,
        definition,
        &Pricing::NoTable,
        CommitsPlaced::NotPlaced,
    )?
    .into_parts();
    let counts = ports
        .unreadable
        .count()
        .map_err(ReadMeasureError::Unreadable)?;
    let session = match scope {
        Scope::All => None,
        Scope::Session(session) => Some(session),
    };
    let report = MeasureReport::of(&account, counts.against(session, &damaged))?;
    Ok(ReadMeasure { report, damaged })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::app::fakes::{
        FakeCorrectionStore, FakeDiffering, FakeKinds, FakeSightingStore, FakeStore,
        FakeUnreadable, FakeWorkStore, FixedClock, NoWorkFacts,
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
        OutcomeState, Presence, RefName, RefTarget, Rule, Unit,
    };
    use crate::domain::price::TableDate;
    use crate::domain::reconcile::{RangeEvents, Ratio};
    use crate::domain::time::Timestamp;
    use crate::domain::work::{
        KeptWorkMark, MadeBy, WorkId, WorkMark, WorkMarkKey, WorkSays, WorkScope,
    };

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
            Unit::Run,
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
        filled(FakeStore::default(), both, other)
    }

    /// `store`, filled as [`store`] fills a new one.
    fn filled(store: FakeStore, both: bool, other: bool) -> FakeStore {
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
        read_under(
            store,
            unreadable,
            scope,
            clock,
            &definition(),
            &NoWorkFacts::default(),
        )
    }

    fn read_under(
        store: &FakeStore,
        unreadable: &FakeUnreadable,
        scope: &Scope,
        clock: &FixedClock,
        definition: &Definition,
        no_work: &NoWorkFacts,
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
                work: no_work.ports(),
            },
            unreadable,
        };
        measure(&ports, scope, definition).map(|read| read.into_parts().0)
    }

    /// The rows of [`definition`], under `unit`.
    fn definition_of(unit: Unit) -> Definition {
        let run = definition();
        Definition::new(
            run.reference().clone(),
            unit,
            EvidencePolicy::RecordsOnly,
            run.rules().to_vec(),
            OutcomeState::Pending,
        )
        .expect("rows")
    }

    #[test]
    fn a_measure_under_the_unit_work_reads_nothing_about_work() {
        // Two marks of one scope follow the same (no) mark: the chain branches,
        // so any read of the work facts would fail (ADR-114: a command that
        // places no commit reads none of them).
        let scope = WorkScope::Session(SessionId::try_from("s1").expect("valid"));
        let mark = |byte: u8, work: &str| {
            KeptWorkMark::new(
                WorkMarkKey::from_sha256(&[byte; 32]),
                WorkMark::new(
                    scope.clone(),
                    None,
                    WorkSays::Start {
                        work: WorkId::try_from(work).expect("valid"),
                        label: None,
                    },
                    Timestamp::from_unix_nanos(1),
                    MadeBy::Command { made_in: None },
                ),
            )
        };
        let branched = NoWorkFacts::with_marks(FakeWorkStore::holding_unread(
            vec![mark(1, "a"), mark(2, "b")],
            Vec::new(),
        ));
        let report = read_under(
            &store(true, false),
            &FakeUnreadable::default(),
            &Scope::All,
            &FixedClock(Ok(Timestamp::from_unix_nanos(42))),
            &definition_of(Unit::Work),
            &branched,
        )
        .expect("measured without reading the work marks");
        assert!(
            matches!(report.offered(), Offered::Measure(_)),
            "{:?}",
            report.offered()
        );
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
        // The whole ledger: the events hold s1's call.
        assert!(reasons.as_slice().contains(&Distrust::PathsDisagree {
            calls: 1,
            events: RangeEvents::Received
        }));
        assert!(
            reasons
                .as_slice()
                .contains(&Distrust::CostAbsent { calls: 1 })
        );
    }

    #[test]
    fn a_session_the_events_hold_no_call_of_says_so_though_the_ledger_has_events() {
        let session = SessionId::try_from("s2").expect("valid");
        let report = read(
            &store(true, true),
            &FakeUnreadable::default(),
            &Scope::Session(session),
        )
        .expect("measured");
        let Offered::Withheld(reasons) = report.offered() else {
            panic!("the checks fail: {:?}", report.offered());
        };
        assert!(reasons.as_slice().contains(&Distrust::PathsDisagree {
            calls: 1,
            events: RangeEvents::NoneReceived
        }));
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

    fn unreadable_of(session: Option<&str>) -> FakeUnreadable {
        let unreadable = FakeUnreadable::default();
        let digest = InputDigest::from_hex(&"0".repeat(64)).expect("valid");
        let input = UnreadableInput::new(digest, 12, "why".to_owned());
        let input = match session {
            Some(session) => input.in_session(SessionId::try_from(session).expect("valid")),
            None => input,
        };
        unreadable.record(&input, &envelope()).expect("recorded");
        unreadable
    }

    #[test]
    fn an_unreadable_record_of_another_session_does_not_withhold_a_session_measure() {
        let session = SessionId::try_from("s1").expect("valid");
        let report = read(
            &store(true, false),
            &unreadable_of(Some("s2")),
            &Scope::Session(session),
        )
        .expect("measured");
        assert!(
            matches!(report.offered(), Offered::Measure(_)),
            "{:?}",
            report.offered()
        );
        assert_eq!(report.checks().unreadable_records(), 0);
    }

    #[test]
    fn an_unreadable_record_of_the_same_session_withholds_a_session_measure() {
        let session = SessionId::try_from("s1").expect("valid");
        let report = read(
            &store(true, false),
            &unreadable_of(Some("s1")),
            &Scope::Session(session),
        )
        .expect("measured");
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
    fn a_record_of_no_session_is_told_beside_a_session_measure_and_does_not_withhold_it() {
        let session = SessionId::try_from("s1").expect("valid");
        let report = read(
            &store(true, false),
            &unreadable_of(None),
            &Scope::Session(session),
        )
        .expect("measured");
        assert!(matches!(report.offered(), Offered::Measure(_)));
        assert_eq!(report.checks().unreadable_beside(), 1);
    }

    #[test]
    fn a_record_of_no_session_withholds_a_measure_of_the_whole_ledger() {
        let report =
            read(&store(true, false), &unreadable_of(None), &Scope::All).expect("measured");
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
    fn a_damaged_file_withholds_the_whole_ledger_and_is_told_beside_a_session() {
        let damaged = || {
            filled(
                FakeStore::with_damaged(&["facts/v1/event/ab/ab.json"]),
                true,
                false,
            )
        };
        let all = read(&damaged(), &FakeUnreadable::default(), &Scope::All).expect("measured");
        let Offered::Withheld(reasons) = all.offered() else {
            panic!("the checks fail: {:?}", all.offered());
        };
        assert!(
            reasons
                .as_slice()
                .contains(&Distrust::UnreadableRecords { count: 1 })
        );
        let session = SessionId::try_from("s1").expect("valid");
        let one = read(
            &damaged(),
            &FakeUnreadable::default(),
            &Scope::Session(session),
        )
        .expect("measured");
        assert!(matches!(one.offered(), Offered::Measure(_)));
        assert_eq!(one.checks().unreadable_beside(), 1);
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
