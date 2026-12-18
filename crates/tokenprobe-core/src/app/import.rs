//! Import: read a source of past calls, keep what it could not read apart, and
//! ingest the facts it did.
//!
//! A [`TranscriptSource`] turns a session record into a batch: the facts, the
//! inputs it could not read and a count of the lines that were about no call.
//! [`import`] records each unreadable input, hands the facts to [`ingest`](super::ingest::ingest) and
//! reports all three (REQ-3, REQ-31, ADR-4, ADR-42). The batch is taken in by
//! the same function [`receive`](super::receive::receive) uses for a delivery
//! of events.
//!
//! ```text
//! source.read() ──> TranscriptBatch { facts, unreadable, ignored, records }
//!                          │
//!    unreadable ── clock.now() once ──> Envelope ──> unreadable_log.record (each)
//!    facts      ───────────────────────────────────> ingest(...) ──> IngestReport
//!    records    (after the facts, ADR-109)
//!      run starts ───> RunStartStore::put_run_start      (each)
//!      tool uses  ───> ToolCallStore::put_tool_use       (each)
//!      instructions ─> InstructionStore::put_instruction (each)
//!    ignored    ──────────────────────────────┐
//!                                             v
//!                         ImportReport { ingest, unreadable, ignored }
//! ```
//!
//! Invariants:
//!
//! - This function makes no judgement about facts: whether one is the same as a
//!   stored one, or differs, is decided by [`ingest`](super::ingest::ingest) and nothing else, and
//!   which of several facts of one call is right is not chosen here or in the
//!   source (ADR-40, ADR-43).
//! - Every unreadable input is recorded, in the order met, under one reading of
//!   the clock; the log keeps one record per digest, so importing the same
//!   source again adds no record.
//! - The report's `unreadable` counts the inputs the source gave up, a repeated
//!   input once for each time it was met; the number of records the log holds is
//!   what [`UnreadableLog::count`] says.
//! - What the source skipped is reported apart from what it could not read: a
//!   last piece with no line break after it (`incomplete_lines`) and a file that
//!   was gone when it was read (`files_gone`) are no unreadable input, and are
//!   not recorded (ADR-84).
//! - The report's `without_prompt` counts the facts handed to the intake whose
//!   prompt id is absent (ADR-44), so the gap is reported and not hidden.
//! - Nothing is recorded when the source fails: it is read before anything is
//!   written.
//! - The records of the batch (the starts of runs, the lines of tool calls and
//!   the instructions of calls) are each kept once under its key by its store,
//!   which keeps a second one that differs as a dispute (ADR-43); nothing here
//!   compares them. A record kept already is the same, so importing a source
//!   again adds none, and importing an older source adds the ones it was read
//!   before without.
//! - The time of receipt of the unreadable records is one reading of the clock;
//!   [`ingest`](super::ingest::ingest) reads the clock for each fact itself and its signature takes no
//!   time, so the times of receipt of one import can differ between the
//!   unreadable records and the facts, and between facts.
//!
//! # Errors
//!
//! [`ImportError::Source`] wraps a [`SourceError`], [`ImportError::Ingest`] an
//! [`IngestError`], [`ImportError::Store`] a [`StoreError`] from the unreadable
//! log and [`ImportError::Clock`] a [`ClockError`]; the `Errors` sections of
//! [`super::ports`] and [`super::ingest`] say what each means and how to fix it.
//! A failure stops the run and returns the error without a report. What was
//! recorded or stored before the failure stays, so the run can be repeated after
//! the cause is fixed: what is already there is counted as the same.

use crate::app::ingest::{IngestError, IngestReport};
use crate::app::intake::{IntakeError, Ports, take_in};
use crate::app::ports::tie::{InstructionStore, RunStartStore, ToolCallStore};
use crate::app::ports::{
    AdapterId, Clock, ClockError, DifferingLog, FactStore, IdSource, IgnoredLines, Skipped,
    SourceError, StoreError, TranscriptRecords, TranscriptSource, UnreadableLog,
};

