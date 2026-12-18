//! The ports of the ledger: what the use cases need from the outside world.
//!
//! The use cases in [`super::ingest`], [`super::import`], [`super::calls`] and
//! [`super::hook`] decide with the domain and reach the world only through the
//! traits declared here, so that the same code runs over files, over a test
//! double or over a database later (ADR-38). The implementations live in
//! [`crate::infra`]. The ports of the hooks before and after a tool call, and
//! the values their reader hands over, are in [`hook`].
//!
//! ```text
//!   import ──read────────> TranscriptSource  facts, unreadable inputs, ignored lines
//!     │   ──record───────> UnreadableLog     keeps an unreadable input, without its bytes
//!     └   ──ingest───┐
//!   receive ──record─> UnreadableLog     (its EventBatch is made by an adapter)
//!     └   ──ingest───┤
//!                    v
//!   ingest ──put──────────> FactStore      keeps observations, one per key
//!     │   ──record───────> DifferingLog    keeps a differing observation, apart
//!     │   ──next─────────> IdSource        the id an observation is given
//!     └   ──now──────────> Clock           when it was received
//!
//!   calls  ──all─────────> FactStore       every observation, whatever the session
//!          ──received────> DifferingLog    every observation set apart, whole
//!          ──kind_of─────> KindReader      the kind the event of a fact says
//!          ──source──────> KindReader      what the kinds were read with
//!
//!   hook   ──open────────> Repositories    the repository a hook ran in (module hook)
//!          ──marks, now, candidates, tail──> Repository
//!          ──put_mark────> MarkStore       keeps the mark before a tool call
//!          ──put_sighting> SightingStore   keeps the sighting after it
//!          ──record──────> UnreadableLog   keeps a hook input that cannot be read
//!
//!   correct ──put_correction──> CorrectionStore   keeps a correction, once per commit and
//!           ──corrections─────>                   the correction it follows; reads them all
//!
//!   label   ──put_label───────> LabelStore        keeps a label, once per session and
//!           ──labels──────────>                   the label it follows; reads them all
//!   prompts ──put_submission──> SubmissionStore   keeps a prompt submission, once per
//!           ──submissions─────>                   session and prompt id; reads them all
//!   classes ──agent_name──────> TraitReader       the agent's name a fact says
//!   work say ──put_statement──> StatementStore    keeps a work statement, once per work
//!            ──statements─────>                   and the statement it follows (module
//!                                                 statement); reads them all
//! ```
//!
//! Invariants:
//!
//! - A [`FactStore`] never compares facts; [`FactStore::put`] says where
//!   sameness is decided.
//! - What is known about a receipt but is not part of the fact (when it was
//!   received, which adapter read it) travels in an [`Envelope`], beside the
//!   observation and never inside it.
//! - A differing observation is kept whole, apart from the facts, with the id of
//!   the observation it differs from and the fields in which it differs
//!   (ADR-40).
//! - A stored file that cannot be read back is reported, never skipped silently:
//!   a read returns it beside what it read, as a
//!   [`DamagedFile`](crate::domain::uncounted::DamagedFile) in a [`Found`], and
//!   goes on. It costs the fact it held, and every report shows the count beside
//!   the unreadable inputs (REQ-31, ADR-85). A stray entry the layout does not
//!   allow is still an error.
//! - An input that cannot be read as a fact is kept as a record of its digest,
//!   its size, why it was refused, when, and the session it belonged to when the
//!   source could tell it, and never as its bytes (ADR-42, ADR-84). The same
//!   input is one record. The same difference of a fact received again is one
//!   record of the [`DifferingLog`] too ([`RecordOutcome`], ADR-85).
//! - A source that finds a last piece of a file with no line break after it, or
//!   a file that is gone, skips it and says so in [`Skipped`]; neither is an
//!   unreadable input (ADR-84).
//! - A [`TranscriptSource`] chooses nothing: it reports every fact it reads, and
//!   whether a fact is the same as a stored one is decided where it is ingested.
//!   An [`EventBatch`] is made by an adapter in the same way: it holds every
//!   fact read, and sameness is decided at the intake.
//! - A batch accounts for every record it was made from: each gave a fact, was
//!   counted in [`IgnoredEvents`], or is an [`UnreadableInput`].
//! - A [`CorrectionStore`] never compares: it returns the correction it finds
//!   under the name of the one it is given, and the use case compares
//!   ([`crate::domain::link::correction::AdmittedCorrection::against`]). It does
//!   not say whether the corrections make one chain either: that is
//!   [`crate::domain::link::correction::Corrections::new`]'s.
//! - A [`KindReader`] reads the kind of a call from the fact its event already
//!   keeps, when the ledger is read, so that a corrected list of kinds applies
//!   to a ledger already written, and says which list it read with
//!   ([`KindSource`]).
//!
//! # Errors
//!
//! - [`StoreError::Io`]: the operating system refused a step; `context` says
//!   which step on which kind of file and `source` says why. Fix the cause it
//!   names (permissions, a full disk, a directory that is not writable) and
//!   run again; what was stored before the failure stays.
//! - [`StoreError::Unreadable`]: a stored file cannot be read back; the remedy
//!   is on the variant.
//! - [`StoreError::NotALedger`]: a command that only reads was given a directory
//!   that is not a ledger; it is as it was. Name a ledger's directory.
//! - [`StoreError::NewerLedger`]: the ledger says it is of a later version of
//!   the format than this build reads. Use the build that wrote it, or a later
//!   one.
//! - [`StoreError::NoFirst`]: the caller set a mark or a sighting apart for a
//!   key or an identity that holds no first one, and nothing was written. The
//!   caller is wrong, not a file: it calls `set_mark_apart` and
//!   `set_sighting_apart` only after a put returned the first one. Fix the
//!   caller.
//! - [`ClockError::BeforeEpoch`]: the system clock reads a time before 1970.
//!   Set the clock.
//! - [`ClockError::OutOfRange`]: the system clock reads a time that a 64-bit
//!   count of nanoseconds cannot hold. Set the clock.
//! - [`AdapterIdError`]: the adapter's name or version is empty, too long or has
//!   a control character; the adapter should pass a short plain text.
//! - [`InputDigestError`]: a digest is not 64 lowercase hexadecimal characters;
//!   the adapter should pass the hexadecimal text of a SHA-256.
//! - [`SourceError::Io`]: the operating system refused a step of reading the
//!   source; `context` says which and `source` why. Fix the cause (permissions,
//!   a file removed during the read) and run again.
//! - [`SourceError::NotATranscript`]: the path given is not something the
//!   adapter reads; the reason says what it is, and the adapter's own
//!   documentation says what it takes.

