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
//!              put_label  Created ───────────────> read back ─> KeepOutcome::of(Kept::New, kept)
//!                         Exists(kept) ─ admitted.against(&kept)
//!                            Ok ──> KeepOutcome::of(Kept::Already, kept)
//!                            Err ─> LabelError::Refused(RecordedAtOnce)
//!              (the branch on the put is `app::kept::keep_once`)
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

use std::collections::BTreeSet;

use crate::app::calls::{ReadError, calls};
use crate::app::kept::{KeepOutcome, keep_once};
use crate::app::ports::{
    AdapterId, Clock, ClockError, DifferingLog, FactStore, KindReader, LabelStore, Scope,
    StoreError,
};
use crate::domain::ids::SessionId;
use crate::domain::label::{
    AdmittedLabel, BrokenLabels, KeptLabel, LabelRefused, LabelText, Labels,
};
use crate::domain::uncounted::{Damaged, DamagedFile, cut_after_unread};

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

/// Every label kept, put in one chain for each session, and the files that
/// could not be read (ADR-85).
///
/// A label that cannot be read costs itself and every label that follows it in
/// its chain: each of those is left out and counted with it as a damaged file,
/// and the read goes on. A label that follows one that is neither kept nor in a
/// file that cannot be read is an error of the chain ([`ReadLabelsError`]).
pub fn read_labels(store: &dyn LabelStore) -> Result<(Labels, Damaged), ReadLabelsError> {
    let (kept, mut damaged) = store.labels()?.into_parts();
    let unread: BTreeSet<String> = damaged
        .files()
        .iter()
        .map(|file| file.location().to_owned())
        .collect();
    let (standing, cut) = cut_after_unread(
        kept,
        KeptLabel::key,
        |item| item.label().after(),
        |key| unread.contains(&store.label_location(key)),
    );
    for item in cut {
        damaged.push(DamagedFile::new(
            store.label_location(item.key()),
            FOLLOWS_UNREAD.to_owned(),
        ));
    }
    Ok((Labels::new(standing)?, damaged))
}

/// The reason given for a label left out because one before it in its chain
/// cannot be read.
const FOLLOWS_UNREAD: &str =
    "it follows a label that cannot be read, so it is left out with that one";

