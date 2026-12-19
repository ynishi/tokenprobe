//! Work placements: facts received afterwards that put a prompt, a call or a
//! commit in a piece of work, or in none, or withdraw what was put, each named
//! with its basis; the keys their senders give them; and work declarations,
//! which make a piece of work known without a scope (REQ-40, REQ-14; ADR-110,
//! ADR-114).
//!
//! ```text
//! a store's placements ──> Placements::new(kept, unread)   one chain per subject
//!                            current(subject)   Nothing | Placed(Late) | Broken
//!                            current_without_estimates(subject)
//!                                               the same, estimates passed over
//!                            head(subject)      Empty | Last | Broken
//!                            sent(key)          the placement that carries a key
//!
//!   subject: Prompt(session, prompt id) | Call(request id) | Commit(full hash)
//!   chain:   first ─after─> next ─after─> … last          the last one decides
//!            Branch   two follow the same one
//!            Unreached  one follows a placement the chain does not reach
//!            Unread   a file under the subject's name could not be read
//!
//! starts (WorkMarks) + WorkDeclarations ──> DeclaredWork::of
//!   placeable(work), label_of(work), declared_work()
//! ```
//!
//! A placement is received, never worked out: tokenprobe compares no time and
//! makes no estimate. It is a fact of its own, written once and never changed,
//! and it changes no stamp, no submission and no record of a route (ADR-106,
//! ADR-109): the place without placements stays, and a placement is read over
//! it. The placements of a subject are one chain, each following the one before
//! it, as corrections of a commit are (REQ-14, ADR-78); the last one is the one
//! that holds, whatever its basis, and a withdraw returns the subject to the
//! place without placements.
//!
//! Invariants:
//!
//! - Whether the placements of a subject are one chain is [`Placements::new`]
//!   alone. A chain that is not one is a [`BrokenChain`], held beside the
//!   others and never an error, so that nothing stops for it (ADR-108).
//! - What holds for a subject now is [`Placements::current`] alone: the last
//!   placement of its chain when it says a piece of work or none, nothing when
//!   it has no chain or its last placement is a withdraw. When a placement of
//!   basis `estimate` decides nothing, the same reading passes over the
//!   placements of that basis ([`Placements::current_without_estimates`]):
//!   the last of the others holds, a withdraw among them.
//! - No basis ranks above another, and the time a placement was received is
//!   data: it neither orders nor names a placement, and is never compared.
//! - Which pieces of work a placement may name, which label a piece of work has
//!   and which work is declared are [`DeclaredWork`] alone, reading the starts
//!   and the declarations together. Whether a continue may name a piece of work
//!   is not read here: only a start makes that so
//!   ([`WorkMarks::declared`](super::work::WorkMarks::declared)).
//! - A declaration belongs to no scope, opens and closes nothing and places
//!   nothing.
//! - Whether a placement is accepted is [`CheckedPlacement::of`] alone, and
//!   whether a batch is, line by line on what the lines before it leave,
//!   [`CheckedBatch::of`] alone; whether a declaration is accepted is
//!   [`CheckedDeclaration::of`] alone. A placement or a declaration that is
//!   refused is never written.
//!
//! ```text
//! work place     KnownSubjects::subject(asked)   the subject, or UnknownPrompt | UnknownCall
//!                                                | CallSessionDiffers
//!                  a commit: with_presence       CommitNotInRepository | RepositoryUnreadable
//!                    (the repository's answer at receipt, CommitPresence; ADR-114)
//!                CheckedPlacement::of            Undeclared, MethodMissing, ChainBroken,
//!                  the sender's key (ADR-110):   KeyDiffers, KeyChainMoved,
//!                    carried by a placement      same content ─> Already
//!                    only its file kept          chain where it stood ─> New (no key file)
//!                    neither                     New, with the key's file to write first
//!                  a withdraw                    NothingToWithdraw, or Already after a withdraw
//!                                                (KeyOnly under a new key: its file alone)
//!                CheckedBatch::of                every line, each on what the lines before
//!                                                it leave; one refused ─> Err(LineResult*)
//! work declare   CheckedDeclaration::of          New | Already, or DeclarationLabelDiffers
//! ```
//!
//! # Errors
//!
//! - [`WorkKeyError`]: a stored key of a placement is not 64 lowercase
//!   hexadecimal characters.
//! - [`PlacementRefused`]: a placement is not accepted; each variant's message
//!   says what to do.
//! - [`WorkRefused::DeclarationLabelDiffers`]: a declaration names work with
//!   another label than the one it has.

use std::collections::{BTreeMap, BTreeSet};
use std::fmt;

use super::call::Calls;
use super::commit::CommitHash;
use super::hex::{from_lower_hex, lower_hex};
use super::ids::{BatchId, MethodId, RequestId, SendKey, SessionId, WriterName};
use super::instruction::CallInstructions;
use super::measured::Measured;
use super::outcome::Presence;
use super::prompt::{PromptRef, Submissions};
use super::tie::ToolCallRecords;
use super::time::Timestamp;
use super::work::{Stamps, WorkId, WorkKeyError, WorkLabel, WorkMarks, WorkRefused};

/// What a placement puts somewhere: a prompt of the ledger, a call of it, or a
/// commit (ADR-114).
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum PlacementSubject {
    /// The prompt, by its session and its prompt id.
    Prompt(PromptRef),
    /// The call, by its request id: the identity of a call.
    Call(RequestId),
    /// A commit, by its full hash.
    Commit(CommitHash),
}

impl PlacementSubject {
    /// The kind of the subject.
    pub fn kind(&self) -> SubjectKind {
        match self {
            PlacementSubject::Prompt(_) => SubjectKind::Prompt,
            PlacementSubject::Call(_) => SubjectKind::Call,
            PlacementSubject::Commit(_) => SubjectKind::Commit,
        }
    }
}

/// The kind of a placement's subject: what `work place` and a commit's line
/// name.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum SubjectKind {
    /// A prompt.
    Prompt,
    /// A call.
    Call,
    /// A commit.
    Commit,
}

impl SubjectKind {
    /// Every kind, in the order of the type.
    pub const ALL: [SubjectKind; 3] = [SubjectKind::Prompt, SubjectKind::Call, SubjectKind::Commit];
}

/// The kind of a subject on a call's path: a call, a prompt or a tool call
/// never reads a commit's chain, so a call's `placement_broken` never names
/// `commit` (ADR-114).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum PathSubject {
    /// A prompt.
    Prompt,
    /// A call.
    Call,
}

impl PathSubject {
    /// Every kind, in the order of the type.
    pub const ALL: [PathSubject; 2] = [PathSubject::Prompt, PathSubject::Call];

    /// The kind of subject this is, as a placement names it.
    pub const fn kind(self) -> SubjectKind {
        match self {
            PathSubject::Prompt => SubjectKind::Prompt,
            PathSubject::Call => SubjectKind::Call,
        }
    }
}

/// What the repository the evidence is read from answered, when a send was
/// received, of each commit the send names (ADR-114).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct CommitPresence(BTreeMap<CommitHash, Presence>);

impl CommitPresence {
    /// Asks `presence` of each distinct commit of `asked` once.
    pub fn of<'c>(
        asked: impl IntoIterator<Item = &'c CommitHash>,
        mut presence: impl FnMut(&CommitHash) -> Presence,
    ) -> Self {
        let mut answers = BTreeMap::new();
        for commit in asked {
            if !answers.contains_key(commit) {
                let answer = presence(commit);
                answers.insert(commit.clone(), answer);
            }
        }
        Self(answers)
    }

    /// What the repository answered of `commit`, if it was asked.
    pub fn of_commit(&self, commit: &CommitHash) -> Option<&Presence> {
        self.0.get(commit)
    }
}

/// The subject as its sender names it. A call is named with the session the
/// sender saw it in, which the intake checks against the call's own session.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SubjectAsked {
    /// A prompt, by its session and its prompt id.
    Prompt(PromptRef),
    /// A call, by the session the sender saw it in and its request id.
    Call {
        /// The session the sender saw the call in.
        session: SessionId,
        /// The request id of the call.
        request: RequestId,
    },
    /// A commit, by its full hash.
    Commit(CommitHash),
}

/// What a placement says of the place of its subject.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PlacementSays {
    /// The subject is in this piece of work.
    Work(WorkId),
    /// The subject is in no piece of work.
    NoWork,
    /// What was put before is withdrawn: the subject is back at its place
    /// without placements.
    Withdraw,
}

/// What a placement rests on. The words are fixed by the format.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Basis {
    /// A tie its sender made by comparing times, with the method that made it:
    /// an estimate made afterwards (REQ-11, REQ-40).
    Estimate,
    /// Said by a person or an agent, not made by comparing times.
    Stated,
    /// Put in to check the tool.
    Test,
}

impl Basis {
    /// Every basis, in the order of the type.
    pub const ALL: [Basis; 3] = [Basis::Estimate, Basis::Stated, Basis::Test];
}

/// What a placement rests on, with the method each basis carries: an estimate
/// always names the method that made it, so an estimate without one cannot be
/// held (ADR-110). [`Basis`] is its word.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Grounds {
    /// An estimate, with the method that made it.
    Estimate(MethodId),
    /// Said by a person or an agent, with a method when one is named.
    Stated(Option<MethodId>),
    /// Put in to check the tool, with a method when one is named.
    Test(Option<MethodId>),
}

impl Grounds {
    /// The grounds of `basis` with `method`, or none when the basis is an
    /// estimate and no method is named.
    pub fn of(basis: Basis, method: Option<MethodId>) -> Option<Self> {
        match basis {
            Basis::Estimate => method.map(Self::Estimate),
            Basis::Stated => Some(Self::Stated(method)),
            Basis::Test => Some(Self::Test(method)),
        }
    }

    /// The basis.
    pub fn basis(&self) -> Basis {
        match self {
            Self::Estimate(_) => Basis::Estimate,
            Self::Stated(_) => Basis::Stated,
            Self::Test(_) => Basis::Test,
        }
    }

    /// The method that made it, when one is named (always, for an estimate).
    pub fn method(&self) -> Option<&MethodId> {
        match self {
            Self::Estimate(method) => Some(method),
            Self::Stated(method) | Self::Test(method) => method.as_ref(),
        }
    }
}

/// The name of a placement in the ledger: a digest made outside the domain
/// from its subject and the placement it follows, and nothing more.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct PlacementKey([u8; 32]);

impl PlacementKey {
    /// Wraps a SHA-256 digest made outside the domain.
    pub fn from_sha256(bytes: &[u8; 32]) -> Self {
        Self(*bytes)
    }

    /// The digest as 64 lowercase hexadecimal characters.
    pub fn to_hex(&self) -> String {
        lower_hex(&self.0)
    }

    /// The key that `text` writes, as [`PlacementKey::to_hex`] makes it.
    ///
    /// # Errors
    ///
    /// [`WorkKeyError::NotLowerHex`]: the text is not 64 characters of `0-9`
    /// and `a-f`.
    pub fn from_hex(text: &str) -> Result<Self, WorkKeyError> {
        from_lower_hex::<32>(text)
            .map(Self)
            .ok_or(WorkKeyError::NotLowerHex)
    }
}

