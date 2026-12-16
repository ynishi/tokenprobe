//! Receive: take in what an adapter made of one delivery of events, keep what it
//! could not read apart, and ingest the facts it did.
//!
//! A delivery of the provider's events reaches an adapter as bytes, and the
//! adapter makes an [`EventBatch`] of them: the facts, the inputs it could not
//! read and a count of the records that were about no call. [`receive`] records
//! each unreadable input, hands the facts to [`ingest`](super::ingest::ingest) and reports all three
//! (ADR-4, ADR-42, REQ-3, REQ-31).
//!
//! ```text
//! adapter ──> EventBatch { facts, unreadable, ignored }
//!                          │
//!    unreadable ── clock.now() once ──> Envelope ──> unreadable_log.record (each)
//!    facts      ───────────────────────────────────> ingest(...) ──> IngestReport
//!    ignored    ──────────────────────────────┐
//!                                             v
//!                         ReceiveReport { ingest, unreadable, ignored }
//! ```
//!
//! Invariants:
//!
//! - This function makes no judgement about facts: whether one is the same as a
//!   stored one, or differs, is decided by [`ingest`](super::ingest::ingest) and nothing else, and
//!   which of several facts of one call is right is not chosen here or in the
//!   adapter (ADR-40, ADR-43).
//! - Every unreadable input is recorded, in the order met, under one reading of
//!   the clock; the log keeps one record per digest, so receiving the same
//!   delivery again adds no record.
//! - The report's `unreadable` counts the inputs the adapter gave up, a repeated
//!   input once for each time it was met; the number of records the log holds
//!   is what [`UnreadableLog::count`] says.
//! - [`import`](super::import::import) takes in a batch the same way, through
//!   the one function that does it, in the private `intake` module, so the two cannot
//!   drift apart.
//! - The time of receipt of the unreadable records is one reading of the clock;
//!   [`ingest`](super::ingest::ingest) reads the clock for each fact itself, so the times of receipt of
//!   one delivery can differ between the unreadable records and the facts, and
//!   between facts.
//!
//! # Errors
//!
//! [`ReceiveError::Ingest`] wraps an [`IngestError`], [`ReceiveError::Store`] a
//! [`StoreError`] from the unreadable log and [`ReceiveError::Clock`] a
//! [`ClockError`]; the `Errors` sections of [`super::ports`] and
//! [`super::ingest`] say what each means and how to fix it. A failure stops the
//! run and returns the error without a report. What was recorded or stored
//! before the failure stays, so the delivery can be received again after the
//! cause is fixed: what is already there is counted as the same.

use crate::app::ingest::{IngestError, IngestReport};
use crate::app::intake::{IntakeError, Ports, take_in};
use crate::app::ports::{
    AdapterId, Clock, ClockError, DifferingLog, EventBatch, FactStore, IdSource, IgnoredEvents,
    StoreError, UnreadableLog,
};

/// How a run of [`receive`] went.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct ReceiveReport {
    ingest: IngestReport,
    unreadable: u64,
    ignored: IgnoredEvents,
}

impl ReceiveReport {
    /// Adds what `other` reports to this report, so that the reports of several
    /// deliveries make the report of all of them. Each count stops at the
    /// largest count instead of wrapping. `ReceiveReport::default()` is the
    /// report of no delivery.
    pub fn absorb(&mut self, other: &Self) {
        self.ingest.absorb(&other.ingest);
        self.unreadable = self.unreadable.saturating_add(other.unreadable);
        self.ignored.absorb(&other.ignored);
    }

    /// How the facts read were received: new, the same, or differing.
    pub fn ingest(&self) -> &IngestReport {
        &self.ingest
    }

    /// How many unreadable inputs were met in this delivery and recorded. The
    /// ledger keeps one record per distinct input, so this can be more than the
    /// number of records the ledger holds (`Ledger::unreadable_count`).
    pub fn unreadable(&self) -> u64 {
        self.unreadable
    }

    /// The records that yielded no fact of their own.
    pub fn ignored(&self) -> &IgnoredEvents {
        &self.ignored
    }
}

/// Why a run of [`receive`] stopped.
#[derive(Debug, thiserror::Error)]
pub enum ReceiveError {
    /// The facts could not be received.
    #[error(transparent)]
    Ingest(IngestError),
    /// The unreadable log failed.
    #[error(transparent)]
    Store(StoreError),
    /// The clock could not be read.
    #[error(transparent)]
    Clock(ClockError),
}

impl From<IntakeError> for ReceiveError {
    fn from(error: IntakeError) -> Self {
        match error {
            IntakeError::Ingest(error) => Self::Ingest(error),
            IntakeError::Store(error) => Self::Store(error),
            IntakeError::Clock(error) => Self::Clock(error),
        }
    }
}

