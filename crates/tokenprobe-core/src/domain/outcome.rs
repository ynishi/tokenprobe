//! Outcomes: an outcome definition, the four states, and the judgement of each
//! commit linked to a run under a definition (REQ-11, REQ-13, REQ-15, REQ-16,
//! REQ-17, REQ-20, REQ-27, REQ-32; ADR-11, ADR-16, ADR-81).
//!
//! ```text
//! OutcomeAccount::of(calls, sightings, corrections, definition, session,
//!                    pricing, judged_at, presence, ask)
//!   |-- LinkAccount::of(.., definition.estimates(), ..)   the links, under the
//!   |                                                     definition's one switch
//!   |-- for each commit linked to a run:
//!   |     Definition::judge(followed, presence, ask) -> Verdict
//!   |       Forked | Uncounted | Returns          -> unknown (not followed)
//!   |       Stands { now } -> presence(now)
//!   |          Missing | Unreadable              -> unknown
//!   |          Present -> the rows, in order:
//!   |             ask(now, condition)
//!   |               Holds(record)                 -> the row's state
//!   |               Holds(estimate), counted      -> the row's state
//!   |               Holds(estimate), excluded     -> unknown, end
//!   |               DoesNotHold                   -> the next row
//!   |               Unreadable | Off              -> unknown, end
//!   |             no row held                     -> otherwise
//!   `-- LinkAccount::split(pricing, part_of)     the calls of the range the
//!                                                links chose, split by part
//!         part_of(run) = State(s)  when every judged commit of the run is in s
//!                        Mixed     when they are in two or more states
//!                        NoLink    when no commit is linked to the run and
//!                                  LinkAccount says the run is WithoutLink
//!                        NotObserved  when none is linked and LinkAccount says
//!                                  the run is NotObserved (no sighting of its
//!                                  session in the ledger); copied, not judged
//! OutcomeAccount::part_of(run)                    the same split, read for one run;
//!                                                 none for a run with no call in
//!                                                 the range
//! ```
//!
//! Invariants:
//!
//! - One switch of estimates (ADR-11): the links, the replacements followed and
//!   the evidence of outcomes are all counted under [`Definition::estimates`],
//!   because [`OutcomeAccount::of`] makes the links itself with it. There is no
//!   way to judge outcomes over links worked out under another policy.
//! - What no definition changes comes first (ADR-81): a commit whose
//!   replacements cannot be followed, or that the repository does not have, is
//!   unknown before any row is read (REQ-20, ADR-16).
//! - Evidence that could not be read, or whose adapter is off, gives unknown and
//!   ends the reading: a later row never decides past it, so a pull request that
//!   could not be asked about never ends as a loss (REQ-20).
//! - Under records only, a row that only an estimate would make hold gives
//!   unknown, not the next row: an estimate left out does not turn into its
//!   opposite. Whether it is left out is decided by [`EvidencePolicy::admit`],
//!   the one place for every kind of evidence (ADR-11).
//! - A judgement is worked out when it is asked for and never kept (REQ-17): the
//!   same facts and the same definition give the same states, and a changed
//!   definition gives changed ones.
//! - The parts of the calls add up to the whole range's calls, because one loop
//!   ([`crate::domain::totals::Totals::split`]) puts each call in the whole and
//!   in its part (REQ-13). The range is the one [`LinkAccount::of`] chose for the
//!   links, split through [`LinkAccount::split`]: it is not chosen twice.
//!   A run's cost is never split among its commits: no fact says which commit a
//!   call's tokens went to.
//! - A run with no judged commit is given its part by [`LinkAccount::of`] alone:
//!   this module copies that answer and never asks whether a sighting of the
//!   run's session exists. Each run of the range is handed to the split with
//!   its part of links, and [`OutcomeAccount::part_of`] reads the split itself,
//!   so the two read the same answer, a run outside the range has none (it is
//!   never given the part of a run the hook was seen in), and the
//!   figures of `NotObserved` are one part of the whole beside `NoLink`
//!   (REQ-13, REQ-25).
//! - This module reads and writes nothing: what a commit's evidence is comes in
//!   through `presence` and `ask`, which the use case gives.
//!
//! # Errors
//!
//! - [`DefinitionError::NoRule`]: a definition has no row.
//! - [`RefNameError`]: a ref name is not a full name under `refs/`.
//! - [`TotalsError`]: a sum of the calls does not fit its type; see
//!   [`crate::domain::totals`].

use std::collections::{BTreeMap, BTreeSet};

use crate::domain::call::{Call, Calls};
use crate::domain::commit::CommitHash;
use crate::domain::ids::{SessionId, id_newtype};
use crate::domain::link::correction::Corrections;
use crate::domain::link::evidence::Strength;
use crate::domain::link::links::{Admission, EvidencePolicy, KeptSightings, LinkedRun};
use crate::domain::link::replacement::Followed;
use crate::domain::link_account::{LinkAccount, Linkage, RunPart};
use crate::domain::nonempty::NonEmpty;
use crate::domain::observation::Run;
use crate::domain::price::{Pricing, TableDate};
use crate::domain::time::Timestamp;
use crate::domain::totals::{Split, TotalsError};

// ---- the states ---------------------------------------------------------------

/// The state of one judged commit (REQ-20, TERM-9).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum OutcomeState {
    /// The work produced what the definition counts.
    Yield,
    /// The work was thrown away, as the definition counts it.
    Loss,
    /// The work may still land.
    Pending,
    /// What is known does not say.
    Unknown,
}

impl OutcomeState {
    /// The four states, in the order the output lists them.
    pub const ALL: [OutcomeState; 4] = [
        OutcomeState::Yield,
        OutcomeState::Loss,
        OutcomeState::Pending,
        OutcomeState::Unknown,
    ];
}

// ---- the definition -----------------------------------------------------------

id_newtype!(
    /// The name of a definition across its writings.
    DefinitionId
);
id_newtype!(
    /// The name of one writing of a definition.
    DefinitionVersion
);

/// The SHA-256 of the bytes of a definition's file, which tells two writings of
/// one id and version apart (ADR-47, ADR-81).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct DefinitionDigest([u8; 32]);

impl DefinitionDigest {
    /// The digest whose bytes are `bytes`.
    pub fn from_sha256(bytes: &[u8; 32]) -> Self {
        Self(*bytes)
    }

    /// The digest in lower-case hexadecimal.
    pub fn to_hex(&self) -> String {
        self.0.iter().map(|byte| format!("{byte:02x}")).collect()
    }
}

/// What names a definition: its id, its version, the day it was written and the
/// digest of its bytes. Figures are made under one definition when all of these
/// are the same (REQ-32).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DefinitionRef {
    id: DefinitionId,
    version: DefinitionVersion,
    date: TableDate,
    digest: DefinitionDigest,
}

impl DefinitionRef {
    /// The reference of a definition.
    pub fn new(
        id: DefinitionId,
        version: DefinitionVersion,
        date: TableDate,
        digest: DefinitionDigest,
    ) -> Self {
        Self {
            id,
            version,
            date,
            digest,
        }
    }

