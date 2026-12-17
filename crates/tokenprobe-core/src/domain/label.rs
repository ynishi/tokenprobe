//! The labels a user gives sessions: a kind of work the user declares for a
//! session, which classification rules can read (REQ-22, REQ-23; ADR-27).
//!
//! ```text
//! Labels::new(kept*)        each session's labels in one chain, from the one
//!                           that follows none
//!   two labels follow the same one         -> BrokenLabels (Branch)
//!   labels the chain does not reach        -> BrokenLabels (Unreached)
//! Labels::of(session)       the last label of the chain, or none
//!
//! AdmittedLabel::of(session, text, made_at, calls, labels)
//!   no call of the session in the ledger  -> LabelRefused::UnknownSession
//!   the key of the last label of the session  -> `after`
//! AdmittedLabel::against(kept)   same text -> Ok | RecordedAtOnce
//! ```
//!
//! A label is named by its session and the label it follows, so the store keeps
//! one label after another and no more, and the order of the chain is their
//! order, as for the corrections of a commit (ADR-78). The last label is the one
//! that counts; the ones before it stay, and nothing is removed. Time is data
//! only.
//!
//! Invariants:
//!
//! - Whether the labels of a session are one chain is [`Labels::new`] alone. A
//!   label that follows none kept for its session, or two labels that follow
//!   the same one, are refused as a whole, never skipped: no label is dropped
//!   unseen.
//! - Which label a session has now is [`Labels::of`] alone.
//! - Whether a label is accepted is [`AdmittedLabel::of`] alone; whether a
//!   label found under the same name is the same is [`AdmittedLabel::against`]
//!   alone.
//! - A label is a word the user chose; the domain reads nothing into it. A rule
//!   names it to give a kind ([`crate::domain::classify`]).
//!
//! # Errors
//!
//! - [`LabelRefused`]: the label is not accepted; each variant's message says
//!   what to do.
//! - [`BrokenLabels`]: labels follow one that is not kept, or two labels follow
//!   the same one ([`Breakage`]). Its message says which files to move out of
//!   the ledger, or to restore from a backup.
//! - [`LabelKeyError`]: a stored key is not 64 lowercase hexadecimal
//!   characters.

use std::collections::{BTreeMap, BTreeSet};
use std::fmt;

use crate::domain::call::Calls;
use crate::domain::hex::{from_lower_hex, lower_hex};
use crate::domain::ids::{SessionId, id_newtype};
use crate::domain::time::Timestamp;

id_newtype!(
    /// The word a user gives a session, such as `fix` or `research`. It follows
    /// the rules of an id.
    LabelText
);

/// The name of a label in the ledger: a digest made outside the domain from
/// its session and the label it follows, and nothing more.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct LabelKey([u8; 32]);

impl LabelKey {
    /// Wraps a SHA-256 digest made outside the domain.
    pub fn from_sha256(bytes: &[u8; 32]) -> LabelKey {
        Self(*bytes)
    }

    /// The digest as 64 lowercase hexadecimal characters.
    pub fn to_hex(&self) -> String {
        lower_hex(&self.0)
    }

    /// The key that `text` writes: exactly 64 lowercase hexadecimal characters,
    /// as [`LabelKey::to_hex`] makes them.
    ///
    /// # Errors
    ///
    /// [`LabelKeyError::NotLowerHex`]: the text is not 64 characters of `0-9`
    /// and `a-f`.
    pub fn from_hex(text: &str) -> Result<LabelKey, LabelKeyError> {
        from_lower_hex::<32>(text)
            .map(Self)
            .ok_or(LabelKeyError::NotLowerHex)
    }
}

/// Why a text is not the key of a label.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum LabelKeyError {
    /// The text is not 64 characters of `0-9` and `a-f`.
    #[error("a label key is 64 lowercase hexadecimal characters")]
    NotLowerHex,
}

/// One label of a session, with the label of the same session it follows, and
/// when it was given.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SessionLabel {
    session: SessionId,
    after: Option<LabelKey>,
    text: LabelText,
    made_at: Timestamp,
}

impl SessionLabel {
    /// A label as a store reads it back. A label a command gives is made by
    /// [`AdmittedLabel::of`].
    pub fn new(
        session: SessionId,
        after: Option<LabelKey>,
        text: LabelText,
        made_at: Timestamp,
    ) -> SessionLabel {
        Self {
            session,
            after,
            text,
            made_at,
        }
    }

    /// The session it labels.
    pub fn session(&self) -> &SessionId {
        &self.session
    }

    /// The label of the same session it follows, none for the first.
    pub fn after(&self) -> Option<&LabelKey> {
        self.after.as_ref()
    }