/// What a sender's key compares: the subject, what is said, the basis, the
/// method and the writer. The batch, the time received, the session it was
/// made in and the placement it follows are not in it, so the same send made
/// again under another batch is the same.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PlacementContent {
    subject: PlacementSubject,
    says: PlacementSays,
    grounds: Grounds,
    writer: WriterName,
}

impl PlacementContent {
    /// The content as a store reads it back, or as the intake makes it.
    pub fn new(
        subject: PlacementSubject,
        says: PlacementSays,
        grounds: Grounds,
        writer: WriterName,
    ) -> Self {
        Self {
            subject,
            says,
            grounds,
            writer,
        }
    }

    /// The subject.
    pub fn subject(&self) -> &PlacementSubject {
        &self.subject
    }

    /// What it says.
    pub fn says(&self) -> &PlacementSays {
        &self.says
    }

    /// What it rests on, with the method.
    pub fn grounds(&self) -> &Grounds {
        &self.grounds
    }

    /// Its basis.
    pub fn basis(&self) -> Basis {
        self.grounds.basis()
    }

    /// The method that made it, when one is named (always, for an estimate).
    pub fn method(&self) -> Option<&MethodId> {
        self.grounds.method()
    }

    /// The name its writer gives.
    pub fn writer(&self) -> &WriterName {
        &self.writer
    }
}

/// One placement, with the placement of the same subject it follows.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Placement {
    content: PlacementContent,
    after: Option<PlacementKey>,
    key: Option<SendKey>,
    batch: Option<BatchId>,
    placed_at: Timestamp,
    made_in: Option<SessionId>,
}

impl Placement {
    /// A placement as a store reads it back.
    pub fn new(
        content: PlacementContent,
        after: Option<PlacementKey>,
        key: Option<SendKey>,
        batch: Option<BatchId>,
        placed_at: Timestamp,
        made_in: Option<SessionId>,
    ) -> Self {
        Self {
            content,
            after,
            key,
            batch,
            placed_at,
            made_in,
        }
    }

    /// What a sender's key compares.
    pub fn content(&self) -> &PlacementContent {
        &self.content
    }

    /// The subject.
    pub fn subject(&self) -> &PlacementSubject {
        self.content.subject()
    }

    /// What it says.
    pub fn says(&self) -> &PlacementSays {
        self.content.says()
    }

    /// Its basis.
    pub fn basis(&self) -> Basis {
        self.content.basis()
    }

    /// The method that made it, when one is named.
    pub fn method(&self) -> Option<&MethodId> {
        self.content.method()
    }

    /// The name its writer gives.
    pub fn writer(&self) -> &WriterName {
        self.content.writer()
    }

    /// The placement of the same subject it follows, none for the first.
    pub fn after(&self) -> Option<&PlacementKey> {
        self.after.as_ref()
    }

    /// The key its sender gave, when one was given.
    pub fn key(&self) -> Option<&SendKey> {
        self.key.as_ref()
    }

    /// The batch it was sent in, when one was named.
    pub fn batch(&self) -> Option<&BatchId> {
        self.batch.as_ref()
    }

    /// When it was received: data, neither its order nor its name.
    pub fn placed_at(&self) -> Timestamp {
        self.placed_at
    }

    /// The session the command that received it ran in, when the agent's
    /// environment named one: data, read by no placement.
    pub fn made_in(&self) -> Option<&SessionId> {
        self.made_in.as_ref()
    }
}

/// A placement as the ledger keeps it: under its key.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct KeptPlacement {
    key: PlacementKey,
    placement: Placement,
}

impl KeptPlacement {
    /// A placement kept under `key`.
    pub fn new(key: PlacementKey, placement: Placement) -> Self {
        Self { key, placement }
    }

    /// Its key.
    pub fn key(&self) -> &PlacementKey {
        &self.key
    }

    /// The placement.
    pub fn placement(&self) -> &Placement {
        &self.placement
    }
}

/// The fact of a sender's key, kept apart from the placement that carries it,
/// so that the same key is not written twice. `after` is the last placement of
/// the subject's chain when the send was checked: it is not compared with the
/// content, and is read only when a send stopped between the key's file and
/// its placement.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SentKey {
    key: SendKey,
    content: PlacementContent,
    after: Option<PlacementKey>,
}

impl SentKey {
    /// A key as a store reads it back, or as the intake makes it.
    pub fn new(key: SendKey, content: PlacementContent, after: Option<PlacementKey>) -> Self {
        Self {
            key,
            content,
            after,
        }
    }

    /// The key.
    pub fn key(&self) -> &SendKey {
        &self.key
    }

    /// What was sent under it.
    pub fn content(&self) -> &PlacementContent {
        &self.content
    }

    /// The last placement of the subject's chain when the send was checked;
    /// none when it had none.
    pub fn after(&self) -> Option<&PlacementKey> {
        self.after.as_ref()
    }

    /// The same key's file, with the chain standing at `written`: the key the
    /// placement of an earlier line of the same batch, on the same subject, was
    /// kept under.
    pub fn following(&self, written: &PlacementKey) -> SentKey {
        SentKey {
            key: self.key.clone(),
            content: self.content.clone(),
            after: Some(*written),
        }
    }

    /// Whether `found`, the file kept under this key's name when this one was
    /// to be written, is this one: the same content, and the chain where it
    /// stood when it was checked.
    ///
    /// # Errors
    ///
    /// [`PlacementRefused::KeyDiffers`]: another send took the key at the same
    /// time with something else, or on a chain that stood elsewhere.
    pub fn against(&self, found: &SentKey) -> Result<(), PlacementRefused> {
        if found.content() == self.content() && found.after() == self.after() {
            Ok(())
        } else {
            Err(PlacementRefused::KeyDiffers(self.key.clone()))
        }
    }
}

/// How the placements of a subject fail to be one chain.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum ChainBreakage {
    /// Two placements or more follow the same one (or none).
    Branch,
    /// Placements follow one that the chain from the first does not reach.
    Unreached,
    /// A file under the subject's name could not be read, so the chain cannot
    /// be told.
    Unread,
}

impl ChainBreakage {
    /// Every breakage, in the order of the type.
    pub const ALL: [ChainBreakage; 3] = [
        ChainBreakage::Branch,
        ChainBreakage::Unreached,
        ChainBreakage::Unread,
    ];
}

/// The placements of a subject that are not one chain.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BrokenChain {
    subject: PlacementSubject,
    breakage: ChainBreakage,
    keys: Vec<PlacementKey>,
}

impl BrokenChain {
    /// The subject whose placements are not one chain.
    pub fn subject(&self) -> &PlacementSubject {
        &self.subject
    }

    /// How the chain is broken.
    pub fn breakage(&self) -> ChainBreakage {
        self.breakage
    }

    /// The keys of the placements that branch the chain or that it does not
    /// reach; for an unread file, the keys of the placements of the subject
    /// that could be read.
    pub fn keys(&self) -> &[PlacementKey] {
        &self.keys
    }
}

impl fmt::Display for BrokenChain {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let keys = self
            .keys
            .iter()
            .map(PlacementKey::to_hex)
            .collect::<Vec<_>>()
            .join(", ");
        match self.breakage {
            ChainBreakage::Branch => write!(
                f,
                "the work placements of a subject are not one chain: {keys} follow the same \
                 placement; move all of these work placement files but one out of the ledger"
            ),
            ChainBreakage::Unreached => write!(
                f,
                "the work placements of a subject are not one chain: {keys} follow a placement \
                 that is not kept; move these work placement files out of the ledger, or restore \
                 the placement they follow from a backup"
            ),
            ChainBreakage::Unread => write!(
                f,
                "a work placement file of a subject cannot be read, so its chain cannot be told; \
                 the file is among the damaged files of the place: restore it from a backup, or \
                 move it out of the ledger"
            ),
        }
    }
}

/// The placements of one subject.
#[derive(Debug, Clone, PartialEq, Eq)]
enum Chain {
    /// One chain, from the placement that follows none to the one no other
    /// follows.
    Whole(Vec<KeptPlacement>),
    /// Not one chain; the placements that could be read are kept, so that the
    /// one carrying a key is still found.
    Broken {
        broken: BrokenChain,
        kept: Vec<KeptPlacement>,
    },
}

impl Chain {
    /// Every placement of the subject that could be read.
    fn kept(&self) -> &[KeptPlacement] {
        match self {
            Chain::Whole(kept) | Chain::Broken { kept, .. } => kept,
        }
    }
}

/// The last placement of a subject's chain, for the intake to check a new one
/// against.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Head<'a> {
    /// The subject has no placement.
    Empty,
    /// This is the last placement.
    Last(&'a KeptPlacement),
    /// The placements are not one chain.
    Broken(&'a BrokenChain),
}

impl<'a> Head<'a> {
    /// The key of the last placement; none when there is none, or when the
    /// chain is broken (which the intake refuses before it asks).
    pub fn last_key(&self) -> Option<&'a PlacementKey> {
        match self {
            Head::Last(kept) => Some(kept.key()),
            Head::Empty | Head::Broken(_) => None,
        }
    }
}

/// What the placements of a subject say of its place now.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Current<'a> {
    /// No placement holds: the subject has none, or its last one is a
    /// withdraw.
    Nothing,
    /// The last placement holds.
    Placed(Late<'a>),
    /// The placements are not one chain.
    Broken(&'a BrokenChain),
}

/// A placement that holds: the last of its chain, saying a piece of work or
/// none.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Late<'a> {
    kept: &'a KeptPlacement,
    says: LateSays<'a>,
}

/// What a placement that holds says.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LateSays<'a> {
    /// The subject is in this piece of work.
    Work(&'a WorkId),
    /// The subject is in no piece of work.
    NoWork,
}

impl<'a> Late<'a> {
    /// The placement that holds, when its last placement says a piece of work
    /// or none; none for a withdraw.
    fn of(kept: &'a KeptPlacement) -> Option<Late<'a>> {
        let says = match kept.placement.says() {
            PlacementSays::Work(work) => LateSays::Work(work),
            PlacementSays::NoWork => LateSays::NoWork,
            PlacementSays::Withdraw => return None,
        };
        Some(Late { kept, says })
    }

    /// What it says.
    pub fn says(&self) -> LateSays<'a> {
        self.says
    }

    /// The placement.
    pub fn placement(&self) -> &'a Placement {
        &self.kept.placement
    }

    /// Its key.
    pub fn key(&self) -> &'a PlacementKey {
        &self.kept.key
    }
}

/// The placements of the ledger, in one chain for each subject; a subject whose
/// placements are not one chain is held as broken, never as an error.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Placements {
    chains: BTreeMap<PlacementSubject, Chain>,
    by_key: BTreeMap<SendKey, (PlacementSubject, PlacementKey)>,
}

