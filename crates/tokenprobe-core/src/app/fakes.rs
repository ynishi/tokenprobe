//! In-memory stand-ins for the ports, shared by the tests of the use cases.

use std::collections::BTreeMap;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Mutex, MutexGuard};

use uuid::Uuid;

use crate::app::ports::{
    Clock, ClockError, DifferingLog, Envelope, FactStore, IdSource, KindReader, KindSource,
    PutOutcome, SourceError, StoreError, TranscriptBatch, TranscriptSource, UnreadableInput,
    UnreadableLog,
};
use crate::domain::ids::{ObservationId, RequestId};
use crate::domain::kind::EventKind;
use crate::domain::nonempty::NonEmpty;
use crate::domain::observation::{Fact, FactField, Observation, ObservationKey};
use crate::domain::time::Timestamp;

/// Locks `mutex`. A double that panicked in another test thread left the data
/// consistent, so the guard is taken from a poisoned lock too.
fn locked<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    match mutex.lock() {
        Ok(guard) => guard,
        Err(poisoned) => poisoned.into_inner(),
    }
}

/// A store over a map, which can be told to fail on its n-th `put`.
#[derive(Default)]
pub(crate) struct FakeStore {
    stored: Mutex<BTreeMap<ObservationKey, (Observation, Envelope)>>,
    puts: AtomicU64,
    fail_on_put: Option<u64>,
    fail_on_all: bool,
}

impl FakeStore {
    pub(crate) fn failing_on_put(number: u64) -> Self {
        Self {
            fail_on_put: Some(number),
            ..Self::default()
        }
    }

    pub(crate) fn failing_on_all() -> Self {
        Self {
            fail_on_all: true,
            ..Self::default()
        }
    }

    pub(crate) fn insert(&self, observation: Observation, envelope: Envelope) {
        locked(&self.stored).insert(observation.key().clone(), (observation, envelope));
    }

    pub(crate) fn len(&self) -> usize {
        locked(&self.stored).len()
    }

    pub(crate) fn envelope_of(&self, key: &ObservationKey) -> Option<Envelope> {
        locked(&self.stored)
            .get(key)
            .map(|(_, envelope)| envelope.clone())
    }
}

pub(crate) fn failure() -> StoreError {
    StoreError::Unreadable {
        location: "the fake".to_owned(),
        reason: "told to fail".to_owned(),
    }
}

impl FactStore for FakeStore {
    fn put(
        &self,
        observation: &Observation,
        envelope: &Envelope,
    ) -> Result<PutOutcome, StoreError> {
        let number = self.puts.fetch_add(1, Ordering::SeqCst).saturating_add(1);
        if self.fail_on_put == Some(number) {
            return Err(failure());
        }
        let mut stored = locked(&self.stored);
        match stored.get(observation.key()) {
            Some((existing, _)) => Ok(PutOutcome::Exists(existing.clone())),
            None => {
                stored.insert(
                    observation.key().clone(),
                    (observation.clone(), envelope.clone()),
                );
                Ok(PutOutcome::Created)
            }
        }
    }

    fn all(&self) -> Result<Vec<Observation>, StoreError> {
        if self.fail_on_all {
            return Err(failure());
        }
        Ok(locked(&self.stored)
            .values()
            .map(|(observation, _)| observation.clone())
            .collect())
    }
}

/// What a differing log was asked to keep.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Recorded {
    pub(crate) received: Observation,
    pub(crate) envelope: Envelope,
    pub(crate) stored: ObservationId,
    pub(crate) fields: Vec<FactField>,
}

/// A differing log over a list.
#[derive(Default)]
pub(crate) struct FakeDiffering {
    records: Mutex<Vec<Recorded>>,
}

impl FakeDiffering {
    pub(crate) fn records(&self) -> Vec<Recorded> {
        locked(&self.records).clone()
    }
}

impl DifferingLog for FakeDiffering {
    fn record(
        &self,
        received: &Observation,
        envelope: &Envelope,
        stored: ObservationId,
        fields: &NonEmpty<FactField>,
    ) -> Result<(), StoreError> {
        locked(&self.records).push(Recorded {
            received: received.clone(),
            envelope: envelope.clone(),
            stored,
            fields: fields.as_slice().to_vec(),
        });
        Ok(())
    }