    /// The word given.
    pub fn text(&self) -> &LabelText {
        &self.text
    }

    /// When it was given: data, not its order.
    pub fn made_at(&self) -> Timestamp {
        self.made_at
    }
}

/// A label as the ledger keeps it: under its key.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct KeptLabel {
    key: LabelKey,
    label: SessionLabel,
}

impl KeptLabel {
    /// A label kept under `key`.
    pub fn new(key: LabelKey, label: SessionLabel) -> KeptLabel {
        Self { key, label }
    }

    /// Its key.
    pub fn key(&self) -> &LabelKey {
        &self.key
    }

    /// The label.
    pub fn label(&self) -> &SessionLabel {
        &self.label
    }
}

/// How the labels of a session fail to be one chain.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Breakage {
    /// Labels follow one that is not kept, so the chain from the first label
    /// does not reach them.
    Unreached,
    /// Two labels or more follow the same label (or none), so the chain
    /// branches and no one label is the last.
    Branch,
}

/// Labels of a session that are not one chain: they follow a label that is not
/// kept, or two of them follow the same label.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BrokenLabels {
    session: SessionId,
    breakage: Breakage,
    keys: Vec<LabelKey>,
}

impl BrokenLabels {
    /// The keys of the labels that are not in the chain, or that branch it.
    pub fn keys(&self) -> &[LabelKey] {
        &self.keys
    }

    /// How the chain is broken.
    pub fn breakage(&self) -> Breakage {
        self.breakage
    }
}

impl fmt::Display for BrokenLabels {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let keys = self
            .keys
            .iter()
            .map(LabelKey::to_hex)
            .collect::<Vec<_>>()
            .join(", ");
        match self.breakage {
            Breakage::Unreached => write!(
                f,
                "the labels of the session {} are not one chain: {keys} follow a label that is \
                 not kept; move these label files out of the ledger, or restore the label they \
                 follow from a backup",
                self.session.as_str()
            ),
            Breakage::Branch => write!(
                f,
                "the labels of the session {} are not one chain: {keys} follow the same label; \
                 move all of these label files but one out of the ledger",
                self.session.as_str()
            ),
        }
    }
}

impl std::error::Error for BrokenLabels {}

/// The labels of the ledger, in one chain for each session.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Labels {
    chains: BTreeMap<SessionId, Vec<KeptLabel>>,
}

impl Labels {
    /// Puts each session's labels in one chain, from the one that follows none
    /// to the one no other follows.
    ///
    /// # Errors
    ///
    /// [`BrokenLabels`]: a session has two labels that follow the same label
    /// ([`Breakage::Branch`]), or labels that the chain from its first label
    /// does not reach ([`Breakage::Unreached`]).
    pub fn new(kept: Vec<KeptLabel>) -> Result<Labels, BrokenLabels> {
        let mut by_session: BTreeMap<SessionId, Vec<KeptLabel>> = BTreeMap::new();
        for label in kept {
            by_session
                .entry(label.label.session.clone())
                .or_default()
                .push(label);
        }
        let mut chains = BTreeMap::new();
        for (session, labels) in by_session {
            let mut by_after: BTreeMap<Option<LabelKey>, Vec<KeptLabel>> = BTreeMap::new();
            for label in labels {
                by_after.entry(label.label.after).or_default().push(label);
            }
            if let Some(branch) = by_after.values().find(|followers| followers.len() > 1) {
                let keys: BTreeSet<LabelKey> = branch.iter().map(|label| label.key).collect();
                return Err(BrokenLabels {
                    session,
                    breakage: Breakage::Branch,
                    keys: keys.into_iter().collect(),
                });
            }
            let mut next: BTreeMap<Option<LabelKey>, KeptLabel> = by_after
                .into_iter()
                .filter_map(|(after, mut followers)| followers.pop().map(|label| (after, label)))
                .collect();
            let mut chain = Vec::new();
            let mut after = None;
            while let Some(label) = next.remove(&after) {
                after = Some(label.key);
                chain.push(label);
            }
            if !next.is_empty() {
                let keys: BTreeSet<LabelKey> = next.values().map(|label| label.key).collect();
                return Err(BrokenLabels {
                    session,
                    breakage: Breakage::Unreached,
                    keys: keys.into_iter().collect(),
                });
            }
            chains.insert(session, chain);
        }
        Ok(Labels { chains })
    }

    /// The label the session has now: the last of its chain, or none.
    pub fn of(&self, session: &SessionId) -> Option<&LabelText> {
        self.chains
            .get(session)
            .and_then(|chain| chain.last())
            .map(|kept| &kept.label.text)
    }