impl Placements {
    /// Puts each subject's placements in one chain, from the one that follows
    /// none to the one no other follows. A subject in `unread` (a file under
    /// its name could not be read) is broken whatever was read of it; one with
    /// two placements that follow the same one is a branch; one with placements
    /// the chain from the first does not reach is unreached.
    pub fn new(kept: Vec<KeptPlacement>, unread: BTreeSet<PlacementSubject>) -> Placements {
        let mut by_subject: BTreeMap<PlacementSubject, Vec<KeptPlacement>> = BTreeMap::new();
        for one in kept {
            by_subject
                .entry(one.placement.subject().clone())
                .or_default()
                .push(one);
        }
        for subject in &unread {
            by_subject.entry(subject.clone()).or_default();
        }
        let mut chains = BTreeMap::new();
        for (subject, placements) in by_subject {
            let chain = if unread.contains(&subject) {
                let keys: BTreeSet<PlacementKey> = placements.iter().map(|one| one.key).collect();
                Chain::Broken {
                    broken: BrokenChain {
                        subject: subject.clone(),
                        breakage: ChainBreakage::Unread,
                        keys: keys.into_iter().collect(),
                    },
                    kept: placements,
                }
            } else {
                chain_of(&subject, placements)
            };
            chains.insert(subject, chain);
        }
        let mut by_key = BTreeMap::new();
        for (subject, chain) in &chains {
            for one in chain.kept() {
                if let Some(sent) = one.placement.key() {
                    by_key
                        .entry(sent.clone())
                        .or_insert_with(|| (subject.clone(), one.key));
                }
            }
        }
        Placements { chains, by_key }
    }

    /// The last placement of the subject, for the intake.
    pub fn head(&self, subject: &PlacementSubject) -> Head<'_> {
        match self.chains.get(subject) {
            None => Head::Empty,
            Some(Chain::Whole(kept)) => kept.last().map_or(Head::Empty, Head::Last),
            Some(Chain::Broken { broken, .. }) => Head::Broken(broken),
        }
    }

    /// What the placements of the subject say of its place now: the one
    /// reading of a subject's chain for a place.
    pub fn current(&self, subject: &PlacementSubject) -> Current<'_> {
        self.current_of(subject, |_| true)
    }

    /// What the placements of the subject say of its place when a placement
    /// of basis `estimate` decides nothing (REQ-11, ADR-111): the last
    /// placement of its chain whose basis is not `estimate`, read as
    /// [`Placements::current`] reads the last, so a withdraw among them
    /// returns the subject to its place without placements; nothing when
    /// every placement of the chain is an estimate's. A chain that is not one
    /// is broken here too.
    pub fn current_without_estimates(&self, subject: &PlacementSubject) -> Current<'_> {
        self.current_of(subject, |kept| kept.placement.basis() != Basis::Estimate)
    }

    /// The one reading of a subject's chain for a place: its last placement
    /// that `acts`, when it says a piece of work or none.
    fn current_of(
        &self,
        subject: &PlacementSubject,
        acts: impl Fn(&KeptPlacement) -> bool,
    ) -> Current<'_> {
        match self.chains.get(subject) {
            None => Current::Nothing,
            Some(Chain::Whole(kept)) => kept
                .iter()
                .rev()
                .find(|one| acts(one))
                .and_then(Late::of)
                .map_or(Current::Nothing, Current::Placed),
            Some(Chain::Broken { broken, .. }) => Current::Broken(broken),
        }
    }

    /// The placement that carries the sender's `key`, whether or not its
    /// subject's chain is whole.
    pub fn sent(&self, key: &SendKey) -> Option<&KeptPlacement> {
        let (subject, placement) = self.by_key.get(key)?;
        self.chains
            .get(subject)?
            .kept()
            .iter()
            .find(|one| one.key == *placement)
    }

    /// Every subject with a chain, whole or broken, in the order of the
    /// subjects.
    pub fn subjects(&self) -> impl Iterator<Item = &PlacementSubject> {
        self.chains.keys()
    }

    /// Every subject whose placements are not one chain, in the order of the
    /// subjects.
    pub fn broken(&self) -> impl Iterator<Item = &BrokenChain> {
        self.chains.values().filter_map(|chain| match chain {
            Chain::Whole(_) => None,
            Chain::Broken { broken, .. } => Some(broken),
        })
    }
}

/// The chain of one subject's placements, or how it is broken.
fn chain_of(subject: &PlacementSubject, placements: Vec<KeptPlacement>) -> Chain {
    let mut followers: BTreeMap<Option<PlacementKey>, Vec<PlacementKey>> = BTreeMap::new();
    for one in &placements {
        followers
            .entry(one.placement.after)
            .or_default()
            .push(one.key);
    }
    let branch: BTreeSet<PlacementKey> = followers
        .values()
        .filter(|keys| keys.len() > 1)
        .flatten()
        .copied()
        .collect();
    if !branch.is_empty() {
        return broken(subject, ChainBreakage::Branch, branch, placements);
    }
    let mut next: BTreeMap<Option<PlacementKey>, &KeptPlacement> = placements
        .iter()
        .map(|one| (one.placement.after, one))
        .collect();
    let mut order = Vec::new();
    let mut after = None;
    while let Some(one) = next.remove(&after) {
        after = Some(one.key);
        order.push(one.clone());
    }
    if !next.is_empty() {
        let unreached: BTreeSet<PlacementKey> = next.values().map(|one| one.key).collect();
        return broken(subject, ChainBreakage::Unreached, unreached, placements);
    }
    Chain::Whole(order)
}

fn broken(
    subject: &PlacementSubject,
    breakage: ChainBreakage,
    keys: BTreeSet<PlacementKey>,
    kept: Vec<KeptPlacement>,
) -> Chain {
    Chain::Broken {
        broken: BrokenChain {
            subject: subject.clone(),
            breakage,
            keys: keys.into_iter().collect(),
        },
        kept,
    }
}

/// A placement the intake accepted, ready to be written, and the file of its
/// sender's key to write before it when the key is new. Only the intake makes
/// one.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CheckedPlacement {
    placement: Placement,
    sent: Option<SentKey>,
}

impl CheckedPlacement {
    /// A placement and its key's file as given, unchecked, for the tests of a
    /// store.
    #[cfg(test)]
    pub(crate) fn unchecked(placement: Placement, sent: Option<SentKey>) -> Self {
        Self { placement, sent }
    }

    /// The placement to write.
    pub fn placement(&self) -> &Placement {
        &self.placement
    }

    /// The file of the sender's key to write before the placement, when the
    /// key is new.
    pub fn sent_key(&self) -> Option<&SentKey> {
        self.sent.as_ref()
    }

    /// The placement `asked` makes, after the last placement of its subject, or
    /// why it is refused (ADR-110). `sent` is the file of the sender's key
    /// when the ledger holds one; `at` is when it is received, and `made_in`
    /// the session the command ran in: data, neither compared nor ordered.
    ///
    /// The checks, in order: the ledger knows the subject (and, for a call, the
    /// session sent is the call's); the work it names was made known by a start
    /// or a declaration; an estimate names its method; the subject's chain is
    /// one; the sender's key; a withdraw has something to withdraw.
    ///
    /// # Errors
    ///
    /// [`PlacementRefused`], each variant as its doc says.
    #[allow(clippy::too_many_arguments)]
    pub fn of(
        asked: PlacementAsked,
        writer: WriterName,
        batch: Option<BatchId>,
        known: &KnownSubjects<'_>,
        declared: &DeclaredWork<'_>,
        placements: &Placements,
        sent: Option<&SentKey>,
        at: Timestamp,
        made_in: Option<SessionId>,
    ) -> Result<Checked, PlacementRefused> {
        let given = Given {
            writer,
            batch,
            known,
            declared,
            at,
            made_in,
        };
        check(asked, &given, &Overlay::of(placements), sent).map(|lined| match lined {
            Lined::New { checked, .. } => Checked::New(checked),
            Lined::Already(already) => Checked::Already(already),
            Lined::KeyOnly { sent, .. } => Checked::KeyOnly(sent),
        })
    }

    /// Whether `kept`, found under the name this placement would take (its
    /// subject and the placement it follows), is the same placement: it has the
    /// same content and the same key. The batch, the time and the session are
    /// data and are not compared (ADR-94).
    ///
    /// # Errors
    ///
    /// [`PlacementRefused::Differs`]: another placement was written after the
    /// same one first.
    pub fn against(&self, kept: &KeptPlacement) -> Result<(), PlacementRefused> {
        let found = kept.placement();
        if found.content() == self.placement.content() && found.key() == self.placement.key() {
            Ok(())
        } else {
            Err(PlacementRefused::Differs)
        }
    }

    /// Whether `found`, the file kept under the name of this placement's key
    /// when its file was to be written, is the one this placement would write:
    /// the same content, and the chain where it stood when it was checked.
    ///
    /// # Errors
    ///
    /// [`PlacementRefused::KeyDiffers`]: another send took the key at the same
    /// time with something else, or on a chain that stood elsewhere.
    pub fn against_sent(&self, found: &SentKey) -> Result<(), PlacementRefused> {
        match &self.sent {
            Some(sent) => sent.against(found),
            None => Ok(()),
        }
    }

    /// The same placement, following `written`: the key the placement of an
    /// earlier line of the same batch, on the same subject, was kept under. Only
    /// a line [`CheckedBatch::follows`] names takes it; the key's file follows
    /// it too.
    pub fn following(&self, written: &PlacementKey) -> CheckedPlacement {
        let mut placement = self.placement.clone();
        placement.after = Some(*written);
        let sent = self.sent.as_ref().map(|sent| sent.following(written));
        CheckedPlacement { placement, sent }
    }
}

/// What a sender asks of the intake: one placement, or one line of a batch.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PlacementAsked {
    /// The subject, as the sender names it.
    pub subject: SubjectAsked,
    /// What it says of the subject's place.
    pub says: PlacementSays,
    /// Its basis.
    pub basis: Basis,
    /// The method that made it; required for an estimate.
    pub method: Option<MethodId>,
    /// The sender's name for this send, when it gives one.
    pub key: Option<SendKey>,
}

/// What the intake made of a placement asked for.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Checked {
    /// A new placement, to be written.
    New(Box<CheckedPlacement>),
    /// What it says is already kept, and nothing is to be written.
    Already(Already),
    /// What it says is already kept (a withdraw after a withdraw), and the key
    /// it is sent under is new: only the key's file is written, with the last
    /// placement of the chain, so that the same send made again after the
    /// chain moved is refused and not taken as a new one (ADR-110).
    KeyOnly(Box<SentKey>),
}

/// Why a placement asked for is already kept.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Already {
    /// The ledger keeps a placement with the same key and the same content:
    /// this one.
    Sent(PlacementKey),
    /// An earlier line of the same batch has the same key and the same
    /// content: this line of it, counted from 0.
    SentEarlier(usize),
    /// A withdraw, and the last placement of the subject is a withdraw.
    WithdrawnAlready,
}

