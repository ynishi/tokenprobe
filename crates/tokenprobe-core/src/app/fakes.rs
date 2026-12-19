//! In-memory stand-ins for the ports, shared by the tests of the use cases.

use std::collections::{BTreeMap, BTreeSet};
use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, MutexGuard};

use uuid::Uuid;

use crate::app::ports::hook::{
    MarkStore, Opened, Repositories, Repository, RepositoryError, RepositoryNow, RepositoryStep,
    SightingRecord, SightingStore, WorkingDir,
};
use crate::app::ports::placement::{FoundPlacements, PlacementStore};
use crate::app::ports::statement::{FoundStatements, StatementStore};
use crate::app::ports::tie::{InstructionStore, Lookup, RunStartStore, ToolCallStore};
use crate::app::ports::work::{ProcessWork, WorkStore, Worktrees};
use crate::app::ports::{
    AdapterId, Clock, ClockError, CorrectionStore, DifferingLog, Envelope, FactStore, Found,
    Gathered, IdSource, KindReader, KindSource, LabelStore, PutOutcome, RecordOutcome, SourceError,
    StoreError, SubmissionStore, TraitReader, TranscriptBatch, TranscriptSource, UnreadableInput,
    UnreadableLog,
};
use crate::domain::classify::AgentName;
use crate::domain::commit::{Candidate, ShortHash};
use crate::domain::ids::{ObservationId, RequestId, SendKey, ToolCallId};
use crate::domain::instruction::{CallInstruction, CallInstructions};
use crate::domain::journal::{HeadMarks, JournalId, Tail, TailQuestion};
use crate::domain::kind::EventKind;
use crate::domain::label::{AdmittedLabel, KeptLabel, LabelKey};
use crate::domain::link::correction::{AdmittedCorrection, CorrectionKey, KeptCorrection};
use crate::domain::link::sighting::{CallKey, CommitSighting, HeadMark, MarkField, SightingField};
use crate::domain::nonempty::NonEmpty;
use crate::domain::observation::{Fact, FactField, Observation, ObservationKey};
use crate::domain::placement::{
    CheckedDeclaration, CheckedPlacement, KeptPlacement, PlacementKey, PlacementSubject, SentKey,
    WorkDeclaration,
};
use crate::domain::prompt::PromptSubmission;
use crate::domain::tie::{
    Kept, RunStart, RunStarts, ToolCallRecords, ToolCallTie, TranscriptToolUse, WorkToolCall,
};
use crate::domain::time::Timestamp;
use crate::domain::uncounted::{Damaged, DamagedFile, UnreadableCounts};
use crate::domain::work::{
    CheckedMark, CheckedStatement, KeptWorkMark, KeptWorkStatement, PromptStamp, StatementKey,
    VariableSeen, WorkId, WorkMarkKey, WorkStatement, WorktreeRef,
};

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
    damaged: Damaged,
    /// How many times `all` was asked.
    reads: AtomicU64,
}

/// A damaged file, as a store reports one.
pub(crate) fn damaged_file(location: &str) -> DamagedFile {
    DamagedFile::new(location.to_owned(), "told to be damaged".to_owned())
}

impl FakeStore {
    /// A store that reports `files` as damaged beside what it holds.
    pub(crate) fn with_damaged(files: &[&str]) -> Self {
        let mut damaged = Damaged::default();
        for location in files {
            damaged.push(damaged_file(location));
        }
        Self {
            damaged,
            ..Self::default()
        }
    }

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