    /// Every label of the session, in the order of the chain.
    pub fn chain(&self, session: &SessionId) -> &[KeptLabel] {
        self.chains.get(session).map_or(&[], Vec::as_slice)
    }

    /// The sessions that have a label, each with the label it has now.
    pub fn current(&self) -> impl Iterator<Item = (&SessionId, &LabelText)> + '_ {
        self.chains
            .iter()
            .filter_map(|(session, chain)| chain.last().map(|kept| (session, &kept.label.text)))
    }
}

/// Why a label is not accepted.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum LabelRefused {
    /// The ledger has no call of the session.
    #[error(
        "the ledger has no call of the session {}; import its record, or check the id with \
         `tokenprobe report`",
        .0.as_str()
    )]
    UnknownSession(SessionId),
    /// Another command gave the session another label after the same label at
    /// the same time.
    #[error(
        "another command gave the session {} the label {} at the same time; run \
         `tokenprobe label` again to put {} after it",
        .session.as_str(),
        .kept.as_str(),
        .wanted.as_str()
    )]
    RecordedAtOnce {
        /// The session.
        session: SessionId,
        /// The label kept.
        kept: LabelText,
        /// The label asked for.
        wanted: LabelText,
    },
}

/// A label the ledger accepts, which follows the last label of its session.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AdmittedLabel(SessionLabel);

impl AdmittedLabel {
    /// Accepts `text` as the next label of `session`, or says why not.
    ///
    /// # Errors
    ///
    /// [`LabelRefused::UnknownSession`]: no call of `calls` is of the session.
    pub fn of(
        session: SessionId,
        text: LabelText,
        made_at: Timestamp,
        calls: &Calls,
        labels: &Labels,
    ) -> Result<AdmittedLabel, LabelRefused> {
        if !calls.iter().any(|call| call.session() == &session) {
            return Err(LabelRefused::UnknownSession(session));
        }
        let after = labels.chain(&session).last().map(|kept| kept.key);
        Ok(Self(SessionLabel::new(session, after, text, made_at)))
    }

    /// The label.
    pub fn label(&self) -> &SessionLabel {
        &self.0
    }

    /// Whether `kept`, found under the name this label would have, says the same.
    ///
    /// # Errors
    ///
    /// [`LabelRefused::RecordedAtOnce`]: it gives another word.
    pub fn against(&self, kept: &KeptLabel) -> Result<(), LabelRefused> {
        if kept.label.text == self.0.text {
            Ok(())
        } else {
            Err(LabelRefused::RecordedAtOnce {
                session: self.0.session.clone(),
                kept: kept.label.text.clone(),
                wanted: self.0.text.clone(),
            })
        }
    }
}

impl fmt::Display for LabelText {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::domain::call::Received;
    use crate::domain::kind::EventKind;
    use crate::domain::observation::fixtures::FactSpec;

    fn calls_of(specs: &[FactSpec]) -> Calls {
        let observations = specs
            .iter()
            .zip(1u128..)
            .map(|(spec, n)| Received::new(spec.observation(n), |_| EventKind::NotStated));
        Calls::from_evidence(observations, Vec::new()).expect("no duplicate key")
    }

    fn session(text: &str) -> SessionId {
        SessionId::try_from(text).expect("valid")
    }

    fn text(word: &str) -> LabelText {
        LabelText::try_from(word).expect("valid")
    }

    fn kept(key: u8, session_id: &str, after: Option<u8>, word: &str) -> KeptLabel {
        KeptLabel::new(
            LabelKey::from_sha256(&[key; 32]),
            SessionLabel::new(
                session(session_id),
                after.map(|byte| LabelKey::from_sha256(&[byte; 32])),
                text(word),
                Timestamp::from_unix_nanos(i64::from(key)),
            ),
        )
    }

    /// The refusal of a session the ledger has no call of.
    fn unknown_session(id: &str) -> LabelRefused {
        LabelRefused::UnknownSession(session(id))
    }

    #[test]
    fn the_last_label_of_the_chain_is_the_one_a_session_has() {
        let labels = Labels::new(vec![
            kept(2, "s1", Some(1), "fix"),
            kept(1, "s1", None, "feature"),
            kept(3, "s2", None, "research"),
        ])
        .expect("one chain each");
        assert_eq!(labels.of(&session("s1")), Some(&text("fix")));
        assert_eq!(labels.of(&session("s2")), Some(&text("research")));
        assert_eq!(labels.of(&session("s3")), None);
        assert_eq!(labels.chain(&session("s1")).len(), 2);
        assert_eq!(labels.current().count(), 2);
    }