pub mod hook;
pub mod outcome;
pub mod placement;
pub mod statement;
pub mod tie;
pub mod work;

use crate::domain::classify::AgentName;
use crate::domain::ids::{IdError, ObservationId, SessionId};
use crate::domain::instruction::CallInstruction;
use crate::domain::kind::EventKind;
use crate::domain::label::{AdmittedLabel, KeptLabel, LabelKey};
use crate::domain::link::correction::{AdmittedCorrection, CorrectionKey, KeptCorrection};
use crate::domain::nonempty::NonEmpty;
use crate::domain::observation::{Fact, FactField, Observation};
use crate::domain::prompt::PromptSubmission;
use crate::domain::tie::{RunStart, TranscriptToolUse};
use crate::domain::time::Timestamp;
use crate::domain::uncounted::{Damaged, UnreadableCounts};

/// One value made of every file of a kind of the ledger (the records of the kind
/// by their key, and the keys disputed), and the files that could not be read.
///
/// It is [`Found`] for a kind whose files are read into one value rather than a
/// list: a damaged file costs the record it held, and is beside the value.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Gathered<T> {
    value: T,
    damaged: Damaged,
}

impl<T> Gathered<T> {
    /// What was read, and the files that could not be.
    pub fn new(value: T, damaged: Damaged) -> Self {
        Self { value, damaged }
    }

    /// What was read.
    pub fn value(&self) -> &T {
        &self.value
    }

    /// The files that could not be read.
    pub fn damaged(&self) -> &Damaged {
        &self.damaged
    }

    /// What was read and the damaged files, apart.
    pub fn into_parts(self) -> (T, Damaged) {
        (self.value, self.damaged)
    }
}

/// What a read of the ledger found, and the files it could not read.
///
/// A file of the ledger that cannot be read back costs the fact it held and does
/// not stop the read: it is a [`DamagedFile`](crate::domain::uncounted::DamagedFile)
/// in `damaged`, counted and reported beside the figures as an unreadable input
/// is (REQ-31, ADR-85).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Found<T> {
    items: Vec<T>,
    damaged: Damaged,
}

impl<T> Found<T> {
    /// What was read, and the files that could not be.
    pub fn new(items: Vec<T>, damaged: Damaged) -> Self {
        Self { items, damaged }
    }

    /// What was read, with no file damaged.
    pub fn intact(items: Vec<T>) -> Self {
        Self {
            items,
            damaged: Damaged::default(),
        }
    }

    /// What was read.
    pub fn items(&self) -> &[T] {
        &self.items
    }

    /// The files that could not be read.
    pub fn damaged(&self) -> &Damaged {
        &self.damaged
    }

    /// What was read and the damaged files, apart.
    pub fn into_parts(self) -> (Vec<T>, Damaged) {
        (self.items, self.damaged)
    }
}

/// The range of the ledger a read covers.
///
/// It is chosen after the calls are put together, by the session of each call,
/// and never by the session of each observation (ADR-57): a store or a log
/// does not know it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Scope {
    /// Everything the ledger holds.
    All,
    /// The calls of one session.
    Session(SessionId),
}

/// The provider and its version that a list of kinds was measured with, as
/// text.
///
/// It is told by the adapter that holds the list and is output as it is, so
/// that a figure that rests on the list says what it was measured with
/// (REQ-27). It follows the rules every id text follows.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProviderVersion(String);

impl ProviderVersion {
    /// Checks the text by the rules every id text follows and keeps it.
    pub fn new(text: &str) -> Result<Self, AdapterIdError> {
        crate::domain::ids::validate(text).map_err(AdapterIdError::Version)?;
        Ok(Self(text.to_owned()))
    }

    /// The text, as given.
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

/// What a reading of the kinds of calls rests on: the adapter that read them,
/// in its version, and the version of the provider its list of kinds was
/// measured with (REQ-27).
///
/// It is not part of any call. The kind of a call is read from what the ledger
/// keeps whenever the ledger is read, so which list was used is told beside the
/// calls ([`crate::app::calls::ReadCalls`]).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct KindSource {
    adapter: AdapterId,
    measured_with: ProviderVersion,
}

impl KindSource {
    /// A list read by `adapter` that was measured with `measured_with`.
    pub fn new(adapter: AdapterId, measured_with: ProviderVersion) -> Self {
        Self {
            adapter,
            measured_with,
        }
    }