    /// The id.
    pub fn id(&self) -> &DefinitionId {
        &self.id
    }

    /// The version.
    pub fn version(&self) -> &DefinitionVersion {
        &self.version
    }

    /// The day it was written.
    pub fn date(&self) -> TableDate {
        self.date
    }

    /// The digest of its bytes.
    pub fn digest(&self) -> &DefinitionDigest {
        &self.digest
    }
}

/// Why a text is not a ref name.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum RefNameError {
    /// It does not start with `refs/`.
    #[error("a ref is named in full, starting with `refs/`")]
    NotFull,
    /// It has a space, a control character or a character git refuses in a ref.
    #[error("a ref name has no space, control character, `~`, `^`, `:`, `?`, `*`, `[` or `\\`")]
    Character,
    /// It has `..`, `//` or `@{`, a part between slashes that is `@`, starts
    /// with `.` or ends in `.lock`, or ends in `/` or `.` where a whole name is
    /// meant: what git's ref-format rules refuse.
    #[error(
        "a ref name has no `..`, `//` or `@{{`, no part between slashes that is `@`, starts with `.` or ends in `.lock`, and does not end in `/` or `.`"
    )]
    Form,
}

/// The checks a ref name and a beginning of ref names share: git's ref-format
/// rules, except those on how a whole name ends. The last part of a beginning
/// may be empty (`refs/tags/`); every other part is checked.
fn check_ref_text(text: &str) -> Result<(), RefNameError> {
    if !text.starts_with("refs/") {
        return Err(RefNameError::NotFull);
    }
    if text.chars().any(|c| {
        c.is_whitespace() || c.is_control() || matches!(c, '~' | '^' | ':' | '?' | '*' | '[' | '\\')
    }) {
        return Err(RefNameError::Character);
    }
    if text.contains("..") || text.contains("//") || text.contains("@{") {
        return Err(RefNameError::Form);
    }
    let refused = |part: &str| part == "@" || part.starts_with('.') || part.ends_with(".lock");
    if text.split('/').any(refused) {
        return Err(RefNameError::Form);
    }
    Ok(())
}

/// A ref named in full, such as `refs/heads/main`.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct RefName(String);

impl RefName {
    /// The name as it was written.
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl TryFrom<&str> for RefName {
    type Error = RefNameError;

    fn try_from(text: &str) -> Result<Self, Self::Error> {
        check_ref_text(text)?;
        if text.ends_with('/') || text.ends_with('.') || text.ends_with(".lock") {
            return Err(RefNameError::Form);
        }
        Ok(Self(text.to_owned()))
    }
}

/// The beginning of ref names, such as `refs/tags/`.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct RefPrefix(String);

impl RefPrefix {
    /// The beginning as it was written.
    pub fn as_str(&self) -> &str {
        &self.0
    }

    /// Whether `name` starts with this beginning.
    pub fn starts(&self, name: &str) -> bool {
        name.starts_with(&self.0)
    }
}

impl TryFrom<&str> for RefPrefix {
    type Error = RefNameError;

    fn try_from(text: &str) -> Result<Self, Self::Error> {
        check_ref_text(text)?;
        Ok(Self(text.to_owned()))
    }
}

/// The refs a commit is looked for from: one named in full, or all whose name
/// starts with a beginning.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum RefTarget {
    /// The one ref.
    Exact(RefName),
    /// Every ref whose name starts with the beginning.
    Prefix(RefPrefix),
}

impl RefTarget {
    /// Whether every commit reachable from `other` is reachable from this
    /// target too, so that a row of `other` after a row of this one never holds
    /// where this one did not. Such a row never gives its own state, but it is
    /// still asked, and can still end the reading as unknown: an exact ref under
    /// an earlier prefix row that the repository does not have is evidence that
    /// could not be read.
    fn covers(&self, other: &RefTarget) -> bool {
        match (self, other) {
            (RefTarget::Exact(a), RefTarget::Exact(b)) => a == b,
            (RefTarget::Prefix(p), RefTarget::Exact(name)) => p.starts(name.as_str()),
            (RefTarget::Prefix(p), RefTarget::Prefix(q)) => p.starts(q.as_str()),
            (RefTarget::Exact(_), RefTarget::Prefix(_)) => false,
        }
    }
}

/// The state of the pull request a commit belongs to, as a condition names it.
///
/// There are two (ADR-28): one pull request merged into the default branch, or
/// open ones only. Any other answer, pull requests all closed without being
/// merged included, is no state: the commit is unknown.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum PullRequestState {
    /// Merged into the default branch.
    Merged,
    /// Still open.
    Open,
}

/// What a row asks of a commit: a kind of evidence and its condition.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum Condition {
    /// Git: the commit is reachable from the target.
    Reachable(RefTarget),
    /// Git: a revert of the commit is reachable from the ref.
    Reverted(RefName),
    /// GitHub: the pull request the commit belongs to is in the state.
    PullRequest(PullRequestState),
}

impl Condition {
    /// Whether this condition holds wherever `later` holds, so that a row of
    /// `later` after a row of this one never gives its own state.
    fn covers(&self, later: &Condition) -> bool {
        match (self, later) {
            (Condition::Reachable(a), Condition::Reachable(b)) => a.covers(b),
            (a, b) => a == b,
        }
    }
}

/// One row of a definition: the condition and the state it gives.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Rule {
    condition: Condition,
    state: OutcomeState,
}

impl Rule {
    /// The row that gives `state` when `condition` holds.
    pub fn new(condition: Condition, state: OutcomeState) -> Self {
        Self { condition, state }
    }

    /// What it asks.
    pub fn condition(&self) -> &Condition {
        &self.condition
    }

    /// The state it gives.
    pub fn state(&self) -> OutcomeState {
        self.state
    }
}

/// Why rows do not make a definition.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum DefinitionError {
    /// There is no row.
    #[error("a definition has one row or more")]
    NoRule,
}

/// A row that never gives its own state, because an earlier row holds wherever
/// it holds (shadowing). It is still asked when the earlier row does not hold,
/// so it can still end the reading as unknown: an exact ref under an earlier
/// prefix row, when the repository does not have the ref. Told, not refused:
/// the definition is the user's.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Shadowed {
    /// The row that never gives its own state, counted from 0.
    pub row: usize,
    /// The earlier row that holds first.
    pub by: usize,
}

/// An outcome definition: what counts as which state, row by row (TERM-7,
/// ADR-81).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Definition {
    reference: DefinitionRef,
    estimates: EvidencePolicy,
    rules: NonEmpty<Rule>,
    otherwise: OutcomeState,
}

/// Whether a commit is in the repository the evidence is read from.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Presence {
    /// It is there.
    Present,
    /// It is not.
    Missing,
    /// The repository could not say.
    Unreadable(String),
}