/// Gives `session` the label `text`, after the last label of the session, or
/// says why the ledger does not accept it.
pub fn label(
    session: SessionId,
    text: LabelText,
    ports: &LabelPorts<'_>,
) -> Result<KeepOutcome<KeptLabel>, LabelError> {
    let every_call = calls(ports.store, ports.differing, ports.kinds, &Scope::All)?.into_calls();
    let (labels, _) = read_labels(ports.labels)?;
    let made_at = ports.clock.now()?;
    let admitted = AdmittedLabel::of(session, text, made_at, &every_call, &labels)?;
    let put = ports.labels.put_label(&admitted, ports.adapter)?;
    keep_once(
        put,
        || {
            let (now, _) = read_labels(ports.labels).map_err(LabelError::KeptUnread)?;
            let wanted = admitted.label();
            now.chain(wanted.session())
                .iter()
                .find(|kept| kept.label().after() == wanted.after())
                .cloned()
                .ok_or(LabelError::Lost)
        },
        |found| admitted.against(found).map_err(LabelError::from),
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::app::fakes::{
        CountingClock, FakeDiffering, FakeKinds, FakeLabelStore, FakeStore, FixedClock,
    };
    use crate::app::kept::Kept;
    use crate::app::ports::{Envelope, KindSource, ProviderVersion};
    use crate::domain::label::{LabelKey, SessionLabel};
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
        assert_eq!(first.kept(), Kept::New);
        let second = label(session("s1"), text("fix"), &ports).expect("kept");
        let second = record_of(second);
        assert!(second.label().after().is_some());
        let (now, damaged) = read_labels(&labels).expect("read");
        assert!(damaged.is_empty());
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
        assert!(labels.labels().expect("read").items().is_empty());
    }

    /// Gives `session` the label `text` over a ledger with a call of `s1`, with
    /// `labels` and `clock`.
    fn run_with(
        labels: &FakeLabelStore,
        clock: &dyn Clock,
        session_id: &str,
        word: &str,
    ) -> Result<KeepOutcome<KeptLabel>, LabelError> {
        let store = store_with_session("s1");
        let differing = FakeDiffering::default();
        let kinds = kinds();
        let adapter = adapter();
        let ports = LabelPorts {
            store: &store,
            differing: &differing,
            kinds: &kinds,
            labels,
            clock,
            adapter: &adapter,
        };
        label(session(session_id), text(word), &ports)
    }

    fn clock() -> FixedClock {
        FixedClock(Ok(Timestamp::from_unix_nanos(5)))
    }

    /// The outcome of a label kept already by another command: the one place a
    /// test builds it.
    fn kept_already(kept: KeptLabel) -> KeepOutcome<KeptLabel> {
        KeepOutcome::of(Kept::Already, kept)
    }

    /// The label of an outcome that kept it new, or a panic that says what it
    /// was instead.
    fn record_of(outcome: KeepOutcome<KeptLabel>) -> KeptLabel {
        assert_eq!(outcome.kept(), Kept::New);
        outcome.into_record()
    }

    /// A label of `s1` after nothing, kept under the key made of `n`.
    fn kept_of(n: u8, word: &str) -> KeptLabel {
        KeptLabel::new(
            LabelKey::from_sha256(&[n; 32]),
            SessionLabel::new(
                session("s1"),
                None,
                text(word),
                Timestamp::from_unix_nanos(3),
            ),
        )
    }

    #[test]
    fn the_label_written_is_the_one_read_back_with_the_time_the_clock_said() {
        let labels = FakeLabelStore::default();
        let outcome = run_with(&labels, &clock(), "s1", "feature").expect("kept");
        let kept = record_of(outcome);
        assert_eq!(kept.label().after(), None);
        assert_eq!(kept.label().text(), &text("feature"));
        assert_eq!(kept.label().made_at(), Timestamp::from_unix_nanos(5));
        assert_eq!(labels.kept(), vec![kept]);
        assert_eq!(labels.puts(), 1);
    }

    #[test]
    fn the_same_label_recorded_at_once_is_already_kept_and_another_is_refused() {
        // Another command kept a label of s1 after nothing, while this one read
        // that the session had none.
        let ahead = kept_of(9, "feature");
        let labels = FakeLabelStore::racing(ahead.clone());
        let same = run_with(&labels, &clock(), "s1", "feature").expect("same");
        assert_eq!(same, kept_already(ahead.clone()));
        assert_eq!(labels.kept(), vec![ahead.clone()]);

        let labels = FakeLabelStore::racing(ahead.clone());
        let other = run_with(&labels, &clock(), "s1", "fix");
        let Err(error) = other else {
            panic!("not refused: {other:?}");
        };
        assert!(
            matches!(
                error,
                LabelError::Refused(LabelRefused::RecordedAtOnce { .. })
            ),
            "{error:?}"
        );
        assert!(!error.was_written());
        assert_eq!(labels.kept(), vec![ahead.clone()]);

        // Run again, the label follows the one kept first.
        let next = run_with(&labels, &clock(), "s1", "fix").expect("kept");
        let next = record_of(next);
        assert_eq!(next.label().after(), Some(ahead.key()));
    }

    #[test]
    fn a_label_written_and_not_read_back_says_it_was_written() {
        // The first read finds none; the second, which looks for the label just
        // written, fails or finds none.
        let unread = FakeLabelStore::failing_from_read(1);
        let Err(error) = run_with(&unread, &clock(), "s1", "feature") else {
            panic!("the read back failed");
        };
        assert!(matches!(error, LabelError::KeptUnread(_)), "{error:?}");
        assert!(error.was_written());
        assert_eq!(unread.kept().len(), 1);

        let lost = FakeLabelStore::forgetting_from_read(1);
        let Err(error) = run_with(&lost, &clock(), "s1", "feature") else {
            panic!("the label is not found");
        };
        assert!(matches!(error, LabelError::Lost), "{error:?}");
        assert!(error.was_written());
        assert_eq!(lost.kept().len(), 1);
    }

    #[test]
    fn a_write_that_fails_is_an_error_of_the_store_and_writes_nothing() {
        let labels = FakeLabelStore::failing_put();
        let Err(error) = run_with(&labels, &clock(), "s1", "feature") else {
            panic!("the write did not fail");
        };
        assert!(matches!(error, LabelError::Store(_)), "{error:?}");
        assert!(!error.was_written());
        assert_eq!(labels.puts(), 1);
        assert!(labels.kept().is_empty());
    }

    #[test]
    fn a_clock_that_cannot_be_read_writes_nothing() {
        let labels = FakeLabelStore::default();
        let broken = FixedClock(Err(ClockError::BeforeEpoch));
        let Err(error) = run_with(&labels, &broken, "s1", "feature") else {
            panic!("the clock did not fail");
        };
        assert!(matches!(error, LabelError::Clock(_)), "{error:?}");
        assert!(!error.was_written());
        assert_eq!(labels.puts(), 0);
    }

    #[test]
    fn the_clock_is_read_once_for_each_label() {
        let labels = FakeLabelStore::default();
        let counting = CountingClock::new(Ok(Timestamp::from_unix_nanos(5)));
        run_with(&labels, &counting, "s1", "feature").expect("kept");
        assert_eq!(counting.reads(), 1);
        run_with(&labels, &counting, "s1", "fix").expect("kept");
        assert_eq!(counting.reads(), 2);

        let refused = CountingClock::new(Ok(Timestamp::from_unix_nanos(5)));
        let result = run_with(&labels, &refused, "s9", "fix");
        assert!(matches!(result, Err(LabelError::Refused(_))), "{result:?}");
        assert_eq!(refused.reads(), 1);
    }

    /// A label of `s1` after the one kept under the key made of `after`.
    fn kept_after(n: u8, after: u8, word: &str) -> KeptLabel {
        KeptLabel::new(
            LabelKey::from_sha256(&[n; 32]),
            SessionLabel::new(
                session("s1"),
                Some(LabelKey::from_sha256(&[after; 32])),
                text(word),
                Timestamp::from_unix_nanos(3),
            ),
        )
    }

    #[test]
    fn a_label_that_cannot_be_read_costs_the_rest_of_its_chain_and_the_read_goes_on() {
        // 1 <- 2 (cannot be read) <- 3 <- 4
        let first = kept_of(1, "feature");
        let unread = kept_after(2, 1, "fix");
        let third = kept_after(3, 2, "docs");
        let fourth = kept_after(4, 3, "chore");
        let labels = FakeLabelStore::holding_unread(
            vec![first.clone(), third.clone(), fourth.clone()],
            vec![unread.clone()],
        );

        let (read, damaged) = read_labels(&labels).expect("the read goes on");

        assert_eq!(read.chain(&session("s1")), &[first]);
        let located: Vec<(String, String)> = damaged
            .files()
            .iter()
            .map(|file| (file.location().to_owned(), file.reason().to_owned()))
            .collect();
        let entry =
            |item: &KeptLabel, reason: &str| (labels.label_location(item.key()), reason.to_owned());
        assert_eq!(
            located,
            vec![
                entry(&unread, "cut short"),
                entry(&third, FOLLOWS_UNREAD),
                entry(&fourth, FOLLOWS_UNREAD),
            ]
        );
    }
}