/// Receives what `batch` holds into the ledger, as `adapter`.
///
/// The ports are passed in, so the use case holds no state and runs the same
/// over any implementation.
pub fn receive(
    batch: EventBatch,
    store: &dyn FactStore,
    differing: &dyn DifferingLog,
    unreadable: &dyn UnreadableLog,
    ids: &dyn IdSource,
    clock: &dyn Clock,
    adapter: &AdapterId,
) -> Result<ReceiveReport, ReceiveError> {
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
    Ok(ReceiveReport {
        ingest: taken.ingest,
        unreadable: taken.unreadable,
        ignored,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::app::fakes::{CounterIds, FakeDiffering, FakeStore, FakeUnreadable, FixedClock};
    use crate::app::ports::{InputDigest, UnreadableInput};
    use crate::domain::observation::fixtures::FactSpec;
    use crate::domain::time::Timestamp;

    fn adapter() -> AdapterId {
        AdapterId::new("test-adapter", "1").expect("valid")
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
        let batch = EventBatch::new(
            Vec::new(),
            vec![input('a', "one"), input('b', "two"), input('a', "one")],
            IgnoredEvents::new(4, 2),
        );
        let log = FakeUnreadable::default();
        let report = receive(
            batch,
            &FakeStore::default(),
            &FakeDiffering::default(),
            &log,
            &CounterIds::default(),
            &clock(),
            &adapter(),
        )
        .expect("received");

        assert_eq!(report.unreadable(), 3);
        assert_eq!(log.count().expect("count").total(), 2);
        let records = log.records();
        assert_eq!(records.len(), 2);
        assert_eq!(records[0].0.reason(), "one");
        assert_eq!(records[1].0.reason(), "two");
        assert_eq!(records[0].1.received_at(), Timestamp::from_unix_nanos(100));
        assert_eq!(records[0].1.adapter(), &adapter());
        assert_eq!(report.ignored().other_events(), 4);
        assert_eq!(report.ignored().without_call_key(), 2);
    }

    #[test]
    fn the_facts_are_passed_to_ingest_which_decides_what_is_the_same() {
        let spec = FactSpec::event("r1");
        let batch = EventBatch::new(
            vec![
                spec.build(),
                spec.build(),
                spec.clone().tokens(99, 5, 3, 2).build(),
                FactSpec::event("r2").build(),
            ],
            Vec::new(),
            IgnoredEvents::default(),
        );
        let store = FakeStore::default();
        let differing = FakeDiffering::default();
        let log = FakeUnreadable::default();
        let report = receive(
            batch,
            &store,
            &differing,
            &log,
            &CounterIds::default(),
            &clock(),
            &adapter(),
        )
        .expect("received");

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
    fn the_reports_of_two_deliveries_add_up_to_the_report_of_both() {
        let store = FakeStore::default();
        let differing = FakeDiffering::default();
        let log = FakeUnreadable::default();
        let ids = CounterIds::default();
        let clock = clock();
        let adapter = adapter();
        let delivery = || {
            EventBatch::new(
                vec![FactSpec::event("r1").build(), FactSpec::event("r2").build()],
                vec![input('a', "one")],
                IgnoredEvents::new(4, 2),
            )
        };

        let first = receive(delivery(), &store, &differing, &log, &ids, &clock, &adapter)
            .expect("received");
        let second = receive(delivery(), &store, &differing, &log, &ids, &clock, &adapter)
            .expect("received");

        let mut both = ReceiveReport::default();
        both.absorb(&first);
        both.absorb(&second);
        let ingested = both.ingest();
        assert_eq!(
            (ingested.created(), ingested.same(), ingested.differing()),
            (2, 2, 0)
        );
        assert_eq!(both.unreadable(), 2);
        assert_eq!(both.ignored().other_events(), 8);
        assert_eq!(both.ignored().without_call_key(), 4);
        // Adding nothing changes nothing.
        let mut same = both;
        same.absorb(&ReceiveReport::default());
        assert_eq!(same, both);
    }

    #[test]
    fn a_count_that_does_not_fit_stops_at_the_largest() {
        let mut ignored = IgnoredEvents::new(u64::MAX, 1);
        ignored.absorb(&IgnoredEvents::new(1, 1));
        assert_eq!(ignored.other_events(), u64::MAX);
        assert_eq!(ignored.without_call_key(), 2);
    }

    #[test]
    fn the_clock_is_not_read_for_unreadable_inputs_when_there_are_none() {
        let report = receive(
            EventBatch::new(Vec::new(), Vec::new(), IgnoredEvents::default()),
            &FakeStore::default(),
            &FakeDiffering::default(),
            &FakeUnreadable::default(),
            &CounterIds::default(),
            &FixedClock(Err(ClockError::BeforeEpoch)),
            &adapter(),
        )
        .expect("nothing needed the clock");
        assert_eq!(report.unreadable(), 0);
    }

    #[test]
    fn a_clock_error_is_returned() {
        let result = receive(
            EventBatch::new(
                Vec::new(),
                vec![input('a', "one")],
                IgnoredEvents::default(),
            ),
            &FakeStore::default(),
            &FakeDiffering::default(),
            &FakeUnreadable::default(),
            &CounterIds::default(),
            &FixedClock(Err(ClockError::OutOfRange)),
            &adapter(),
        );
        assert!(matches!(
            result,
            Err(ReceiveError::Clock(ClockError::OutOfRange))
        ));
    }

    #[test]
    fn a_failure_of_the_unreadable_log_is_returned_before_any_fact_is_stored() {
        let store = FakeStore::default();
        let result = receive(
            EventBatch::new(
                vec![FactSpec::event("r1").build()],
                vec![input('a', "one")],
                IgnoredEvents::default(),
            ),
            &store,
            &FakeDiffering::default(),
            &FakeUnreadable::failing(),
            &CounterIds::default(),
            &clock(),
            &adapter(),
        );
        assert!(matches!(result, Err(ReceiveError::Store(_))));
        assert_eq!(store.len(), 0);
    }

    #[test]
    fn an_ingest_error_is_returned() {
        let result = receive(
            EventBatch::new(
                vec![FactSpec::event("r1").build()],
                Vec::new(),
                IgnoredEvents::default(),
            ),
            &FakeStore::failing_on_put(1),
            &FakeDiffering::default(),
            &FakeUnreadable::default(),
            &CounterIds::default(),
            &clock(),
            &adapter(),
        );
        assert!(matches!(result, Err(ReceiveError::Ingest(_))));
    }
}
