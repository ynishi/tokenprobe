//! Ingest: receive facts and put them in the ledger, once each.
//!
//! An adapter turns what a path said into [`Fact`]s; [`ingest`] gives each one
//! an id and a time of receipt, asks the store to keep it, and settles what
//! happens when the key was already taken (REQ-2, REQ-7, ADR-38, ADR-40).
//!
//! ```text
//! Fact ──ids.next()──> Observation ──┐
//!      ──clock.now()─> Envelope ─────┴─> store.put
//!                                          │
//!                    ┌─────────────────────┴───────────────┐
//!                 Created                          Exists(stored)
//!                    │                                     │
//!               created += 1              stored.fact().compare(&fact)
//!                                          │                         │
//!                                        Same                  Differs(fields)
//!                                       same += 1        differing.record(received,
//!                                                          envelope, stored id, fields)
//!                                                          │             │
//!                                                         New       AlreadyThere
//!                                                   differing += 1   same += 1
//! ```
//!
//! Invariants:
//!
//! - Sameness is decided by [`Fact::compare`] on the observation the store
//!   returns, as [`FactStore::put`] states; this function is where that
//!   comparison is made.
//! - A fact that is not the same as the stored one is never stored in its
//!   place. It is kept whole in the differing log with the id of the stored
//!   observation and the fields in which it differs, and the call keeps the
//!   observation received first (ADR-40, ADR-43).
//! - A difference that was kept already is the same: a session that was forked
//!   holds the copy of an earlier response, and importing it again receives the
//!   same difference each time. The log names it by what it says, answers
//!   [`RecordOutcome::AlreadyThere`] the second time, and the report counts it
//!   as `same`, so `differing` does not grow with every import (ADR-85, ADR-97,
//!   ADR-98).
//! - The comparison is [`Comparison`] as for marks and sightings. The receipt is
//!   not the hook's [`Receipt`](crate::app::hook::Receipt): a difference kept
//!   by an earlier receipt is counted here as the same, and a hook tells it as
//!   differing again (ADR-97).
//! - Each fact takes one id and one reading of the clock, in the order the facts
//!   arrive.
//!
//! # Errors
//!
//! [`IngestError::Store`] wraps a [`StoreError`] from the store or the
//! differing log, and [`IngestError::Clock`] a [`ClockError`] from the clock;
//! the `Errors` section of [`super::ports`] says how to fix each. A failure stops the
//! run and returns the error without a report. What was stored before the
//! failure stays stored, so the run can be repeated after the cause is fixed:
//! the facts already stored are then counted as `same`.

use crate::app::ports::{
    AdapterId, Clock, ClockError, DifferingLog, Envelope, FactStore, IdSource, PutOutcome,
    RecordOutcome, StoreError,
};
use crate::domain::compare::Comparison;
use crate::domain::observation::{Fact, Observation};

/// How a run of [`ingest`] went, fact by fact.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct IngestReport {
    created: u64,
    same: u64,
    differing: u64,
}

impl IngestReport {
    /// Adds the counts of `other` to these, stopping at the largest count.
    pub(crate) fn absorb(&mut self, other: &Self) {
        self.created = self.created.saturating_add(other.created);
        self.same = self.same.saturating_add(other.same);
        self.differing = self.differing.saturating_add(other.differing);
    }

    /// How many facts were new: their key was free and they are stored.
    pub fn created(&self) -> u64 {
        self.created
    }

    /// How many facts were received before, and are the same as what is stored,
    /// with the differences received again that an earlier receipt kept apart
    /// (ADR-85, ADR-97).
    pub fn same(&self) -> u64 {
        self.same
    }

    /// How many facts were received before, differ from what is stored, and
    /// were kept apart now. A difference kept apart by an earlier receipt is
    /// counted in [`IngestReport::same`].
    pub fn differing(&self) -> u64 {
        self.differing
    }
}