/// Why a placement is not accepted. Nothing is written for it.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum PlacementRefused {
    /// The ledger holds no submission, no stamp and no call of the prompt.
    #[error(
        "the ledger holds no submission, stamp or call of this prompt; check the session and \
         the prompt id, or import the session's records first"
    )]
    UnknownPrompt,
    /// The ledger holds no call with the request id.
    #[error(
        "the ledger holds no call with this request id; check it, or import the session's \
         records first"
    )]
    UnknownCall,
    /// The call is of another session than the one sent: the line the sender
    /// saw is a copy of the response in another session's records.
    #[error(
        "the call with this request id is of the session {}, not of the one given; send the \
         call's own session",
        .call_session.as_str()
    )]
    CallSessionDiffers {
        /// The session of the call.
        call_session: SessionId,
    },
    /// No start and no declaration made the work known.
    #[error(
        "no start or declaration made the work {} known; declare it with `tokenprobe work \
         declare {}`",
        .0.as_str(),
        .0.as_str()
    )]
    Undeclared(WorkId),
    /// An estimate that names no method.
    #[error("a placement of basis estimate names the method that made it; give `--method <ID>`")]
    MethodMissing,
    /// A withdraw, and the subject has no placement.
    #[error("the subject has no work placement to withdraw")]
    NothingToWithdraw,
    /// The key is kept with something else: by another send, or by another
    /// writer.
    #[error(
        "the key {} was sent before with another subject, saying, basis, method or writer; send \
         this under a new key",
        .0.as_str()
    )]
    KeyDiffers(SendKey),
    /// The file of the key is kept and its placement is not, and the subject's
    /// chain has moved since the send was checked.
    #[error(
        "the send of the key {} stopped before its placement was written, and the subject has \
         been placed since; look at the subject's place, and send under a new key if this is \
         still to hold",
        .key.as_str()
    )]
    KeyChainMoved {
        /// The key.
        key: SendKey,
    },
    /// The subject's placements are not one chain.
    #[error(
        "the work placements of this subject are not one chain, so nothing is put after them; \
         `tokenprobe export --format json` names the subject's files under `placed.late`"
    )]
    ChainBroken(ChainBreakage),
    /// Another placement was written after the same one at the same time.
    #[error(
        "another command placed this subject at the same time; run the command again to put \
         this placement after that one"
    )]
    Differs,
    /// The repository the evidence is read from has no commit of this hash.
    #[error(
        "the repository has no commit {}; check the hash, or give the repository that has it \
         with `--repository <DIR>`",
        .0.as_str()
    )]
    CommitNotInRepository(CommitHash),
    /// The repository could not say whether it has the commit; git's reason.
    #[error("the repository could not say whether it has the commit {}: {reason}", .commit.as_str())]
    RepositoryUnreadable {
        /// The commit asked.
        commit: CommitHash,
        /// What git answered.
        reason: String,
    },
}

/// The subjects the ledger knows: the calls by their request ids, and the
/// prompts the calls carry, the submissions and the stamps name, and a route
/// reaches through the records of runs (the prompts the hook's ties and the
/// main run's tool uses carry, and those the instructions of the main run
/// name). The one set both a reader of the placements and the intake of
/// `work place` know subjects by (ADR-110).
#[derive(Debug, Clone)]
pub struct KnownSubjects<'a> {
    calls: BTreeMap<&'a RequestId, &'a SessionId>,
    prompts: BTreeSet<PromptRef>,
    /// The intake's: what the repository answered of the commits of one send.
    commits: CommitPresence,
}

impl<'a> KnownSubjects<'a> {
    /// What `calls`, `submissions`, `stamps`, the tool call records `records`
    /// and the instructions `instructions` make known.
    pub fn of(
        calls: &'a Calls,
        submissions: &Submissions,
        stamps: &Stamps,
        records: &ToolCallRecords,
        instructions: &CallInstructions,
    ) -> Self {
        let mut by_request = BTreeMap::new();
        let mut prompts = BTreeSet::new();
        for call in calls.iter() {
            by_request.insert(call.request_id(), call.session());
            if let Measured::Present(prompt) = call.prompt() {
                prompts.insert(PromptRef::new(call.session().clone(), prompt.clone()));
            }
        }
        prompts.extend(submissions.prompts().cloned());
        prompts.extend(stamps.prompts().cloned());
        // A prompt reached only through a route, which no call carries and no
        // hook took: a subagent's call reaches it by the records of its run.
        prompts.extend(records.prompts());
        prompts.extend(instructions.prompts());
        Self {
            calls: by_request,
            prompts,
            commits: CommitPresence::default(),
        }
    }

    /// The intake's: what the repository answered, at receipt, of the commits
    /// of one send. A commit the repository was not asked of is refused as not
    /// in it.
    pub fn with_presence(self, commits: CommitPresence) -> Self {
        Self { commits, ..self }
    }

    /// Every subject known: the calls by their request ids, then the prompts.
    /// No commit: the commits a reader of the placements names a file by are
    /// given apart from this set (ADR-114).
    pub fn subjects(&self) -> impl Iterator<Item = PlacementSubject> + '_ {
        self.calls
            .keys()
            .map(|request| PlacementSubject::Call((*request).clone()))
            .chain(self.prompts.iter().cloned().map(PlacementSubject::Prompt))
    }

    /// The subject `asked` names, or why it is not one the ledger knows.
    ///
    /// # Errors
    ///
    /// [`PlacementRefused::UnknownPrompt`], [`PlacementRefused::UnknownCall`],
    /// [`PlacementRefused::CallSessionDiffers`],
    /// [`PlacementRefused::CommitNotInRepository`] and
    /// [`PlacementRefused::RepositoryUnreadable`].
    pub fn subject(&self, asked: &SubjectAsked) -> Result<PlacementSubject, PlacementRefused> {
        match asked {
            SubjectAsked::Prompt(prompt) => {
                if self.prompts.contains(prompt) {
                    Ok(PlacementSubject::Prompt(prompt.clone()))
                } else {
                    Err(PlacementRefused::UnknownPrompt)
                }
            }
            SubjectAsked::Call { session, request } => match self.calls.get(request) {
                None => Err(PlacementRefused::UnknownCall),
                Some(own) if *own != session => Err(PlacementRefused::CallSessionDiffers {
                    call_session: (*own).clone(),
                }),
                Some(_) => Ok(PlacementSubject::Call(request.clone())),
            },
            SubjectAsked::Commit(commit) => match self.commits.of_commit(commit) {
                Some(Presence::Present) => Ok(PlacementSubject::Commit(commit.clone())),
                Some(Presence::Unreadable(reason)) => Err(PlacementRefused::RepositoryUnreadable {
                    commit: commit.clone(),
                    reason: reason.clone(),
                }),
                Some(Presence::Missing) | None => {
                    Err(PlacementRefused::CommitNotInRepository(commit.clone()))
                }
            },
        }
    }
}

/// What every line of one send shares.
struct Given<'g, 'a> {
    writer: WriterName,
    batch: Option<BatchId>,
    known: &'g KnownSubjects<'a>,
    declared: &'g DeclaredWork<'a>,
    at: Timestamp,
    made_in: Option<SessionId>,
}

/// Where a subject's chain stands for a check: as the ledger holds it, or
/// after a line of the same batch.
enum Standing<'p> {
    Empty,
    Kept(&'p KeptPlacement),
    Line { line: usize, withdraw: bool },
    Broken(ChainBreakage),
}

/// The placements of the ledger, and what the lines of a batch accepted so far
/// would add to them.
struct Overlay<'p> {
    placements: &'p Placements,
    heads: BTreeMap<PlacementSubject, (usize, bool)>,
    keys: BTreeMap<SendKey, (usize, PlacementContent)>,
}

impl<'p> Overlay<'p> {
    fn of(placements: &'p Placements) -> Self {
        Self {
            placements,
            heads: BTreeMap::new(),
            keys: BTreeMap::new(),
        }
    }

    fn standing(&self, subject: &PlacementSubject) -> Standing<'p> {
        if let Some((line, withdraw)) = self.heads.get(subject) {
            return Standing::Line {
                line: *line,
                withdraw: *withdraw,
            };
        }
        match self.placements.head(subject) {
            Head::Empty => Standing::Empty,
            Head::Last(kept) => Standing::Kept(kept),
            Head::Broken(broken) => Standing::Broken(broken.breakage()),
        }
    }

    /// What an accepted line of the batch leaves for the lines after it.
    fn accept(&mut self, line: usize, checked: &CheckedPlacement) {
        let placement = checked.placement();
        let withdraw = matches!(placement.says(), PlacementSays::Withdraw);
        self.heads
            .insert(placement.subject().clone(), (line, withdraw));
        if let Some(key) = placement.key() {
            self.keys
                .insert(key.clone(), (line, placement.content().clone()));
        }
    }

    /// What a line of the batch that keeps only its key's file leaves: the key
    /// is sent, and the chain does not move.
    fn accept_key(&mut self, line: usize, sent: &SentKey) {
        self.keys
            .insert(sent.key().clone(), (line, sent.content().clone()));
    }
}

/// What one check came to, with the line of the batch the placement follows.
enum Lined {
    New {
        checked: Box<CheckedPlacement>,
        follows: Option<usize>,
    },
    Already(Already),
    KeyOnly {
        sent: Box<SentKey>,
        follows: Option<usize>,
    },
}

/// The one check of a placement (ADR-110), on the ledger's placements and what
/// the earlier lines of its batch would add.
fn check(
    asked: PlacementAsked,
    given: &Given<'_, '_>,
    overlay: &Overlay<'_>,
    sent: Option<&SentKey>,
) -> Result<Lined, PlacementRefused> {
    let subject = given.known.subject(&asked.subject)?;
    if let PlacementSays::Work(work) = &asked.says
        && !given.declared.placeable(work)
    {
        return Err(PlacementRefused::Undeclared(work.clone()));
    }
    let Some(grounds) = Grounds::of(asked.basis, asked.method) else {
        return Err(PlacementRefused::MethodMissing);
    };
    let standing = overlay.standing(&subject);
    let (after, follows) = match &standing {
        Standing::Broken(breakage) => return Err(PlacementRefused::ChainBroken(*breakage)),
        Standing::Empty => (None, None),
        Standing::Kept(kept) => (Some(*kept.key()), None),
        // The key of an earlier line is known once it is written: the writer
        // puts it in (`CheckedPlacement::following`).
        Standing::Line { line, .. } => (None, Some(*line)),
    };
    let content = PlacementContent::new(subject, asked.says, grounds, given.writer.clone());
    let mut key_file = None;
    if let Some(key) = &asked.key {
        if let Some((line, earlier)) = overlay.keys.get(key) {
            return if *earlier == content {
                Ok(Lined::Already(Already::SentEarlier(*line)))
            } else {
                Err(PlacementRefused::KeyDiffers(key.clone()))
            };
        }
        if let Some(carrier) = overlay.placements.sent(key) {
            return if *carrier.placement().content() == content {
                Ok(Lined::Already(Already::Sent(*carrier.key())))
            } else {
                Err(PlacementRefused::KeyDiffers(key.clone()))
            };
        }
        match sent {
            Some(kept) if *kept.content() != content => {
                return Err(PlacementRefused::KeyDiffers(key.clone()));
            }
            // A send stopped between the key's file and its placement: it goes on
            // only where the chain stood when it was checked.
            Some(kept) => {
                let stands = match &standing {
                    Standing::Empty => kept.after().is_none(),
                    Standing::Kept(last) => kept.after() == Some(last.key()),
                    Standing::Line { .. } | Standing::Broken(_) => false,
                };
                if !stands {
                    return Err(PlacementRefused::KeyChainMoved { key: key.clone() });
                }
            }
            None => key_file = Some(SentKey::new(key.clone(), content.clone(), after)),
        }
    }
    if matches!(content.says(), PlacementSays::Withdraw) {
        let withdrawn = match &standing {
            Standing::Empty => return Err(PlacementRefused::NothingToWithdraw),
            Standing::Kept(last) => matches!(last.placement().says(), PlacementSays::Withdraw),
            Standing::Line { withdraw, .. } => *withdraw,
            Standing::Broken(_) => false,
        };
        if withdrawn {
            // Nothing is placed; a new key still keeps its file, with the last
            // placement of the chain, so that a send made again once the chain
            // moved is refused and does not withdraw what was put after.
            return Ok(match key_file {
                Some(sent) => Lined::KeyOnly {
                    sent: Box::new(sent),
                    follows,
                },
                None => Lined::Already(Already::WithdrawnAlready),
            });
        }
    }
    let placement = Placement::new(
        content,
        after,
        asked.key,
        given.batch.clone(),
        given.at,
        given.made_in.clone(),
    );
    Ok(Lined::New {
        checked: Box::new(CheckedPlacement {
            placement,
            sent: key_file,
        }),
        follows,
    })
}

