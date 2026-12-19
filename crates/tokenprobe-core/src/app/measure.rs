//! Measure: read every call of the ledger once, judge the commits as `outcomes`
//! does over the same calls, count what could not be read, and hand the account
//! and what counts against the range to the one entrance of the domain that
//! judges whether the figures can be trusted and makes the measure (REQ-28,
//! REQ-29, REQ-31, REQ-32; ADR-25, ADR-26, ADR-30, ADR-84).
//!
//! ```text
//! refuse_session_under_work(scope, definition)   one session under the unit
//!                                                `work`: refused, nothing read
//! store, differing, kinds ──calls(.., &Scope::All)──> every call, damaged files
//! unreadable ──count──> records by session, and with none
//!                              │
//! UnderWork::of(definition)
//!   None (unit `run`):
//!     outcomes::judge(every call, scope, definition, Pricing::NoTable,
//!                     CommitsPlaced::NotPlaced) ──> account, and the damaged
//!                                                   files of the three reads
//!     counts.against(session of the scope, damaged files)  ──> what counts
//!                              │      against the range, and what is told beside
//!     MeasureReport::of(account, that)   (the paths are reconciled over the
//!                                         account's own calls of the range)
//!     ──> Measured::Run
//!   Some(under) (unit `work`, the whole ledger):
//!     outcomes::judge_work(every call, under, Pricing::NoTable) ──> WorkJudgement
//!     WorkJudgement::work ──> WorkOutcomes          (the core's one entrance)
//!     damaged files of the three reads + place_damaged (the files
//!       `place_damaged_files` counts, ADR-109, ADR-112)
//!       ──counts.against(none, ..)──> what withholds the range
//!     WorkMarks::open_now ──> the pieces of work open now
//!     WorkMeasureReport::of(work outcomes, open, that, work_damaged_beside)
//!     ──> Measured::Work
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
//! - Under the unit `run` a measure places no commit in a piece of work:
//!   nothing about work is read (no work mark, placement or record of a tool
//!   call) and no repository is asked of a commit placed with no link
//!   (ADR-114).
//! - Under the unit `work` a measure is of the whole ledger only, and a range
//!   of one session is refused before anything is read (ADR-111). The commits
//!   are placed and judged as `outcomes` places and judges them, by the same
//!   one way (`judge_work`), the work facts read once; what came of each piece
//!   of work is taken from `WorkOutcomes::of` alone, and nothing here decides a
//!   place (ADR-114, ADR-119). A file `place_damaged_files` counts (ADR-109,
//!   ADR-112) that could not be read withholds the measure; a work mark cut
//!   from its chain and a work
//!   declaration file that could not be read decide no place (ADR-112), and
//!   are told beside it (ADR-84).
//! - No price table is read: the yield is over the reported cost (ADR-26), and
//!   a cost computed from a table is not a figure of the measure.
//! - No decision is made here: the commits are judged by
//!   [`OutcomeAccount::of`](crate::domain::outcome::OutcomeAccount::of)
//!   (through `outcomes::judge` or `outcomes::judge_work`), and trust by
//!   [`MeasureReport::of`] or [`WorkMeasureReport::of`]; nothing is written
//!   (REQ-17).
//!
//! # Errors
//!
//! [`ReadMeasureError`] says which step failed: the reads of `outcomes`
//! ([`ReadOutcomesError`]), the count of unreadable records, or a sum of the
//! measure.

use std::collections::BTreeSet;

use crate::app::calls::calls;
use crate::app::outcomes::{
    CommitsPlaced, OutcomePorts, ReadOutcomesError, UnderWork, judge, judge_work,
    refuse_session_under_work,
};
use crate::app::ports::{Scope, StoreError, UnreadableLog};
use crate::domain::measure::{MeasureError, MeasureReport, WorkMeasureReport};
use crate::domain::outcome::Definition;
use crate::domain::price::Pricing;
use crate::domain::uncounted::Damaged;
use crate::domain::work::WorkId;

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