    fn received(&self) -> Result<Vec<Observation>, StoreError> {
        Ok(locked(&self.records)
            .iter()
            .map(|record| record.received.clone())
            .collect())
    }
}

/// A reader of kinds that says what it was told for the event of a request id,
/// and that the event states no kind for any other. It counts how often it was
/// asked.
pub(crate) struct FakeKinds {
    told: BTreeMap<RequestId, EventKind>,
    source: KindSource,
    asked: AtomicU64,
}

impl FakeKinds {
    /// A reader that rests on `source` and says no kind until it is told one.
    pub(crate) fn new(source: KindSource) -> Self {
        Self {
            told: BTreeMap::new(),
            source,
            asked: AtomicU64::new(0),
        }
    }

    /// The event of `request_id` says `kind`.
    pub(crate) fn saying(mut self, request_id: RequestId, kind: EventKind) -> Self {
        self.told.insert(request_id, kind);
        self
    }

    /// How many facts it was asked the kind of.
    pub(crate) fn asked(&self) -> u64 {
        self.asked.load(Ordering::SeqCst)
    }
}

impl KindReader for FakeKinds {
    fn kind_of(&self, fact: &Fact) -> EventKind {
        self.asked.fetch_add(1, Ordering::SeqCst);
        self.told
            .get(fact.key().request_id())
            .cloned()
            .unwrap_or(EventKind::NotStated)
    }

    fn source(&self) -> &KindSource {
        &self.source
    }
}

/// An unreadable log over a list, one record per digest, which can be told to
/// fail.
#[derive(Default)]
pub(crate) struct FakeUnreadable {
    records: Mutex<Vec<(UnreadableInput, Envelope)>>,
    fail: bool,
}

impl FakeUnreadable {
    pub(crate) fn failing() -> Self {
        Self {
            fail: true,
            ..Self::default()
        }
    }

    /// The records kept, in the order they were first recorded.
    pub(crate) fn records(&self) -> Vec<(UnreadableInput, Envelope)> {
        locked(&self.records).clone()
    }
}

impl UnreadableLog for FakeUnreadable {
    fn record(&self, input: &UnreadableInput, envelope: &Envelope) -> Result<(), StoreError> {
        if self.fail {
            return Err(failure());
        }
        let mut records = locked(&self.records);
        if !records
            .iter()
            .any(|(kept, _)| kept.digest() == input.digest())
        {
            records.push((input.clone(), envelope.clone()));
        }
        Ok(())
    }

    fn count(&self) -> Result<u64, StoreError> {
        if self.fail {
            return Err(failure());
        }
        let mut count: u64 = 0;
        for _ in locked(&self.records).iter() {
            count = count.saturating_add(1);
        }
        Ok(count)
    }
}

/// A source that gives its batch, or its error, once.
pub(crate) struct FakeSource {
    result: Mutex<Option<Result<TranscriptBatch, SourceError>>>,
}

impl FakeSource {
    pub(crate) fn of(batch: TranscriptBatch) -> Self {
        Self {
            result: Mutex::new(Some(Ok(batch))),
        }
    }

    pub(crate) fn failing(error: SourceError) -> Self {
        Self {
            result: Mutex::new(Some(Err(error))),
        }
    }
}

impl TranscriptSource for FakeSource {
    fn read(&self) -> Result<TranscriptBatch, SourceError> {
        match locked(&self.result).take() {
            Some(result) => result,
            None => Err(SourceError::NotATranscript {
                reason: "the fake was read before".to_owned(),
            }),
        }
    }
}

/// Ids 1, 2, 3, ... as fixed UUIDs.
#[derive(Default)]
pub(crate) struct CounterIds {
    last: AtomicU64,
}

impl IdSource for CounterIds {
    fn next(&self) -> ObservationId {
        let number = self.last.fetch_add(1, Ordering::SeqCst).saturating_add(1);
        ObservationId::from_uuid(Uuid::from_u128(u128::from(number)))
    }
}

/// The id the n-th call of [`CounterIds`] gives.
pub(crate) fn id(number: u128) -> ObservationId {
    ObservationId::from_uuid(Uuid::from_u128(number))
}

/// A clock that always answers the same.
pub(crate) struct FixedClock(pub(crate) Result<Timestamp, ClockError>);

impl Clock for FixedClock {
    fn now(&self) -> Result<Timestamp, ClockError> {
        self.0
    }
}