    /// The adapter that reads the kinds, and its version.
    pub fn adapter(&self) -> &AdapterId {
        &self.adapter
    }

    /// The provider's version the list was measured with.
    pub fn measured_with(&self) -> &ProviderVersion {
        &self.measured_with
    }
}

/// The reader of the kind of a call from the fact of its event: an adapter, the
/// one place a provider's words for a kind are known (ADR-55).
pub trait KindReader {
    /// The kind the event of `fact` says.
    ///
    /// It is asked of the facts of events only, and reads what the fact already
    /// keeps; it chooses nothing a ledger holds.
    fn kind_of(&self, fact: &Fact) -> EventKind;

    /// What the readings of this reader rest on.
    fn source(&self) -> &KindSource;
}

/// Why a text is not an adapter's name or version.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum AdapterIdError {
    /// The name is not a valid id text.
    #[error("the adapter's name is not valid: {0}")]
    Name(IdError),
    /// The version is not a valid id text.
    #[error("the adapter's version is not valid: {0}")]
    Version(IdError),
}

/// Which adapter, in which version, read a fact.
///
/// It is kept with every stored observation so that a later reader can tell
/// what produced it, and it is not part of the fact: reading the same claim
/// with another version of an adapter yields the same fact (ADR-38).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AdapterId {
    name: String,
    version: String,
}

impl AdapterId {
    /// Checks the two texts by the rules every id text follows (not empty,
    /// within the length limit, no control character) and keeps them.
    pub fn new(name: &str, version: &str) -> Result<Self, AdapterIdError> {
        crate::domain::ids::validate(name).map_err(AdapterIdError::Name)?;
        crate::domain::ids::validate(version).map_err(AdapterIdError::Version)?;
        Ok(Self {
            name: name.to_owned(),
            version: version.to_owned(),
        })
    }

    /// The adapter's name, as given.
    pub fn name(&self) -> &str {
        &self.name
    }

    /// The adapter's version, as given.
    pub fn version(&self) -> &str {
        &self.version
    }
}

/// What is known about the receipt of a fact and is not part of it.
///
/// It is kept beside the observation so that comparing two facts never sees it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Envelope {
    received_at: Timestamp,
    adapter: AdapterId,
}

impl Envelope {
    /// Pairs the time of receipt with the adapter that read the fact.
    pub fn new(received_at: Timestamp, adapter: AdapterId) -> Self {
        Self {
            received_at,
            adapter,
        }
    }

    /// When the fact was received.
    pub fn received_at(&self) -> Timestamp {
        self.received_at
    }

    /// The adapter that read the fact.
    pub fn adapter(&self) -> &AdapterId {
        &self.adapter
    }
}

/// What a put found under the key of the value: [`FactStore::put`] of an
/// observation, and the puts of a mark and of a sighting in [`hook`], and of a
/// correction ([`CorrectionStore::put_correction`]).
///
/// For every store but those of [`tie`] it is the store's answer and never a
/// comparison: `Exists` says only that the key is taken. The stores of [`tie`]
/// keep a record no use case compares, so they tell `Exists` (the value there
/// equals the given one, by the value's own equality) from `Disputed`. For the
/// others, whether what is there is the same is the domain's
/// ([`Comparison`](crate::domain::compare::Comparison), or a record's `against`),
/// and what a use case makes of both is the use case's
/// ([`Receipt`](crate::app::hook::Receipt),
/// [`KeepOutcome`](crate::app::kept::KeepOutcome), the counts of
/// [`ingest`](crate::app::ingest::ingest)).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PutOutcome<T = Observation> {
    /// The key was free and the value is stored.
    Created,
    /// The key was taken; this is the value stored under it, and the given one
    /// was not stored.
    Exists(T),
    /// The key was taken by a value that is not the given one; this is the value
    /// stored under it, it stays, and the given one was kept apart as a dispute
    /// of the key. Only the stores of [`tie`] answer it: a key with a dispute is
    /// read as disputed ([`Read::Disputed`](crate::domain::tie::Read::Disputed)).
    Disputed(T),
}

/// Why a store or a log could not do what it was asked.
#[derive(Debug, thiserror::Error)]
pub enum StoreError {
    /// The operating system refused a step.
    #[error("{context}")]
    Io {
        /// Which step on which kind of file failed.
        context: String,
        /// Why the operating system refused.
        #[source]
        source: std::io::Error,
    },
    /// A stored file cannot be read back as a valid value, or a stored entry is
    /// not one the layout allows.
    ///
    /// `location` names it and `reason` says what is wrong: it is cut short, is
    /// not valid JSON, has a version this build does not know, does not map to
    /// valid values, is under the wrong name, or is a stray entry. It is
    /// reported, never skipped, because a figure that silently left out a fact
    /// would be wrong without saying so. tokenprobe never rewrites the file:
    /// restore it from a backup, or move it out of the ledger directory (the
    /// observation it held is then missing from the ledger), and run again.
    #[error("{location} cannot be read: {reason}")]
    Unreadable {
        /// Which file it is.
        location: String,
        /// What is wrong with it.
        reason: String,
    },
    /// The directory is not a ledger: it holds no `ledger.json` (ADR-85).
    ///
    /// `location` names the directory. A command that reads lays out nothing, so
    /// the directory is as it was. Name the directory of a ledger, or make one
    /// with a command that writes (an import).
    #[error("{location} is not a ledger: it has no ledger.json")]
    NotALedger {
        /// The directory.
        location: String,
    },
    /// The ledger was written in a later version of the format than this build
    /// reads (ADR-85).
    ///
    /// `location` names the file that says so. Nothing was read or written: a
    /// ledger read short would give a figure that leaves out what this build
    /// cannot see. Use the build that wrote it, or a later one.
    #[error("{location} says the ledger is of version {found}; this build reads version {known}")]
    NewerLedger {
        /// The file that names the version.
        location: String,
        /// The version it names.
        found: u64,
        /// The version this build reads.
        known: u64,
    },
    /// A mark or a sighting was set apart for a key or an identity under which
    /// nothing is stored, so there is no first one to set it apart from.
    ///
    /// `location` names where the first one would be. Nothing was written. It is
    /// a fault of the caller, not of a file: a later value is handed over only
    /// after a put found the first one. Fix the caller.
    #[error("{location} holds no first value to set a later one apart from")]
    NoFirst {
        /// Where the first value of the key or the identity would be.
        location: String,
    },
}