/// What an adapter answered of one condition of one commit.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Answer {
    /// It holds, on evidence of this strength.
    Holds(Strength),
    /// It does not hold.
    DoesNotHold,
    /// The evidence could not be read; the words say why.
    Unreadable(String),
    /// The adapter that reads this kind of evidence is not turned on.
    Off,
}

impl Definition {
    /// The definition of `rules` read in order, `otherwise` when none holds.
    ///
    /// # Errors
    ///
    /// [`DefinitionError::NoRule`]: `rules` is empty.
    pub fn new(
        reference: DefinitionRef,
        estimates: EvidencePolicy,
        rules: Vec<Rule>,
        otherwise: OutcomeState,
    ) -> Result<Self, DefinitionError> {
        let rules = NonEmpty::new(rules).ok_or(DefinitionError::NoRule)?;
        Ok(Self {
            reference,
            estimates,
            rules,
            otherwise,
        })
    }

    /// What names it.
    pub fn reference(&self) -> &DefinitionRef {
        &self.reference
    }

    /// The one switch of estimates (ADR-11).
    pub fn estimates(&self) -> EvidencePolicy {
        self.estimates
    }

    /// The rows, in order.
    pub fn rules(&self) -> &[Rule] {
        self.rules.as_slice()
    }

    /// The state when no row holds.
    pub fn otherwise(&self) -> OutcomeState {
        self.otherwise
    }

    /// The rows that never give their own state, each with the first earlier
    /// row that holds wherever it holds. Such a row can still end the reading
    /// as unknown; see [`Shadowed`].
    pub fn shadowed(&self) -> Vec<Shadowed> {
        let rules = self.rules();
        rules
            .iter()
            .enumerate()
            .filter_map(|(row, later)| {
                rules[..row]
                    .iter()
                    .position(|earlier| earlier.condition.covers(&later.condition))
                    .map(|by| Shadowed { row, by })
            })
            .collect()
    }

    /// Judges the commit `followed` leads to, asking `presence` whether the
    /// repository has it and `ask` what each row's evidence says, in order.
    pub fn judge(
        &self,
        followed: &Followed,
        presence: impl FnOnce(&CommitHash) -> Presence,
        mut ask: impl FnMut(&CommitHash, &Condition) -> Answer,
    ) -> Verdict {
        let now = match followed {
            Followed::Stands { now, .. } => now,
            Followed::Forked { at, .. } => {
                return Verdict::unknown(Basis::NotFollowed(NotFollowed::Forked(at.clone())));
            }
            Followed::Uncounted { at, .. } => {
                return Verdict::unknown(Basis::NotFollowed(NotFollowed::Uncounted(at.clone())));
            }
            Followed::Returns { at, .. } => {
                return Verdict::unknown(Basis::NotFollowed(NotFollowed::Returns(at.clone())));
            }
        };
        match presence(now) {
            Presence::Present => {}
            Presence::Missing => return Verdict::unknown(Basis::Missing(now.clone())),
            Presence::Unreadable(reason) => {
                return Verdict::unknown(Basis::PresenceUnreadable {
                    now: now.clone(),
                    reason,
                });
            }
        }
        let mut read = Vec::new();
        for (row, rule) in self.rules().iter().enumerate() {
            let answer = ask(now, &rule.condition);
            read.push(RowRead {
                row,
                condition: rule.condition.clone(),
                answer: answer.clone(),
            });
            let ended = match answer {
                Answer::DoesNotHold => continue,
                Answer::Holds(strength) => match self.estimates.admit(strength) {
                    Admission::Admitted => (rule.state, Basis::Row { row, strength }),
                    Admission::Excluded => (OutcomeState::Unknown, Basis::EstimateExcluded { row }),
                },
                Answer::Unreadable(reason) => {
                    (OutcomeState::Unknown, Basis::Unreadable { row, reason })
                }
                Answer::Off => (OutcomeState::Unknown, Basis::Off { row }),
            };
            return Verdict {
                state: ended.0,
                basis: ended.1,
                now: Some(now.clone()),
                read,
            };
        }
        Verdict {
            state: self.otherwise,
            basis: Basis::Otherwise,
            now: Some(now.clone()),
            read,
        }
    }
}

// ---- the judgement ------------------------------------------------------------

/// Where following a commit's replacements stopped short of a commit that
/// stands.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum NotFollowed {
    /// At a fork (ADR-62).
    Forked(CommitHash),
    /// At a replacement the switch of estimates does not count.
    Uncounted(CommitHash),
    /// Where the chain came back to a commit already passed.
    Returns(CommitHash),
}

/// What decided a commit's state (REQ-27).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Basis {
    /// The replacements could not be followed: unknown.
    NotFollowed(NotFollowed),
    /// The repository does not have the commit that stands: unknown.
    Missing(CommitHash),
    /// The repository could not say whether it has it: unknown.
    PresenceUnreadable {
        /// The commit that stands.
        now: CommitHash,
        /// Why.
        reason: String,
    },
    /// The row held.
    Row {
        /// The row, counted from 0.
        row: usize,
        /// The strength of the evidence it held on.
        strength: Strength,
    },
    /// The row's evidence could not be read: unknown.
    Unreadable {
        /// The row, counted from 0.
        row: usize,
        /// Why.
        reason: String,
    },
    /// The row's adapter is off: unknown.
    Off {
        /// The row, counted from 0.
        row: usize,
    },
    /// Only an estimate made the row hold, and estimates are excluded: unknown.
    EstimateExcluded {
        /// The row, counted from 0.
        row: usize,
    },
    /// No row held.
    Otherwise,
}

/// Why a commit is unknown, as the output counts them.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum UnknownReason {
    /// Following stopped at a fork.
    Forked,
    /// Following stopped at a replacement not counted.
    Uncounted,
    /// Following came back to a commit already passed.
    Returns,
    /// The repository does not have the commit.
    Missing,
    /// Evidence could not be read.
    Unreadable,
    /// An adapter is off.
    Off,
    /// Only an estimate would have decided, and estimates are excluded.
    EstimateExcluded,
    /// The definition's row or `otherwise` gave unknown.
    Defined,
}

impl Basis {
    /// Why the state is unknown, when it is; `state` is the verdict's.
    fn unknown_reason(&self, state: OutcomeState) -> Option<UnknownReason> {
        if state != OutcomeState::Unknown {
            return None;
        }
        Some(match self {
            Basis::NotFollowed(NotFollowed::Forked(_)) => UnknownReason::Forked,
            Basis::NotFollowed(NotFollowed::Uncounted(_)) => UnknownReason::Uncounted,
            Basis::NotFollowed(NotFollowed::Returns(_)) => UnknownReason::Returns,
            Basis::Missing(_) => UnknownReason::Missing,
            Basis::PresenceUnreadable { .. } | Basis::Unreadable { .. } => {
                UnknownReason::Unreadable
            }
            Basis::Off { .. } => UnknownReason::Off,
            Basis::EstimateExcluded { .. } => UnknownReason::EstimateExcluded,
            Basis::Row { .. } | Basis::Otherwise => UnknownReason::Defined,
        })
    }
}