/// Why a run of [`ingest`] stopped.
#[derive(Debug, thiserror::Error)]
pub enum IngestError {
    /// The store or the differing log failed.
    #[error(transparent)]
    Store(#[from] StoreError),
    /// The clock could not be read.
    #[error(transparent)]
    Clock(#[from] ClockError),
}

/// Receives `facts`, read by `adapter`, into the ledger.
///
/// It is the one way a fact enters the ledger. The ports are passed in, so the
/// use case holds no state and runs the same over any implementation.
pub fn ingest(
    store: &dyn FactStore,
    differing: &dyn DifferingLog,
    ids: &dyn IdSource,
    clock: &dyn Clock,
    adapter: &AdapterId,
    facts: impl IntoIterator<Item = Fact>,
) -> Result<IngestReport, IngestError> {
    let mut report = IngestReport::default();
    for fact in facts {
        let id = ids.next();
        let received_at = clock.now()?;
        let observation = Observation::new(id, fact);
        let envelope = Envelope::new(received_at, adapter.clone());
        match store.put(&observation, &envelope)? {
            PutOutcome::Created => {
                // One step per received fact: the count cannot reach `u64::MAX`.
                report.created = report.created.saturating_add(1);
            }
            // A fact store never answers `Disputed`; were one to, the fact is
            // compared as for `Exists`, and the domain decides.
            PutOutcome::Exists(stored) | PutOutcome::Disputed(stored) => {
                match stored.fact().compare(observation.fact()) {
                    Comparison::Same => {
                        report.same = report.same.saturating_add(1);
                    }
                    Comparison::Differs(fields) => {
                        match differing.record(
                            &observation,
                            &envelope,
                            *stored.id(),
                            fields.fields(),
                        )? {
                            RecordOutcome::New => {
                                report.differing = report.differing.saturating_add(1);
                            }
                            // The same difference was kept by an earlier receipt (a
                            // forked session imported again): it is a fact received
                            // before and already told, so it is the same (ADR-85, ADR-97).
                            RecordOutcome::AlreadyThere => {
                                report.same = report.same.saturating_add(1);
                            }
                        }
                    }
                }
            }
        }
    }
    Ok(report)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::app::fakes::{CounterIds, FakeDiffering, FakeStore, FixedClock, id};
    use crate::domain::observation::FactField;
    use crate::domain::observation::fixtures::FactSpec;
    use crate::domain::time::Timestamp;

    fn adapter() -> AdapterId {
        AdapterId::new("test-adapter", "1").expect("valid")
    }

    fn at(nanos: i64) -> FixedClock {
        FixedClock(Ok(Timestamp::from_unix_nanos(nanos)))
    }

    #[test]
    fn a_fact_with_a_free_key_is_created() {
        let store = FakeStore::default();
        let differing = FakeDiffering::default();
        let report = ingest(
            &store,
            &differing,
            &CounterIds::default(),
            &at(100),
            &adapter(),
            [FactSpec::event("r1").build()],
        )
        .expect("ingested");
        assert_eq!(
            (report.created(), report.same(), report.differing()),
            (1, 0, 0)
        );
        assert_eq!(store.len(), 1);
        assert!(differing.records().is_empty());
    }

    #[test]
    fn created_same_and_differing_are_counted_apart() {
        let store = FakeStore::default();
        let differing = FakeDiffering::default();
        let spec = FactSpec::event("r1");
        let facts = vec![
            spec.build(),
            spec.build(),
            spec.clone().tokens(99, 5, 3, 2).build(),
            FactSpec::event("r2").build(),
        ];
        let report = ingest(
            &store,
            &differing,
            &CounterIds::default(),
            &at(100),
            &adapter(),
            facts,
        )
        .expect("ingested");
        assert_eq!(
            (report.created(), report.same(), report.differing()),
            (2, 1, 1)
        );
        assert_eq!(store.len(), 2);
    }

    #[test]
    fn a_differing_fact_is_kept_whole_with_the_stored_id_and_the_fields() {
        let store = FakeStore::default();
        let differing = FakeDiffering::default();
        let spec = FactSpec::event("r1");
        let received = spec.clone().tokens(99, 5, 3, 2).model("other");
        ingest(
            &store,
            &differing,
            &CounterIds::default(),
            &at(100),
            &adapter(),
            [spec.build(), received.build()],
        )
        .expect("ingested");

        let records = differing.records();
        assert_eq!(records.len(), 1);
        // The first fact took id 1 and the second id 2.
        assert_eq!(records[0].stored, id(1));
        assert_eq!(records[0].received, received.observation(2));
        assert_eq!(records[0].fields, vec![FactField::Model, FactField::Tokens]);
        assert_eq!(
            records[0].envelope.received_at(),
            Timestamp::from_unix_nanos(100)
        );
        assert_eq!(records[0].envelope.adapter(), &adapter());
    }

    #[test]
    fn the_same_difference_received_again_is_kept_once_and_counted_as_the_same() {
        let store = FakeStore::default();
        let differing = FakeDiffering::default();
        let ids = CounterIds::default();
        let spec = FactSpec::event("r1");
        let other = spec.clone().tokens(99, 5, 3, 2);

        let first = ingest(
            &store,
            &differing,
            &ids,
            &at(100),
            &adapter(),
            [spec.build(), other.build()],
        )
        .expect("ingested");
        // A forked session imported again: the same difference, under a new id.
        let again = ingest(
            &store,
            &differing,
            &ids,
            &at(200),
            &adapter(),
            [spec.build(), other.build()],
        )
        .expect("ingested");

        assert_eq!(
            (first.created(), first.same(), first.differing()),
            (1, 0, 1)
        );
        assert_eq!(
            (again.created(), again.same(), again.differing()),
            (0, 2, 0)
        );
        assert_eq!(differing.records().len(), 1);
    }

    #[test]
    fn the_stored_observation_is_not_replaced_by_a_differing_one() {
        let store = FakeStore::default();
        let differing = FakeDiffering::default();
        let spec = FactSpec::event("r1");
        ingest(
            &store,
            &differing,
            &CounterIds::default(),
            &at(100),
            &adapter(),
            [spec.build(), spec.clone().tokens(99, 5, 3, 2).build()],
        )
        .expect("ingested");
        let kept = store.all().expect("all");
        assert_eq!(kept.items(), [spec.observation(1)]);
    }

    #[test]
    fn a_fact_that_differs_only_in_id_and_time_of_receipt_is_the_same() {
        let store = FakeStore::default();
        let differing = FakeDiffering::default();
        let ids = CounterIds::default();
        let spec = FactSpec::event("r1");

        let first = ingest(
            &store,
            &differing,
            &ids,
            &at(100),
            &adapter(),
            [spec.build()],
        )
        .expect("ingested");
        let later_adapter = AdapterId::new("test-adapter", "2").expect("valid");
        let second = ingest(
            &store,
            &differing,
            &ids,
            &at(999),
            &later_adapter,
            [spec.build()],
        )
        .expect("ingested");

        assert_eq!(
            (first.created(), first.same(), first.differing()),
            (1, 0, 0)
        );
        assert_eq!(
            (second.created(), second.same(), second.differing()),
            (0, 1, 0)
        );
        assert!(differing.records().is_empty());
        let stored = store.envelope_of(spec.build().key()).expect("stored");
        assert_eq!(stored.received_at(), Timestamp::from_unix_nanos(100));
        assert_eq!(stored.adapter().version(), "1");
    }

    #[test]
    fn a_fact_that_differs_in_a_field_is_not_the_same_even_when_one_side_is_absent() {
        let store = FakeStore::default();
        let differing = FakeDiffering::default();
        let spec = FactSpec::event("r1");
        let report = ingest(
            &store,
            &differing,
            &CounterIds::default(),
            &at(100),
            &adapter(),
            [spec.build(), spec.clone().no_split().build()],
        )
        .expect("ingested");
        assert_eq!(report.differing(), 1);
        assert_eq!(
            differing.records()[0].fields,
            vec![FactField::CacheWriteSplit]
        );
    }

    #[test]
    fn a_store_error_stops_the_run_and_is_returned() {
        let store = FakeStore::failing_on_put(2);
        let differing = FakeDiffering::default();
        let result = ingest(
            &store,
            &differing,
            &CounterIds::default(),
            &at(100),
            &adapter(),
            [
                FactSpec::event("r1").build(),
                FactSpec::event("r2").build(),
                FactSpec::event("r3").build(),
            ],
        );
        assert!(matches!(
            result,
            Err(IngestError::Store(StoreError::Unreadable { .. }))
        ));
        // The first fact stays stored; the third was never tried.
        assert_eq!(store.len(), 1);
    }

    #[test]
    fn a_clock_error_stops_the_run_before_anything_is_stored() {
        let store = FakeStore::default();
        let differing = FakeDiffering::default();
        let result = ingest(
            &store,
            &differing,
            &CounterIds::default(),
            &FixedClock(Err(ClockError::BeforeEpoch)),
            &adapter(),
            [FactSpec::event("r1").build()],
        );
        assert!(matches!(
            result,
            Err(IngestError::Clock(ClockError::BeforeEpoch))
        ));
        assert_eq!(store.len(), 0);
    }

    #[test]
    fn no_facts_give_an_empty_report() {
        let report = ingest(
            &FakeStore::default(),
            &FakeDiffering::default(),
            &CounterIds::default(),
            &at(100),
            &adapter(),
            Vec::new(),
        )
        .expect("ingested");
        assert_eq!(report, IngestReport::default());
    }
}