/// Why the time of receipt cannot be read.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum ClockError {
    /// The clock reads a time before the Unix epoch.
    #[error("the system clock reads a time before 1970")]
    BeforeEpoch,
    /// The clock reads a time too far from the epoch to count in nanoseconds
    /// in 64 bits.
    #[error("the system clock reads a time that does not fit in 64 bits of nanoseconds")]
    OutOfRange,
}

/// The keeper of observations: one per key, written once and never changed
/// (ADR-38, ADR-40).
pub trait FactStore {
    /// Stores `observation` when no observation has its key.
    ///
    /// Whether a fact received again is the same as the stored one is decided
    /// by [`crate::domain::observation::Fact::compare`] and by nothing else:
    /// never by the store, never by `==`, never by a digest of the key
    /// (REQ-2, ADR-38). So the store does not compare: when the key is taken it
    /// returns the stored observation and leaves it as it is, and the caller
    /// compares. The id and the time of receipt are not part of a fact, so the
    /// same claim received again, later and under a new id, is the same.
    fn put(&self, observation: &Observation, envelope: &Envelope)
    -> Result<PutOutcome, StoreError>;

    /// Every observation, whatever its session, in the order of their keys'
    /// canonical text, and the files that could not be read.
    ///
    /// A range is not the store's to choose: it is chosen after the calls are
    /// put together (ADR-57). A file that cannot be read costs the observation it
    /// held and is reported beside the others (ADR-85).
    fn all(&self) -> Result<Found<Observation>, StoreError>;
}

/// What recording a differing observation found.
///
/// It is the answer of a port, not a comparison: a record is named by the digest
/// of the fact received, so a name already taken is the same record and nothing
/// is compared (ADR-85, ADR-98). It is not [`PutOutcome`]: a key taken there holds a value
/// that may say otherwise, which is why `Exists` carries it and this carries
/// nothing. It is not [`Kept`](crate::app::kept::Kept): `Already` follows a
/// judgement of the domain, and this follows the name alone (ADR-94).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RecordOutcome {
    /// The difference was not kept yet, and is now.
    New,
    /// The same difference was kept before: nothing was written.
    AlreadyThere,
}

/// The keeper of differing observations: received for a key that was taken, by
/// a fact that is not the same, and set aside whole (ADR-40, ADR-43).
pub trait DifferingLog {
    /// Keeps `received`, which differs from the stored observation `stored` in
    /// `fields`.
    ///
    /// A difference is named by what it says (the fact received), not by the
    /// receipt, so the same difference received again, under a new id and at
    /// another time, is [`RecordOutcome::AlreadyThere`] and keeps one record
    /// (ADR-85, ADR-98).
    fn record(
        &self,
        received: &Observation,
        envelope: &Envelope,
        stored: ObservationId,
        fields: &NonEmpty<FactField>,
    ) -> Result<RecordOutcome, StoreError>;

    /// Every observation that was recorded, whole, in no particular order, and
    /// the files that could not be read.
    ///
    /// The same difference is kept once, but two facts that differ from the
    /// stored one in different ways are two records, and each is returned:
    /// telling whether they are the same is the call builder's, by
    /// [`crate::domain::observation::Fact::compare`]. It does not depend on a
    /// scope: a differing observation can differ in the session itself (a copy
    /// does), and what a call says must not depend on which range is asked for.
    fn received(&self) -> Result<Found<Observation>, StoreError>;
}

/// The keeper of corrections of links: one under each name, written once and
/// never changed (ADR-38, ADR-78).
///
/// A correction is named by its commit and the correction it follows, so only
/// one correction can follow another. It never compares: the use case does, with
/// [`AdmittedCorrection::against`].
pub trait CorrectionStore {
    /// Keeps `correction` under the name of its commit and the correction it
    /// follows; when the name is taken, returns the one kept there and leaves it
    /// as it is.
    fn put_correction(
        &self,
        correction: &AdmittedCorrection,
        adapter: &AdapterId,
    ) -> Result<PutOutcome<KeptCorrection>, StoreError>;

    /// Every correction kept, each with its key and checked to be under the name
    /// that its commit and the correction it follows give, and the files that
    /// could not be read. Whether they make one chain for each commit is not the
    /// store's to say
    /// ([`Corrections::new`](crate::domain::link::correction::Corrections::new)).
    fn corrections(&self) -> Result<Found<KeptCorrection>, StoreError>;

    /// Where the correction named `key` is kept, as a damaged file of
    /// [`CorrectionStore::corrections`] names it, whether or not it is there.
    fn correction_location(&self, key: &CorrectionKey) -> String;
}

