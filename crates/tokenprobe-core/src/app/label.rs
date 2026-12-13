//! Label: give a session a word for its kind of work, as a fact that follows the
//! last label of the session (REQ-22, REQ-23; ADR-27, ADR-38, ADR-78).
//!
//! ```text
//!   calls(.., &Scope::All) ──> every call
//!   read_labels ─────────────> Labels::new(store.labels())
//!   clock.now() once ────────> made_at
//!          AdmittedLabel::of(session, text, made_at, calls, labels)
//!            Err(refused) ───> LabelError::Refused          nothing is written
//!            Ok(admitted)
//!              put_label  Created ───────────────> read back ─> Kept
//!                         Exists(kept) ─ admitted.against(&kept)
//!                            Ok ──> AlreadyKept(kept)
//!                            Err ─> LabelError::Refused(RecordedAtOnce)
//! ```
//!
//! Invariants:
//!
//! - Every judgement is the domain's: whether the ledger accepts the label and
//!   which label it follows is `AdmittedLabel::of`, whether the labels make one
//!   chain is `Labels::new`, and whether the one found under the same name is the
//!   same is `AdmittedLabel::against`. The store never compares (ADR-38).
//! - The clock is read once, after everything is read, and what it says is data
//!   of the label only.
//! - Nothing is written for a label that is refused. A label written stays.
//!
//! # Errors
//!
//! [`LabelError`] says which step failed: `Calls` (see [`crate::app::calls`]),
//! `Labels` ([`ReadLabelsError`]), `Store` and `Clock`
//! ([`crate::app::ports`]), `Refused` (the message says why and what to do;
//! nothing was written), and `KeptUnread` and `Lost`, after the label was
//! written ([`LabelError::was_written`]).

use crate::app::calls::{ReadError, calls};
use crate::app::ports::{
    AdapterId, Clock, ClockError, DifferingLog, FactStore, KindReader, LabelStore, PutOutcome,
    Scope, StoreError,
};
use crate::domain::ids::SessionId;
use crate::domain::label::{
    AdmittedLabel, BrokenLabels, KeptLabel, LabelRefused, LabelText, Labels,
};

/// The ports a label is given through, and the adapter it is kept as.
pub struct LabelPorts<'a> {
    /// The ledger's observations.
    pub store: &'a dyn FactStore,
    /// The observations set apart.
    pub differing: &'a dyn DifferingLog,
    /// What reads the kind of a call.
    pub kinds: &'a dyn KindReader,
    /// The labels.
    pub labels: &'a dyn LabelStore,
    /// The time a label is given at.
    pub clock: &'a dyn Clock,
    /// The adapter the label is kept as.
    pub adapter: &'a AdapterId,
}

/// What giving a label came to.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum LabelOutcome {
    /// The label is kept, as the next of its session's chain.
    Kept(KeptLabel),
    /// Another command kept the same label after the same one first: that one is
    /// the label, and nothing was written.
    AlreadyKept(KeptLabel),
}