/// The stores of the records an import reads beside the facts (ADR-109).
pub struct RecordStores<'a> {
    /// Keeps the lines of tool calls.
    pub tool_calls: &'a dyn ToolCallStore,
    /// Keeps the starts of subagents' runs.
    pub starts: &'a dyn RunStartStore,
    /// Keeps the instructions the calls of subagents' runs answer.
    pub instructions: &'a dyn InstructionStore,
}

/// How a run of [`import`] went.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ImportReport {
    ingest: IngestReport,
    unreadable: u64,
    ignored: IgnoredLines,
    skipped: Skipped,
    without_prompt: u64,
}

impl ImportReport {
    /// What the source skipped, and told apart from what it could not read: the
    /// last pieces of files with no line break after them, and the files that
    /// were gone when they were read (ADR-84).
    pub fn skipped(&self) -> Skipped {
        self.skipped
    }

    /// The last pieces of files that had no line break after them: not whole
    /// yet, so skipped, and read whole by a later import.
    pub fn incomplete_lines(&self) -> u64 {
        self.skipped.incomplete_lines()
    }

    /// The files that were listed and were gone when they were read.
    pub fn files_gone(&self) -> u64 {
        self.skipped.files_gone()
    }

    /// How the facts read were received: new, the same, or differing.
    pub fn ingest(&self) -> &IngestReport {
        &self.ingest
    }

    /// How many unreadable inputs were met in this import and recorded. The ledger
    /// keeps one record per distinct input, so this can be more than the number
    /// of records the ledger holds (`Ledger::unreadable_count`).
    pub fn unreadable(&self) -> u64 {
        self.unreadable
    }

    /// The lines that yielded no fact of their own.
    pub fn ignored(&self) -> &IgnoredLines {
        &self.ignored
    }

    /// How many of the facts read in this import have no prompt id (ADR-44).
    ///
    /// It counts facts handed to the intake by this import, repeats of a fact
    /// the ledger already holds included. The report of the ledger counts
    /// calls instead ([`RunTotals::without_prompt`](crate::domain::totals::RunTotals::without_prompt)); the two are not the same
    /// number.
    pub fn without_prompt(&self) -> u64 {
        self.without_prompt
    }
}