/// The keeper of session labels: one per session and the label it follows,
/// written once and never changed (ADR-38, ADR-78).
///
/// It never compares: the use case does, with [`AdmittedLabel::against`].
pub trait LabelStore {
    /// Keeps `label` under the name of its session and the label it follows;
    /// when the name is taken, returns the one kept there and leaves it as it is.
    fn put_label(
        &self,
        label: &AdmittedLabel,
        adapter: &AdapterId,
    ) -> Result<PutOutcome<KeptLabel>, StoreError>;

    /// Every label kept, each with its key and checked to be under the name its
    /// session and the label it follows give, and the files that could not be
    /// read. Whether they make one chain for each session is not the store's to
    /// say ([`Labels::new`](crate::domain::label::Labels::new)).
    fn labels(&self) -> Result<Found<KeptLabel>, StoreError>;

    /// Where the label named `key` is kept, as a damaged file of
    /// [`LabelStore::labels`] names it, whether or not it is there.
    fn label_location(&self, key: &LabelKey) -> String;
}

/// The keeper of prompt submissions: one per session and prompt id, written once
/// and never changed (ADR-38, ADR-101).
///
/// It never compares: the use case does, with [`PromptSubmission::compare`].
pub trait SubmissionStore {
    /// Keeps `submission` under the name of its session and its prompt id; when
    /// the name is taken, returns the one kept there and leaves it as it is.
    ///
    /// It compares nothing (ADR-38). The first submission a ledger keeps raises
    /// the ledger's format before the file is made; when that cannot be done
    /// nothing is written, and the error says so.
    fn put_submission(
        &self,
        submission: &PromptSubmission,
        adapter: &AdapterId,
    ) -> Result<PutOutcome<PromptSubmission>, StoreError>;

    /// Every submission kept, each checked to be under the name its session and
    /// prompt id give, and the files that could not be read.
    fn submissions(&self) -> Result<Found<PromptSubmission>, StoreError>;
}

/// The reader of what a fact says of the agent that made it: an adapter, the one
/// place a provider's words for an agent's type are known (ADR-27).
pub trait TraitReader {
    /// The name of the agent `fact` says made its call, or none when it says
    /// none or gives one name to every agent alike.
    fn agent_name(&self, fact: &Fact) -> Option<AgentName>;
}

/// The maker of the id an observation is given when it is received.
///
/// The domain never makes an id (see [`ObservationId`]); this is where one comes from.
pub trait IdSource {
    /// A new id, different from every id given before.
    fn next(&self) -> ObservationId;
}

/// The reader of the time, so that the use cases never read it themselves.
pub trait Clock {
    /// The current time.
    fn now(&self) -> Result<Timestamp, ClockError>;
}

/// Why a text is not the digest of an input.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum InputDigestError {
    /// The text is not 64 characters long.
    #[error("a digest is 64 characters long")]
    WrongLength,
    /// The text has a character that is not a lowercase hexadecimal digit.
    #[error("a digest has only the characters 0-9 and a-f")]
    NotLowercaseHex,
}

/// The digest of the bytes of an input: their SHA-256, as 64 lowercase
/// hexadecimal characters.
///
/// The ledger names the record of an unreadable input by it (ADR-42). The
/// adapter that holds the bytes hashes them and hands over the 32 bytes of the
/// hash ([`InputDigest::from_sha256`]); a text is only checked for its form
/// ([`InputDigest::from_hex`]).
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct InputDigest(String);

impl InputDigest {
    /// The digest of the 32 bytes of a SHA-256 hash, written in lowercase
    /// hexadecimal. It cannot fail: any 32 bytes have such a text.
    pub fn from_sha256(hash: &[u8; 32]) -> Self {
        Self(crate::domain::hex::lower_hex(hash))
    }

    /// Checks that `text` is 64 lowercase hexadecimal characters and keeps it.
    pub fn from_hex(text: &str) -> Result<Self, InputDigestError> {
        if text.len() != 64 {
            return Err(InputDigestError::WrongLength);
        }
        if !text
            .bytes()
            .all(|byte| matches!(byte, b'0'..=b'9' | b'a'..=b'f'))
        {
            return Err(InputDigestError::NotLowercaseHex);
        }
        Ok(Self(text.to_owned()))
    }

    /// The digest as text.
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

/// An input that could not be read as a fact, as the ledger keeps it: what it
/// was and why it was refused, never its bytes (ADR-42).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UnreadableInput {
    digest: InputDigest,
    size: u64,
    reason: String,
    session: Option<SessionId>,
}

impl UnreadableInput {
    /// An input of `size` bytes with `digest`, refused for `reason`, whose
    /// session is not told.
    ///
    /// `reason` says what was wrong with the input and never quotes it.
    pub fn new(digest: InputDigest, size: u64, reason: String) -> Self {
        Self {
            digest,
            size,
            reason,
            session: None,
        }
    }

    /// The same input, said to belong to `session`.
    ///
    /// It is said only when the source can tell it: the session of the file a
    /// transcript line was read from, or a session id that could be read from the
    /// bytes of a hook input or an event despite the failure (ADR-84).
    #[must_use]
    pub fn in_session(mut self, session: SessionId) -> Self {
        self.session = Some(session);
        self
    }

    /// The session the input belongs to, when the source could tell it.
    pub fn session(&self) -> Option<&SessionId> {
        self.session.as_ref()
    }