/// The result of one line of a batch: what the check made of it, and what
/// writing it came to.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum LineResult {
    /// It was written now (or, while checking, would be).
    Kept,
    /// What it says was already kept; nothing was written for it.
    Already,
    /// It is refused, for this reason.
    Refused(PlacementRefused),
    /// It could not be checked: it rests on an earlier line that was refused.
    NotChecked,
    /// It was accepted and not written: another line was refused, or the
    /// writing stopped before it.
    NotWritten,
}

/// How much of a batch was written.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Written {
    /// Every line was written or was already kept.
    All,
    /// No line was written, and some line was not already kept.
    None,
    /// Some lines were written and some were not.
    Part,
}

impl Written {
    /// What `lines` came to: all when every line is kept or already, none when
    /// no line is kept and another is not already, part otherwise.
    pub fn of(lines: &[LineResult]) -> Written {
        let done = |line: &LineResult| matches!(line, LineResult::Kept | LineResult::Already);
        if lines.iter().all(done) {
            Written::All
        } else if lines.iter().any(|line| matches!(line, LineResult::Kept)) {
            Written::Part
        } else {
            Written::None
        }
    }
}

/// A batch the intake accepted whole: every line checked, each on what the
/// lines before it leave (ADR-110). Made only by [`CheckedBatch::of`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CheckedBatch {
    lines: Vec<Checked>,
    follows: Vec<Option<usize>>,
    followed: BTreeSet<usize>,
}

impl CheckedBatch {
    /// Checks every line of `asked` in order, each on the ledger's placements
    /// and what the accepted lines before it would add: the last placement of
    /// a subject, and the keys sent. `sent` gives the file of a key the ledger
    /// holds.
    ///
    /// # Errors
    ///
    /// When a line is refused, the result of every line: `Refused` with its
    /// reason, `NotChecked` for a line whose subject or key an earlier refused
    /// line also names (what it rests on cannot be told), `Already` for a line
    /// already kept, and `NotWritten` for a line that would have been written.
    #[allow(clippy::too_many_arguments)]
    pub fn of(
        asked: Vec<PlacementAsked>,
        writer: WriterName,
        batch: Option<BatchId>,
        known: &KnownSubjects<'_>,
        declared: &DeclaredWork<'_>,
        placements: &Placements,
        sent: &dyn Fn(&SendKey) -> Option<SentKey>,
        at: Timestamp,
        made_in: Option<SessionId>,
    ) -> Result<CheckedBatch, Vec<LineResult>> {
        let given = Given {
            writer,
            batch,
            known,
            declared,
            at,
            made_in,
        };
        let mut overlay = Overlay::of(placements);
        let mut lines = Vec::new();
        let mut follows = Vec::new();
        let mut results = Vec::new();
        let mut refused = false;
        let mut unsure_subjects = BTreeSet::new();
        let mut unsure_keys = BTreeSet::new();
        for (line, one) in asked.into_iter().enumerate() {
            let subject = known.subject(&one.subject).ok();
            let rests_on_refused = subject
                .as_ref()
                .is_some_and(|subject| unsure_subjects.contains(subject))
                || one
                    .key
                    .as_ref()
                    .is_some_and(|key| unsure_keys.contains(key));
            if rests_on_refused {
                if let Some(subject) = subject {
                    unsure_subjects.insert(subject);
                }
                if let Some(key) = one.key.clone() {
                    unsure_keys.insert(key);
                }
                results.push(LineResult::NotChecked);
                continue;
            }
            let file = one.key.as_ref().and_then(sent);
            let key = one.key.clone();
            match check(one, &given, &overlay, file.as_ref()) {
                Ok(Lined::New {
                    checked,
                    follows: on,
                }) => {
                    overlay.accept(line, &checked);
                    results.push(LineResult::NotWritten);
                    lines.push(Checked::New(checked));
                    follows.push(on);
                }
                Ok(Lined::Already(already)) => {
                    results.push(LineResult::Already);
                    lines.push(Checked::Already(already));
                    follows.push(None);
                }
                Ok(Lined::KeyOnly { sent, follows: on }) => {
                    // The key's file is still to be written: if another line
                    // is refused, this line is not done.
                    overlay.accept_key(line, &sent);
                    results.push(LineResult::NotWritten);
                    lines.push(Checked::KeyOnly(sent));
                    follows.push(on);
                }
                Err(reason) => {
                    refused = true;
                    if let Some(subject) = subject {
                        unsure_subjects.insert(subject);
                    }
                    if let Some(key) = key {
                        unsure_keys.insert(key);
                    }
                    results.push(LineResult::Refused(reason));
                }
            }
        }
        if refused {
            return Err(results);
        }
        let followed = follows.iter().flatten().copied().collect();
        Ok(CheckedBatch {
            lines,
            follows,
            followed,
        })
    }

    /// Every line, in the order given.
    pub fn lines(&self) -> &[Checked] {
        &self.lines
    }

    /// The earlier line of the batch whose placement the placement of `line`
    /// follows (the same subject): its key is put in when it is written.
    pub fn follows(&self, line: usize) -> Option<usize> {
        self.follows.get(line).copied().flatten()
    }

    /// Whether a later line follows the placement of `line`, so that the key it
    /// is kept under is needed.
    pub fn is_followed(&self, line: usize) -> bool {
        self.followed.contains(&line)
    }
}

/// A declaration of a piece of work: its id and its label, without a scope.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WorkDeclaration {
    work: WorkId,
    label: Option<WorkLabel>,
    declared_at: Timestamp,
    made_in: Option<SessionId>,
}

impl WorkDeclaration {
    /// A declaration as a store reads it back.
    pub fn new(
        work: WorkId,
        label: Option<WorkLabel>,
        declared_at: Timestamp,
        made_in: Option<SessionId>,
    ) -> Self {
        Self {
            work,
            label,
            declared_at,
            made_in,
        }
    }

    /// The work it declares.
    pub fn work(&self) -> &WorkId {
        &self.work
    }

    /// The word the work is shown with, when one was given.
    pub fn label(&self) -> Option<&WorkLabel> {
        self.label.as_ref()
    }

    /// When it was made: data, not its order.
    pub fn declared_at(&self) -> Timestamp {
        self.declared_at
    }

    /// The session the command that made it ran in, when the agent's
    /// environment named one: data.
    pub fn made_in(&self) -> Option<&SessionId> {
        self.made_in.as_ref()
    }
}

/// The declarations of the ledger, one for each piece of work.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct WorkDeclarations(BTreeMap<WorkId, WorkDeclaration>);

impl WorkDeclarations {
    /// The declarations a store read. A store keeps one for each piece of work;
    /// were two of one work given, the first is the one held.
    pub fn new(kept: impl IntoIterator<Item = WorkDeclaration>) -> Self {
        let mut by_work = BTreeMap::new();
        for declaration in kept {
            by_work
                .entry(declaration.work.clone())
                .or_insert(declaration);
        }
        Self(by_work)
    }

    /// The declaration of `work`, when there is one.
    pub fn of(&self, work: &WorkId) -> Option<&WorkDeclaration> {
        self.0.get(work)
    }

    /// Every declaration, in the order of the ids.
    pub fn iter(&self) -> impl Iterator<Item = &WorkDeclaration> {
        self.0.values()
    }
}

/// A declaration the intake accepted, ready to be written. Only the intake
/// makes one.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CheckedDeclaration {
    declaration: WorkDeclaration,
}

impl CheckedDeclaration {
    /// A declaration as given, unchecked, for the tests of a store.
    #[cfg(test)]
    pub(crate) fn unchecked(declaration: WorkDeclaration) -> Self {
        Self { declaration }
    }

    /// The declaration to write.
    pub fn declaration(&self) -> &WorkDeclaration {
        &self.declaration
    }

    /// The declaration of `work` with `label`, or why it is refused (ADR-110).
    /// A piece of work is declared once: the same label again, or no label
    /// again, is already kept. A label that differs from the one a start or the
    /// declaration gave is refused.
    ///
    /// # Errors
    ///
    /// [`WorkRefused::DeclarationLabelDiffers`].
    pub fn of(
        work: WorkId,
        label: Option<WorkLabel>,
        marks: &WorkMarks,
        declarations: &WorkDeclarations,
        at: Timestamp,
        made_in: Option<SessionId>,
    ) -> Result<DeclarationChecked, WorkRefused> {
        if let Some(kept) = declarations.of(&work) {
            return if kept.label() == label.as_ref() {
                Ok(DeclarationChecked::Already)
            } else {
                Err(WorkRefused::DeclarationLabelDiffers {
                    work,
                    kept: kept.label().cloned(),
                    wanted: label,
                })
            };
        }
        if let (Some(wanted), Some(started)) = (&label, marks.label_of(&work))
            && wanted != started
        {
            return Err(WorkRefused::DeclarationLabelDiffers {
                kept: Some(started.clone()),
                wanted: label,
                work,
            });
        }
        Ok(DeclarationChecked::New(CheckedDeclaration {
            declaration: WorkDeclaration::new(work, label, at, made_in),
        }))
    }

    /// Whether `kept`, found under the name of this declaration's work, is the
    /// same declaration: it gives the same label. The time and the session are
    /// data and are not compared.
    ///
    /// # Errors
    ///
    /// [`WorkRefused::DeclarationLabelDiffers`]: another declaration of the
    /// work was written first with another label.
    pub fn against(&self, kept: &WorkDeclaration) -> Result<(), WorkRefused> {
        if kept.label() == self.declaration.label() {
            Ok(())
        } else {
            Err(WorkRefused::DeclarationLabelDiffers {
                work: self.declaration.work().clone(),
                kept: kept.label().cloned(),
                wanted: self.declaration.label().cloned(),
            })
        }
    }
}

/// What the intake made of a declaration asked for.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DeclarationChecked {
    /// A new declaration, to be written.
    New(CheckedDeclaration),
    /// The work is declared with the same label; nothing is to be written.
    Already,
}

/// The pieces of work a start or a declaration made known: the one place that
/// says where a placement may put a subject, which label a piece of work has
/// and which work is declared. Whether a continue may name a piece of work is
/// not read here.
#[derive(Debug, Clone, Copy)]
pub struct DeclaredWork<'a> {
    marks: &'a WorkMarks,
    declarations: &'a WorkDeclarations,
}

impl<'a> DeclaredWork<'a> {
    /// The starts of `marks` and the declarations, read together.
    pub fn of(marks: &'a WorkMarks, declarations: &'a WorkDeclarations) -> Self {
        Self {
            marks,
            declarations,
        }
    }

    /// Whether a placement may put a subject in `work`: a start or a
    /// declaration made it known. A work statement names only such work
    /// ([`CheckedStatement::of`](super::work::CheckedStatement::of)).
    pub fn placeable(&self, work: &WorkId) -> bool {
        self.marks.declared(work) || self.declarations.of(work).is_some()
    }