/// Why a run of [`import`] stopped.
#[derive(Debug, thiserror::Error)]
pub enum ImportError {
    /// The source could not be read.
    #[error(transparent)]
    Source(#[from] SourceError),
    /// The facts could not be received.
    #[error(transparent)]
    Ingest(#[from] IngestError),
    /// The unreadable log failed.
    #[error(transparent)]
    Store(#[from] StoreError),
    /// The clock could not be read.
    #[error(transparent)]
    Clock(#[from] ClockError),
}

/// Reads `source` and receives what it holds into the ledger, as `adapter`:
/// the facts, the inputs it could not read, and the records that place the
/// calls of a subagent's run, into `records`.
///
/// The ports are passed in, so the use case holds no state and runs the same
/// over any implementation.
#[expect(
    clippy::too_many_arguments,
    reason = "each is a port or a value the one entrance of the import takes; grouping them would only move the list"
)]
pub fn import(
    source: &dyn TranscriptSource,
    store: &dyn FactStore,
    differing: &dyn DifferingLog,
    unreadable: &dyn UnreadableLog,
    records: &RecordStores<'_>,
    ids: &dyn IdSource,
    clock: &dyn Clock,
    adapter: &AdapterId,
) -> Result<ImportReport, ImportError> {
    let mut batch = source.read()?;
    let skipped = batch.skipped();
    let read = batch.take_records();
    let (facts, inputs, ignored) = batch.into_parts();
    let ports = Ports {
        store,
        differing,
        unreadable,
        ids,
        clock,
        adapter,
    };
    let taken = take_in(facts, inputs, &ports)?;
    keep_records(&read, records, adapter)?;
    Ok(ImportReport {
        ingest: taken.ingest,
        unreadable: taken.unreadable,
        ignored,
        skipped,
        without_prompt: taken.without_prompt,
    })
}

/// Keeps each record read, once under its key. What the store answers (kept,
/// the same, or a dispute it kept apart) is the store's: a dispute is read back
/// as such by the place, so nothing is chosen here.
fn keep_records(
    read: &TranscriptRecords,
    stores: &RecordStores<'_>,
    adapter: &AdapterId,
) -> Result<(), StoreError> {
    for start in read.run_starts() {
        stores.starts.put_run_start(start, adapter)?;
    }
    for used in read.tool_uses() {
        stores.tool_calls.put_tool_use(used, adapter)?;
    }
    for given in read.instructions() {
        stores.instructions.put_instruction(given, adapter)?;
    }
    Ok(())
}

impl From<IntakeError> for ImportError {
    fn from(error: IntakeError) -> Self {
        match error {
            IntakeError::Ingest(error) => Self::Ingest(error),
            IntakeError::Store(error) => Self::Store(error),
            IntakeError::Clock(error) => Self::Clock(error),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::app::fakes::{
        CounterIds, FakeDiffering, FakeRecordStore, FakeSource, FakeStore, FakeUnreadable,
        FixedClock,
    };
    use crate::app::ports::{InputDigest, TranscriptBatch, UnreadableInput};
    use crate::domain::ids::{AgentId, RequestId, SessionId, ToolCallId};
    use crate::domain::instruction::{Answers, CallInstruction};
    use crate::domain::link::sighting::CallKey;
    use crate::domain::measured::Measured;
    use crate::domain::observation::fixtures::FactSpec;
    use crate::domain::observation::{Parent, SeenPlace};
    use crate::domain::tie::{
        CarriedPrompt, Read, RunStart, StartedBy, TiedCall, ToolUseRun, TranscriptToolUse,
    };
    use crate::domain::time::Timestamp;

    fn adapter() -> AdapterId {
        AdapterId::new("test-adapter", "1").expect("valid")
    }

    /// The stores of records, all over `store`.
    fn records_into(store: &FakeRecordStore) -> RecordStores<'_> {
        RecordStores {
            tool_calls: store,
            starts: store,
            instructions: store,
        }
    }

    #[test]
    fn the_records_read_beside_the_facts_are_kept_once_each() {
        let session = SessionId::try_from("s1").expect("valid");
        let agent = AgentId::try_from("a1").expect("valid");
        let call = ToolCallId::try_from("t1").expect("valid");
        let start = RunStart::new(
            session.clone(),
            agent.clone(),
            StartedBy::ToolCall {
                tool_call: call.clone(),
                parent: Parent::Main,
            },
        );
        let used = TranscriptToolUse::new(
            CallKey::new(session.clone(), call),
            TiedCall::SubagentStart,
            ToolUseRun::Main {
                prompt: CarriedPrompt::NotCarried,
            },
        );
        let given = CallInstruction::new(
            session.clone(),
            agent.clone(),
            RequestId::try_from("r1").expect("valid"),
            Answers::Opening,
        );
        let batch = TranscriptBatch::new(Vec::new(), Vec::new(), IgnoredLines::default())
            .with_records(TranscriptRecords::new(
                vec![start.clone()],
                vec![used.clone(), used.clone()],
                vec![given.clone()],
            ));
        let store = FakeRecordStore::default();
        for _ in 0..2 {
            import(
                &FakeSource::of(batch.clone()),
                &FakeStore::default(),
                &FakeDiffering::default(),
                &FakeUnreadable::default(),
                &records_into(&store),
                &CounterIds::default(),
                &clock(),
                &adapter(),
            )
            .expect("imported");
        }
        // Read again, the same records are the same, and no key is disputed.
        let (starts, _) = store.run_starts().expect("read").into_parts();
        assert_eq!(starts.of(&session, &agent), Read::Kept(start.by()));
        let (tool_calls, _) = store.tool_call_records().expect("read").into_parts();
        assert_eq!(
            tool_calls.transcript_use(used.key(), &SeenPlace::Main),
            Read::Kept(&used)
        );
        let (instructions, _) = store.call_instructions().expect("read").into_parts();
        assert_eq!(
            instructions.of(&session, &agent, given.request()),
            Read::Kept(given.answers())
        );
    }

    fn clock() -> FixedClock {
        FixedClock(Ok(Timestamp::from_unix_nanos(100)))
    }

    fn input(digit: char, reason: &str) -> UnreadableInput {
        let digest = InputDigest::from_hex(&digit.to_string().repeat(64)).expect("valid");
        UnreadableInput::new(digest, 7, reason.to_owned())
    }

    #[test]
    fn every_unreadable_input_is_recorded_once_with_one_envelope() {
        let source = FakeSource::of(TranscriptBatch::new(
            Vec::new(),
            vec![input('a', "one"), input('b', "two"), input('a', "one")],
            IgnoredLines::new(4, 2, 3, 1),
        ));
        let log = FakeUnreadable::default();
        let report = import(
            &source,
            &FakeStore::default(),
            &FakeDiffering::default(),
            &log,
            &records_into(&FakeRecordStore::default()),
            &CounterIds::default(),
            &clock(),
            &adapter(),
        )
        .expect("imported");

        // The input met twice is one record; the report counts what was met.
        assert_eq!(report.unreadable(), 3);
        assert_eq!(log.count().expect("count").total(), 2);
        let records = log.records();
        assert_eq!(records.len(), 2);
        assert_eq!(records[0].0.reason(), "one");
        assert_eq!(records[1].0.reason(), "two");
        assert_eq!(records[0].1.received_at(), Timestamp::from_unix_nanos(100));
        assert_eq!(records[0].1.adapter(), &adapter());
        assert_eq!(report.ignored().other_kinds(), 4);
        assert_eq!(report.ignored().without_call_key(), 2);
        assert_eq!(report.ignored().error_responses(), 3);
        assert_eq!(report.ignored().repeated(), 1);
    }

    #[test]
    fn what_the_source_skipped_is_reported_and_is_not_recorded_as_unreadable() {
        let source = FakeSource::of(
            TranscriptBatch::new(Vec::new(), Vec::new(), IgnoredLines::default())
                .with_skipped(Skipped::new(2, 1)),
        );
        let log = FakeUnreadable::default();
        let report = import(
            &source,
            &FakeStore::default(),
            &FakeDiffering::default(),
            &log,
            &records_into(&FakeRecordStore::default()),
            &CounterIds::default(),
            &clock(),
            &adapter(),
        )
        .expect("imported");
        assert_eq!(report.incomplete_lines(), 2);
        assert_eq!(report.files_gone(), 1);
        assert_eq!(report.skipped(), Skipped::new(2, 1));
        assert_eq!(report.unreadable(), 0);
        assert_eq!(log.count().expect("count").total(), 0);
    }

    #[test]
    fn the_facts_without_a_prompt_id_are_counted() {
        use crate::domain::measured::AbsentReason;
        let mut without = FactSpec::event("r1");
        without.prompt = Measured::Absent(AbsentReason::NotCarried);
        let source = FakeSource::of(TranscriptBatch::new(
            vec![without.build(), FactSpec::event("r2").build()],
            Vec::new(),
            IgnoredLines::default(),
        ));
        let report = import(
            &source,
            &FakeStore::default(),
            &FakeDiffering::default(),
            &FakeUnreadable::default(),
            &records_into(&FakeRecordStore::default()),
            &CounterIds::default(),
            &clock(),
            &adapter(),
        )
        .expect("imported");
        assert_eq!(report.without_prompt(), 1);
    }

    #[test]
    fn the_facts_are_passed_to_ingest() {
        let spec = FactSpec::event("r1");
        let source = FakeSource::of(TranscriptBatch::new(
            vec![
                spec.build(),
                spec.build(),
                spec.clone().tokens(99, 5, 3, 2).build(),
                FactSpec::event("r2").build(),
            ],
            Vec::new(),
            IgnoredLines::default(),
        ));
        let store = FakeStore::default();
        let differing = FakeDiffering::default();
        let log = FakeUnreadable::default();
        let report = import(
            &source,
            &store,
            &differing,
            &log,
            &records_into(&FakeRecordStore::default()),
            &CounterIds::default(),
            &clock(),
            &adapter(),
        )
        .expect("imported");

        let ingested = report.ingest();
        assert_eq!(
            (ingested.created(), ingested.same(), ingested.differing()),
            (2, 1, 1)
        );
        assert_eq!(store.len(), 2);
        assert_eq!(differing.records().len(), 1);
        assert_eq!(report.unreadable(), 0);
        assert_eq!(log.count().expect("count").total(), 0);
    }

    #[test]
    fn the_clock_is_not_read_for_unreadable_inputs_when_there_are_none() {
        let source = FakeSource::of(TranscriptBatch::new(
            Vec::new(),
            Vec::new(),
            IgnoredLines::default(),
        ));
        let report = import(
            &source,
            &FakeStore::default(),
            &FakeDiffering::default(),
            &FakeUnreadable::default(),
            &records_into(&FakeRecordStore::default()),
            &CounterIds::default(),
            &FixedClock(Err(ClockError::BeforeEpoch)),
            &adapter(),
        )
        .expect("nothing needed the clock");
        assert_eq!(report.unreadable(), 0);
    }

    #[test]
    fn a_source_error_is_returned_and_nothing_is_written() {
        let source = FakeSource::failing(SourceError::NotATranscript {
            reason: "told to fail".to_owned(),
        });
        let store = FakeStore::default();
        let log = FakeUnreadable::default();
        let result = import(
            &source,
            &store,
            &FakeDiffering::default(),
            &log,
            &records_into(&FakeRecordStore::default()),
            &CounterIds::default(),
            &clock(),
            &adapter(),
        );
        assert!(matches!(
            result,
            Err(ImportError::Source(SourceError::NotATranscript { .. }))
        ));
        assert_eq!(store.len(), 0);
        assert_eq!(log.count().expect("count").total(), 0);
    }

    #[test]
    fn a_clock_error_is_returned() {
        let source = FakeSource::of(TranscriptBatch::new(
            Vec::new(),
            vec![input('a', "one")],
            IgnoredLines::default(),
        ));
        let result = import(
            &source,
            &FakeStore::default(),
            &FakeDiffering::default(),
            &FakeUnreadable::default(),
            &records_into(&FakeRecordStore::default()),
            &CounterIds::default(),
            &FixedClock(Err(ClockError::OutOfRange)),
            &adapter(),
        );
        assert!(matches!(
            result,
            Err(ImportError::Clock(ClockError::OutOfRange))
        ));
    }

    #[test]
    fn a_failure_of_the_unreadable_log_is_returned() {
        let source = FakeSource::of(TranscriptBatch::new(
            vec![FactSpec::event("r1").build()],
            vec![input('a', "one")],
            IgnoredLines::default(),
        ));
        let store = FakeStore::default();
        let result = import(
            &source,
            &store,
            &FakeDiffering::default(),
            &FakeUnreadable::failing(),
            &records_into(&FakeRecordStore::default()),
            &CounterIds::default(),
            &clock(),
            &adapter(),
        );
        assert!(matches!(result, Err(ImportError::Store(_))));
        assert_eq!(store.len(), 0);
    }

    #[test]
    fn an_ingest_error_is_returned() {
        let source = FakeSource::of(TranscriptBatch::new(
            vec![FactSpec::event("r1").build()],
            Vec::new(),
            IgnoredLines::default(),
        ));
        let result = import(
            &source,
            &FakeStore::failing_on_put(1),
            &FakeDiffering::default(),
            &FakeUnreadable::default(),
            &records_into(&FakeRecordStore::default()),
            &CounterIds::default(),
            &clock(),
            &adapter(),
        );
        assert!(matches!(result, Err(ImportError::Ingest(_))));
    }
}