    /// How many times every observation was read.
    pub(crate) fn reads(&self) -> u64 {
        self.reads.load(Ordering::SeqCst)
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

    fn all(&self) -> Result<Found<Observation>, StoreError> {
        self.reads.fetch_add(1, Ordering::SeqCst);
        if self.fail_on_all {
            return Err(failure());
        }
        Ok(Found::new(
            locked(&self.stored)
                .values()
                .map(|(observation, _)| observation.clone())
                .collect(),
            self.damaged.clone(),
        ))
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

/// A differing log over a list, which keeps one record of a difference
/// received again, as the one of the files does: two records are the same
/// difference when the fact received is the same, whatever its id and its time
/// of receipt.
#[derive(Default)]
pub(crate) struct FakeDiffering {
    records: Mutex<Vec<Recorded>>,
    damaged: Damaged,
    /// How many times `received` was asked.
    reads: AtomicU64,
}

impl FakeDiffering {
    /// How many times every record was read.
    pub(crate) fn reads(&self) -> u64 {
        self.reads.load(Ordering::SeqCst)
    }

    /// A log that reports `files` as damaged beside what it holds.
    pub(crate) fn with_damaged(files: &[&str]) -> Self {
        let mut damaged = Damaged::default();
        for location in files {
            damaged.push(damaged_file(location));
        }
        Self {
            damaged,
            ..Self::default()
        }
    }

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
    ) -> Result<RecordOutcome, StoreError> {
        let mut records = locked(&self.records);
        if records
            .iter()
            .any(|kept| kept.received.fact() == received.fact() && kept.stored == stored)
        {
            return Ok(RecordOutcome::AlreadyThere);
        }
        records.push(Recorded {
            received: received.clone(),
            envelope: envelope.clone(),
            stored,
            fields: fields.as_slice().to_vec(),
        });
        Ok(RecordOutcome::New)
    }

    fn received(&self) -> Result<Found<Observation>, StoreError> {
        self.reads.fetch_add(1, Ordering::SeqCst);
        Ok(Found::new(
            locked(&self.records)
                .iter()
                .map(|record| record.received.clone())
                .collect(),
            self.damaged.clone(),
        ))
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

    fn count(&self) -> Result<UnreadableCounts, StoreError> {
        if self.fail {
            return Err(failure());
        }
        let mut counts = UnreadableCounts::default();
        for (input, _) in locked(&self.records).iter() {
            counts.add(input.session());
        }
        Ok(counts)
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

/// A clock that always answers the same, and counts how often it was read.
pub(crate) struct CountingClock {
    answer: Result<Timestamp, ClockError>,
    reads: AtomicU64,
}

impl CountingClock {
    /// A clock that says `answer` every time.
    pub(crate) fn new(answer: Result<Timestamp, ClockError>) -> Self {
        Self {
            answer,
            reads: AtomicU64::new(0),
        }
    }

    /// How many times it was read.
    pub(crate) fn reads(&self) -> u64 {
        self.reads.load(Ordering::SeqCst)
    }
}

impl Clock for CountingClock {
    fn now(&self) -> Result<Timestamp, ClockError> {
        self.reads.fetch_add(1, Ordering::SeqCst);
        self.answer
    }
}

/// What a [`FakeRepository`] was asked, and in which order.
#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub(crate) struct Asked {
    pub(crate) marks: u64,
    pub(crate) now: u64,
    pub(crate) candidates: Vec<ShortHash>,
    pub(crate) tails: Vec<JournalId>,
}

/// The error a double gives when it is told to fail at `step`.
fn refused(step: RepositoryStep) -> RepositoryError {
    RepositoryError::Refused {
        step,
        reason: "told to fail".to_owned(),
    }
}

/// A repository that says what it was told and counts what it is asked. A
/// short hash it was told nothing about has no candidates, a journal it was told
/// nothing about cannot be read, and it can be told to fail.
#[derive(Clone)]
pub(crate) struct FakeRepository {
    marks: Option<HeadMarks>,
    now: Option<RepositoryNow>,
    candidates: BTreeMap<ShortHash, Vec<Candidate>>,
    failing: BTreeSet<ShortHash>,
    tails: BTreeMap<JournalId, Tail>,
    asked: Arc<Mutex<Asked>>,
}

impl FakeRepository {
    /// A repository whose journals were marked as `marks` and are now `now`.
    pub(crate) fn new(marks: HeadMarks, now: RepositoryNow) -> Self {
        Self {
            marks: Some(marks),
            now: Some(now),
            candidates: BTreeMap::new(),
            failing: BTreeSet::new(),
            tails: BTreeMap::new(),
            asked: Arc::new(Mutex::new(Asked::default())),
        }
    }

    /// The marks cannot be listed.
    pub(crate) fn failing_marks(mut self) -> Self {
        self.marks = None;
        self
    }

    /// The journals now cannot be listed.
    pub(crate) fn failing_now(mut self) -> Self {
        self.now = None;
        self
    }

    /// The objects whose names begin with `short` are `candidates`.
    pub(crate) fn naming(mut self, short: ShortHash, candidates: Vec<Candidate>) -> Self {
        self.candidates.insert(short, candidates);
        self
    }

    /// The objects whose names begin with `short` cannot be listed.
    pub(crate) fn failing_on(mut self, short: ShortHash) -> Self {
        self.failing.insert(short);
        self
    }

    /// The journal `journal` holds `tail` from whatever place it is asked.
    pub(crate) fn reading(mut self, journal: JournalId, tail: Tail) -> Self {
        self.tails.insert(journal, tail);
        self
    }

    /// What every copy of this repository was asked, in order.
    pub(crate) fn asked(&self) -> Asked {
        locked(&self.asked).clone()
    }
}

impl Repository for FakeRepository {
    fn marks(&self) -> Result<HeadMarks, RepositoryError> {
        let mut asked = locked(&self.asked);
        asked.marks = asked.marks.saturating_add(1);
        self.marks
            .clone()
            .ok_or_else(|| refused(RepositoryStep::Worktrees))
    }

    fn now(&self) -> Result<RepositoryNow, RepositoryError> {
        let mut asked = locked(&self.asked);
        asked.now = asked.now.saturating_add(1);
        self.now
            .clone()
            .ok_or_else(|| refused(RepositoryStep::Worktrees))
    }

    fn candidates(&self, short: &ShortHash) -> Result<Vec<Candidate>, RepositoryError> {
        locked(&self.asked).candidates.push(short.clone());
        if self.failing.contains(short) {
            return Err(refused(RepositoryStep::Candidates));
        }
        Ok(self.candidates.get(short).cloned().unwrap_or_default())
    }

    fn tail(&self, question: &TailQuestion) -> Tail {
        locked(&self.asked).tails.push(*question.journal());
        self.tails
            .get(question.journal())
            .cloned()
            .unwrap_or(Tail::Unreadable)
    }
}

/// What a [`FakeRepositories`] answers to every directory.
enum Answer {
    Repository(FakeRepository),
    NotARepository,
    OtherObjectNames,
    Fails,
}

/// An opener that gives the same answer for every directory, and keeps the
/// directories it was asked about.
pub(crate) struct FakeRepositories {
    answer: Answer,
    dirs: Mutex<Vec<PathBuf>>,
}

impl FakeRepositories {
    fn answering(answer: Answer) -> Self {
        Self {
            answer,
            dirs: Mutex::new(Vec::new()),
        }
    }

    /// Every directory is in `repository`.
    pub(crate) fn holding(repository: FakeRepository) -> Self {
        Self::answering(Answer::Repository(repository))
    }

    /// Every directory is in no repository.
    pub(crate) fn not_a_repository() -> Self {
        Self::answering(Answer::NotARepository)
    }

    /// Every directory is in a repository that names its objects otherwise.
    pub(crate) fn other_object_names() -> Self {
        Self::answering(Answer::OtherObjectNames)
    }

    /// No directory can be opened.
    pub(crate) fn failing() -> Self {
        Self::answering(Answer::Fails)
    }

    /// The directories asked about, in order.
    pub(crate) fn opened(&self) -> Vec<PathBuf> {
        locked(&self.dirs).clone()
    }
}

impl Repositories for FakeRepositories {
    fn open(&self, dir: &WorkingDir) -> Result<Opened, RepositoryError> {
        locked(&self.dirs).push(dir.as_path().to_owned());
        match &self.answer {
            Answer::Repository(repository) => Ok(Opened::Repository(Box::new(repository.clone()))),
            Answer::NotARepository => Ok(Opened::NotARepository),
            Answer::OtherObjectNames => Ok(Opened::OtherObjectNames),
            Answer::Fails => Err(refused(RepositoryStep::Open)),
        }
    }
}

/// A store of marks over a map, one per key, which counts how often it was
/// called and keeps the adapters it was given.
#[derive(Default)]
pub(crate) struct FakeMarkStore {
    stored: Mutex<BTreeMap<CallKey, HeadMark>>,
    apart: Mutex<Vec<(HeadMark, Vec<MarkField>)>>,
    adapters: Mutex<Vec<AdapterId>>,
    calls: AtomicU64,
}

impl FakeMarkStore {
    /// A store that holds `mark` already.
    pub(crate) fn holding(mark: HeadMark) -> Self {
        let store = Self::default();
        locked(&store.stored).insert(mark.key().clone(), mark);
        store
    }

    /// The marks stored, in the order of their keys.
    pub(crate) fn stored(&self) -> Vec<HeadMark> {
        locked(&self.stored).values().cloned().collect()
    }

    /// The marks set apart, each with the fields in which it differed.
    pub(crate) fn apart(&self) -> Vec<(HeadMark, Vec<MarkField>)> {
        locked(&self.apart).clone()
    }

    /// The adapter of each put and each set apart, in order.
    pub(crate) fn adapters(&self) -> Vec<AdapterId> {
        locked(&self.adapters).clone()
    }

    /// How many times any method was called.
    pub(crate) fn calls(&self) -> u64 {
        self.calls.load(Ordering::SeqCst)
    }

    fn written_by(&self, adapter: &AdapterId) {
        self.calls.fetch_add(1, Ordering::SeqCst);
        locked(&self.adapters).push(adapter.clone());
    }
}

impl MarkStore for FakeMarkStore {
    fn put_mark(
        &self,
        mark: &HeadMark,
        adapter: &AdapterId,
    ) -> Result<PutOutcome<HeadMark>, StoreError> {
        self.written_by(adapter);
        let mut stored = locked(&self.stored);
        match stored.get(mark.key()) {
            Some(first) => Ok(PutOutcome::Exists(first.clone())),
            None => {
                stored.insert(mark.key().clone(), mark.clone());
                Ok(PutOutcome::Created)
            }
        }
    }

    fn set_mark_apart(
        &self,
        mark: &HeadMark,
        adapter: &AdapterId,
        fields: &NonEmpty<MarkField>,
    ) -> Result<(), StoreError> {
        self.written_by(adapter);
        if !locked(&self.stored).contains_key(mark.key()) {
            return Err(StoreError::NoFirst {
                location: "the first mark of the key".to_owned(),
            });
        }
        let mut apart = locked(&self.apart);
        if !apart.iter().any(|(kept, _)| kept == mark) {
            apart.push((mark.clone(), fields.as_slice().to_vec()));
        }
        Ok(())
    }

    fn mark(&self, key: &CallKey) -> Result<Option<HeadMark>, StoreError> {
        self.calls.fetch_add(1, Ordering::SeqCst);
        Ok(locked(&self.stored).get(key).cloned())
    }
}

/// A store of sightings over a list, one first sighting per identity with the
/// later ones put apart for it, which counts how often it was called and keeps
/// the adapters it was given.
#[derive(Default)]
pub(crate) struct FakeSightingStore {
    records: Mutex<Vec<(CommitSighting, Vec<CommitSighting>)>>,
    apart: Mutex<Vec<(CommitSighting, Vec<SightingField>)>>,
    adapters: Mutex<Vec<AdapterId>>,
    calls: AtomicU64,
    damaged: Damaged,
}

impl FakeSightingStore {
    /// A store that reports `files` as damaged beside what it holds.
    pub(crate) fn with_damaged(files: &[&str]) -> Self {
        let mut damaged = Damaged::default();
        for location in files {
            damaged.push(damaged_file(location));
        }
        Self {
            damaged,
            ..Self::default()
        }
    }

    /// A store that holds `records` as they are given, without looking at their
    /// identities.
    pub(crate) fn holding(records: Vec<SightingRecord>) -> Self {
        let held = records
            .into_iter()
            .map(SightingRecord::into_parts)
            .collect();
        Self {
            records: Mutex::new(held),
            ..Self::default()
        }
    }

    /// Every first sighting with the later ones put apart for it, in the order
    /// they were first stored.
    pub(crate) fn kept(&self) -> Vec<(CommitSighting, Vec<CommitSighting>)> {
        locked(&self.records).clone()
    }

    /// The sightings set apart, each with the fields in which it differed.
    pub(crate) fn apart(&self) -> Vec<(CommitSighting, Vec<SightingField>)> {
        locked(&self.apart).clone()
    }

    /// The adapter of each put and each set apart, in order.
    pub(crate) fn adapters(&self) -> Vec<AdapterId> {
        locked(&self.adapters).clone()
    }

    /// How many times any method was called.
    pub(crate) fn calls(&self) -> u64 {
        self.calls.load(Ordering::SeqCst)
    }

    fn written_by(&self, adapter: &AdapterId) {
        self.calls.fetch_add(1, Ordering::SeqCst);
        locked(&self.adapters).push(adapter.clone());
    }
}

impl SightingStore for FakeSightingStore {
    fn put_sighting(
        &self,
        sighting: &CommitSighting,
        adapter: &AdapterId,
    ) -> Result<PutOutcome<CommitSighting>, StoreError> {
        self.written_by(adapter);
        let mut records = locked(&self.records);
        let identity = sighting.content().identity();
        match records
            .iter()
            .find(|(first, _)| first.content().identity() == identity)
        {
            Some((first, _)) => Ok(PutOutcome::Exists(first.clone())),
            None => {
                records.push((sighting.clone(), Vec::new()));
                Ok(PutOutcome::Created)
            }
        }
    }

    fn set_sighting_apart(
        &self,
        sighting: &CommitSighting,
        adapter: &AdapterId,
        fields: &NonEmpty<SightingField>,
    ) -> Result<(), StoreError> {
        self.written_by(adapter);
        let mut records = locked(&self.records);
        let identity = sighting.content().identity();
        let position = records
            .iter()
            .position(|(first, _)| first.content().identity() == identity);
        let same = |kept: &CommitSighting| kept.content() == sighting.content();
        let Some((_, later)) = position.and_then(|index| records.get_mut(index)) else {
            return Err(StoreError::NoFirst {
                location: "the first sighting of the identity".to_owned(),
            });
        };
        if !later.iter().any(same) {
            later.push(sighting.clone());
        }
        let mut apart = locked(&self.apart);
        if !apart.iter().any(|(kept, _)| same(kept)) {
            apart.push((sighting.clone(), fields.as_slice().to_vec()));
        }
        Ok(())
    }

    fn sightings(&self) -> Result<Found<SightingRecord>, StoreError> {
        self.calls.fetch_add(1, Ordering::SeqCst);
        Ok(Found::new(
            locked(&self.records)
                .iter()
                .map(|(first, later)| SightingRecord::new(first.clone(), later.clone()))
                .collect(),
            self.damaged.clone(),
        ))
    }
}

/// A store of corrections over a list, one under each name (a commit and the
/// correction it follows), which counts the puts and keeps the adapters it was
/// given. It can be told to hide what it holds from the first read, as a store
/// does for a command that read before another wrote, and to fail.
#[derive(Default)]
pub(crate) struct FakeCorrectionStore {
    kept: Mutex<Vec<KeptCorrection>>,
    adapters: Mutex<Vec<AdapterId>>,
    puts: AtomicU64,
    reads: AtomicU64,
    /// What the first read does not see.
    hidden_from_first_read: Vec<KeptCorrection>,
    /// The read, counted from 0, from which every read fails.
    failing_from_read: Option<u64>,
    /// The read, counted from 0, from which every read finds none.
    forgetting_from_read: Option<u64>,
    /// What every read finds in a file it cannot read.
    unread: Vec<KeptCorrection>,
}

impl FakeCorrectionStore {
    /// A store that holds `kept` already.
    pub(crate) fn holding(kept: Vec<KeptCorrection>) -> Self {
        Self {
            kept: Mutex::new(kept),
            ..Self::default()
        }
    }

    /// A store that holds `kept` and `unread`, and whose every read finds each of
    /// `unread` in a file it cannot read.
    pub(crate) fn holding_unread(kept: Vec<KeptCorrection>, unread: Vec<KeptCorrection>) -> Self {
        let mut all = kept;
        all.extend(unread.iter().cloned());
        Self {
            kept: Mutex::new(all),
            unread,
            ..Self::default()
        }
    }

    /// A store that holds `kept`, and that the first read does not see: another
    /// command wrote it after that read.
    pub(crate) fn racing(kept: KeptCorrection) -> Self {
        Self::racing_after(Vec::new(), kept)
    }

    /// A store that holds `held`, which every read sees, and `ahead`, which the
    /// first read does not: another command wrote it after that read.
    pub(crate) fn racing_after(held: Vec<KeptCorrection>, ahead: KeptCorrection) -> Self {
        let mut all = held;
        all.push(ahead.clone());
        Self {
            kept: Mutex::new(all),
            hidden_from_first_read: vec![ahead],
            ..Self::default()
        }
    }

    /// A store whose reads fail.
    pub(crate) fn failing() -> Self {
        Self::failing_from_read(0)
    }

    /// A store whose reads fail from the `n`-th, counted from 0.
    pub(crate) fn failing_from_read(n: u64) -> Self {
        Self {
            failing_from_read: Some(n),
            ..Self::default()
        }
    }

    /// A store that finds none from the `n`-th read, counted from 0, whatever it
    /// holds.
    pub(crate) fn forgetting_from_read(n: u64) -> Self {
        Self {
            forgetting_from_read: Some(n),
            ..Self::default()
        }
    }

    /// The corrections kept, in the order they were first kept.
    pub(crate) fn kept(&self) -> Vec<KeptCorrection> {
        locked(&self.kept).clone()
    }

    /// The adapter of each put, in order.
    pub(crate) fn adapters(&self) -> Vec<AdapterId> {
        locked(&self.adapters).clone()
    }

    /// How many times a correction was put.
    pub(crate) fn puts(&self) -> u64 {
        self.puts.load(Ordering::SeqCst)
    }
}

/// A store of labels over a list, which names the n-th label it keeps by n and
/// counts the puts. Like [`FakeCorrectionStore`], it can be told to hide what it
/// holds from the first read, as a store does for a command that read before
/// another wrote, to fail or find none from a read on, and to fail every put.
#[derive(Default)]
pub(crate) struct FakeLabelStore {
    kept: Mutex<Vec<KeptLabel>>,
    puts: AtomicU64,
    reads: AtomicU64,
    /// What the first read does not see.
    hidden_from_first_read: Vec<KeptLabel>,
    /// The read, counted from 0, from which every read fails.
    failing_from_read: Option<u64>,
    /// The read, counted from 0, from which every read finds none.
    forgetting_from_read: Option<u64>,
    /// Every put fails, and keeps nothing.
    failing_put: bool,
    /// What every read finds in a file it cannot read.
    unread: Vec<KeptLabel>,
}

impl FakeLabelStore {
    /// A store that holds `kept` and `unread`, and whose every read finds each of
    /// `unread` in a file it cannot read.
    pub(crate) fn holding_unread(kept: Vec<KeptLabel>, unread: Vec<KeptLabel>) -> Self {
        let mut all = kept;
        all.extend(unread.iter().cloned());
        Self {
            kept: Mutex::new(all),
            unread,
            ..Self::default()
        }
    }

    /// A store that holds `ahead`, and that the first read does not see: another
    /// command wrote it after that read.
    pub(crate) fn racing(ahead: KeptLabel) -> Self {
        Self {
            kept: Mutex::new(vec![ahead.clone()]),
            hidden_from_first_read: vec![ahead],
            ..Self::default()
        }
    }

    /// A store whose reads fail from the `n`-th, counted from 0.
    pub(crate) fn failing_from_read(n: u64) -> Self {
        Self {
            failing_from_read: Some(n),
            ..Self::default()
        }
    }

    /// A store that finds none from the `n`-th read, counted from 0, whatever it
    /// holds.
    pub(crate) fn forgetting_from_read(n: u64) -> Self {
        Self {
            forgetting_from_read: Some(n),
            ..Self::default()
        }
    }

    /// A store whose every put fails and keeps nothing.
    pub(crate) fn failing_put() -> Self {
        Self {
            failing_put: true,
            ..Self::default()
        }
    }

    /// The labels kept, in the order they were first kept.
    pub(crate) fn kept(&self) -> Vec<KeptLabel> {
        locked(&self.kept).clone()
    }

    /// How many times a label was put.
    pub(crate) fn puts(&self) -> u64 {
        self.puts.load(Ordering::SeqCst)
    }
}

impl LabelStore for FakeLabelStore {
    fn put_label(
        &self,
        label: &AdmittedLabel,
        _adapter: &AdapterId,
    ) -> Result<PutOutcome<KeptLabel>, StoreError> {
        self.puts.fetch_add(1, Ordering::SeqCst);
        if self.failing_put {
            return Err(failure());
        }
        let wanted = label.label();
        let mut kept = locked(&self.kept);
        let found = kept.iter().find(|held| {
            held.label().session() == wanted.session() && held.label().after() == wanted.after()
        });
        if let Some(held) = found {
            return Ok(PutOutcome::Exists(held.clone()));
        }
        // A double holds a few labels; past 255 the keys would repeat.
        let number = u8::try_from(kept.len().saturating_add(1)).unwrap_or(u8::MAX);
        kept.push(KeptLabel::new(
            LabelKey::from_sha256(&[number; 32]),
            wanted.clone(),
        ));
        Ok(PutOutcome::Created)
    }

    fn labels(&self) -> Result<Found<KeptLabel>, StoreError> {
        let read = self.reads.fetch_add(1, Ordering::SeqCst);
        if self.failing_from_read.is_some_and(|from| read >= from) {
            return Err(failure());
        }
        if self.forgetting_from_read.is_some_and(|from| read >= from) {
            return Ok(Found::intact(Vec::new()));
        }
        let mut seen = locked(&self.kept).clone();
        if read == 0 {
            seen.retain(|held| !self.hidden_from_first_read.contains(held));
        }
        seen.retain(|held| !self.unread.contains(held));
        let mut damaged = Damaged::default();
        for held in &self.unread {
            damaged.push(DamagedFile::new(
                self.label_location(held.key()),
                "cut short".to_owned(),
            ));
        }
        Ok(Found::new(seen, damaged))
    }

    fn label_location(&self, key: &LabelKey) -> String {
        format!("labels/{}.json", key.to_hex())
    }
}

/// A store of prompt submissions over a list, one per name (a session and a
/// prompt id), which counts the puts and keeps the adapters it was given. It can
/// be told to fail every put and keep nothing.
#[derive(Default)]
pub(crate) struct FakeSubmissionStore {
    kept: Mutex<Vec<PromptSubmission>>,
    adapters: Mutex<Vec<AdapterId>>,
    puts: AtomicU64,
    /// Every put fails, and keeps nothing.
    failing_put: bool,
}

impl FakeSubmissionStore {
    /// A store whose every put fails and keeps nothing.
    pub(crate) fn failing_put() -> Self {
        Self {
            failing_put: true,
            ..Self::default()
        }
    }

    /// The submissions kept, in the order they were first kept.
    pub(crate) fn kept(&self) -> Vec<PromptSubmission> {
        locked(&self.kept).clone()
    }

    /// The adapter of each put, in order.
    pub(crate) fn adapters(&self) -> Vec<AdapterId> {
        locked(&self.adapters).clone()
    }

    /// How many times a submission was put.
    pub(crate) fn puts(&self) -> u64 {
        self.puts.load(Ordering::SeqCst)
    }
}

impl SubmissionStore for FakeSubmissionStore {
    fn put_submission(
        &self,
        submission: &PromptSubmission,
        adapter: &AdapterId,
    ) -> Result<PutOutcome<PromptSubmission>, StoreError> {
        self.puts.fetch_add(1, Ordering::SeqCst);
        locked(&self.adapters).push(adapter.clone());
        if self.failing_put {
            return Err(failure());
        }
        let wanted = submission.prompt();
        let mut kept = locked(&self.kept);
        match kept.iter().find(|held| held.prompt() == wanted) {
            Some(held) => Ok(PutOutcome::Exists(held.clone())),
            None => {
                kept.push(submission.clone());
                Ok(PutOutcome::Created)
            }
        }
    }

    fn submissions(&self) -> Result<Found<PromptSubmission>, StoreError> {
        Ok(Found::intact(locked(&self.kept).clone()))
    }
}

/// A reader of agents' names that says the name it was told for each fact, and
/// none for any other.
///
/// It is told a whole fact, as a real reader reads one: two observations of one
/// request (an event and a record, or a stored one and one set apart under the
/// same key) can carry different names, or one a name and the other none.
#[derive(Default)]
pub(crate) struct FakeTraits {
    names: Vec<(Fact, AgentName)>,
}

impl FakeTraits {
    /// The same reader, saying `name` for `fact`.
    pub(crate) fn naming(mut self, fact: Fact, name: AgentName) -> Self {
        self.names.retain(|(told, _)| told != &fact);
        self.names.push((fact, name));
        self
    }
}

impl TraitReader for FakeTraits {
    fn agent_name(&self, fact: &Fact) -> Option<AgentName> {
        self.names
            .iter()
            .find(|(told, _)| told == fact)
            .map(|(_, name)| name.clone())
    }
}

impl CorrectionStore for FakeCorrectionStore {
    fn put_correction(
        &self,
        correction: &AdmittedCorrection,
        adapter: &AdapterId,
    ) -> Result<PutOutcome<KeptCorrection>, StoreError> {
        self.puts.fetch_add(1, Ordering::SeqCst);
        locked(&self.adapters).push(adapter.clone());
        let wanted = correction.correction();
        let mut kept = locked(&self.kept);
        let found = kept.iter().find(|held| {
            held.correction().commit() == wanted.commit()
                && held.correction().after() == wanted.after()
        });
        if let Some(held) = found {
            return Ok(PutOutcome::Exists(held.clone()));
        }
        // A double holds a few corrections; past 255 the keys would repeat.
        let number = u8::try_from(kept.len().saturating_add(1)).unwrap_or(u8::MAX);
        kept.push(KeptCorrection::new(
            CorrectionKey::from_sha256(&[number; 32]),
            wanted.clone(),
        ));
        Ok(PutOutcome::Created)
    }

    fn corrections(&self) -> Result<Found<KeptCorrection>, StoreError> {
        let read = self.reads.fetch_add(1, Ordering::SeqCst);
        if self.failing_from_read.is_some_and(|from| read >= from) {
            return Err(failure());
        }
        if self.forgetting_from_read.is_some_and(|from| read >= from) {
            return Ok(Found::intact(Vec::new()));
        }
        let mut seen = locked(&self.kept).clone();
        if read == 0 {
            seen.retain(|held| !self.hidden_from_first_read.contains(held));
        }
        seen.retain(|held| !self.unread.contains(held));
        let mut damaged = Damaged::default();
        for held in &self.unread {
            damaged.push(DamagedFile::new(
                self.correction_location(held.key()),
                "cut short".to_owned(),
            ));
        }
        Ok(Found::new(seen, damaged))
    }

    fn correction_location(&self, key: &CorrectionKey) -> String {
        format!("corrections/{}.json", key.to_hex())
    }
}

/// A store of work marks and prompt stamps over two lists. It can be told to
/// fail every read of the marks.
#[derive(Default)]
pub(crate) struct FakeWorkStore {
    marks: Mutex<Vec<KeptWorkMark>>,
    stamps: Mutex<Vec<PromptStamp>>,
    /// Every read of the marks fails.
    failing_marks: bool,
    /// The marks every read finds in a file it cannot read.
    unread: Vec<KeptWorkMark>,
    /// Marks another writer puts between the check and the put: each is kept
    /// just before a put of a mark of its name (its scope and the mark it
    /// follows).
    racing: Mutex<Vec<KeptWorkMark>>,
    /// The stamp files every read finds and cannot read.
    unread_stamps: Vec<DamagedFile>,
}

impl FakeWorkStore {
    /// This store, whose every read of the stamps also finds `unread`, files
    /// it cannot read.
    pub(crate) fn with_unread_stamps(self, unread: Vec<DamagedFile>) -> Self {
        Self {
            unread_stamps: unread,
            ..self
        }
    }

    /// This store, in which another writer puts `marks` after a mark was
    /// checked: each is found under its name when the mark of that name is put.
    pub(crate) fn racing(self, marks: Vec<KeptWorkMark>) -> Self {
        Self {
            racing: Mutex::new(marks),
            ..self
        }
    }

    /// A store that holds `kept`, and whose every read finds each of `unread`,
    /// which are among them, in a file it cannot read.
    pub(crate) fn holding_unread(kept: Vec<KeptWorkMark>, unread: Vec<KeptWorkMark>) -> Self {
        Self {
            marks: Mutex::new(kept),
            unread,
            ..Self::default()
        }
    }

    /// A store whose every read of the marks fails.
    pub(crate) fn failing_marks() -> Self {
        Self {
            failing_marks: true,
            ..Self::default()
        }
    }

    /// The marks kept, in the order they were first kept.
    pub(crate) fn marks_kept(&self) -> Vec<KeptWorkMark> {
        locked(&self.marks).clone()
    }

    /// The stamps kept, in the order they were first kept.
    pub(crate) fn stamps_kept(&self) -> Vec<PromptStamp> {
        locked(&self.stamps).clone()
    }
}

impl WorkStore for FakeWorkStore {
    fn put_mark(
        &self,
        mark: &CheckedMark,
        _adapter: &AdapterId,
    ) -> Result<PutOutcome<KeptWorkMark>, StoreError> {
        let wanted = mark.mark();
        let mut kept = locked(&self.marks);
        // Another writer's mark of the same name, put between the check and
        // this put.
        let mut racing = locked(&self.racing);
        if let Some(index) = racing.iter().position(|held| {
            held.mark().scope() == wanted.scope() && held.mark().after() == wanted.after()
        }) {
            kept.push(racing.remove(index));
        }
        drop(racing);
        let found = kept.iter().find(|held| {
            held.mark().scope() == wanted.scope() && held.mark().after() == wanted.after()
        });
        if let Some(held) = found {
            return Ok(PutOutcome::Exists(held.clone()));
        }
        // A double holds a few marks; past 255 the keys would repeat.
        let number = u8::try_from(kept.len().saturating_add(1)).unwrap_or(u8::MAX);
        kept.push(KeptWorkMark::new(
            WorkMarkKey::from_sha256(&[number; 32]),
            wanted.clone(),
        ));
        Ok(PutOutcome::Created)
    }

    fn marks(&self) -> Result<Found<KeptWorkMark>, StoreError> {
        if self.failing_marks {
            return Err(failure());
        }
        let mut seen = locked(&self.marks).clone();
        seen.retain(|held| !self.unread.contains(held));
        let mut damaged = Damaged::default();
        for held in &self.unread {
            damaged.push(DamagedFile::new(
                self.mark_location(held.key()),
                "cut short".to_owned(),
            ));
        }
        Ok(Found::new(seen, damaged))
    }

    fn mark_location(&self, key: &WorkMarkKey) -> String {
        format!("work_marks/{}.json", key.to_hex())
    }

    fn put_stamp(
        &self,
        stamp: &PromptStamp,
        _adapter: &AdapterId,
    ) -> Result<PutOutcome<PromptStamp>, StoreError> {
        let mut kept = locked(&self.stamps);
        match kept.iter().find(|held| held.prompt() == stamp.prompt()) {
            Some(held) => Ok(PutOutcome::Exists(held.clone())),
            None => {
                kept.push(stamp.clone());
                Ok(PutOutcome::Created)
            }
        }
    }

    fn stamps(&self) -> Result<Found<PromptStamp>, StoreError> {
        let mut damaged = Damaged::default();
        for file in &self.unread_stamps {
            damaged.push(file.clone());
        }
        Ok(Found::new(locked(&self.stamps).clone(), damaged))
    }
}

/// A teller of worktrees that says one thing of every directory.
pub(crate) struct FakeWorktrees(Option<Option<WorktreeRef>>);

impl FakeWorktrees {
    /// Every directory is in `worktree`.
    pub(crate) fn in_worktree(worktree: WorktreeRef) -> Self {
        Self(Some(Some(worktree)))
    }

    /// Every directory is in no worktree.
    pub(crate) fn outside() -> Self {
        Self(Some(None))
    }

    /// The repository cannot be asked.
    pub(crate) fn failing() -> Self {
        Self(None)
    }
}

impl Worktrees for FakeWorktrees {
    fn worktree_of(&self, _dir: &WorkingDir) -> Result<Option<WorktreeRef>, RepositoryError> {
        self.0.ok_or_else(|| RepositoryError::Refused {
            step: RepositoryStep::Open,
            reason: "told to fail".to_owned(),
        })
    }
}

/// The variable of the agent's environment, saying what it was told.
pub(crate) struct FakeProcessWork(pub(crate) VariableSeen);

impl ProcessWork for FakeProcessWork {
    fn work(&self) -> VariableSeen {
        self.0.clone()
    }
}

/// A store of the records of tool calls, run starts and instructions over
/// lists: a second record of a key that is not equal to the first is kept as a
/// dispute, as the ledger's files keep it.
#[derive(Default)]
pub(crate) struct FakeRecordStore {
    ties: Mutex<Vec<ToolCallTie>>,
    tie_disputes: Mutex<Vec<ToolCallTie>>,
    uses: Mutex<Vec<TranscriptToolUse>>,
    use_disputes: Mutex<Vec<TranscriptToolUse>>,
    starts: Mutex<Vec<RunStart>>,
    start_disputes: Mutex<Vec<RunStart>>,
    instructions: Mutex<Vec<CallInstruction>>,
    instruction_disputes: Mutex<Vec<CallInstruction>>,
    work_tool_calls: Mutex<Vec<WorkToolCall>>,
    work_tool_call_disputes: Mutex<Vec<WorkToolCall>>,
    /// The keys whose tie's file cannot be read by [`ToolCallStore::tie_of`].
    unread_ties: Vec<CallKey>,
}

/// Keeps `value` in `kept` under the key `key_of` gives, or, when the key holds a
/// value that is not equal, in `disputes`.
fn put_record<T: Clone + PartialEq, K: PartialEq>(
    kept: &Mutex<Vec<T>>,
    disputes: &Mutex<Vec<T>>,
    value: &T,
    key_of: impl Fn(&T) -> K,
) -> PutOutcome<T> {
    let mut held = locked(kept);
    let key = key_of(value);
    match held.iter().find(|one| key_of(one) == key) {
        None => {
            held.push(value.clone());
            PutOutcome::Created
        }
        Some(first) if first == value => PutOutcome::Exists(first.clone()),
        Some(first) => {
            let mut apart = locked(disputes);
            if !apart.contains(value) {
                apart.push(value.clone());
            }
            PutOutcome::Disputed(first.clone())
        }
    }
}

impl ToolCallStore for FakeRecordStore {
    fn put_tie(
        &self,
        tie: &ToolCallTie,
        _adapter: &AdapterId,
    ) -> Result<PutOutcome<ToolCallTie>, StoreError> {
        Ok(put_record(&self.ties, &self.tie_disputes, tie, |one| {
            one.key().clone()
        }))
    }

    fn put_tool_use(
        &self,
        used: &TranscriptToolUse,
        _adapter: &AdapterId,
    ) -> Result<PutOutcome<TranscriptToolUse>, StoreError> {
        Ok(put_record(
            &self.uses,
            &self.use_disputes,
            used,
            TranscriptToolUse::kept_key,
        ))
    }

    fn tool_call_records(&self) -> Result<Gathered<ToolCallRecords>, StoreError> {
        let records = ToolCallRecords::new(
            locked(&self.ties).clone(),
            locked(&self.tie_disputes).clone(),
            locked(&self.uses).clone(),
            locked(&self.use_disputes).clone(),
        );
        Ok(Gathered::new(records, Damaged::default()))
    }

    fn tie_of(&self, key: &CallKey) -> Result<Lookup<ToolCallTie>, StoreError> {
        if self.unread_ties.contains(key) {
            return Ok(Lookup::Damaged(DamagedFile::new(
                format!("tool_call_ties/{}.json", key.call().as_str()),
                "cut short".to_owned(),
            )));
        }
        if locked(&self.tie_disputes)
            .iter()
            .any(|one| one.key() == key)
        {
            return Ok(Lookup::Disputed);
        }
        Ok(locked(&self.ties)
            .iter()
            .find(|one| one.key() == key)
            .map_or(Lookup::NotSeen, |tie| Lookup::Kept(tie.clone())))
    }

    fn put_work_tool_call(
        &self,
        call: &WorkToolCall,
        _adapter: &AdapterId,
    ) -> Result<PutOutcome<WorkToolCall>, StoreError> {
        Ok(put_record(
            &self.work_tool_calls,
            &self.work_tool_call_disputes,
            call,
            |one| one.call().clone(),
        ))
    }

    fn work_tool_call(&self, call: &ToolCallId) -> Result<Lookup<WorkToolCall>, StoreError> {
        if locked(&self.work_tool_call_disputes)
            .iter()
            .any(|one| one.call() == call)
        {
            return Ok(Lookup::Disputed);
        }
        Ok(locked(&self.work_tool_calls)
            .iter()
            .find(|one| one.call() == call)
            .map_or(Lookup::NotSeen, |kept| Lookup::Kept(kept.clone())))
    }
}

impl FakeRecordStore {
    /// This store, whose file of the tie of `key` cannot be read.
    pub(crate) fn with_unread_tie(self, key: CallKey) -> Self {
        let mut unread_ties = self.unread_ties;
        unread_ties.push(key);
        Self {
            unread_ties,
            ..self
        }
    }
}

impl RunStartStore for FakeRecordStore {
    fn put_run_start(
        &self,
        start: &RunStart,
        _adapter: &AdapterId,
    ) -> Result<PutOutcome<RunStart>, StoreError> {
        Ok(put_record(
            &self.starts,
            &self.start_disputes,
            start,
            RunStart::kept_key,
        ))
    }

    fn run_starts(&self) -> Result<Gathered<RunStarts>, StoreError> {
        let kept = Kept::new(
            locked(&self.starts)
                .iter()
                .map(|start| (start.kept_key(), start.by().clone())),
            locked(&self.start_disputes).iter().map(RunStart::kept_key),
        );
        Ok(Gathered::new(RunStarts::new(kept), Damaged::default()))
    }
}

impl InstructionStore for FakeRecordStore {
    fn put_instruction(
        &self,
        given: &CallInstruction,
        _adapter: &AdapterId,
    ) -> Result<PutOutcome<CallInstruction>, StoreError> {
        Ok(put_record(
            &self.instructions,
            &self.instruction_disputes,
            given,
            CallInstruction::kept_key,
        ))
    }

    fn call_instructions(&self) -> Result<Gathered<CallInstructions>, StoreError> {
        let kept = Kept::new(
            locked(&self.instructions)
                .iter()
                .map(|given| (given.kept_key(), given.answers().clone())),
            locked(&self.instruction_disputes)
                .iter()
                .map(CallInstruction::kept_key),
        );
        Ok(Gathered::new(
            CallInstructions::new(kept),
            Damaged::default(),
        ))
    }
}

/// The stores of what a ledger holds about work, all empty: what a use case
/// that reads the work facts under the unit `work` is given in a test.
#[derive(Default)]
pub(crate) struct NoWorkFacts {
    submissions: FakeSubmissionStore,
    work: FakeWorkStore,
    records: FakeRecordStore,
    placements: FakePlacementStore,
}

impl NoWorkFacts {
    /// These stores, empty but for the work marks of `work`.
    pub(crate) fn with_marks(work: FakeWorkStore) -> Self {
        Self {
            work,
            ..Self::default()
        }
    }

    /// These stores, empty but for the placements of `placements`.
    pub(crate) fn with_placements(placements: FakePlacementStore) -> Self {
        Self {
            placements,
            ..Self::default()
        }
    }

    /// The store of prompt submissions, for a test to keep a submission in.
    pub(crate) fn submission_store(&self) -> &FakeSubmissionStore {
        &self.submissions
    }

    /// The store of work marks and stamps, for a test to keep a stamp in.
    pub(crate) fn work_store(&self) -> &FakeWorkStore {
        &self.work
    }

    /// The store of the records of the route, for a test to keep a tie in.
    pub(crate) fn record_store(&self) -> &FakeRecordStore {
        &self.records
    }

    /// The ports over these stores.
    pub(crate) fn ports(&self) -> crate::app::work::WorkFactPorts<'_> {
        crate::app::work::WorkFactPorts {
            submissions: &self.submissions,
            work: &self.work,
            records: &self.records,
            starts: &self.records,
            instructions: &self.records,
            placements: &self.placements,
        }
    }
}

/// A store of work placements, of their senders' keys and of declarations over
/// lists. Its every read of the placements finds the files of `unread` it was
/// given, by the name of their subject's directory.
#[derive(Default)]
pub(crate) struct FakePlacementStore {
    placements: Mutex<Vec<KeptPlacement>>,
    keys: Mutex<Vec<SentKey>>,
    declarations: Mutex<Vec<WorkDeclaration>>,
    /// The placement files every read finds and cannot read.
    unread: Vec<(String, DamagedFile)>,
    /// The declaration files every read finds and cannot read.
    unread_declarations: Vec<DamagedFile>,
    /// Placements another sender writes between the check and the write: each
    /// is put in just before a put of a placement of its name (its subject and
    /// the placement it follows).
    racing: Mutex<Vec<KeptPlacement>>,
    /// Keys' files another sender writes between the check and the write: each
    /// is put in just before a put of a file of its key.
    racing_keys: Mutex<Vec<SentKey>>,
}

impl FakePlacementStore {
    /// This store, in which another sender writes `placements` and the keys'
    /// files `keys` after a send was checked: each is found under its name
    /// when the send's own file of that name is put.
    pub(crate) fn racing(self, placements: Vec<KeptPlacement>, keys: Vec<SentKey>) -> Self {
        Self {
            racing: Mutex::new(placements),
            racing_keys: Mutex::new(keys),
            ..self
        }
    }

    /// This store, whose every read of the declarations also finds the files of
    /// `unread`, which it cannot read.
    pub(crate) fn with_unread_declarations(self, unread: Vec<DamagedFile>) -> Self {
        Self {
            unread_declarations: unread,
            ..self
        }
    }

    /// A store that holds `kept`, and whose every read finds the placement
    /// files of `unread`, which it cannot read.
    pub(crate) fn holding(kept: Vec<KeptPlacement>, unread: Vec<(String, DamagedFile)>) -> Self {
        Self {
            placements: Mutex::new(kept),
            unread,
            ..Self::default()
        }
    }

    /// The placements kept, in the order they were first kept.
    pub(crate) fn placements_kept(&self) -> Vec<KeptPlacement> {
        locked(&self.placements).clone()
    }

    /// The keys' files kept, in the order they were first kept.
    pub(crate) fn keys_kept(&self) -> Vec<SentKey> {
        locked(&self.keys).clone()
    }
}

/// A store of work statements over a list. Its every read finds the files of
/// `unread` it was given, by the name of their work's directory.
#[derive(Default)]
pub(crate) struct FakeStatementStore {
    statements: Mutex<Vec<KeptWorkStatement>>,
    /// The statement files every read finds and cannot read.
    unread: Vec<(String, DamagedFile)>,
    /// Statements another writer puts between the check and the put: each is
    /// kept just before a put of a statement of its name.
    racing: Mutex<Vec<KeptWorkStatement>>,
}

impl FakeStatementStore {
    /// A store that holds `kept`, and whose every read finds the statement
    /// files of `unread`, which it cannot read.
    pub(crate) fn holding(
        kept: Vec<KeptWorkStatement>,
        unread: Vec<(String, DamagedFile)>,
    ) -> Self {
        Self {
            statements: Mutex::new(kept),
            unread,
            racing: Mutex::default(),
        }
    }

    /// This store, in which another writer puts `statements` after a
    /// statement was checked.
    pub(crate) fn racing(self, statements: Vec<KeptWorkStatement>) -> Self {
        Self {
            racing: Mutex::new(statements),
            ..self
        }
    }

    /// The statements kept, in the order they were first kept.
    pub(crate) fn statements_kept(&self) -> Vec<KeptWorkStatement> {
        locked(&self.statements).clone()
    }
}

impl StatementStore for FakeStatementStore {
    fn put_statement(
        &self,
        checked: &CheckedStatement,
        _adapter: &AdapterId,
    ) -> Result<PutOutcome<KeptWorkStatement>, StoreError> {
        let statement = checked.statement();
        let mut kept = locked(&self.statements);
        // Another writer's statement of the same name, put between the check
        // and this put.
        let mut racing = locked(&self.racing);
        if let Some(index) = racing.iter().position(|held| {
            held.statement().work() == statement.work()
                && held.statement().after() == statement.after()
        }) {
            kept.push(racing.remove(index));
        }
        drop(racing);
        if let Some(held) = kept.iter().find(|held| {
            held.statement().work() == statement.work()
                && held.statement().after() == statement.after()
        }) {
            return Ok(PutOutcome::Exists(held.clone()));
        }
        // A double holds a few statements; past 255 the keys would repeat.
        let number = u8::try_from(kept.len().saturating_add(1)).unwrap_or(u8::MAX);
        kept.push(KeptWorkStatement::new(
            StatementKey::from_sha256(&[number; 32]),
            statement.clone(),
        ));
        Ok(PutOutcome::Created)
    }

    fn statements(&self) -> Result<FoundStatements, StoreError> {
        Ok(FoundStatements {
            kept: locked(&self.statements).clone(),
            unread: self.unread.clone(),
        })
    }

    fn work_name(&self, work: &WorkId) -> String {
        format!("work-{}", work.as_str())
    }
}

impl PlacementStore for FakePlacementStore {
    fn put_placement(
        &self,
        placement: &CheckedPlacement,
        _adapter: &AdapterId,
    ) -> Result<PutOutcome<KeptPlacement>, StoreError> {
        let wanted = placement.placement();
        let mut kept = locked(&self.placements);
        let same_name = |held: &KeptPlacement| {
            held.placement().subject() == wanted.subject()
                && held.placement().after() == wanted.after()
        };
        let mut racing = locked(&self.racing);
        if let Some(at) = racing.iter().position(same_name) {
            kept.push(racing.remove(at));
        }
        drop(racing);
        if let Some(held) = kept.iter().find(|held| same_name(held)) {
            return Ok(PutOutcome::Exists(held.clone()));
        }
        // A double holds a few placements; past 255 the keys would repeat.
        let number = u8::try_from(kept.len().saturating_add(1)).unwrap_or(u8::MAX);
        kept.push(KeptPlacement::new(
            PlacementKey::from_sha256(&[number; 32]),
            wanted.clone(),
        ));
        Ok(PutOutcome::Created)
    }

    fn put_sent_key(
        &self,
        sent: &SentKey,
        _adapter: &AdapterId,
    ) -> Result<PutOutcome<SentKey>, StoreError> {
        let mut kept = locked(&self.keys);
        let mut racing = locked(&self.racing_keys);
        if let Some(at) = racing.iter().position(|held| held.key() == sent.key()) {
            kept.push(racing.remove(at));
        }
        drop(racing);
        match kept.iter().find(|held| held.key() == sent.key()) {
            Some(held) => Ok(PutOutcome::Exists(held.clone())),
            None => {
                kept.push(sent.clone());
                Ok(PutOutcome::Created)
            }
        }
    }

    fn sent_key(&self, key: &SendKey) -> Result<Option<SentKey>, StoreError> {
        Ok(locked(&self.keys)
            .iter()
            .find(|held| held.key() == key)
            .cloned())
    }

    fn placements(&self) -> Result<FoundPlacements, StoreError> {
        Ok(FoundPlacements {
            kept: locked(&self.placements).clone(),
            unread: self.unread.clone(),
        })
    }

    fn subject_name(&self, subject: &PlacementSubject) -> String {
        match subject {
            PlacementSubject::Prompt(prompt) => format!(
                "prompt-{}-{}",
                prompt.session().as_str(),
                prompt.prompt().as_str()
            ),
            PlacementSubject::Call(request) => format!("call-{}", request.as_str()),
            PlacementSubject::Commit(commit) => format!("commit-{}", commit.as_str()),
        }
    }

    fn put_declaration(
        &self,
        declaration: &CheckedDeclaration,
        _adapter: &AdapterId,
    ) -> Result<PutOutcome<WorkDeclaration>, StoreError> {
        let wanted = declaration.declaration();
        let mut kept = locked(&self.declarations);
        match kept.iter().find(|held| held.work() == wanted.work()) {
            Some(held) => Ok(PutOutcome::Exists(held.clone())),
            None => {
                kept.push(wanted.clone());
                Ok(PutOutcome::Created)
            }
        }
    }

    fn declarations(&self) -> Result<Found<WorkDeclaration>, StoreError> {
        let mut damaged = Damaged::default();
        for file in &self.unread_declarations {
            damaged.push(file.clone());
        }
        Ok(Found::new(locked(&self.declarations).clone(), damaged))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::domain::ids::{AgentId, PromptId, SessionId, ToolCallId};
    use crate::domain::instruction::Answers;
    use crate::domain::observation::{Parent, SeenPlace};
    use crate::domain::tie::{CarriedPrompt, Read, StartedBy, TiedCall, ToolUseRun};
    use crate::domain::work::MadeBy;

    fn adapter() -> AdapterId {
        AdapterId::new("fake", "1").expect("valid")
    }

    fn session() -> SessionId {
        SessionId::try_from("s1").expect("valid")
    }

    fn agent() -> AgentId {
        AgentId::try_from("a1").expect("valid")
    }

    #[test]
    fn the_record_store_keeps_the_first_and_a_dispute() {
        let store = FakeRecordStore::default();
        let key = CallKey::new(session(), ToolCallId::try_from("t1").expect("valid"));
        let tie = |prompt: &str| {
            ToolCallTie::new(
                key.clone(),
                SeenPlace::Main,
                TiedCall::SubagentStart,
                CarriedPrompt::Carried(PromptId::try_from(prompt).expect("valid")),
            )
        };
        assert_eq!(
            store.put_tie(&tie("p1"), &adapter()).expect("kept"),
            PutOutcome::Created
        );
        assert_eq!(
            store.put_tie(&tie("p1"), &adapter()).expect("kept"),
            PutOutcome::Exists(tie("p1"))
        );
        assert_eq!(
            store.put_tie(&tie("p2"), &adapter()).expect("kept"),
            PutOutcome::Disputed(tie("p1"))
        );
        let records = store.tool_call_records().expect("read");
        assert_eq!(records.value().tie(&key), Read::Disputed);

        let start = |tool: &str| {
            RunStart::new(
                session(),
                agent(),
                StartedBy::ToolCall {
                    tool_call: ToolCallId::try_from(tool).expect("valid"),
                    parent: Parent::Main,
                },
            )
        };
        store.put_run_start(&start("t1"), &adapter()).expect("kept");
        let starts = store.run_starts().expect("read");
        assert_eq!(
            starts.value().of(&session(), &agent()),
            Read::Kept(start("t1").by())
        );
        store.put_run_start(&start("t2"), &adapter()).expect("kept");
        let starts = store.run_starts().expect("read");
        assert_eq!(starts.value().of(&session(), &agent()), Read::Disputed);

        let request = RequestId::try_from("r1").expect("valid");
        let given = CallInstruction::new(session(), agent(), request.clone(), Answers::Opening);
        store.put_instruction(&given, &adapter()).expect("kept");
        let instructions = store.call_instructions().expect("read");
        assert_eq!(
            instructions.value().of(&session(), &agent(), &request),
            Read::Kept(&Answers::Opening)
        );

        let used = TranscriptToolUse::new(
            key.clone(),
            TiedCall::SubagentStart,
            ToolUseRun::Main {
                prompt: CarriedPrompt::NotCarried,
            },
        );
        store.put_tool_use(&used, &adapter()).expect("kept");
        let records = store.tool_call_records().expect("read");
        assert_eq!(
            records.value().transcript_use(&key, &SeenPlace::Main),
            Read::Kept(&used)
        );
    }

    #[test]
    fn the_placement_store_keeps_one_of_a_name_and_finds_its_unread_files() {
        use crate::domain::ids::WriterName;
        use crate::domain::placement::{Grounds, Placement, PlacementContent, PlacementSays};
        use crate::domain::work::WorkId;

        let subject = PlacementSubject::Call(RequestId::try_from("r1").expect("valid"));
        let content = PlacementContent::new(
            subject.clone(),
            PlacementSays::Work(WorkId::try_from("w1").expect("valid")),
            Grounds::Stated(None),
            WriterName::try_from("person").expect("valid"),
        );
        let placement = Placement::new(
            content.clone(),
            None,
            Some(SendKey::try_from("k1").expect("valid")),
            None,
            Timestamp::from_unix_nanos(1),
            None,
        );
        let unread = (
            "call-r2".to_owned(),
            DamagedFile::new("work_placements/x.json".to_owned(), "cut short".to_owned()),
        );
        let store = FakePlacementStore::holding(Vec::new(), vec![unread.clone()]);
        let checked = CheckedPlacement::unchecked(placement, None);
        assert_eq!(
            store.put_placement(&checked, &adapter()).expect("kept"),
            PutOutcome::Created
        );
        let kept = store.placements_kept();
        let first = kept.first().cloned().expect("one placement");
        assert_eq!(
            store.put_placement(&checked, &adapter()).expect("kept"),
            PutOutcome::Exists(first)
        );
        let found = store.placements().expect("read");
        assert_eq!(found.kept, kept);
        assert_eq!(found.unread, vec![unread]);
        assert_eq!(store.subject_name(&subject), "call-r1");

        let key = SendKey::try_from("k1").expect("valid");
        let sent = SentKey::new(key.clone(), content, None);
        assert_eq!(store.sent_key(&key).expect("read"), None);
        assert_eq!(
            store.put_sent_key(&sent, &adapter()).expect("kept"),
            PutOutcome::Created
        );
        assert_eq!(
            store.put_sent_key(&sent, &adapter()).expect("kept"),
            PutOutcome::Exists(sent.clone())
        );
        assert_eq!(store.sent_key(&key).expect("read"), Some(sent.clone()));
        assert_eq!(store.keys_kept(), vec![sent]);

        let declaration = WorkDeclaration::new(
            WorkId::try_from("w1").expect("valid"),
            None,
            Timestamp::from_unix_nanos(1),
            None,
        );
        let checked = CheckedDeclaration::unchecked(declaration.clone());
        assert_eq!(
            store.put_declaration(&checked, &adapter()).expect("kept"),
            PutOutcome::Created
        );
        assert_eq!(
            store.put_declaration(&checked, &adapter()).expect("kept"),
            PutOutcome::Exists(declaration.clone())
        );
        assert_eq!(store.declarations().expect("read").items(), [declaration]);
    }

    #[test]
    fn the_statement_store_keeps_one_statement_per_name_and_finds_its_unread_files() {
        use crate::domain::work::WorkStated;

        let work = WorkId::try_from("w1").expect("valid");
        let unread = (
            "work-w2".to_owned(),
            DamagedFile::new("work_statements/v1/x.json".to_owned(), "broken".to_owned()),
        );
        let store = FakeStatementStore::holding(Vec::new(), vec![unread.clone()]);
        let first = WorkStatement::new(
            work.clone(),
            WorkStated::Done,
            None,
            Timestamp::from_unix_nanos(1),
            MadeBy::Command { made_in: None },
        );
        assert_eq!(
            store
                .put_statement(&CheckedStatement::unchecked(first.clone()), &adapter())
                .expect("kept"),
            PutOutcome::Created
        );
        let again = WorkStatement::new(
            work.clone(),
            WorkStated::Dropped,
            None,
            Timestamp::from_unix_nanos(2),
            MadeBy::Command { made_in: None },
        );
        match store
            .put_statement(&CheckedStatement::unchecked(again), &adapter())
            .expect("kept")
        {
            PutOutcome::Exists(held) => assert_eq!(held.statement(), &first),
            other => panic!("expected the one kept, got {other:?}"),
        }
        assert_eq!(store.statements_kept().len(), 1);
        let found = store.statements().expect("read");
        assert_eq!(found.kept, store.statements_kept());
        assert_eq!(found.unread, [unread]);
        assert_eq!(store.work_name(&work), "work-w1");
    }
}