    /// The word `work` is shown with: the label its start or its declaration
    /// gave. Labels that differ are refused when they are made; were two given
    /// all the same, the first in the order of the words is the one read.
    pub fn label_of(&self, work: &WorkId) -> Option<&'a WorkLabel> {
        let started = self.marks.label_of(work);
        let declared = self.declarations.of(work).and_then(WorkDeclaration::label);
        match (started, declared) {
            (Some(one), Some(other)) => Some(one.min(other)),
            (one, other) => one.or(other),
        }
    }

    /// Every piece of work a start or a declaration made known, each once, in
    /// the order of the ids.
    pub fn declared_work(&self) -> BTreeSet<&'a WorkId> {
        let mut all = self.marks.declared_work();
        all.extend(self.declarations.iter().map(WorkDeclaration::work));
        all
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::domain::ids::PromptId;
    use crate::domain::work::{KeptWorkMark, MadeBy, WorkMark, WorkMarkKey, WorkSays, WorkScope};

    fn session() -> SessionId {
        SessionId::try_from("sess_01").expect("valid")
    }

    fn prompt_subject() -> PlacementSubject {
        PlacementSubject::Prompt(PromptRef::new(
            session(),
            PromptId::try_from("prompt_01").expect("valid"),
        ))
    }

    fn call_subject() -> PlacementSubject {
        PlacementSubject::Call(RequestId::try_from("req_01").expect("valid"))
    }

    fn work(text: &str) -> WorkId {
        WorkId::try_from(text).expect("valid")
    }

    fn label(text: &str) -> WorkLabel {
        WorkLabel::try_from(text).expect("valid")
    }

    fn key(number: u8) -> PlacementKey {
        PlacementKey::from_sha256(&[number; 32])
    }

    fn send(text: &str) -> SendKey {
        SendKey::try_from(text).expect("valid")
    }

    /// The grounds of `basis`: an estimate names a method, the others none.
    fn grounds(basis: Basis) -> Grounds {
        let method = match basis {
            Basis::Estimate => Some(MethodId::try_from("window/1").expect("valid")),
            Basis::Stated | Basis::Test => None,
        };
        Grounds::of(basis, method).expect("an estimate names its method")
    }

    fn placed(
        subject: PlacementSubject,
        number: u8,
        after: Option<u8>,
        says: PlacementSays,
        basis: Basis,
        at: i64,
    ) -> KeptPlacement {
        KeptPlacement::new(
            key(number),
            Placement::new(
                PlacementContent::new(
                    subject,
                    says,
                    grounds(basis),
                    WriterName::try_from("reader").expect("valid"),
                ),
                after.map(key),
                None,
                None,
                Timestamp::from_unix_nanos(at),
                None,
            ),
        )
    }

    fn in_work(
        subject: PlacementSubject,
        number: u8,
        after: Option<u8>,
        id: &str,
    ) -> KeptPlacement {
        placed(
            subject,
            number,
            after,
            PlacementSays::Work(work(id)),
            Basis::Estimate,
            i64::from(number),
        )
    }

    fn says_work<'a>(current: Current<'a>) -> Option<&'a WorkId> {
        match current {
            Current::Placed(late) => match late.says() {
                LateSays::Work(id) => Some(id),
                LateSays::NoWork => None,
            },
            Current::Nothing | Current::Broken(_) => None,
        }
    }

    #[test]
    fn the_last_placement_of_a_chain_holds_whatever_the_order_given() {
        let chain = vec![
            in_work(prompt_subject(), 3, Some(2), "c"),
            in_work(prompt_subject(), 1, None, "a"),
            in_work(prompt_subject(), 2, Some(1), "b"),
        ];
        let placements = Placements::new(chain, BTreeSet::new());
        assert_eq!(
            says_work(placements.current(&prompt_subject())),
            Some(&work("c"))
        );
        assert_eq!(placements.head(&prompt_subject()).last_key(), Some(&key(3)));
        assert_eq!(placements.current(&call_subject()), Current::Nothing);
        assert_eq!(placements.head(&call_subject()), Head::Empty);
        assert_eq!(placements.broken().count(), 0);
    }

    #[test]
    fn a_withdraw_leaves_nothing_holding_and_the_time_received_orders_nothing() {
        // The withdraw was received "before" the placement it follows: the
        // chain, not the time, says which is last.
        let chain = vec![
            in_work(prompt_subject(), 1, None, "a"),
            placed(
                prompt_subject(),
                2,
                Some(1),
                PlacementSays::Withdraw,
                Basis::Stated,
                -5,
            ),
        ];
        let placements = Placements::new(chain, BTreeSet::new());
        assert_eq!(placements.current(&prompt_subject()), Current::Nothing);
        assert_eq!(placements.head(&prompt_subject()).last_key(), Some(&key(2)));
    }

    #[test]
    fn no_basis_ranks_above_another() {
        let stated_then_estimate = vec![
            placed(
                call_subject(),
                1,
                None,
                PlacementSays::Work(work("a")),
                Basis::Stated,
                1,
            ),
            placed(
                call_subject(),
                2,
                Some(1),
                PlacementSays::NoWork,
                Basis::Estimate,
                2,
            ),
        ];
        let placements = Placements::new(stated_then_estimate, BTreeSet::new());
        match placements.current(&call_subject()) {
            Current::Placed(late) => {
                assert_eq!(late.says(), LateSays::NoWork);
                assert_eq!(late.placement().basis(), Basis::Estimate);
                assert_eq!(late.key(), &key(2));
            }
            other => panic!("expected a placement, got {other:?}"),
        }
    }

    #[test]
    fn a_branch_an_unreached_placement_and_an_unread_file_break_only_their_subject() {
        let other = PlacementSubject::Call(RequestId::try_from("req_02").expect("valid"));
        let kept = vec![
            in_work(prompt_subject(), 1, None, "a"),
            in_work(prompt_subject(), 2, Some(1), "b"),
            in_work(prompt_subject(), 3, Some(1), "c"),
            in_work(call_subject(), 4, Some(9), "a"),
            in_work(other.clone(), 5, None, "a"),
        ];
        let placements = Placements::new(kept.clone(), BTreeSet::new());
        match placements.current(&prompt_subject()) {
            Current::Broken(broken) => {
                assert_eq!(broken.breakage(), ChainBreakage::Branch);
                assert_eq!(broken.keys(), [key(2), key(3)]);
                assert!(broken.to_string().contains(&key(2).to_hex()));
            }
            found => panic!("expected a branch, got {found:?}"),
        }
        match placements.head(&call_subject()) {
            Head::Broken(broken) => {
                assert_eq!(broken.breakage(), ChainBreakage::Unreached);
                assert_eq!(broken.keys(), [key(4)]);
                assert_eq!(broken.subject(), &call_subject());
            }
            found => panic!("expected an unreached placement, got {found:?}"),
        }
        assert_eq!(says_work(placements.current(&other)), Some(&work("a")));
        assert_eq!(placements.broken().count(), 2);

        let unread = Placements::new(kept, BTreeSet::from([other.clone()]));
        match unread.current(&other) {
            Current::Broken(broken) => {
                assert_eq!(broken.breakage(), ChainBreakage::Unread);
                assert_eq!(broken.keys(), [key(5)]);
            }
            found => panic!("expected an unread chain, got {found:?}"),
        }
        assert_eq!(unread.broken().count(), 3);
        // A subject with no placement read, only a file that could not be.
        let alone = Placements::new(Vec::new(), BTreeSet::from([call_subject()]));
        assert!(matches!(alone.head(&call_subject()), Head::Broken(_)));
        assert_eq!(alone.head(&call_subject()).last_key(), None);
    }

    #[test]
    fn the_placement_that_carries_a_key_is_found_even_in_a_broken_chain() {
        let mut carrying = in_work(call_subject(), 4, Some(9), "a");
        carrying.placement.key = Some(send("k-1"));
        let mut whole = in_work(prompt_subject(), 1, None, "a");
        whole.placement.key = Some(send("k-2"));
        let placements = Placements::new(vec![carrying, whole], BTreeSet::new());
        assert_eq!(
            placements.sent(&send("k-1")).map(KeptPlacement::key),
            Some(&key(4))
        );
        assert_eq!(
            placements.sent(&send("k-2")).map(KeptPlacement::key),
            Some(&key(1))
        );
        assert_eq!(placements.sent(&send("k-3")), None);
    }

    #[test]
    fn a_sent_key_holds_what_was_sent_and_where_the_chain_stood() {
        let content = PlacementContent::new(
            call_subject(),
            PlacementSays::NoWork,
            Grounds::Stated(None),
            WriterName::try_from("person").expect("valid"),
        );
        let sent = SentKey::new(send("k"), content.clone(), Some(key(7)));
        assert_eq!(sent.key(), &send("k"));
        assert_eq!(sent.content(), &content);
        assert_eq!(sent.after(), Some(&key(7)));
        assert_eq!(call_subject().kind(), SubjectKind::Call);
        assert_eq!(prompt_subject().kind(), SubjectKind::Prompt);
        // Further on, the file of the same key stands where `written` stands,
        // and a file found under its name is it only with the same content and
        // the same standing.
        let further = sent.following(&key(8));
        assert_eq!(further.after(), Some(&key(8)));
        assert_eq!(further.content(), &content);
        assert_eq!(sent.against(&sent), Ok(()));
        assert_eq!(
            sent.against(&further),
            Err(PlacementRefused::KeyDiffers(send("k")))
        );
    }

    #[test]
    fn an_estimate_cannot_be_held_without_its_method() {
        let method = MethodId::try_from("window/1").expect("valid");
        assert_eq!(Grounds::of(Basis::Estimate, None), None);
        let estimate = Grounds::of(Basis::Estimate, Some(method.clone())).expect("grounds");
        assert_eq!(estimate.basis(), Basis::Estimate);
        assert_eq!(estimate.method(), Some(&method));
        let stated = Grounds::of(Basis::Stated, None).expect("grounds");
        assert_eq!(stated.basis(), Basis::Stated);
        assert_eq!(stated.method(), None);
        let test = Grounds::of(Basis::Test, Some(method.clone())).expect("grounds");
        assert_eq!(test.basis(), Basis::Test);
        assert_eq!(test.method(), Some(&method));
    }

    #[test]
    fn a_placement_key_is_read_back_from_its_hex_and_nothing_else() {
        let one = key(0xab);
        assert_eq!(PlacementKey::from_hex(&one.to_hex()), Ok(one));
        assert_eq!(PlacementKey::from_hex("AB"), Err(WorkKeyError::NotLowerHex));
    }

    #[test]
    fn a_declaration_or_a_start_makes_work_placeable_with_its_label() {
        let marks = WorkMarks::new(vec![KeptWorkMark::new(
            WorkMarkKey::from_sha256(&[1; 32]),
            WorkMark::new(
                WorkScope::Session(session()),
                None,
                WorkSays::Start {
                    work: work("started"),
                    label: Some(label("fix")),
                },
                Timestamp::from_unix_nanos(1),
                MadeBy::Command { made_in: None },
            ),
        )])
        .expect("one chain");
        let declarations = WorkDeclarations::new([
            WorkDeclaration::new(
                work("declared"),
                Some(label("s2")),
                Timestamp::from_unix_nanos(2),
                None,
            ),
            WorkDeclaration::new(work("bare"), None, Timestamp::from_unix_nanos(3), None),
        ]);
        let declared = DeclaredWork::of(&marks, &declarations);
        assert!(declared.placeable(&work("started")));
        assert!(declared.placeable(&work("declared")));
        assert!(declared.placeable(&work("bare")));
        assert!(!declared.placeable(&work("unknown")));
        assert_eq!(declared.label_of(&work("started")), Some(&label("fix")));
        assert_eq!(declared.label_of(&work("declared")), Some(&label("s2")));
        assert_eq!(declared.label_of(&work("bare")), None);
        assert_eq!(
            declared.declared_work(),
            BTreeSet::from([&work("bare"), &work("declared"), &work("started")])
        );
        // A declaration does not make a continue possible.
        assert!(!marks.declared(&work("declared")));
    }

    #[test]
    fn of_two_declarations_of_one_work_the_first_is_held() {
        let declarations = WorkDeclarations::new([
            WorkDeclaration::new(
                work("a"),
                Some(label("x")),
                Timestamp::from_unix_nanos(1),
                None,
            ),
            WorkDeclaration::new(
                work("a"),
                Some(label("y")),
                Timestamp::from_unix_nanos(2),
                None,
            ),
        ]);
        assert_eq!(
            declarations.of(&work("a")).and_then(WorkDeclaration::label),
            Some(&label("x"))
        );
        assert_eq!(declarations.iter().count(), 1);
    }

    // ---- the intake (ADR-110) ------------------------------------

    use crate::domain::call::Received;
    use crate::domain::kind::EventKind;
    use crate::domain::observation::fixtures::FactSpec;

    /// One call, `req_01` of `sess_01` carrying `prompt_01`, and one submitted
    /// prompt, `prompt_02` of `sess_01`.
    struct Ledger {
        calls: Calls,
        submissions: Submissions,
        stamps: Stamps,
        marks: WorkMarks,
        declarations: WorkDeclarations,
    }

    impl Ledger {
        fn new() -> Self {
            let spec = FactSpec::event("req_01")
                .session("sess_01")
                .prompt("prompt_01");
            let calls = Calls::from_evidence(
                [Received::new(spec.observation(1), |_| EventKind::NotStated)],
                Vec::new(),
            )
            .expect("no duplicate key");
            Self {
                calls,
                submissions: Submissions::new([crate::domain::prompt::PromptSubmission::new(
                    submitted(),
                )]),
                stamps: Stamps::new(Vec::new()),
                marks: WorkMarks::default(),
                declarations: WorkDeclarations::new([
                    WorkDeclaration::new(work("x"), None, Timestamp::from_unix_nanos(1), None),
                    WorkDeclaration::new(work("y"), None, Timestamp::from_unix_nanos(1), None),
                ]),
            }
        }

        fn check(
            &self,
            asked: PlacementAsked,
            writer: &str,
            placements: &Placements,
            sent: Option<&SentKey>,
        ) -> Result<Checked, PlacementRefused> {
            let known = KnownSubjects::of(
                &self.calls,
                &self.submissions,
                &self.stamps,
                &ToolCallRecords::default(),
                &CallInstructions::default(),
            );
            let declared = DeclaredWork::of(&self.marks, &self.declarations);
            CheckedPlacement::of(
                asked,
                WriterName::try_from(writer).expect("valid"),
                None,
                &known,
                &declared,
                placements,
                sent,
                Timestamp::from_unix_nanos(9),
                None,
            )
        }

        fn batch(
            &self,
            asked: Vec<PlacementAsked>,
            placements: &Placements,
        ) -> Result<CheckedBatch, Vec<LineResult>> {
            let known = KnownSubjects::of(
                &self.calls,
                &self.submissions,
                &self.stamps,
                &ToolCallRecords::default(),
                &CallInstructions::default(),
            );
            let declared = DeclaredWork::of(&self.marks, &self.declarations);
            CheckedBatch::of(
                asked,
                WriterName::try_from("reader").expect("valid"),
                Some(BatchId::try_from("b1").expect("valid")),
                &known,
                &declared,
                placements,
                &|_| None,
                Timestamp::from_unix_nanos(9),
                None,
            )
        }
    }

    fn submitted() -> PromptRef {
        PromptRef::new(session(), PromptId::try_from("prompt_02").expect("valid"))
    }

    fn asked(subject: SubjectAsked, says: PlacementSays, key: Option<&str>) -> PlacementAsked {
        PlacementAsked {
            subject,
            says,
            basis: Basis::Stated,
            method: None,
            key: key.map(send),
        }
    }

    fn on_prompt(says: PlacementSays, key: Option<&str>) -> PlacementAsked {
        asked(SubjectAsked::Prompt(submitted()), says, key)
    }

    fn new_of(checked: Result<Checked, PlacementRefused>) -> CheckedPlacement {
        match checked {
            Ok(Checked::New(checked)) => *checked,
            other => panic!("expected a new placement, got {other:?}"),
        }
    }

    /// Keeps `checked` under the key `number`.
    fn kept(checked: &CheckedPlacement, number: u8) -> KeptPlacement {
        KeptPlacement::new(key(number), checked.placement().clone())
    }

    #[test]
    fn a_subject_the_ledger_does_not_know_and_work_no_one_made_known_are_refused() {
        let ledger = Ledger::new();
        let none = Placements::default();
        let unknown = SubjectAsked::Prompt(PromptRef::new(
            session(),
            PromptId::try_from("prompt_09").expect("valid"),
        ));
        let refused = |one| {
            ledger
                .check(one, "reader", &none, None)
                .expect_err("refused")
        };
        assert_eq!(
            refused(asked(unknown, PlacementSays::NoWork, None)),
            PlacementRefused::UnknownPrompt
        );
        let call = |session_text: &str, request: &str| SubjectAsked::Call {
            session: SessionId::try_from(session_text).expect("valid"),
            request: RequestId::try_from(request).expect("valid"),
        };
        assert_eq!(
            refused(asked(
                call("sess_01", "req_09"),
                PlacementSays::NoWork,
                None
            )),
            PlacementRefused::UnknownCall
        );
        assert_eq!(
            refused(asked(
                call("sess_02", "req_01"),
                PlacementSays::NoWork,
                None
            )),
            PlacementRefused::CallSessionDiffers {
                call_session: session()
            }
        );
        assert_eq!(
            refused(on_prompt(PlacementSays::Work(work("z")), None)),
            PlacementRefused::Undeclared(work("z"))
        );
        let mut estimate = on_prompt(PlacementSays::Work(work("x")), None);
        estimate.basis = Basis::Estimate;
        assert_eq!(refused(estimate), PlacementRefused::MethodMissing);
        assert_eq!(
            refused(on_prompt(PlacementSays::Withdraw, None)),
            PlacementRefused::NothingToWithdraw
        );
        // The prompt a call carries, and the call, are known.
        let carried = SubjectAsked::Prompt(PromptRef::new(
            session(),
            PromptId::try_from("prompt_01").expect("valid"),
        ));
        let first = new_of(ledger.check(
            asked(carried, PlacementSays::NoWork, None),
            "reader",
            &none,
            None,
        ));
        assert_eq!(first.placement().after(), None);
        assert_eq!(first.sent_key(), None);
        assert!(
            ledger
                .check(
                    asked(call("sess_01", "req_01"), PlacementSays::NoWork, None),
                    "reader",
                    &none,
                    None
                )
                .is_ok()
        );
    }

    #[test]
    fn a_broken_chain_takes_nothing_after_it() {
        let ledger = Ledger::new();
        let broken = Placements::new(
            Vec::new(),
            BTreeSet::from([PlacementSubject::Prompt(submitted())]),
        );
        assert_eq!(
            ledger
                .check(
                    on_prompt(PlacementSays::NoWork, None),
                    "reader",
                    &broken,
                    None
                )
                .expect_err("refused"),
            PlacementRefused::ChainBroken(ChainBreakage::Unread)
        );
    }

    #[test]
    fn a_resend_under_a_key_is_already_kept_and_leaves_a_later_statement_in_place() {
        let ledger = Ledger::new();
        let first = new_of(ledger.check(
            on_prompt(PlacementSays::Work(work("x")), Some("k")),
            "reader",
            &Placements::default(),
            None,
        ));
        let sent = first.sent_key().cloned().expect("a new key has its file");
        assert_eq!(sent.after(), None);
        // A person puts the prompt in y, without a key.
        let person = new_of(ledger.check(
            on_prompt(PlacementSays::Work(work("y")), None),
            "person",
            &Placements::new(vec![kept(&first, 1)], BTreeSet::new()),
            None,
        ));
        assert_eq!(person.placement().after(), Some(&key(1)));
        let both = Placements::new(vec![kept(&first, 1), kept(&person, 2)], BTreeSet::new());
        assert_eq!(
            ledger.check(
                on_prompt(PlacementSays::Work(work("x")), Some("k")),
                "reader",
                &both,
                Some(&sent)
            ),
            Ok(Checked::Already(Already::Sent(key(1))))
        );
        // The same key with another saying, or from another writer.
        assert_eq!(
            ledger.check(
                on_prompt(PlacementSays::NoWork, Some("k")),
                "reader",
                &both,
                Some(&sent)
            ),
            Err(PlacementRefused::KeyDiffers(send("k")))
        );
        assert_eq!(
            ledger.check(
                on_prompt(PlacementSays::Work(work("x")), Some("k")),
                "other",
                &both,
                Some(&sent)
            ),
            Err(PlacementRefused::KeyDiffers(send("k")))
        );
        // Without a key, the same placement again is a new fact.
        let again = new_of(ledger.check(
            on_prompt(PlacementSays::Work(work("y")), None),
            "person",
            &both,
            None,
        ));
        assert_eq!(again.placement().after(), Some(&key(2)));
    }

    #[test]
    fn a_send_stopped_after_its_key_goes_on_only_where_the_chain_stood() {
        let ledger = Ledger::new();
        let first = new_of(ledger.check(
            on_prompt(PlacementSays::Work(work("x")), Some("k")),
            "reader",
            &Placements::default(),
            None,
        ));
        let sent = first.sent_key().cloned().expect("a key file");
        // Only the key's file was written, and nothing moved since.
        let resumed = new_of(ledger.check(
            on_prompt(PlacementSays::Work(work("x")), Some("k")),
            "reader",
            &Placements::default(),
            Some(&sent),
        ));
        assert_eq!(resumed.sent_key(), None);
        assert_eq!(resumed.placement().after(), None);
        assert_eq!(resumed.placement().key(), Some(&send("k")));
        // A person placed the prompt in between.
        let person = new_of(ledger.check(
            on_prompt(PlacementSays::Work(work("y")), None),
            "person",
            &Placements::default(),
            None,
        ));
        let moved = Placements::new(vec![kept(&person, 3)], BTreeSet::new());
        assert_eq!(
            ledger.check(
                on_prompt(PlacementSays::Work(work("x")), Some("k")),
                "reader",
                &moved,
                Some(&sent)
            ),
            Err(PlacementRefused::KeyChainMoved { key: send("k") })
        );
    }

    #[test]
    fn a_withdraw_after_a_withdraw_is_already_kept_whoever_sends_it() {
        let ledger = Ledger::new();
        let first = new_of(ledger.check(
            on_prompt(PlacementSays::Work(work("x")), None),
            "reader",
            &Placements::default(),
            None,
        ));
        let withdraw = new_of(ledger.check(
            on_prompt(PlacementSays::Withdraw, None),
            "reader",
            &Placements::new(vec![kept(&first, 1)], BTreeSet::new()),
            None,
        ));
        let chain = Placements::new(vec![kept(&first, 1), kept(&withdraw, 2)], BTreeSet::new());
        let mut other = on_prompt(PlacementSays::Withdraw, None);
        other.basis = Basis::Test;
        assert_eq!(
            ledger.check(other, "person", &chain, None),
            Ok(Checked::Already(Already::WithdrawnAlready))
        );
        // Under a new key, nothing is placed either, and the key's file is
        // kept with the last placement of the chain.
        let mut keyed = on_prompt(PlacementSays::Withdraw, Some("w"));
        keyed.basis = Basis::Test;
        match ledger.check(keyed, "person", &chain, None) {
            Ok(Checked::KeyOnly(sent)) => {
                assert_eq!(sent.key(), &send("w"));
                assert_eq!(sent.after(), Some(&key(2)));
                assert_eq!(sent.content().says(), &PlacementSays::Withdraw);
            }
            other => panic!("expected only the key's file, got {other:?}"),
        }
    }

    /// A keyed withdraw that found the subject withdrawn already keeps its
    /// key, so the same send made again after a person placed the subject is
    /// refused, and does not withdraw that placement.
    #[test]
    fn a_keyed_withdraw_already_kept_is_refused_when_sent_again_after_the_chain_moved() {
        let ledger = Ledger::new();
        let first = new_of(ledger.check(
            on_prompt(PlacementSays::Work(work("x")), None),
            "reader",
            &Placements::default(),
            None,
        ));
        let withdraw = new_of(ledger.check(
            on_prompt(PlacementSays::Withdraw, None),
            "reader",
            &Placements::new(vec![kept(&first, 1)], BTreeSet::new()),
            None,
        ));
        let withdrawn = vec![kept(&first, 1), kept(&withdraw, 2)];
        let chain = Placements::new(withdrawn.clone(), BTreeSet::new());
        let sent = match ledger.check(
            on_prompt(PlacementSays::Withdraw, Some("k")),
            "tool",
            &chain,
            None,
        ) {
            Ok(Checked::KeyOnly(sent)) => *sent,
            other => panic!("expected only the key's file, got {other:?}"),
        };
        // Sent again while the chain stands where it stood: already kept.
        assert_eq!(
            ledger.check(
                on_prompt(PlacementSays::Withdraw, Some("k")),
                "tool",
                &chain,
                Some(&sent)
            ),
            Ok(Checked::Already(Already::WithdrawnAlready))
        );
        // A person puts the prompt in y.
        let person = new_of(ledger.check(
            on_prompt(PlacementSays::Work(work("y")), None),
            "person",
            &chain,
            None,
        ));
        let mut moved = withdrawn;
        moved.push(kept(&person, 3));
        let moved = Placements::new(moved, BTreeSet::new());
        assert_eq!(
            ledger.check(
                on_prompt(PlacementSays::Withdraw, Some("k")),
                "tool",
                &moved,
                Some(&sent)
            ),
            Err(PlacementRefused::KeyChainMoved { key: send("k") })
        );
        assert_eq!(
            says_work(moved.current(&PlacementSubject::Prompt(submitted()))),
            Some(&work("y"))
        );
    }

    #[test]
    fn a_placement_found_under_its_name_is_the_same_only_with_the_same_content_and_key() {
        let ledger = Ledger::new();
        let wanted = new_of(ledger.check(
            on_prompt(PlacementSays::Work(work("x")), Some("k")),
            "reader",
            &Placements::default(),
            None,
        ));
        assert_eq!(wanted.against(&kept(&wanted, 1)), Ok(()));
        let other = new_of(ledger.check(
            on_prompt(PlacementSays::Work(work("y")), Some("k")),
            "reader",
            &Placements::default(),
            None,
        ));
        assert_eq!(
            wanted.against(&kept(&other, 1)),
            Err(PlacementRefused::Differs)
        );
        let sent = wanted.sent_key().cloned().expect("a key file");
        assert_eq!(wanted.against_sent(&sent), Ok(()));
        let elsewhere = SentKey::new(send("k"), sent.content().clone(), Some(key(4)));
        assert_eq!(
            wanted.against_sent(&elsewhere),
            Err(PlacementRefused::KeyDiffers(send("k")))
        );
        let followed = wanted.following(&key(7));
        assert_eq!(followed.placement().after(), Some(&key(7)));
        assert_eq!(followed.sent_key().and_then(SentKey::after), Some(&key(7)));
    }

    #[test]
    fn a_batch_checks_each_line_on_what_the_lines_before_it_leave() {
        let ledger = Ledger::new();
        let batch = ledger
            .batch(
                vec![
                    on_prompt(PlacementSays::Work(work("x")), Some("k1")),
                    on_prompt(PlacementSays::Withdraw, None),
                    on_prompt(PlacementSays::Withdraw, None),
                    on_prompt(PlacementSays::Work(work("x")), Some("k1")),
                ],
                &Placements::default(),
            )
            .expect("accepted");
        assert!(matches!(batch.lines()[0], Checked::New(_)));
        assert!(matches!(batch.lines()[1], Checked::New(_)));
        assert_eq!(
            batch.lines()[2],
            Checked::Already(Already::WithdrawnAlready)
        );
        assert_eq!(batch.lines()[3], Checked::Already(Already::SentEarlier(0)));
        assert_eq!(batch.follows(0), None);
        assert_eq!(batch.follows(1), Some(0));
        assert!(batch.is_followed(0));
        assert!(!batch.is_followed(1));
    }

    #[test]
    fn a_batch_with_a_refused_line_is_refused_whole_and_says_each_line() {
        let ledger = Ledger::new();
        let call = SubjectAsked::Call {
            session: session(),
            request: RequestId::try_from("req_01").expect("valid"),
        };
        let results = ledger
            .batch(
                vec![
                    asked(call, PlacementSays::NoWork, None),
                    on_prompt(PlacementSays::Work(work("z")), None),
                    on_prompt(PlacementSays::NoWork, None),
                    on_prompt(PlacementSays::Work(work("x")), Some("k")),
                    on_prompt(PlacementSays::NoWork, Some("k")),
                ],
                &Placements::default(),
            )
            .expect_err("refused");
        assert_eq!(
            results,
            vec![
                LineResult::NotWritten,
                LineResult::Refused(PlacementRefused::Undeclared(work("z"))),
                LineResult::NotChecked,
                LineResult::NotChecked,
                LineResult::NotChecked,
            ]
        );
        assert_eq!(Written::of(&results), Written::None);
        // The same key with another content in one batch.
        let call = SubjectAsked::Call {
            session: session(),
            request: RequestId::try_from("req_01").expect("valid"),
        };
        let results = ledger
            .batch(
                vec![
                    on_prompt(PlacementSays::Work(work("x")), Some("k")),
                    asked(call, PlacementSays::NoWork, Some("k")),
                ],
                &Placements::default(),
            )
            .expect_err("refused");
        assert_eq!(
            results,
            vec![
                LineResult::NotWritten,
                LineResult::Refused(PlacementRefused::KeyDiffers(send("k"))),
            ]
        );
    }

    /// A keyed withdraw of a subject withdrawn already still has its key's
    /// file to write, so in a refused batch it is not written, never already
    /// kept: a sender that resent only the refused lines would leave the key
    /// unsent, and the same send made again after a person placed the subject
    /// would withdraw that placement.
    #[test]
    fn a_keyed_withdraw_with_only_its_key_to_write_is_not_written_in_a_refused_batch() {
        let ledger = Ledger::new();
        let first = new_of(ledger.check(
            on_prompt(PlacementSays::Work(work("x")), None),
            "reader",
            &Placements::default(),
            None,
        ));
        let withdraw = new_of(ledger.check(
            on_prompt(PlacementSays::Withdraw, None),
            "reader",
            &Placements::new(vec![kept(&first, 1)], BTreeSet::new()),
            None,
        ));
        let chain = Placements::new(vec![kept(&first, 1), kept(&withdraw, 2)], BTreeSet::new());
        let results = ledger
            .batch(
                vec![
                    on_prompt(PlacementSays::Withdraw, Some("k")),
                    asked(
                        SubjectAsked::Call {
                            session: session(),
                            request: RequestId::try_from("req_01").expect("valid"),
                        },
                        PlacementSays::Work(work("z")),
                        None,
                    ),
                ],
                &chain,
            )
            .expect_err("refused");
        assert_eq!(
            results,
            vec![
                LineResult::NotWritten,
                LineResult::Refused(PlacementRefused::Undeclared(work("z"))),
            ]
        );
        assert_eq!(Written::of(&results), Written::None);
    }

    #[test]
    fn what_a_batch_wrote_is_all_none_or_part() {
        assert_eq!(Written::of(&[]), Written::All);
        assert_eq!(
            Written::of(&[LineResult::Kept, LineResult::Already]),
            Written::All
        );
        assert_eq!(
            Written::of(&[LineResult::Already, LineResult::NotWritten]),
            Written::None
        );
        assert_eq!(
            Written::of(&[LineResult::Kept, LineResult::NotWritten]),
            Written::Part
        );
    }

    #[test]
    fn a_declaration_is_made_once_and_keeps_the_label_of_the_work() {
        let marks = WorkMarks::new(vec![KeptWorkMark::new(
            WorkMarkKey::from_sha256(&[1; 32]),
            WorkMark::new(
                WorkScope::Session(session()),
                None,
                WorkSays::Start {
                    work: work("started"),
                    label: Some(label("fix")),
                },
                Timestamp::from_unix_nanos(1),
                MadeBy::Command { made_in: None },
            ),
        )])
        .expect("one chain");
        let at = Timestamp::from_unix_nanos(2);
        let none = WorkDeclarations::default();
        let checked =
            match CheckedDeclaration::of(work("new"), Some(label("s2")), &marks, &none, at, None)
                .expect("accepted")
            {
                DeclarationChecked::New(checked) => checked,
                DeclarationChecked::Already => panic!("expected a new declaration"),
            };
        let held = WorkDeclarations::new([checked.declaration().clone()]);
        assert_eq!(
            CheckedDeclaration::of(work("new"), Some(label("s2")), &marks, &held, at, None),
            Ok(DeclarationChecked::Already)
        );
        assert_eq!(
            CheckedDeclaration::of(work("new"), None, &marks, &held, at, None),
            Err(WorkRefused::DeclarationLabelDiffers {
                work: work("new"),
                kept: Some(label("s2")),
                wanted: None,
            })
        );
        assert_eq!(
            CheckedDeclaration::of(
                work("started"),
                Some(label("docs")),
                &marks,
                &none,
                at,
                None
            ),
            Err(WorkRefused::DeclarationLabelDiffers {
                work: work("started"),
                kept: Some(label("fix")),
                wanted: Some(label("docs")),
            })
        );
        assert!(checked.against(checked.declaration()).is_ok());
        assert!(
            CheckedDeclaration::of(work("started"), None, &marks, &none, at, None).is_ok(),
            "a declaration without a label names the started work"
        );
    }
}