/// The report of a measure, of the unit its definition declares.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Measured {
    /// Under a definition of unit `run`: the measure by run, under bounds
    /// version 1.
    Run(MeasureReport),
    /// Under a definition of unit `work`: the measure by piece of work, under
    /// bounds `work-1` (ADR-119).
    Work(WorkMeasureReport),
}

/// The measure of a range, with the files of the ledger that could not be read
/// while it was worked out (ADR-85).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ReadMeasure {
    report: Measured,
    damaged: Damaged,
}

impl ReadMeasure {
    /// The report: whether the figures can be trusted, and the measure when they
    /// can.
    pub fn report(&self) -> &Measured {
        &self.report
    }

    /// The files that could not be read. Each cost what it held, and which
    /// session that was cannot be told; they count against a measure of the whole
    /// ledger and are told beside a measure of a session (ADR-84). Under the
    /// unit `work` they also hold the files `place_damaged_files` counts
    /// (ADR-109, ADR-112) that could not be read, which withhold it.
    pub fn damaged(&self) -> &Damaged {
        &self.damaged
    }

    /// The report and the damaged files, apart.
    pub fn into_parts(self) -> (Measured, Damaged) {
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

/// The measure of `scope` under `definition`: by run under the unit `run`, by
/// piece of work under the unit `work`.
///
/// # Errors
///
/// [`ReadOutcomesError::SessionUnderWorkUnit`] (in
/// [`ReadMeasureError::Outcomes`]) when `scope` is one session and
/// `definition` is of unit `work`, before anything is read; otherwise as
/// [`ReadMeasureError`] says.
pub fn measure(
    ports: &MeasurePorts<'_>,
    scope: &Scope,
    definition: &Definition,
) -> Result<ReadMeasure, ReadMeasureError> {
    refuse_session_under_work(scope, definition)?;
    let outcomes = &ports.outcomes;
    let (every_call, _, damaged) = calls(
        outcomes.store,
        outcomes.differing,
        outcomes.kinds,
        &Scope::All,
    )
    .map_err(ReadOutcomesError::from)?
    .into_parts();
    let count_unreadable = || {
        ports
            .unreadable
            .count()
            .map_err(ReadMeasureError::Unreadable)
    };
    match UnderWork::of(definition) {
        None => {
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
            let counts = count_unreadable()?;
            let session = match scope {
                Scope::All => None,
                Scope::Session(session) => Some(session),
            };
            let report = MeasureReport::of(&account, counts.against(session, &damaged))?;
            Ok(ReadMeasure {
                report: Measured::Run(report),
                damaged,
            })
        }
        Some(under) => {
            let judged = judge_work(outcomes, every_call, damaged, under, &Pricing::NoTable)?;
            let work = judged
                .work(&Pricing::NoTable)
                .map_err(ReadOutcomesError::from)?;
            let counts = count_unreadable()?;
            // The files `place_damaged_files` counts decide a place, so each
            // could have changed the measure (ADR-84): they withhold it with
            // the files of the three reads, and are named with them.
            let mut damaged = judged.damaged().clone();
            damaged.absorb(judged.place_damaged().clone());
            let open: BTreeSet<&WorkId> = judged
                .facts()
                .marks()
                .open_now()
                .into_iter()
                .map(|(_, work)| work)
                .collect();
            let report = WorkMeasureReport::of(
                &work,
                &open,
                counts.against(None, &damaged),
                judged.work_damaged_beside(),
            )?;
            Ok(ReadMeasure {
                report: Measured::Work(report),
                damaged,
            })
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::app::fakes::{
        FakeCorrectionStore, FakeDiffering, FakeKinds, FakePlacementStore, FakeSightingStore,
        FakeStore, FakeUnreadable, FakeWorkStore, FixedClock, NoWorkFacts,
    };
    use crate::app::ports::hook::SightingRecord;
    use crate::app::ports::outcome::RepositoryEvidence;
    use crate::app::ports::{
        AdapterId, ClockError, Envelope, InputDigest, KindSource, ProviderVersion, UnreadableInput,
    };
    use crate::domain::commit::CommitHash;
    use crate::domain::commit::fixtures::{commit, made};
    use crate::domain::ids::SessionId;
    use crate::domain::link::evidence::Strength;
    use crate::domain::link::links::EvidencePolicy;
    use crate::domain::link::links::fixtures::{adding, identified, seen, sighting_at, succeeded};
    use crate::domain::measure::{
        Baseline, CostShare, Distrust, Offered, WorkDistrust, WorkOffered,
    };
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
        read_whole(store, unreadable, scope, clock, definition, no_work).map(|read| {
            match read.into_parts().0 {
                Measured::Run(report) => report,
                Measured::Work(report) => panic!("a measure by run is asked: {report:?}"),
            }
        })
    }

    /// What `measure` reads under `definition`, whatever its unit.
    fn read_whole(
        store: &FakeStore,
        unreadable: &FakeUnreadable,
        scope: &Scope,
        clock: &FixedClock,
        definition: &Definition,
        no_work: &NoWorkFacts,
    ) -> Result<ReadMeasure, ReadMeasureError> {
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
        measure(&ports, scope, definition)
    }

    /// The measure by piece of work of the whole ledger of [`store`]`(true,
    /// false)`, with what the ledger holds about work in `work`.
    fn by_work(work: &NoWorkFacts) -> ReadMeasure {
        read_whole(
            &store(true, false),
            &FakeUnreadable::default(),
            &Scope::All,
            &FixedClock(Ok(Timestamp::from_unix_nanos(42))),
            &definition_of(Unit::Work),
            work,
        )
        .expect("measured")
    }

    /// The report of a measure by piece of work.
    fn work_report(read: &ReadMeasure) -> &WorkMeasureReport {
        match read.report() {
            Measured::Work(report) => report,
            Measured::Run(report) => panic!("a measure by piece of work is asked: {report:?}"),
        }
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

    /// A mark of session s1's scope, `byte` its key, following `after`.
    fn mark_of(byte: u8, after: Option<u8>, says: WorkSays) -> KeptWorkMark {
        KeptWorkMark::new(
            WorkMarkKey::from_sha256(&[byte; 32]),
            WorkMark::new(
                WorkScope::Session(SessionId::try_from("s1").expect("valid")),
                after.map(|key| WorkMarkKey::from_sha256(&[key; 32])),
                says,
                Timestamp::from_unix_nanos(i64::from(byte)),
                MadeBy::Command { made_in: None },
            ),
        )
    }

    fn start(work: &str) -> WorkSays {
        WorkSays::Start {
            work: WorkId::try_from(work).expect("valid"),
            label: None,
        }
    }

    /// Two marks of one scope follow the same (no) mark: the chain branches, so
    /// any read of the work facts fails.
    fn branched() -> NoWorkFacts {
        NoWorkFacts::with_marks(FakeWorkStore::holding_unread(
            vec![mark_of(1, None, start("a")), mark_of(2, None, start("b"))],
            Vec::new(),
        ))
    }

    #[test]
    fn a_measure_under_the_unit_run_reads_nothing_about_work() {
        // ADR-114: under the unit `run` a measure places no commit and reads
        // none of the work facts, so the branched chain stops nothing.
        let report = read_under(
            &store(true, false),
            &FakeUnreadable::default(),
            &Scope::All,
            &FixedClock(Ok(Timestamp::from_unix_nanos(42))),
            &definition_of(Unit::Run),
            &branched(),
        )
        .expect("measured without reading the work marks");
        assert_eq!(report.bounds().version(), "1");
        assert!(
            matches!(report.offered(), Offered::Measure(_)),
            "{:?}",
            report.offered()
        );
    }

    #[test]
    fn a_measure_under_the_unit_work_reads_the_work_facts() {
        // ADR-119: under the unit `work` the commits are placed as `outcomes`
        // places them, so the work facts are read, and a branched chain is an
        // error of the read.
        let error = read_whole(
            &store(true, false),
            &FakeUnreadable::default(),
            &Scope::All,
            &FixedClock(Ok(Timestamp::from_unix_nanos(42))),
            &definition_of(Unit::Work),
            &branched(),
        )
        .expect_err("the work facts are read");
        assert!(
            matches!(
                error,
                ReadMeasureError::Outcomes(ReadOutcomesError::WorkFacts(_))
            ),
            "{error:?}"
        );
    }

    #[test]
    fn one_session_under_the_unit_work_is_refused_before_anything_is_read() {
        // The clock fails and the chain branches: either read would fail with
        // its own error, so the refusal came first.
        let error = read_whole(
            &store(true, false),
            &FakeUnreadable::failing(),
            &Scope::Session(SessionId::try_from("s1").expect("valid")),
            &FixedClock(Err(ClockError::BeforeEpoch)),
            &definition_of(Unit::Work),
            &branched(),
        )
        .expect_err("refused");
        assert!(
            matches!(
                error,
                ReadMeasureError::Outcomes(ReadOutcomesError::SessionUnderWorkUnit)
            ),
            "{error:?}"
        );
    }

    #[test]
    fn a_measure_under_the_unit_work_is_judged_under_bounds_work_1() {
        let read = by_work(&NoWorkFacts::default());
        let report = work_report(&read);
        assert_eq!(report.bounds().version(), "work-1");
        assert_eq!(report.checks().calls(), 1);
        assert_eq!(report.checks().linked_judged(), 1);
        // The one call carries a prompt id whose submission no hook saw: it is
        // outside any piece of work, and so is the whole range.
        assert_eq!(report.checks().calls_outside(), 1);
        assert_eq!(report.checks().calls_no_prompt(), 0);
        let WorkOffered::Withheld(reasons) = report.offered() else {
            panic!("the checks fail: {:?}", report.offered());
        };
        assert!(
            reasons
                .as_slice()
                .contains(&WorkDistrust::OutsideWork { calls: 1, of: 1 })
        );
    }

    #[test]
    fn an_unread_placement_file_withholds_a_measure_by_work_only_and_is_named() {
        use crate::app::ports::placement::PlacementStore;
        use crate::domain::placement::PlacementSubject;
        use crate::domain::uncounted::DamagedFile;

        let placements = || {
            let name =
                FakePlacementStore::default().subject_name(&PlacementSubject::Commit(commit(9)));
            NoWorkFacts::with_placements(FakePlacementStore::holding(
                Vec::new(),
                vec![(
                    name,
                    DamagedFile::new(
                        "work_placements/v1/c/3.json".to_owned(),
                        "not json".to_owned(),
                    ),
                )],
            ))
        };
        let read = by_work(&placements());
        let report = work_report(&read);
        assert_eq!(report.checks().unreadable_records(), 1);
        assert_eq!(report.checks().work_damaged_beside(), 0);
        let WorkOffered::Withheld(reasons) = report.offered() else {
            panic!("the checks fail: {:?}", report.offered());
        };
        assert!(
            reasons
                .as_slice()
                .contains(&WorkDistrust::UnreadableRecords { count: 1 })
        );
        assert!(
            read.damaged()
                .files()
                .iter()
                .any(|file| file.location() == "work_placements/v1/c/3.json")
        );
        // Under the unit `run` no placement is read: the same ledger is
        // measured as before.
        let run = read_under(
            &store(true, false),
            &FakeUnreadable::default(),
            &Scope::All,
            &FixedClock(Ok(Timestamp::from_unix_nanos(42))),
            &definition_of(Unit::Run),
            &placements(),
        )
        .expect("measured");
        assert_eq!(run.checks().unreadable_records(), 0);
        assert!(matches!(run.offered(), Offered::Measure(_)));
    }

    #[test]
    fn an_unread_declaration_file_is_told_beside_a_measure_by_work_and_withholds_nothing() {
        use crate::domain::uncounted::DamagedFile;

        let declarations = NoWorkFacts::with_placements(
            FakePlacementStore::default().with_unread_declarations(vec![DamagedFile::new(
                "work_declarations/v1/a.json".to_owned(),
                "not json".to_owned(),
            )]),
        );
        let read = by_work(&declarations);
        let report = work_report(&read);
        assert_eq!(report.checks().work_damaged_beside(), 1);
        assert_eq!(report.checks().unreadable_records(), 0);
        let WorkOffered::Withheld(reasons) = report.offered() else {
            panic!("the checks fail: {:?}", report.offered());
        };
        assert!(
            !reasons
                .as_slice()
                .iter()
                .any(|reason| matches!(reason, WorkDistrust::UnreadableRecords { .. }))
        );
    }

    #[test]
    fn an_unread_mark_file_withholds_a_measure_by_work_and_the_mark_cut_after_it_is_told_beside() {
        // Mark 1 cannot be read; mark 2 follows it and is cut from the chain.
        let first = mark_of(1, None, start("a"));
        let cut = NoWorkFacts::with_marks(FakeWorkStore::holding_unread(
            vec![first.clone(), mark_of(2, Some(1), WorkSays::Stop)],
            vec![first],
        ));
        let read = by_work(&cut);
        let report = work_report(&read);
        assert_eq!(report.checks().unreadable_records(), 1);
        assert_eq!(report.checks().work_damaged_beside(), 1);
    }

    #[test]
    fn an_unread_stamp_file_withholds_a_measure_by_work_only() {
        use crate::domain::uncounted::DamagedFile;

        // A stamp file is among the files `place_damaged_files` counts: it
        // decides a place, so it could have changed the measure by work.
        let stamps = || {
            NoWorkFacts::with_marks(FakeWorkStore::default().with_unread_stamps(vec![
                DamagedFile::new(
                    "prompt_stamps/v1/s1/p1.json".to_owned(),
                    "not json".to_owned(),
                ),
            ]))
        };
        let read = by_work(&stamps());
        let report = work_report(&read);
        assert_eq!(report.checks().unreadable_records(), 1);
        assert_eq!(report.checks().work_damaged_beside(), 0);
        let WorkOffered::Withheld(reasons) = report.offered() else {
            panic!("the checks fail: {:?}", report.offered());
        };
        assert!(
            reasons
                .as_slice()
                .contains(&WorkDistrust::UnreadableRecords { count: 1 })
        );
        assert!(
            read.damaged()
                .files()
                .iter()
                .any(|file| file.location() == "prompt_stamps/v1/s1/p1.json")
        );
        // Under the unit `run` no stamp is read: the same ledger is measured
        // as before.
        let run = read_under(
            &store(true, false),
            &FakeUnreadable::default(),
            &Scope::All,
            &FixedClock(Ok(Timestamp::from_unix_nanos(42))),
            &definition_of(Unit::Run),
            &stamps(),
        )
        .expect("measured");
        assert_eq!(run.checks().unreadable_records(), 0);
        assert!(matches!(run.offered(), Offered::Measure(_)));
    }

    /// Call `r1` of session `s1`'s main run in prompt `p1`, by both paths;
    /// with the work facts: `p1` submitted and stamped `A`, and the tool call
    /// `t1` that made commit 3 tied to `p1`, so the call and the commit are
    /// in `A`, tied by record.
    fn stamped() -> (FakeStore, NoWorkFacts) {
        use crate::app::ports::SubmissionStore as _;
        use crate::app::ports::tie::ToolCallStore as _;
        use crate::app::ports::work::WorkStore as _;
        use crate::domain::ids::PromptId;
        use crate::domain::link::links::fixtures::{session, tool};
        use crate::domain::link::sighting::CallKey;
        use crate::domain::observation::SeenPlace;
        use crate::domain::prompt::{PromptRef, PromptSubmission};
        use crate::domain::tie::{CarriedPrompt, TiedCall, ToolCallTie};
        use crate::domain::work::{PromptStamp, StampSource, Stamped};

        let store = FakeStore::default();
        let event = FactSpec::event("r1")
            .session("s1")
            .run(RunRef::Main)
            .prompt("p1")
            .cost("0.5");
        store.insert(event.observation(1), envelope());
        let transcript = FactSpec::transcript("m1", "r1")
            .session("s1")
            .run(RunRef::Main)
            .prompt("p1");
        store.insert(transcript.observation(2), envelope());
        let work = NoWorkFacts::default();
        let adapter = AdapterId::new("test-hook", "1").expect("valid");
        let p1 = PromptId::try_from("p1").expect("valid");
        let prompt = PromptRef::new(session("s1"), p1.clone());
        work.submission_store()
            .put_submission(&PromptSubmission::new(prompt.clone()), &adapter)
            .expect("kept");
        work.work_store()
            .put_stamp(
                &PromptStamp::new(
                    prompt,
                    Stamped::work(
                        WorkId::try_from("A").expect("valid"),
                        BTreeSet::from([StampSource::Variable]),
                    )
                    .expect("a source"),
                ),
                &adapter,
            )
            .expect("kept");
        work.record_store()
            .put_tie(
                &ToolCallTie::new(
                    CallKey::new(session("s1"), tool("t1")),
                    SeenPlace::Main,
                    TiedCall::Bash,
                    CarriedPrompt::Carried(p1),
                ),
                &adapter,
            )
            .expect("kept");
        (store, work)
    }

    #[test]
    fn a_measure_by_work_takes_each_part_from_the_judgement_outcomes_makes() {
        // Rule 5 of ADR-119: over the same fakes, each piece of work of the
        // measure has the part `outcomes` gives it under the unit `work`.
        use crate::app::outcomes::outcomes;

        let (store, work) = stamped();
        let clock = FixedClock(Ok(Timestamp::from_unix_nanos(42)));
        let definition = definition_of(Unit::Work);
        let read = read_whole(
            &store,
            &FakeUnreadable::default(),
            &Scope::All,
            &clock,
            &definition,
            &work,
        )
        .expect("measured");
        let report = work_report(&read);
        let WorkOffered::Measure(set) = report.offered() else {
            panic!("the checks pass: {:?}", report.offered());
        };
        assert!(!set.works().is_empty(), "{set:?}");
        let kinds = FakeKinds::new(KindSource::new(
            AdapterId::new("fake-kinds", "1").expect("valid"),
            ProviderVersion::new("fake-provider 1").expect("valid"),
        ));
        let sightings = sightings();
        let ports = OutcomePorts {
            store: &store,
            differing: &FakeDiffering::default(),
            kinds: &kinds,
            sightings: &sightings,
            corrections: &FakeCorrectionStore::default(),
            clock: &clock,
            repository: &OnMain,
            pull_requests: None,
            work: work.ports(),
        };
        let judged = outcomes(&ports, &Scope::All, &definition, &Pricing::NoTable).expect("judged");
        let by_outcomes = judged
            .work(&Pricing::NoTable)
            .expect("fits")
            .expect("the unit work reads the work facts");
        for figures in set.works() {
            assert_eq!(
                figures.part(),
                by_outcomes.part_of(figures.work()),
                "{figures:?}"
            );
        }
        assert_eq!(
            set.works()[0].part(),
            crate::domain::work_outcome::WorkPart::State(OutcomeState::Yield)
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
