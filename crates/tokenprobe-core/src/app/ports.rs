//! The ports of the ledger: what the use cases need from the outside world.
//!
//! The use cases in [`super::ingest`] and [`super::calls`] decide with the
//! domain and reach the world only through the traits declared here, so that
//! the same code runs over files, over a test double or over a database later
//! (ADR-38). The implementations live in [`crate::infra`].
//!
//! ```text
//!   ingest ──put──────────> FactStore      keeps observations, one per key
//!     │   ──record───────> DifferingLog    keeps a differing observation, apart
//!     │   ──next─────────> IdSource        the id an observation is given
//!     └   ──now──────────> Clock           when it was received
//!
//!   calls  ──all─────────> FactStore
//!          ──keys────────> DifferingLog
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
//! - A stored file that cannot be read back is reported, never skipped: a
//!   figure that silently left out a fact would be wrong without saying so.
//!
//! # Errors
//!
//! - [`StoreError::Io`]: the operating system refused a step; `context` says
//!   which step on which kind of file and `source` says why. Fix the cause it
//!   names (permissions, a full disk, a directory that is not writable) and
//!   run again; what was stored before the failure stays.
//! - [`StoreError::Unreadable`]: a stored file cannot be read back; the remedy
//!   is on the variant.
//! - [`ClockError::BeforeEpoch`]: the system clock reads a time before 1970.
//!   Set the clock.
//! - [`ClockError::OutOfRange`]: the system clock reads a time that a 64-bit
//!   count of nanoseconds cannot hold. Set the clock.
//! - [`AdapterIdError`]: the adapter's name or version is empty, too long or has
//!   a control character; the adapter should pass a short plain text.

use std::collections::BTreeSet;

use crate::domain::ids::{IdError, ObservationId, SessionId};
use crate::domain::nonempty::NonEmpty;
use crate::domain::observation::{FactField, Observation, ObservationKey};
use crate::domain::time::Timestamp;

/// The range of the ledger a read covers.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Scope {
    /// Everything the ledger holds.
    All,
    /// The facts of one session.
    Session(SessionId),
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

/// What [`FactStore::put`] found at the key of the observation.
#[derive(Debug, Clone, PartialEq, Eq)]
#[expect(
    clippy::large_enum_variant,
    reason = "one value per received fact, consumed at once; boxing would only add an allocation"
)]
pub enum PutOutcome {
    /// The key was free and the observation is stored.
    Created,
    /// The key was taken; this is the observation stored under it, and the
    /// given one was not stored.
    Exists(Observation),
}

/// Why a store or a log could not do what it was asked.
#[derive(Debug, thiserror::Error)]
pub enum StoreError {
    /// The operating system refused a step.
    #[error("{context}: {source}")]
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

    /// The observations in `scope`, in the order of their keys' canonical text.
    fn all(&self, scope: &Scope) -> Result<Vec<Observation>, StoreError>;
}

/// The keeper of differing observations: received for a key that was taken, by
/// a fact that is not the same, and set aside whole (ADR-40, ADR-43).
pub trait DifferingLog {
    /// Keeps `received`, which differs from the stored observation `stored` in
    /// `fields`. Recording the same received observation twice keeps one record.
    fn record(
        &self,
        received: &Observation,
        envelope: &Envelope,
        stored: ObservationId,
        fields: &NonEmpty<FactField>,
    ) -> Result<(), StoreError>;

    /// Every key for which a differing observation was recorded.
    ///
    /// A key recorded many times appears once: the unit is the key. It does not
    /// depend on a scope: a differing observation can differ in the session
    /// itself, and the mark on a call must not depend on which range is asked
    /// for. Keys of calls outside the range are ignored by the call builder.
    fn keys(&self) -> Result<BTreeSet<ObservationKey>, StoreError>;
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
    fn an_envelope_reports_what_it_was_given() {
        let adapter = AdapterId::new("a", "1").expect("valid");
        let envelope = Envelope::new(Timestamp::from_unix_nanos(42), adapter.clone());
        assert_eq!(envelope.received_at(), Timestamp::from_unix_nanos(42));
        assert_eq!(envelope.adapter(), &adapter);
    }
}