    #[test]
    fn a_label_that_follows_none_kept_breaks_the_chain() {
        let error = Labels::new(vec![
            kept(1, "s1", None, "feature"),
            kept(4, "s1", Some(9), "fix"),
        ])
        .expect_err("not one chain");
        assert_eq!(error.breakage(), Breakage::Unreached);
        assert_eq!(error.keys(), &[LabelKey::from_sha256(&[4; 32])]);
        assert!(error.to_string().contains(&"04".repeat(32)));
    }

    #[test]
    fn two_labels_that_follow_the_same_one_break_the_chain_and_none_is_dropped() {
        let error = Labels::new(vec![
            kept(1, "s1", None, "feature"),
            kept(2, "s1", Some(1), "fix"),
            kept(3, "s1", Some(1), "research"),
        ])
        .expect_err("a branch");
        assert_eq!(error.breakage(), Breakage::Branch);
        assert_eq!(
            error.keys(),
            &[
                LabelKey::from_sha256(&[2; 32]),
                LabelKey::from_sha256(&[3; 32])
            ]
        );
        assert!(error.to_string().contains(&"03".repeat(32)));
        let first = Labels::new(vec![
            kept(1, "s1", None, "feature"),
            kept(2, "s1", None, "fix"),
        ])
        .expect_err("two first labels");
        assert_eq!(first.breakage(), Breakage::Branch);
    }

    #[test]
    fn a_label_follows_the_last_of_its_session_and_needs_a_call_of_it() {
        let calls = calls_of(&[FactSpec::event("r1").session("s1")]);
        let labels = Labels::new(vec![kept(1, "s1", None, "feature")]).expect("chain");
        let admitted = AdmittedLabel::of(
            session("s1"),
            text("fix"),
            Timestamp::from_unix_nanos(5),
            &calls,
            &labels,
        )
        .expect("accepted");
        assert_eq!(
            admitted.label().after(),
            Some(&LabelKey::from_sha256(&[1; 32]))
        );
        assert_eq!(
            AdmittedLabel::of(
                session("s9"),
                text("fix"),
                Timestamp::from_unix_nanos(5),
                &calls,
                &labels,
            ),
            Err(unknown_session("s9"))
        );
    }

    #[test]
    fn a_label_found_under_the_same_name_is_the_same_only_with_the_same_word() {
        let calls = calls_of(&[FactSpec::event("r1").session("s1")]);
        let admitted = AdmittedLabel::of(
            session("s1"),
            text("fix"),
            Timestamp::from_unix_nanos(5),
            &calls,
            &Labels::default(),
        )
        .expect("accepted");
        assert!(admitted.against(&kept(1, "s1", None, "fix")).is_ok());
        assert!(matches!(
            admitted.against(&kept(1, "s1", None, "feature")),
            Err(LabelRefused::RecordedAtOnce { .. })
        ));
    }

    #[test]
    fn what_a_refused_label_says_is_pinned_word_for_word() {
        assert_eq!(
            unknown_session("s9").to_string(),
            "the ledger has no call of the session s9; import its record, or check the id with \
             `tokenprobe report`"
        );

        let calls = calls_of(&[FactSpec::event("r1").session("s1")]);
        let admitted = AdmittedLabel::of(
            session("s1"),
            text("fix"),
            Timestamp::from_unix_nanos(5),
            &calls,
            &Labels::default(),
        )
        .expect("accepted");
        let refused = admitted
            .against(&kept(1, "s1", None, "feature"))
            .expect_err("another word");
        assert_eq!(
            refused.to_string(),
            "another command gave the session s1 the label feature at the same time; run \
             `tokenprobe label` again to put fix after it"
        );
    }

    #[test]
    fn what_a_broken_chain_of_labels_says_is_pinned_word_for_word() {
        let unreached = Labels::new(vec![
            kept(1, "s1", None, "feature"),
            kept(4, "s1", Some(9), "fix"),
        ])
        .expect_err("not one chain");
        assert_eq!(
            unreached.to_string(),
            format!(
                "the labels of the session s1 are not one chain: {} follow a label that is not \
                 kept; move these label files out of the ledger, or restore the label they \
                 follow from a backup",
                "04".repeat(32)
            )
        );

        let branch = Labels::new(vec![
            kept(1, "s1", None, "feature"),
            kept(2, "s1", Some(1), "fix"),
            kept(3, "s1", Some(1), "research"),
        ])
        .expect_err("a branch");
        assert_eq!(
            branch.to_string(),
            format!(
                "the labels of the session s1 are not one chain: {}, {} follow the same label; \
                 move all of these label files but one out of the ledger",
                "02".repeat(32),
                "03".repeat(32)
            )
        );
    }
}