/// One row read, with what its evidence answered.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RowRead {
    /// The row, counted from 0.
    pub row: usize,
    /// What the row asked.
    pub condition: Condition,
    /// The answer.
    pub answer: Answer,
}

/// The state of one commit under a definition, and what it rests on.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Verdict {
    state: OutcomeState,
    basis: Basis,
    now: Option<CommitHash>,
    read: Vec<RowRead>,
}

impl Verdict {
    fn unknown(basis: Basis) -> Self {
        Self {
            state: OutcomeState::Unknown,
            basis,
            now: None,
            read: Vec::new(),
        }
    }

    /// The state.
    pub fn state(&self) -> OutcomeState {
        self.state
    }

    /// What decided it.
    pub fn basis(&self) -> &Basis {
        &self.basis
    }

    /// The commit judged: the one that stands, when the replacements led to one
    /// the repository has.
    pub fn now(&self) -> Option<&CommitHash> {
        self.now.as_ref()
    }

    /// The rows read, in order, with their answers.
    pub fn read(&self) -> &[RowRead] {
        &self.read
    }

    /// Why it is unknown, when it is.
    pub fn unknown_reason(&self) -> Option<UnknownReason> {
        self.basis.unknown_reason(self.state)
    }
}

// ---- the account --------------------------------------------------------------

/// Which part of the calls a run's calls go to (REQ-13).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum OutcomePart {
    /// Every judged commit of the run is in this state.
    State(OutcomeState),
    /// The run's judged commits are in two or more states: reported apart, not
    /// split.
    Mixed,
    /// No commit is linked to the run, and the ledger holds a commit sighting of
    /// its session: its cost is not attributed.
    NoLink,
    /// No commit is linked to the run, and the ledger holds no commit sighting
    /// of its session: whether it made a commit was not observed (REQ-25,
    /// REQ-31). Its cost is not attributed either, and is told apart from
    /// [`OutcomePart::NoLink`].
    NotObserved,
}

impl OutcomePart {
    /// The seven parts, in the order the output lists them.
    pub const ALL: [OutcomePart; 7] = [
        OutcomePart::State(OutcomeState::Yield),
        OutcomePart::State(OutcomeState::Loss),
        OutcomePart::State(OutcomeState::Pending),
        OutcomePart::State(OutcomeState::Unknown),
        OutcomePart::Mixed,
        OutcomePart::NoLink,
        OutcomePart::NotObserved,
    ];
}

/// One commit linked to a run, judged.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct JudgedUnit {
    commit: CommitHash,
    run: LinkedRun,
    link: Strength,
    followed: Followed,
    verdict: Verdict,
}

impl JudgedUnit {
    /// The commit the run is linked to.
    pub fn commit(&self) -> &CommitHash {
        &self.commit
    }

    /// The run.
    pub fn run(&self) -> &LinkedRun {
        &self.run
    }

    /// The strength of the link.
    pub fn link(&self) -> Strength {
        self.link
    }

    /// Where its replacements led.
    pub fn followed(&self) -> &Followed {
        &self.followed
    }

    /// Its state and what it rests on.
    pub fn verdict(&self) -> &Verdict {
        &self.verdict
    }
}

/// What `outcomes` reports: each commit linked to a run judged under one
/// definition, and the calls of the range split by the state of their run.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OutcomeAccount {
    definition: DefinitionRef,
    estimates: EvidencePolicy,
    judged_at: Timestamp,
    shadowed: Vec<Shadowed>,
    units: Vec<JudgedUnit>,
    states: BTreeMap<OutcomeState, u64>,
    unknown: BTreeMap<UnknownReason, u64>,
    /// The part of each run with a judged commit.
    judged: BTreeMap<Run, OutcomePart>,
    /// What gives the other runs of the range their part: [`part_in`] reads it
    /// with `judged`, and nothing else gives a run a part.
    linkage: Linkage,
    /// The part of each run with a call in the range: [`part_in`] applied to the
    /// runs of the calls, the one answer [`OutcomeAccount::part_of`] reads and
    /// the figures are split by. A run that is not in it has no call in the
    /// range.
    runs: Split<OutcomePart>,
    /// The calls of the range, chosen once by [`LinkAccount::of`] and split into
    /// `runs`: what a use case that needs the same calls (the reconciliation of
    /// a measure, the classes of a kind of work) takes from here.
    range_calls: Calls,
}

/// The part of a run of the range: the one the judged commits of the run say
/// when it has any; otherwise as the links told it (`linked`), copied and not
/// judged here. The one rule, asked of the runs of the range alone.
fn part_in(judged: &BTreeMap<Run, OutcomePart>, run: &Run, linked: RunPart) -> OutcomePart {
    match judged.get(run) {
        Some(part) => *part,
        None => match linked {
            RunPart::NotObserved => OutcomePart::NotObserved,
            RunPart::WithLink | RunPart::WithoutLink => OutcomePart::NoLink,
        },
    }
}