    /// The digest of the input's bytes.
    pub fn digest(&self) -> &InputDigest {
        &self.digest
    }

    /// The size of the input in bytes.
    pub fn size(&self) -> u64 {
        self.size
    }

    /// Why the input could not be read.
    pub fn reason(&self) -> &str {
        &self.reason
    }
}

/// The keeper of unreadable inputs: a record of each, without its bytes
/// (ADR-42), so that what could not be counted is reported and not dropped
/// (REQ-31).
pub trait UnreadableLog {
    /// Keeps the record of `input`. The same input (the same digest) recorded
    /// again keeps one record, the first.
    fn record(&self, input: &UnreadableInput, envelope: &Envelope) -> Result<(), StoreError>;

    /// How many records the log holds, by the session each belongs to and with
    /// none (ADR-84).
    ///
    /// A record that cannot be read back is counted as a record of no session
    /// that can be told: it stands for an input that could not be read, and which
    /// session it was of is lost with it.
    fn count(&self) -> Result<UnreadableCounts, StoreError>;
}

/// What a source skipped, for it is not whole yet or is not there, and counted
/// apart so that nothing is dropped unseen (ADR-84).
///
/// None of it is an [`UnreadableInput`]: a later import reads what an
/// incomplete line will be, and a file that is gone has nothing to read.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Skipped {
    incomplete_lines: u64,
    files_gone: u64,
}

impl Skipped {
    /// Counts `incomplete_lines` and `files_gone`.
    pub fn new(incomplete_lines: u64, files_gone: u64) -> Self {
        Self {
            incomplete_lines,
            files_gone,
        }
    }

    /// Last pieces of a file with no line break after them: the source of the
    /// file is writing them still, and they are read whole by a later import.
    pub fn incomplete_lines(&self) -> u64 {
        self.incomplete_lines
    }

    /// Files that were listed and were gone when they were read.
    pub fn files_gone(&self) -> u64 {
        self.files_gone
    }
}

/// How many lines a source read yielded no fact of their own, by why.
///
/// A line that is not about a call, or only repeats what an earlier line of the
/// same call said, is not unreadable: it was read and holds nothing more to
/// count. It is counted here so that nothing is dropped unseen. Together with
/// the facts and the unreadable inputs of a batch, the counts account for every
/// line the source read: `lines read = facts + other kinds + without call key +
/// error responses + repeated + unreadable inputs`.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct IgnoredLines {
    other_kinds: u64,
    without_call_key: u64,
    error_responses: u64,
    repeated: u64,
}

impl IgnoredLines {
    /// Counts `other_kinds`, `without_call_key`, `error_responses` and
    /// `repeated`.
    pub fn new(
        other_kinds: u64,
        without_call_key: u64,
        error_responses: u64,
        repeated: u64,
    ) -> Self {
        Self {
            other_kinds,
            without_call_key,
            error_responses,
            repeated,
        }
    }

    /// Lines whose kind carries no call.
    pub fn other_kinds(&self) -> u64 {
        self.other_kinds
    }

    /// Lines of the kind that carries calls, but without what identifies a call.
    pub fn without_call_key(&self) -> u64 {
        self.without_call_key
    }

    /// Response lines the source states answer a request that failed and used
    /// no tokens: not calls (ADR-58).
    pub fn error_responses(&self) -> u64 {
        self.error_responses
    }

    /// Lines that only repeat what an earlier line of the same call already
    /// gave, and so yield no fact of their own.
    pub fn repeated(&self) -> u64 {
        self.repeated
    }
}

/// The records a [`TranscriptSource`] read beside the facts, which place the
/// calls of a subagent's run (ADR-109): the starts of runs, the lines of tool
/// calls, and the instructions the calls of a subagent's run answer.
///
/// They are not facts of calls: they are kept by their own stores, written
/// once under their keys, and they count no line of their own (a line that
/// gives one is counted as the call line or the line of another kind it is).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct TranscriptRecords {
    run_starts: Vec<RunStart>,
    tool_uses: Vec<TranscriptToolUse>,
    instructions: Vec<CallInstruction>,
}

impl TranscriptRecords {
    /// The starts, the tool uses and the instructions read, each in the order
    /// read.
    pub fn new(
        run_starts: Vec<RunStart>,
        tool_uses: Vec<TranscriptToolUse>,
        instructions: Vec<CallInstruction>,
    ) -> Self {
        Self {
            run_starts,
            tool_uses,
            instructions,
        }
    }

    /// The starts of subagents' runs, from their transcripts' metadata.
    pub fn run_starts(&self) -> &[RunStart] {
        &self.run_starts
    }

    /// The lines of tool calls of the tools whose calls are tied.
    pub fn tool_uses(&self) -> &[TranscriptToolUse] {
        &self.tool_uses
    }

    /// The instructions the calls of subagents' runs answer.
    pub fn instructions(&self) -> &[CallInstruction] {
        &self.instructions
    }
}

/// Everything a [`TranscriptSource`] read.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TranscriptBatch {
    facts: Vec<Fact>,
    unreadable: Vec<UnreadableInput>,
    ignored: IgnoredLines,
    skipped: Skipped,
    records: TranscriptRecords,
}

impl TranscriptBatch {
    /// A batch of the facts read, the inputs that could not be read and the
    /// lines that were about no call, with nothing skipped and no records.
    pub fn new(facts: Vec<Fact>, unreadable: Vec<UnreadableInput>, ignored: IgnoredLines) -> Self {
        Self {
            facts,
            unreadable,
            ignored,
            skipped: Skipped::default(),
            records: TranscriptRecords::default(),
        }
    }