/// Why the labels could not be read.
#[derive(Debug, thiserror::Error)]
pub enum ReadLabelsError {
    /// The store failed: a label file cannot be read back, or is not under the
    /// name of what it holds, or an entry is not one the layout allows.
    #[error(transparent)]
    Store(#[from] StoreError),
    /// The labels of a session are not one chain. The message names the labels
    /// to move out of the ledger.
    #[error(transparent)]
    Broken(#[from] BrokenLabels),
}

/// Why a label could not be given.
#[derive(Debug, thiserror::Error)]
pub enum LabelError {
    /// The calls of the ledger could not be read.
    #[error(transparent)]
    Calls(#[from] ReadError),
    /// The labels could not be read.
    #[error(transparent)]
    Labels(#[from] ReadLabelsError),
    /// A store failed.
    #[error(transparent)]
    Store(#[from] StoreError),
    /// The clock could not be read.
    #[error(transparent)]
    Clock(#[from] ClockError),
    /// The ledger does not accept the label.
    #[error(transparent)]
    Refused(#[from] LabelRefused),
    /// The label was written, and the labels could not be read again to find it.
    #[error("the labels cannot be read again after the label was written")]
    KeptUnread(#[source] ReadLabelsError),
    /// The label was written and is not among the labels read again.
    #[error("the label written is not among the labels read again")]
    Lost,
}

impl LabelError {
    /// Whether the label was written before this failed.
    pub fn was_written(&self) -> bool {
        matches!(self, Self::KeptUnread(_) | Self::Lost)
    }
}

/// Every label kept, put in one chain for each session.
pub fn read_labels(store: &dyn LabelStore) -> Result<Labels, ReadLabelsError> {
    Ok(Labels::new(store.labels()?)?)
}

/// Gives `session` the label `text`, after the last label of the session, or
/// says why the ledger does not accept it.
pub fn label(
    session: SessionId,
    text: LabelText,
    ports: &LabelPorts<'_>,
) -> Result<LabelOutcome, LabelError> {
    let every_call = calls(ports.store, ports.differing, ports.kinds, &Scope::All)?.into_calls();
    let labels = read_labels(ports.labels)?;
    let made_at = ports.clock.now()?;
    let admitted = AdmittedLabel::of(session, text, made_at, &every_call, &labels)?;
    match ports.labels.put_label(&admitted, ports.adapter)? {
        PutOutcome::Created => {
            let now = read_labels(ports.labels).map_err(LabelError::KeptUnread)?;
            let wanted = admitted.label();
            now.chain(wanted.session())
                .iter()
                .find(|kept| kept.label().after() == wanted.after())
                .map(|kept| LabelOutcome::Kept(kept.clone()))
                .ok_or(LabelError::Lost)
        }
        PutOutcome::Exists(kept) => {
            admitted.against(&kept)?;
            Ok(LabelOutcome::AlreadyKept(kept))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::app::fakes::{FakeDiffering, FakeKinds, FakeLabelStore, FakeStore, FixedClock};
    use crate::app::ports::{Envelope, KindSource, ProviderVersion};
    use crate::domain::observation::fixtures::FactSpec;
    use crate::domain::time::Timestamp;

    fn adapter() -> AdapterId {
        AdapterId::new("tokenprobe-label", "1.0.0").expect("valid")
    }

    fn kinds() -> FakeKinds {
        FakeKinds::new(KindSource::new(
            adapter(),
            ProviderVersion::new("fake-provider 1").expect("valid"),
        ))
    }

    fn store_with_session(session: &str) -> FakeStore {
        let store = FakeStore::default();
        let envelope = Envelope::new(Timestamp::from_unix_nanos(1), adapter());
        store.insert(
            FactSpec::event("r1").session(session).observation(1),
            envelope,
        );
        store
    }

    fn text(word: &str) -> LabelText {
        LabelText::try_from(word).expect("valid")
    }

    fn session(id: &str) -> SessionId {
        SessionId::try_from(id).expect("valid")
    }

    #[test]
    fn a_label_is_kept_after_the_last_one_and_the_last_is_the_one_the_session_has() {
        let store = store_with_session("s1");
        let differing = FakeDiffering::default();
        let kinds = kinds();
        let labels = FakeLabelStore::default();
        let clock = FixedClock(Ok(Timestamp::from_unix_nanos(5)));
        let adapter = adapter();
        let ports = LabelPorts {
            store: &store,
            differing: &differing,
            kinds: &kinds,
            labels: &labels,
            clock: &clock,
            adapter: &adapter,
        };
        let first = label(session("s1"), text("feature"), &ports).expect("kept");
        assert!(matches!(first, LabelOutcome::Kept(_)));
        let second = label(session("s1"), text("fix"), &ports).expect("kept");
        let LabelOutcome::Kept(second) = second else {
            panic!("kept");
        };
        assert!(second.label().after().is_some());
        let now = read_labels(&labels).expect("read");
        assert_eq!(now.of(&session("s1")), Some(&text("fix")));
        assert_eq!(now.chain(&session("s1")).len(), 2);
    }

    #[test]
    fn a_session_with_no_call_is_refused_and_nothing_is_written() {
        let store = store_with_session("s1");
        let differing = FakeDiffering::default();
        let kinds = kinds();
        let labels = FakeLabelStore::default();
        let clock = FixedClock(Ok(Timestamp::from_unix_nanos(5)));
        let adapter = adapter();
        let ports = LabelPorts {
            store: &store,
            differing: &differing,
            kinds: &kinds,
            labels: &labels,
            clock: &clock,
            adapter: &adapter,
        };
        let refused = label(session("s9"), text("fix"), &ports);
        assert!(matches!(
            refused,
            Err(LabelError::Refused(LabelRefused::UnknownSession(_)))
        ));
        assert!(labels.labels().expect("read").is_empty());
    }
}