impl OutcomeAccount {
    /// Works out the links of the whole ledger under the definition's switch of
    /// estimates, keeps the range of `session` when one is given, judges each
    /// commit of the range linked to a run, and splits the calls of the range by
    /// the state of their run.
    ///
    /// `calls`, `sightings` and `corrections` are the whole ledger's, as
    /// [`LinkAccount::of`] asks. `presence` and `ask` read the evidence of a
    /// commit; they are asked only of commits that stand.
    ///
    /// # Errors
    ///
    /// [`TotalsError`]: the calls of the range cannot be summed.
    #[expect(
        clippy::too_many_arguments,
        reason = "the facts, the definition, the range, the pricing, the time and the two readers of evidence are each one value the one entrance takes"
    )]
    pub fn of(
        calls: Calls,
        sightings: &KeptSightings,
        corrections: &Corrections,
        definition: &Definition,
        session: Option<&SessionId>,
        pricing: &Pricing<'_>,
        judged_at: Timestamp,
        mut presence: impl FnMut(&CommitHash) -> Presence,
        mut ask: impl FnMut(&CommitHash, &Condition) -> Answer,
    ) -> Result<OutcomeAccount, TotalsError> {
        let account = LinkAccount::of(
            calls,
            sightings,
            corrections,
            definition.estimates(),
            session,
            &Pricing::NoTable,
        )?;
        let mut units = Vec::new();
        for judged in account.commits() {
            let Some((run, link)) = judged.settled().linked() else {
                continue;
            };
            let verdict = definition.judge(judged.followed(), &mut presence, &mut ask);
            units.push(JudgedUnit {
                commit: judged.commit().clone(),
                run: run.clone(),
                link,
                followed: judged.followed().clone(),
                verdict,
            });
        }
        let mut states: BTreeMap<OutcomeState, u64> = BTreeMap::new();
        let mut unknown: BTreeMap<UnknownReason, u64> = BTreeMap::new();
        let mut of_run: BTreeMap<Run, BTreeSet<OutcomeState>> = BTreeMap::new();
        for unit in &units {
            *states.entry(unit.verdict.state).or_default() += 1;
            if let Some(reason) = unit.verdict.unknown_reason() {
                *unknown.entry(reason).or_default() += 1;
            }
            if let LinkedRun::Ledger(run) = &unit.run {
                of_run
                    .entry(run.clone())
                    .or_default()
                    .insert(unit.verdict.state);
            }
        }
        // Every run of the range is given its part here, once, and the split
        // keeps it. The judged commits of a run say it; a run with none is told
        // apart as the links told it (`LinkAccount::of` decides it, and this
        // only copies it: the account hands each run with its `RunPart`, so no
        // run of the range is looked up and none is put in a part by default).
        let judged: BTreeMap<Run, OutcomePart> = of_run
            .into_iter()
            .map(|(run, set)| {
                let part = match set.iter().next() {
                    Some(only) if set.len() == 1 => OutcomePart::State(*only),
                    _ => OutcomePart::Mixed,
                };
                (run, part)
            })
            .collect();
        let runs = account.split(pricing, |run, linked| part_in(&judged, run, linked))?;
        let linkage = account.linkage().clone();
        Ok(OutcomeAccount {
            definition: definition.reference().clone(),
            estimates: definition.estimates(),
            judged_at,
            shadowed: definition.shadowed(),
            units,
            states,
            unknown,
            judged,
            linkage,
            runs,
            range_calls: account.into_range_calls(),
        })
    }

    /// The calls of the range, the ones [`OutcomeAccount::runs`] is split from:
    /// the one choice of the range, which everything else worked out over the
    /// range of this account (the agreement of the two paths, the classes of the
    /// calls) takes from here and never chooses again (ADR-77).
    pub fn range_calls(&self) -> &Calls {
        &self.range_calls
    }

    /// The part the calls of `run` go to: the one [`OutcomeAccount::runs`] puts
    /// them in (REQ-13). It is read from that split, so the two never differ.
    /// None when the run has no call in the range: what is not known of a run
    /// is not given as a part, least of all as [`OutcomePart::NoLink`], which
    /// says the hook was seen in its session and no commit was made.
    pub fn part_of(&self, run: &Run) -> Option<OutcomePart> {
        self.runs.run_part(run)
    }

    /// The part of the run of `call`, a call of the range: what
    /// [`OutcomeAccount::part_of`] says of that run, worked out by the same rule
    /// ([`part_in`]) from what the account holds, so that a use case that puts
    /// the calls of the range in parts call by call has a part for each call and
    /// no run to look up. Asked of the calls of [`OutcomeAccount::range_calls`]
    /// alone.
    pub(crate) fn part_of_call(&self, call: &Call) -> OutcomePart {
        let run = call.in_run();
        part_in(&self.judged, &run, self.linkage.part(&run))
    }

    /// The definition judged under.
    pub fn definition(&self) -> &DefinitionRef {
        &self.definition
    }

    /// The switch of estimates everything was counted under.
    pub fn estimates(&self) -> EvidencePolicy {
        self.estimates
    }

    /// When the judgement was made (REQ-20).
    pub fn judged_at(&self) -> Timestamp {
        self.judged_at
    }

    /// The definition's rows that never give their own state.
    pub fn shadowed(&self) -> &[Shadowed] {
        &self.shadowed
    }

    /// Each commit of the range linked to a run, judged, in the order of the
    /// commits.
    pub fn units(&self) -> &[JudgedUnit] {
        &self.units
    }

    /// How many commits are in `state`.
    pub fn count(&self, state: OutcomeState) -> u64 {
        self.states.get(&state).copied().unwrap_or(0)
    }

    /// How many unknown commits there are for each reason, the reasons with none
    /// left out.
    pub fn unknown_reasons(&self) -> impl Iterator<Item = (UnknownReason, u64)> + '_ {
        self.unknown.iter().map(|(reason, count)| (*reason, *count))
    }

    /// The calls of the range split by the state of their run.
    pub fn runs(&self) -> &Split<OutcomePart> {
        &self.runs
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::domain::commit::fixtures::{amended, commit, made};
    use crate::domain::link::links::fixtures::{
        adding, agent_run, identified, kept_sightings, ledger, seen, seen_agent, succeeded,
    };
    use crate::domain::link::sighting::{CallSpan, SightingContent};
    use crate::domain::observation::{RunRef, SeenRun};
    use crate::domain::totals::Totals;

    fn reference(version: &str) -> DefinitionRef {
        DefinitionRef::new(
            DefinitionId::try_from("test").expect("valid"),
            DefinitionVersion::try_from(version).expect("valid"),
            TableDate::new(20_800).expect("in range"),
            DefinitionDigest::from_sha256(&[7; 32]),
        )
    }

    fn main_ref() -> RefName {
        RefName::try_from("refs/heads/main").expect("valid")
    }

    fn merged_pull_request(estimates: EvidencePolicy) -> Definition {
        Definition::new(
            reference("1"),
            estimates,
            vec![
                Rule::new(Condition::Reverted(main_ref()), OutcomeState::Loss),
                Rule::new(
                    Condition::PullRequest(PullRequestState::Merged),
                    OutcomeState::Yield,
                ),
                Rule::new(
                    Condition::PullRequest(PullRequestState::Open),
                    OutcomeState::Pending,
                ),
            ],
            OutcomeState::Pending,
        )
        .expect("rows")
    }

    fn stands(byte: u8) -> Followed {
        Followed::Stands {
            now: commit(byte),
            through: vec![],
        }
    }

    /// Answers each condition as `answers` says, and `DoesNotHold` otherwise.
    fn asking(answers: Vec<(Condition, Answer)>) -> impl FnMut(&CommitHash, &Condition) -> Answer {
        move |_, condition| {
            answers
                .iter()
                .find(|(c, _)| c == condition)
                .map(|(_, a)| a.clone())
                .unwrap_or(Answer::DoesNotHold)
        }
    }

    fn present(_: &CommitHash) -> Presence {
        Presence::Present
    }

    #[test]
    fn each_state_is_given_by_the_first_row_that_holds() {
        let definition = merged_pull_request(EvidencePolicy::RecordsOnly);
        let merged = Condition::PullRequest(PullRequestState::Merged);
        let open = Condition::PullRequest(PullRequestState::Open);
        for (answers, state) in [
            (
                vec![(merged.clone(), Answer::Holds(Strength::Record))],
                OutcomeState::Yield,
            ),
            (
                vec![(open, Answer::Holds(Strength::Record))],
                OutcomeState::Pending,
            ),
            (vec![], OutcomeState::Pending),
        ] {
            let verdict = definition.judge(&stands(3), present, asking(answers));
            assert_eq!(verdict.state(), state);
        }
        // A revert decides before a merge: the row order is the definition's.
        let verdict = definition.judge(
            &stands(3),
            present,
            asking(vec![
                (
                    Condition::Reverted(main_ref()),
                    Answer::Holds(Strength::Record),
                ),
                (merged, Answer::Holds(Strength::Record)),
            ]),
        );
        assert_eq!(verdict.state(), OutcomeState::Loss);
        assert_eq!(verdict.read().len(), 1);
    }

    #[test]
    fn an_estimate_decides_only_when_estimates_are_counted() {
        let reverted = Condition::Reverted(main_ref());
        let answers = || vec![(reverted.clone(), Answer::Holds(Strength::Estimate))];
        let excluded = merged_pull_request(EvidencePolicy::RecordsOnly).judge(
            &stands(3),
            present,
            asking(answers()),
        );
        assert_eq!(excluded.state(), OutcomeState::Unknown);
        assert_eq!(excluded.basis(), &Basis::EstimateExcluded { row: 0 });
        assert_eq!(
            excluded.unknown_reason(),
            Some(UnknownReason::EstimateExcluded)
        );
        let counted = merged_pull_request(EvidencePolicy::WithEstimates).judge(
            &stands(3),
            present,
            asking(answers()),
        );
        assert_eq!(counted.state(), OutcomeState::Loss);
        assert_eq!(
            counted.basis(),
            &Basis::Row {
                row: 0,
                strength: Strength::Estimate
            }
        );
    }

    #[test]
    fn evidence_that_could_not_be_read_or_is_off_ends_the_reading_as_unknown() {
        let definition = merged_pull_request(EvidencePolicy::RecordsOnly);
        let merged = Condition::PullRequest(PullRequestState::Merged);
        let open = Condition::PullRequest(PullRequestState::Open);
        // A later row would hold, and give pending, if the reading went past.
        let answers = |at_merged: Answer| {
            vec![
                (merged.clone(), at_merged),
                (open.clone(), Answer::Holds(Strength::Record)),
            ]
        };
        let unread = definition.judge(
            &stands(3),
            present,
            asking(answers(Answer::Unreadable("no answer".to_owned()))),
        );
        assert_eq!(unread.state(), OutcomeState::Unknown);
        assert_eq!(unread.unknown_reason(), Some(UnknownReason::Unreadable));
        assert_eq!(
            unread.basis(),
            &Basis::Unreadable {
                row: 1,
                reason: "no answer".to_owned()
            }
        );
        assert_eq!(unread.read().len(), 2);
        let off = definition.judge(&stands(3), present, asking(answers(Answer::Off)));
        assert_eq!(off.state(), OutcomeState::Unknown);
        assert_eq!(off.unknown_reason(), Some(UnknownReason::Off));
        assert_eq!(off.basis(), &Basis::Off { row: 1 });
        assert_eq!(off.read().len(), 2);
    }

    #[test]
    fn a_commit_not_followed_or_not_in_the_repository_is_unknown_before_any_row() {
        let definition = merged_pull_request(EvidencePolicy::RecordsOnly);
        let mut asked = 0;
        let returns = Followed::Returns {
            at: commit(4),
            through: vec![],
        };
        let verdict = definition.judge(&returns, present, |_, _| {
            asked += 1;
            Answer::Holds(Strength::Record)
        });
        assert_eq!(verdict.unknown_reason(), Some(UnknownReason::Returns));
        let missing = definition.judge(
            &stands(3),
            |_| Presence::Missing,
            |_, _| {
                asked += 1;
                Answer::Holds(Strength::Record)
            },
        );
        assert_eq!(missing.basis(), &Basis::Missing(commit(3)));
        assert_eq!(missing.unknown_reason(), Some(UnknownReason::Missing));
        let forked = Followed::Forked {
            at: commit(4),
            first: commit(5),
            rest: NonEmpty::with_head(commit(6), vec![]),
            through: vec![],
        };
        let verdict = definition.judge(&forked, present, |_, _| {
            asked += 1;
            Answer::Holds(Strength::Record)
        });
        assert_eq!(verdict.state(), OutcomeState::Unknown);
        assert_eq!(
            verdict.basis(),
            &Basis::NotFollowed(NotFollowed::Forked(commit(4)))
        );
        assert_eq!(verdict.unknown_reason(), Some(UnknownReason::Forked));
        let unreadable = definition.judge(
            &stands(3),
            |_| Presence::Unreadable("no repository".to_owned()),
            |_, _| {
                asked += 1;
                Answer::Holds(Strength::Record)
            },
        );
        assert_eq!(unreadable.state(), OutcomeState::Unknown);
        assert_eq!(
            unreadable.basis(),
            &Basis::PresenceUnreadable {
                now: commit(3),
                reason: "no repository".to_owned()
            }
        );
        assert_eq!(unreadable.unknown_reason(), Some(UnknownReason::Unreadable));
        assert!(unreadable.read().is_empty());
        assert_eq!(asked, 0);
    }

    #[test]
    fn a_replacement_not_counted_is_unknown_before_any_row_and_the_reasons_add_up_to_unknown() {
        let calls = ledger(&[
            ("s1", RunRef::Main),
            ("s2", RunRef::Main),
            ("s3", RunRef::Main),
            ("s4", RunRef::Main),
        ]);
        let (s1, s2, s3, s4) = (seen("s1"), seen("s2"), seen("s3"), seen("s4"));
        // Commit 1 is a record; commit 2 amends it and is only added, so under
        // records only the replacement is not counted and 1 is not followed.
        let sightings = kept_sightings(vec![
            record(1, &s1, "t1"),
            identified(&s1, "t2", succeeded(&[]), adding(vec![amended(1, 2)])),
            record(3, &s2, "t3"),
            record(4, &s3, "t4"),
            record(5, &s4, "t5"),
            record(6, &s4, "t6"),
        ]);
        let mut asked: Vec<CommitHash> = Vec::new();
        let account = OutcomeAccount::of(
            calls,
            &sightings,
            &Corrections::default(),
            &reachable_main(),
            None,
            &Pricing::NoTable,
            Timestamp::from_unix_nanos(2),
            |hash| {
                if *hash == commit(5) {
                    Presence::Unreadable("no repository".to_owned())
                } else if *hash == commit(6) {
                    Presence::Missing
                } else {
                    Presence::Present
                }
            },
            |hash, _| {
                asked.push(hash.clone());
                if *hash == commit(3) {
                    Answer::Holds(Strength::Record)
                } else {
                    Answer::Off
                }
            },
        )
        .expect("fits");
        let reason_of = |byte: u8| {
            account
                .units()
                .iter()
                .find(|unit| unit.commit() == &commit(byte))
                .map(|unit| unit.verdict().unknown_reason())
        };
        assert_eq!(reason_of(1), Some(Some(UnknownReason::Uncounted)));
        assert_eq!(reason_of(3), Some(None));
        assert_eq!(reason_of(4), Some(Some(UnknownReason::Off)));
        assert_eq!(reason_of(5), Some(Some(UnknownReason::Unreadable)));
        assert_eq!(reason_of(6), Some(Some(UnknownReason::Missing)));
        assert!(!asked.contains(&commit(1)));
        assert!(!asked.contains(&commit(5)));
        assert!(!asked.contains(&commit(6)));
        let reasons: u64 = account.unknown_reasons().map(|(_, count)| count).sum();
        assert_eq!(reasons, account.count(OutcomeState::Unknown));
        assert!(account.count(OutcomeState::Unknown) >= 4);
    }

    #[test]
    fn a_changed_definition_gives_a_changed_judgement_from_the_same_facts() {
        let open = Condition::PullRequest(PullRequestState::Open);
        let answers = || vec![(open.clone(), Answer::Holds(Strength::Record))];
        let first = merged_pull_request(EvidencePolicy::RecordsOnly);
        let changed = Definition::new(
            reference("2"),
            EvidencePolicy::RecordsOnly,
            vec![Rule::new(open.clone(), OutcomeState::Loss)],
            OutcomeState::Unknown,
        )
        .expect("rows");
        assert_eq!(
            first.judge(&stands(3), present, asking(answers())).state(),
            OutcomeState::Pending
        );
        assert_eq!(
            changed
                .judge(&stands(3), present, asking(answers()))
                .state(),
            OutcomeState::Loss
        );
    }

    #[test]
    fn a_row_an_earlier_row_covers_is_told_as_shadowed() {
        let tags = RefPrefix::try_from("refs/tags/").expect("valid");
        let release = RefName::try_from("refs/tags/v1").expect("valid");
        let definition = Definition::new(
            reference("1"),
            EvidencePolicy::RecordsOnly,
            vec![
                Rule::new(
                    Condition::Reachable(RefTarget::Prefix(tags)),
                    OutcomeState::Yield,
                ),
                Rule::new(
                    Condition::Reachable(RefTarget::Exact(release)),
                    OutcomeState::Loss,
                ),
                Rule::new(Condition::Reverted(main_ref()), OutcomeState::Loss),
                Rule::new(Condition::Reverted(main_ref()), OutcomeState::Pending),
            ],
            OutcomeState::Pending,
        )
        .expect("rows");
        assert_eq!(
            definition.shadowed(),
            vec![Shadowed { row: 1, by: 0 }, Shadowed { row: 3, by: 2 }]
        );
        assert!(
            merged_pull_request(EvidencePolicy::RecordsOnly)
                .shadowed()
                .is_empty()
        );
    }

    #[test]
    fn a_definition_without_rows_and_refs_not_in_full_are_refused() {
        assert_eq!(
            Definition::new(
                reference("1"),
                EvidencePolicy::RecordsOnly,
                vec![],
                OutcomeState::Pending
            ),
            Err(DefinitionError::NoRule)
        );
        assert_eq!(RefName::try_from("main"), Err(RefNameError::NotFull));
        assert_eq!(
            RefName::try_from("refs/heads/a b"),
            Err(RefNameError::Character)
        );
        assert_eq!(RefName::try_from("refs/heads/"), Err(RefNameError::Form));
        assert!(RefPrefix::try_from("refs/heads/").is_ok());
    }

    #[test]
    fn what_gits_ref_format_refuses_is_refused() {
        for text in [
            "refs/heads/a..b",
            "refs/heads//a",
            "refs/heads/a@{1}",
            "refs/heads/@",
            "refs/@/main",
            "refs/heads/.hidden",
            "refs/.git/main",
            "refs/heads/main.lock",
            "refs/heads/a.lock/b",
            "refs/heads/a.",
        ] {
            assert_eq!(RefName::try_from(text), Err(RefNameError::Form), "{text}");
        }
        for text in [
            "refs/heads/a..b",
            "refs/heads//",
            "refs/heads/a@{",
            "refs/@/",
            "refs/.hidden/",
            "refs/heads/a.lock/",
        ] {
            assert_eq!(RefPrefix::try_from(text), Err(RefNameError::Form), "{text}");
        }
        for text in [
            "refs/heads/main",
            "refs/heads/a.b",
            "refs/heads/a@b",
            "refs/tags/v1.0",
            "refs/heads/locked",
        ] {
            assert!(RefName::try_from(text).is_ok(), "{text}");
        }
        assert!(RefPrefix::try_from("refs/tags/v").is_ok());
        assert!(RefPrefix::try_from("refs/heads/feature/").is_ok());
    }

    fn record(byte: u8, run: &SeenRun, id: &str) -> SightingContent {
        identified(
            run,
            id,
            succeeded(&[byte]),
            adding(vec![made(Some(2), byte)]),
        )
    }

    fn estimate(byte: u8, run: &SeenRun, id: &str) -> SightingContent {
        identified(run, id, succeeded(&[byte]), CallSpan::NoMark)
    }

    fn reachable_main() -> Definition {
        Definition::new(
            reference("1"),
            EvidencePolicy::RecordsOnly,
            vec![Rule::new(
                Condition::Reachable(RefTarget::Exact(main_ref())),
                OutcomeState::Yield,
            )],
            OutcomeState::Pending,
        )
        .expect("rows")
    }

    #[test]
    fn the_runs_are_split_by_the_state_of_their_commits_and_add_up_to_the_whole() {
        let calls = ledger(&[
            ("s1", RunRef::Main),
            ("s2", RunRef::Main),
            ("s3", RunRef::Main),
            ("s4", RunRef::Main),
        ]);
        let (s1, s2, s3) = (seen("s1"), seen("s2"), seen("s3"));
        let sightings = kept_sightings(vec![
            record(3, &s1, "t1"),
            record(4, &s2, "t2"),
            record(5, &s3, "t3"),
            record(6, &s3, "t4"),
        ]);
        // 3 and 5 reach main; 4 and 6 do not.
        let reaches = |hash: &CommitHash| [3u8, 5].iter().any(|b| *hash == commit(*b));
        let account = OutcomeAccount::of(
            calls,
            &sightings,
            &Corrections::default(),
            &reachable_main(),
            None,
            &Pricing::NoTable,
            Timestamp::from_unix_nanos(9),
            present,
            |commit, _| {
                if reaches(commit) {
                    Answer::Holds(Strength::Record)
                } else {
                    Answer::DoesNotHold
                }
            },
        )
        .expect("fits");
        assert_eq!(account.units().len(), 4);
        assert_eq!(account.count(OutcomeState::Yield), 2);
        assert_eq!(account.count(OutcomeState::Pending), 2);
        let parts: Vec<(String, OutcomePart)> = account
            .runs()
            .runs()
            .map(|(run, part, _)| (run.session().as_str().to_owned(), part))
            .collect();
        assert_eq!(
            parts,
            vec![
                ("s1".to_owned(), OutcomePart::State(OutcomeState::Yield)),
                ("s2".to_owned(), OutcomePart::State(OutcomeState::Pending)),
                ("s3".to_owned(), OutcomePart::Mixed),
                // No sighting of s4: whether it made a commit was not observed.
                ("s4".to_owned(), OutcomePart::NotObserved),
            ]
        );
        let calls_of = |part| account.runs().part(part).totals().calls();
        let sum: u64 = OutcomePart::ALL.into_iter().map(calls_of).sum();
        assert_eq!(sum, account.runs().all().totals().calls());
        assert_eq!(account.judged_at(), Timestamp::from_unix_nanos(9));
    }

    #[test]
    fn a_run_with_no_commit_is_no_link_if_the_hook_was_seen_and_not_observed_if_not() {
        let calls = ledger(&[
            ("s1", RunRef::Main),
            ("s2", RunRef::Main),
            ("s3", RunRef::Main),
            ("s4", RunRef::Main),
        ]);
        // The hook was seen in s1, s2 and s3. Run s2 only names a commit that
        // run s3 names too, so neither is linked to it.
        let sightings = kept_sightings(vec![
            record(3, &seen("s1"), "t1"),
            estimate(5, &seen("s2"), "t2"),
            estimate(5, &seen("s3"), "t3"),
        ]);
        let session = |text: &str| SessionId::try_from(text).expect("valid");
        for (range, expected) in [
            (
                None,
                vec![
                    OutcomePart::State(OutcomeState::Yield),
                    OutcomePart::NoLink,
                    OutcomePart::NoLink,
                    OutcomePart::NotObserved,
                ],
            ),
            // A session looked at alone is told by the sightings of the whole
            // ledger: s4 is not observed whether or not s1 is in the range.
            (Some(session("s4")), vec![OutcomePart::NotObserved]),
            (Some(session("s2")), vec![OutcomePart::NoLink]),
        ] {
            let account = OutcomeAccount::of(
                calls.clone(),
                &sightings,
                &Corrections::default(),
                &reachable_main(),
                range.as_ref(),
                &Pricing::NoTable,
                Timestamp::from_unix_nanos(9),
                present,
                |_, _| Answer::Holds(Strength::Record),
            )
            .expect("fits");
            let parts: Vec<OutcomePart> = account.runs().runs().map(|(_, part, _)| part).collect();
            assert_eq!(parts, expected, "{range:?}");
            let calls_of = |part| account.runs().part(part).totals().calls();
            let sum: u64 = OutcomePart::ALL.into_iter().map(calls_of).sum();
            assert_eq!(sum, account.runs().all().totals().calls(), "{range:?}");
        }
    }

    #[test]
    fn the_part_of_a_run_is_the_part_the_split_puts_it_in() {
        let calls = ledger(&[
            ("s1", RunRef::Main),
            ("s2", RunRef::Main),
            ("s3", RunRef::Main),
        ]);
        let (s1, s2) = (seen("s1"), seen("s2"));
        let sightings = kept_sightings(vec![
            record(3, &s1, "t1"),
            record(4, &s2, "t2"),
            record(5, &s2, "t3"),
        ]);
        let account = OutcomeAccount::of(
            calls,
            &sightings,
            &Corrections::default(),
            &reachable_main(),
            None,
            &Pricing::NoTable,
            Timestamp::from_unix_nanos(9),
            present,
            |hash, _| {
                if *hash == commit(4) {
                    Answer::DoesNotHold
                } else {
                    Answer::Holds(Strength::Record)
                }
            },
        )
        .expect("fits");
        let mut seen_parts = BTreeSet::new();
        for (run, part, _) in account.runs().runs() {
            assert_eq!(account.part_of(run), Some(part), "{run:?}");
            seen_parts.insert(part);
        }
        assert_eq!(
            seen_parts,
            [
                OutcomePart::State(OutcomeState::Yield),
                OutcomePart::Mixed,
                OutcomePart::NotObserved
            ]
            .into()
        );
        // A run with no call in the range is in no part of it: not given as a
        // result (not as no link, which is observed).
        let elsewhere = Run::new(SessionId::try_from("s9").expect("valid"), RunRef::Main);
        assert_eq!(account.part_of(&elsewhere), None);
    }

    #[test]
    fn the_parts_of_a_session_add_up_to_the_calls_of_that_session() {
        let calls = ledger(&[
            ("s1", RunRef::Main),
            ("s1", agent_run("a1", None)),
            ("s2", RunRef::Main),
            ("s2", RunRef::Main),
        ]);
        let sightings = kept_sightings(vec![
            record(3, &seen("s1"), "t1"),
            // The agent a9 of s1 has no call in the ledger.
            record(4, &seen_agent("s1", "a9"), "t2"),
            record(5, &seen("s2"), "t3"),
        ]);
        let s1 = SessionId::try_from("s1").expect("valid");
        let account = OutcomeAccount::of(
            calls.clone(),
            &sightings,
            &Corrections::default(),
            &reachable_main(),
            Some(&s1),
            &Pricing::NoTable,
            Timestamp::from_unix_nanos(3),
            present,
            |_, _| Answer::Holds(Strength::Record),
        )
        .expect("fits");
        let of_session = Totals::of(&calls.of_session(&s1), &Pricing::NoTable).expect("fits");
        let calls_of = |part| account.runs().part(part).totals().calls();
        let sum: u64 = OutcomePart::ALL.into_iter().map(calls_of).sum();
        assert_eq!(sum, of_session.all().totals().calls());
        assert_eq!(account.runs().all().totals().calls(), 2);
        // The commits of the session, the one linked to a run with no calls
        // among them.
        assert_eq!(account.units().len(), 2);
        assert!(
            account
                .units()
                .iter()
                .any(|unit| matches!(unit.run(), LinkedRun::NoCalls(_)))
        );
        // That run is in no part: the parts hold the two runs of s1 that have
        // calls, and no run of s2.
        let mut parts: Vec<OutcomePart> = account.runs().runs().map(|(_, part, _)| part).collect();
        parts.sort();
        assert_eq!(
            parts,
            vec![OutcomePart::State(OutcomeState::Yield), OutcomePart::NoLink]
        );
        assert!(
            account
                .runs()
                .runs()
                .all(|(run, _, _)| run.session() == &s1)
        );
    }

    #[test]
    fn the_links_are_worked_out_under_the_definitions_switch_of_estimates() {
        let calls = ledger(&[("s1", RunRef::Main)]);
        let sightings = kept_sightings(vec![estimate(3, &seen("s1"), "t1")]);
        for (estimates, units) in [
            (EvidencePolicy::RecordsOnly, 0),
            (EvidencePolicy::WithEstimates, 1),
        ] {
            let definition = Definition::new(
                reference("1"),
                estimates,
                vec![Rule::new(
                    Condition::Reachable(RefTarget::Exact(main_ref())),
                    OutcomeState::Yield,
                )],
                OutcomeState::Pending,
            )
            .expect("rows");
            let account = OutcomeAccount::of(
                calls.clone(),
                &sightings,
                &Corrections::default(),
                &definition,
                None,
                &Pricing::NoTable,
                Timestamp::from_unix_nanos(1),
                present,
                |_, _| Answer::Holds(Strength::Record),
            )
            .expect("fits");
            assert_eq!(account.units().len(), units, "{estimates:?}");
            assert_eq!(account.estimates(), estimates);
        }
    }
}