    /// The same batch, with the records read beside the facts.
    #[must_use]
    pub fn with_records(mut self, records: TranscriptRecords) -> Self {
        self.records = records;
        self
    }

    /// The records read beside the facts.
    pub fn records(&self) -> &TranscriptRecords {
        &self.records
    }

    /// Takes the records out of the batch, leaving none in it.
    pub fn take_records(&mut self) -> TranscriptRecords {
        std::mem::take(&mut self.records)
    }

    /// The same batch, with what the source skipped.
    #[must_use]
    pub fn with_skipped(mut self, skipped: Skipped) -> Self {
        self.skipped = skipped;
        self
    }

    /// What the source skipped.
    pub fn skipped(&self) -> Skipped {
        self.skipped
    }

    /// The facts read, in the order they were read.
    pub fn facts(&self) -> &[Fact] {
        &self.facts
    }

    /// The inputs that could not be read, in the order they were met.
    pub fn unreadable(&self) -> &[UnreadableInput] {
        &self.unreadable
    }

    /// The lines that were about no call.
    pub fn ignored(&self) -> IgnoredLines {
        self.ignored
    }

    /// The facts, the unreadable inputs and the ignored lines, apart.
    pub fn into_parts(self) -> (Vec<Fact>, Vec<UnreadableInput>, IgnoredLines) {
        (self.facts, self.unreadable, self.ignored)
    }
}

/// How many records of a body of events yielded no fact of their own, by why.
///
/// A record that is not about a call, or is about one but carries nothing that
/// identifies it, is not unreadable: it was read and holds no fact. It is
/// counted here so that nothing is dropped unseen. Together with the facts and
/// the unreadable inputs of a batch, the counts account for every record the
/// batch was made from.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct IgnoredEvents {
    other_events: u64,
    without_call_key: u64,
}

impl IgnoredEvents {
    /// Counts `other_events` and `without_call_key`.
    pub fn new(other_events: u64, without_call_key: u64) -> Self {
        Self {
            other_events,
            without_call_key,
        }
    }

    /// Adds the counts of `other` to these, stopping at the largest count.
    pub(crate) fn absorb(&mut self, other: &Self) {
        self.other_events = self.other_events.saturating_add(other.other_events);
        self.without_call_key = self.without_call_key.saturating_add(other.without_call_key);
    }

    /// Records that are not about a call.
    pub fn other_events(&self) -> u64 {
        self.other_events
    }

    /// Records of the kind that carries a call, without what identifies it.
    pub fn without_call_key(&self) -> u64 {
        self.without_call_key
    }
}

/// Everything an adapter made of what the provider's events sent in one
/// delivery.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EventBatch {
    facts: Vec<Fact>,
    unreadable: Vec<UnreadableInput>,
    ignored: IgnoredEvents,
}

impl EventBatch {
    /// A batch of the facts read, the inputs that could not be read and the
    /// records that were about no call.
    pub fn new(facts: Vec<Fact>, unreadable: Vec<UnreadableInput>, ignored: IgnoredEvents) -> Self {
        Self {
            facts,
            unreadable,
            ignored,
        }
    }

    /// The facts read, in the order they were read.
    pub fn facts(&self) -> &[Fact] {
        &self.facts
    }

    /// The inputs that could not be read, in the order they were met.
    pub fn unreadable(&self) -> &[UnreadableInput] {
        &self.unreadable
    }

    /// The records that were about no call.
    pub fn ignored(&self) -> IgnoredEvents {
        self.ignored
    }

    /// The facts, the unreadable inputs and the ignored records, apart.
    pub fn into_parts(self) -> (Vec<Fact>, Vec<UnreadableInput>, IgnoredEvents) {
        (self.facts, self.unreadable, self.ignored)
    }
}

/// Why a source could not be read.
#[derive(Debug, thiserror::Error)]
pub enum SourceError {
    /// The operating system refused a step.
    #[error("{context}")]
    Io {
        /// Which step on which file failed.
        context: String,
        /// Why the operating system refused.
        #[source]
        source: std::io::Error,
    },
    /// The path given is not something the adapter reads.
    #[error("not a transcript: {reason}")]
    NotATranscript {
        /// What the path is instead.
        reason: String,
    },
}

/// The reader of a session record into facts: an adapter, the one place a
/// provider's format is known (ADR-4, REQ-37).
pub trait TranscriptSource {
    /// Reads everything the source holds.
    ///
    /// A line that cannot be read is an [`UnreadableInput`] in the batch, never
    /// an error and never dropped: the source fails only when it cannot be read
    /// at all.
    fn read(&self) -> Result<TranscriptBatch, SourceError>;
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_adapter_id_keeps_its_name_and_version() {
        let adapter = AdapterId::new("claude-code-events", "1.2.0").expect("valid");
        assert_eq!(adapter.name(), "claude-code-events");
        assert_eq!(adapter.version(), "1.2.0");
    }

    #[test]
    fn an_empty_name_is_refused() {
        assert_eq!(
            AdapterId::new("", "1"),
            Err(AdapterIdError::Name(IdError::Empty))
        );
    }

    #[test]
    fn a_version_with_a_control_character_is_refused() {
        assert_eq!(
            AdapterId::new("a", "1\n2"),
            Err(AdapterIdError::Version(IdError::ControlCharacter))
        );
    }

    #[test]
    fn a_name_over_the_length_limit_is_refused() {
        let long = "a".repeat(257);
        assert_eq!(
            AdapterId::new(&long, "1"),
            Err(AdapterIdError::Name(IdError::TooLong))
        );
    }

    #[test]
    fn a_digest_is_64_lowercase_hex_characters() {
        let text = "ab".repeat(32);
        assert_eq!(InputDigest::from_hex(&text).expect("valid").as_str(), text);
        assert_eq!(
            InputDigest::from_hex(&"a".repeat(63)),
            Err(InputDigestError::WrongLength)
        );
        assert_eq!(
            InputDigest::from_hex(&"A".repeat(64)),
            Err(InputDigestError::NotLowercaseHex)
        );
        assert_eq!(
            InputDigest::from_hex(&"g".repeat(64)),
            Err(InputDigestError::NotLowercaseHex)
        );
    }

    #[test]
    fn an_unreadable_input_reports_what_it_was_given() {
        let digest = InputDigest::from_hex(&"0".repeat(64)).expect("valid");
        let input = UnreadableInput::new(digest.clone(), 12, "why".to_owned());
        assert_eq!(input.digest(), &digest);
        assert_eq!(input.size(), 12);
        assert_eq!(input.reason(), "why");
        assert_eq!(input.session(), None);
    }

    #[test]
    fn an_unreadable_input_names_its_session_only_when_told() {
        let digest = InputDigest::from_hex(&"0".repeat(64)).expect("valid");
        let session = SessionId::try_from("s1").expect("valid");
        let input = UnreadableInput::new(digest, 12, "why".to_owned()).in_session(session.clone());
        assert_eq!(input.session(), Some(&session));
    }

    #[test]
    fn what_a_read_found_is_given_back_with_the_files_it_could_not_read() {
        use crate::domain::uncounted::DamagedFile;
        let mut damaged = Damaged::default();
        damaged.push(DamagedFile::new(
            "a.json".to_owned(),
            "cut short".to_owned(),
        ));
        let found = Found::new(vec![1, 2], damaged.clone());
        assert_eq!(found.items(), [1, 2]);
        assert_eq!(found.damaged(), &damaged);
        assert_eq!(found.into_parts(), (vec![1, 2], damaged));
        assert!(Found::intact(vec![1]).damaged().is_empty());
    }

    #[test]
    fn a_batch_of_a_transcript_says_what_was_skipped() {
        let batch = TranscriptBatch::new(Vec::new(), Vec::new(), IgnoredLines::default());
        assert_eq!(batch.skipped(), Skipped::default());
        let batch = batch.with_skipped(Skipped::new(2, 1));
        assert_eq!(batch.skipped().incomplete_lines(), 2);
        assert_eq!(batch.skipped().files_gone(), 1);
    }

    #[test]
    fn a_digest_of_a_hash_is_its_bytes_in_lowercase_hexadecimal() {
        let mut hash = [0u8; 32];
        hash[0] = 0x01;
        hash[1] = 0xab;
        hash[31] = 0xff;
        let digest = InputDigest::from_sha256(&hash);
        assert_eq!(digest.as_str().len(), 64);
        assert!(digest.as_str().starts_with("01ab"));
        assert!(digest.as_str().ends_with("ff"));
        // A text built this way is one the checked constructor accepts.
        assert_eq!(InputDigest::from_hex(digest.as_str()), Ok(digest));
    }

    #[test]
    fn a_batch_of_events_gives_back_its_parts() {
        let digest = InputDigest::from_hex(&"0".repeat(64)).expect("valid");
        let input = UnreadableInput::new(digest, 1, "why".to_owned());
        let batch = EventBatch::new(Vec::new(), vec![input.clone()], IgnoredEvents::new(5, 2));
        assert!(batch.facts().is_empty());
        assert_eq!(batch.unreadable(), std::slice::from_ref(&input));
        assert_eq!(batch.ignored().other_events(), 5);
        assert_eq!(batch.ignored().without_call_key(), 2);
        let (facts, unreadable, ignored) = batch.into_parts();
        assert!(facts.is_empty());
        assert_eq!(unreadable, vec![input]);
        assert_eq!(ignored, IgnoredEvents::new(5, 2));
    }

    #[test]
    fn a_provider_version_keeps_its_text_and_refuses_one_that_is_not_an_id_text() {
        assert_eq!(
            ProviderVersion::new("example-provider 1.2")
                .expect("valid")
                .as_str(),
            "example-provider 1.2"
        );
        assert_eq!(
            ProviderVersion::new(""),
            Err(AdapterIdError::Version(IdError::Empty))
        );
        assert_eq!(
            ProviderVersion::new("a\nb"),
            Err(AdapterIdError::Version(IdError::ControlCharacter))
        );
    }

    #[test]
    fn a_kind_source_names_the_adapter_and_what_it_was_measured_with() {
        let adapter = AdapterId::new("a", "1").expect("valid");
        let measured = ProviderVersion::new("p 2").expect("valid");
        let source = KindSource::new(adapter.clone(), measured.clone());
        assert_eq!(source.adapter(), &adapter);
        assert_eq!(source.measured_with(), &measured);
    }

    #[test]
    fn an_envelope_reports_what_it_was_given() {
        let adapter = AdapterId::new("a", "1").expect("valid");
        let envelope = Envelope::new(Timestamp::from_unix_nanos(42), adapter.clone());
        assert_eq!(envelope.received_at(), Timestamp::from_unix_nanos(42));
        assert_eq!(envelope.adapter(), &adapter);
    }
}
