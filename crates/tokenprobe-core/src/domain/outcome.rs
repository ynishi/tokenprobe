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
//!   |       Stopped { stop } -> unknown (not followed): Basis::NotFollowed(stop)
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
//!         part_in(judged, run, linkage) -> RunOutcome
//!           Linked(j)   when a commit is linked to the run: j holds its commits,
//!                       and j.part() is
//!                         State(s)  when every judged commit of the run is in s
//!                         Mixed     when they are in two or more states
//!           Unlinked(u) when none is: u = Linkage::unlinked(run), which says
//!                       Sighted or NotObserved (no sighting of its session in
//!                       the ledger); wrapped as OutcomePart::Unlinked(u), not
//!                       judged
//!         the split's part of a run is RunOutcome::part()
//! OutcomeAccount::part_of(run)                    the same split, read for one run;
//!                                                 none for a run with no call in
//!                                                 the range
//! OutcomeAccount::outcome_of_call(call)           the same RunOutcome, read for
//!                                                 the run of one call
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
//! - A run has a judged commit when a counted link names it, and then the one
//!   value it is read from, [`JudgedRun`], holds its commits and works out its
//!   part from their states; it holds none otherwise, and a run in it has at
//!   least one commit. A run with no judged commit is told apart by the links
//!   alone, `Linkage::unlinked`, which this module asks and never answers for:
//!   it never asks whether a sighting of the run's session exists, and there is
//!   no reading of "has a link" for it to fold into "has none". The totals, the
//!   part of a call and the commits of a call are all [`RunOutcome`], and
//!   [`OutcomeAccount::part_of`] reads the split itself, so they read the same
//!   answer, a run outside the range has none (it is never given the part of a
//!   run the hook was seen in), and the figures of
//!   `Unlinked(UnlinkedRun::NotObserved)` are one part of the whole beside
//!   `Unlinked(UnlinkedRun::Sighted)` (REQ-13, REQ-25).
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
use crate::domain::link::correction::{Corrections, KeptCorrection, MadeLink, Settles};
use crate::domain::link::evidence::Strength;
use crate::domain::link::links::{Admission, EvidencePolicy, KeptSightings, Link, LinkedRun};
use crate::domain::link::replacement::{Followed, Replacements, Stop};
use crate::domain::link_account::{LinkAccount, Linkage, UnlinkedRun};
use crate::domain::nonempty::NonEmpty;
use crate::domain::observation::Run;
use crate::domain::price::{Pricing, TableDate};
use crate::domain::time::Timestamp;
use crate::domain::totals::{Split, TotalsError};
use crate::domain::work_outcome::PlacedOnly;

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

impl PullRequestState {
    /// Both states, in the order the output lists them.
    pub const ALL: [PullRequestState; 2] = [PullRequestState::Merged, PullRequestState::Open];
}

/// A kind of evidence a row asks about, without its condition.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum ConditionKind {
    /// Git: the commit is reachable from a target.
    Reachable,
    /// Git: a revert of the commit is reachable from a ref.
    Reverted,
    /// GitHub: the pull request the commit belongs to is in a state.
    PullRequest,
}

impl ConditionKind {
    /// Every kind of evidence, in the order the output lists them.
    pub const ALL: [ConditionKind; 3] = [
        ConditionKind::Reachable,
        ConditionKind::Reverted,
        ConditionKind::PullRequest,
    ];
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
    /// The kind of evidence it asks about.
    pub const fn kind(&self) -> ConditionKind {
        match self {
            Condition::Reachable(_) => ConditionKind::Reachable,
            Condition::Reverted(_) => ConditionKind::Reverted,
            Condition::PullRequest(_) => ConditionKind::PullRequest,
        }
    }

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

/// The unit a definition counts outcomes over (TERM-8; ADR-8, ADR-81,
/// ADR-111): declared by a definition of format 2, and `run` for a definition
/// of format 1. The rows are the same under both; only what the states of the
/// commits are gathered into differs.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Unit {
    /// Each commit linked to a run, followed through its replacements, its
    /// cost carried by its run.
    Run,
    /// Each piece of work, with the commits placed in it by the tool calls
    /// that made them.
    Work,
}

impl Unit {
    /// Every unit, in the order of the type.
    pub const ALL: [Unit; 2] = [Unit::Run, Unit::Work];
}

/// An outcome definition: what counts as which state, row by row (TERM-7,
/// ADR-81).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Definition {
    reference: DefinitionRef,
    unit: Unit,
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
    /// The definition of `rules` read in order, `otherwise` when none holds,
    /// counted over `unit`.
    ///
    /// # Errors
    ///
    /// [`DefinitionError::NoRule`]: `rules` is empty.
    pub fn new(
        reference: DefinitionRef,
        unit: Unit,
        estimates: EvidencePolicy,
        rules: Vec<Rule>,
        otherwise: OutcomeState,
    ) -> Result<Self, DefinitionError> {
        let rules = NonEmpty::new(rules).ok_or(DefinitionError::NoRule)?;
        Ok(Self {
            reference,
            unit,
            estimates,
            rules,
            otherwise,
        })
    }

    /// What names it.
    pub fn reference(&self) -> &DefinitionRef {
        &self.reference
    }

    /// The unit it counts over: what a definition of format 2 declares, and
    /// [`Unit::Run`] for one of format 1.
    pub fn unit(&self) -> Unit {
        self.unit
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
            Followed::Stands { now, through: _ } => now,
            Followed::Stopped { stop, through: _ } => {
                return Verdict::unknown(Basis::NotFollowed(stop.clone()));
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

/// What decided a commit's state (REQ-27).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Basis {
    /// Following the replacements stopped short of a commit that stands:
    /// unknown (ADR-16, ADR-81).
    ///
    /// It is the stop of the `Followed` the commit was judged from: the verdict
    /// is judged from the `Followed` the unit holds, and the unit keeps that
    /// `Followed` beside the verdict.
    NotFollowed(Stop),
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

/// Why a commit is unknown, as the output counts them. The first three are the
/// kinds of [`Stop`], one for each; the others come from no stop. A reason is
/// made from a stop by `UnknownReason::of_stop` alone.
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

impl UnknownReason {
    /// The reason a commit is unknown when following its replacements stopped
    /// (ADR-81): the kind of the stop. This is the one place a stop is turned
    /// into a reason; `Basis::unknown_reason` calls it.
    pub(crate) const fn of_stop(stop: &Stop) -> UnknownReason {
        match stop {
            Stop::Forked { .. } => UnknownReason::Forked,
            Stop::Uncounted { .. } => UnknownReason::Uncounted,
            Stop::Returns { .. } => UnknownReason::Returns,
        }
    }
}

impl Basis {
    /// Why the state is unknown, when it is; `state` is the verdict's.
    fn unknown_reason(&self, state: OutcomeState) -> Option<UnknownReason> {
        if state != OutcomeState::Unknown {
            return None;
        }
        Some(match self {
            Basis::NotFollowed(stop) => UnknownReason::of_stop(stop),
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
    /// No counted commit is linked to the run: the place the links gave it
    /// (ADR-89), not judged. Its cost is not attributed.
    Unlinked(UnlinkedRun),
}

impl OutcomePart {
    /// The seven parts, in the order the output lists them.
    pub const ALL: [OutcomePart; 7] = [
        OutcomePart::State(OutcomeState::Yield),
        OutcomePart::State(OutcomeState::Loss),
        OutcomePart::State(OutcomeState::Pending),
        OutcomePart::State(OutcomeState::Unknown),
        OutcomePart::Mixed,
        OutcomePart::Unlinked(UnlinkedRun::Sighted),
        OutcomePart::Unlinked(UnlinkedRun::NotObserved),
    ];
}

/// One commit linked to a run, judged.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct JudgedUnit {
    commit: CommitHash,
    run: LinkedRun,
    link: Strength,
    made: UnitMade,
    followed: Followed,
    verdict: Verdict,
}

/// What made the link of a judged commit, as the settled commit said
/// ([`MadeLink`]), kept with the unit.
#[derive(Debug, Clone, PartialEq, Eq)]
enum UnitMade {
    /// The rule's link, from the sightings, with every claim it rests on.
    Sightings(Link),
    /// The correction that made the link.
    Correction(KeptCorrection),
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

    /// What made the link: the rule, with its claims, or a correction.
    pub fn made(&self) -> MadeLink<'_> {
        match &self.made {
            UnitMade::Sightings(link) => MadeLink::Sightings(link),
            UnitMade::Correction(by) => MadeLink::Correction { run: &self.run, by },
        }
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

/// One commit no counted link places that a work placement places, judged
/// under the unit `work` (ADR-114): the commit, where its replacements led,
/// and its state.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct JudgedPlaced {
    commit: CommitHash,
    followed: Followed,
    verdict: Verdict,
}

impl JudgedPlaced {
    /// The commit its placement names.
    pub fn commit(&self) -> &CommitHash {
        &self.commit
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

/// The commits no counted link places that a work placement places, judged
/// under the unit `work` and kept apart from the linked units (ADR-114): their
/// states and the reasons of their `unknown`, counted here only.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct PlacedCommits {
    units: Vec<JudgedPlaced>,
    states: BTreeMap<OutcomeState, u64>,
    unknown: BTreeMap<UnknownReason, u64>,
}

impl PlacedCommits {
    /// The commits judged, in the order of the commits.
    pub fn units(&self) -> &[JudgedPlaced] {
        &self.units
    }

    /// How many of them are in `state`.
    pub fn count(&self, state: OutcomeState) -> u64 {
        self.states.get(&state).copied().unwrap_or(0)
    }

    /// How many of them are unknown for each reason, the reasons with none
    /// left out.
    pub fn unknown_reasons(&self) -> impl Iterator<Item = (UnknownReason, u64)> + '_ {
        self.unknown.iter().map(|(reason, count)| (*reason, *count))
    }
}

/// How many commits were judged, linked and placed with no link, never added:
/// the two sets are counted apart (ADR-114) and each mixes ties of both
/// strengths.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct JudgedCommits {
    linked: u64,
    placed: Option<u64>,
}

impl JudgedCommits {
    /// The commits the sightings claim that were judged: the units.
    pub fn linked(&self) -> u64 {
        self.linked
    }

    /// The commits placed with no link that were judged; None when no work
    /// placement was read.
    pub fn placed(&self) -> Option<u64> {
        self.placed
    }
}

/// What `outcomes` reports: each commit linked to a run judged under one
/// definition, and the calls of the range split by the state of their run.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OutcomeAccount {
    definition: DefinitionRef,
    /// The unit the definition declares (ADR-111).
    unit: Unit,
    estimates: EvidencePolicy,
    judged_at: Timestamp,
    shadowed: Vec<Shadowed>,
    units: Vec<JudgedUnit>,
    /// None when no work placement was read: the unit `run`, or a command that
    /// places no commit (ADR-114). Some, maybe empty, under the unit `work`
    /// once [`OutcomeAccount::judge_placed`] ran: the commits no counted link
    /// places that a work placement places, judged apart from `units`.
    placed: Option<PlacedCommits>,
    states: BTreeMap<OutcomeState, u64>,
    unknown: BTreeMap<UnknownReason, u64>,
    /// Each run with a judged commit, with its commits.
    judged: BTreeMap<Run, JudgedRun>,
    /// What tells a run with no judged commit apart: [`part_in`] reads it with
    /// `judged`, and nothing else gives a run a part.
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

/// One counted link of a run, judged: the commit as linked and its state.
#[derive(Debug, Clone, PartialEq, Eq)]
struct RunCommit {
    commit: CommitHash,
    state: OutcomeState,
}

/// A run of the range with one or more counted links: its commits in the order
/// of the commits, each with its state. It cannot hold no commit, so a run that
/// is in one has a link, and its part is worked out from the states of its
/// commits and kept nowhere else.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct JudgedRun {
    commits: NonEmpty<RunCommit>,
}

impl JudgedRun {
    /// The commits the run is linked to, each as linked (the identity `links`
    /// names it by), in the order of the commits. There is at least one.
    pub fn commits(&self) -> impl Iterator<Item = &CommitHash> {
        self.commits.as_slice().iter().map(|entry| &entry.commit)
    }

    /// The part of the run: [`OutcomePart::State`] when every commit is in one
    /// state, and [`OutcomePart::Mixed`] when they are in two or more (ADR-81).
    /// It gives no other part, and is the one place this is worked out.
    pub fn part(&self) -> OutcomePart {
        let first = self.commits.first().state;
        if self
            .commits
            .as_slice()
            .iter()
            .all(|entry| entry.state == first)
        {
            OutcomePart::State(first)
        } else {
            OutcomePart::Mixed
        }
    }
}

/// What became of a run of the range: the one value its outcome part and the
/// commits it is linked to are both read from.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RunOutcome<'a> {
    /// One or more counted links.
    Linked(&'a JudgedRun),
    /// No counted link: the place the links gave the run (ADR-89).
    Unlinked(UnlinkedRun),
}

impl RunOutcome<'_> {
    /// The part of the run: that of its commits when it has any, and otherwise
    /// the part of a run with no link, as the links told it.
    pub fn part(self) -> OutcomePart {
        match self {
            RunOutcome::Linked(run) => run.part(),
            RunOutcome::Unlinked(unlinked) => OutcomePart::Unlinked(unlinked),
        }
    }
}

/// What became of a run of the range: its judged commits when it has any, and
/// otherwise how a run with no link is told apart, which the links decide
/// (`linkage`) and this only copies. The one rule, asked of the runs of the
/// range alone.
fn part_in<'a>(
    judged: &'a BTreeMap<Run, JudgedRun>,
    run: &Run,
    linkage: &Linkage,
) -> RunOutcome<'a> {
    match judged.get(run) {
        Some(linked) => RunOutcome::Linked(linked),
        None => RunOutcome::Unlinked(linkage.unlinked(run)),
    }
}

/// A count of items in memory as a `u64`.
fn count_of(items: usize) -> u64 {
    u64::try_from(items).unwrap_or(u64::MAX)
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
            // The run and the strength are what `Settled::linked` gives; the
            // link itself is kept so that the tool calls that made the commit
            // can be read from its claims (ADR-111).
            let Settles::Linked(made) = judged.settled().settles() else {
                continue;
            };
            let run = made.run();
            let kept = match made {
                MadeLink::Sightings(link) => UnitMade::Sightings(link.clone()),
                MadeLink::Correction { by, .. } => UnitMade::Correction(by.clone()),
            };
            let verdict = definition.judge(judged.followed(), &mut presence, &mut ask);
            units.push(JudgedUnit {
                commit: judged.commit().clone(),
                run: run.clone(),
                link: made.strength(),
                made: kept,
                followed: judged.followed().clone(),
                verdict,
            });
        }
        let mut states: BTreeMap<OutcomeState, u64> = BTreeMap::new();
        let mut unknown: BTreeMap<UnknownReason, u64> = BTreeMap::new();
        // The commits of each run, the first of a run as the head: a run is
        // only in the map with one, so none of them is ever empty.
        let mut of_run: BTreeMap<Run, (RunCommit, Vec<RunCommit>)> = BTreeMap::new();
        for unit in &units {
            *states.entry(unit.verdict.state).or_default() += 1;
            if let Some(reason) = unit.verdict.unknown_reason() {
                *unknown.entry(reason).or_default() += 1;
            }
            if let LinkedRun::Ledger(run) = &unit.run {
                let entry = RunCommit {
                    commit: unit.commit.clone(),
                    state: unit.verdict.state,
                };
                match of_run.get_mut(run) {
                    Some((_, tail)) => tail.push(entry),
                    None => {
                        of_run.insert(run.clone(), (entry, Vec::new()));
                    }
                }
            }
        }
        // Every run of the range is given what became of it here, once, and the
        // split keeps its part. The judged commits of a run say it; a run with
        // none is told apart by the linkage of the account, which decides it
        // and which this only asks, so that a run that has a counted link is
        // never read as having none.
        let judged: BTreeMap<Run, JudgedRun> = of_run
            .into_iter()
            .map(|(run, (head, tail))| {
                let commits = NonEmpty::with_head(head, tail);
                (run, JudgedRun { commits })
            })
            .collect();
        let linkage = account.linkage().clone();
        let runs = account.split(pricing, |run| part_in(&judged, run, &linkage).part())?;
        Ok(OutcomeAccount {
            definition: definition.reference().clone(),
            unit: definition.unit(),
            estimates: definition.estimates(),
            judged_at,
            shadowed: definition.shadowed(),
            units,
            placed: None,
            states,
            unknown,
            judged,
            linkage,
            runs,
            range_calls: account.into_range_calls(),
        })
    }

    /// Under the unit `work`: judges each commit of `only` by the
    /// definition's rows, followed through the ledger's replacements under
    /// the switch, and keeps them apart from the linked units (ADR-114).
    /// What an earlier call judged is replaced, so a second call counts no
    /// commit twice. The states of the commits and the reasons of their
    /// `unknown` are counted here, and nowhere else. Under the unit `run`
    /// nothing is judged and nothing is kept: no placement is read there, and
    /// [`OutcomeAccount::placed`] stays None.
    ///
    /// `sightings` are the whole ledger's, the same [`OutcomeAccount::of`]
    /// was given. `presence` and `ask` read the evidence of a commit; they are
    /// asked only of commits that stand.
    pub fn judge_placed(
        &mut self,
        only: &PlacedOnly<'_>,
        sightings: &KeptSightings,
        definition: &Definition,
        mut presence: impl FnMut(&CommitHash) -> Presence,
        mut ask: impl FnMut(&CommitHash, &Condition) -> Answer,
    ) {
        match self.unit {
            Unit::Work => {}
            Unit::Run => {
                self.placed = None;
                return;
            }
        }
        let replacements = Replacements::of(sightings);
        let mut placed = PlacedCommits::default();
        for commit in only.commits() {
            let followed = replacements.follow(commit, self.estimates);
            let verdict = definition.judge(&followed, &mut presence, &mut ask);
            *placed.states.entry(verdict.state).or_default() += 1;
            if let Some(reason) = verdict.unknown_reason() {
                *placed.unknown.entry(reason).or_default() += 1;
            }
            placed.units.push(JudgedPlaced {
                commit: commit.clone(),
                followed,
                verdict,
            });
        }
        self.placed = Some(placed);
    }

    /// The commits placed with no link, judged by
    /// [`OutcomeAccount::judge_placed`] and counted apart from
    /// [`OutcomeAccount::count`], which keeps the linked commits; None when no
    /// work placement was read.
    pub fn placed(&self) -> Option<&PlacedCommits> {
        self.placed.as_ref()
    }

    /// How many commits were judged: the units, and the units of the commits
    /// placed with no link (None when no placement was read). The two are
    /// never added (ADR-114).
    pub fn judged(&self) -> JudgedCommits {
        JudgedCommits {
            linked: count_of(self.units.len()),
            placed: self
                .placed
                .as_ref()
                .map(|placed| count_of(placed.units.len())),
        }
    }

    /// The commits judged as linked ([`OutcomeAccount::units`]): what
    /// [`PlacedOnly::of`] is given as `linked`.
    pub fn linked(&self) -> BTreeSet<&CommitHash> {
        self.units.iter().map(JudgedUnit::commit).collect()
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
    /// is not given as a part, least of all as
    /// `OutcomePart::Unlinked(UnlinkedRun::Sighted)`, which says the hook was
    /// seen in its session and no commit was made.
    pub fn part_of(&self, run: &Run) -> Option<OutcomePart> {
        self.runs.run_part(run)
    }

    /// What became of the run of `call`, a call of the range: its commits and
    /// its part, [`RunOutcome::part`] being what [`OutcomeAccount::part_of`]
    /// says of that run. It is worked out by the same rule ([`part_in`]) from
    /// what the account holds, so that a use case that puts the calls of the
    /// range in parts call by call has an outcome for each call and no run to
    /// look up. Asked of the calls of [`OutcomeAccount::range_calls`] alone.
    pub(crate) fn outcome_of_call(&self, call: &Call) -> RunOutcome<'_> {
        part_in(&self.judged, &call.in_run(), &self.linkage)
    }

    /// The definition judged under.
    pub fn definition(&self) -> &DefinitionRef {
        &self.definition
    }

    /// The switch of estimates everything was counted under.
    pub fn estimates(&self) -> EvidencePolicy {
        self.estimates
    }

    /// The unit the definition judged under declares (ADR-111): `run` for a
    /// definition of format 1.
    pub fn unit(&self) -> Unit {
        self.unit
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
    use std::collections::BTreeSet;

    use super::*;
    use crate::domain::commit::fixtures::{amended, commit, made};
    use crate::domain::link::correction::{Correction, CorrectionKey, KeptCorrection, Says};
    use crate::domain::link::links::fixtures::{
        adding, agent_run, identified, kept_sightings, ledger, seen, seen_agent, succeeded,
    };
    use crate::domain::link::sighting::{CallSpan, SightingContent};
    use crate::domain::link_account::RunPart;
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
            Unit::Run,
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
        let returns = Followed::Stopped {
            stop: Stop::Returns { at: commit(4) },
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
        let fork = Stop::Forked {
            at: commit(4),
            first: commit(5),
            rest: NonEmpty::with_head(commit(6), vec![]),
        };
        let forked = Followed::Stopped {
            stop: fork.clone(),
            through: vec![],
        };
        let verdict = definition.judge(&forked, present, |_, _| {
            asked += 1;
            Answer::Holds(Strength::Record)
        });
        assert_eq!(verdict.state(), OutcomeState::Unknown);
        assert_eq!(verdict.basis(), &Basis::NotFollowed(fork));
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
            Unit::Run,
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
            Unit::Run,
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
                Unit::Run,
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

    #[test]
    fn a_condition_tells_the_kind_of_evidence_it_asks_about() {
        let tags = RefPrefix::try_from("refs/tags/").expect("valid");
        let kinds = [
            Condition::Reachable(RefTarget::Exact(main_ref())).kind(),
            Condition::Reachable(RefTarget::Prefix(tags)).kind(),
            Condition::Reverted(main_ref()).kind(),
            Condition::PullRequest(PullRequestState::Merged).kind(),
            Condition::PullRequest(PullRequestState::Open).kind(),
        ];
        assert_eq!(
            kinds,
            [
                ConditionKind::Reachable,
                ConditionKind::Reachable,
                ConditionKind::Reverted,
                ConditionKind::PullRequest,
                ConditionKind::PullRequest,
            ]
        );
        // Every kind there is is asked about by one of the conditions above.
        for kind in ConditionKind::ALL {
            assert!(kinds.contains(&kind), "{kind:?}");
        }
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
            Unit::Run,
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
                (
                    "s4".to_owned(),
                    OutcomePart::Unlinked(UnlinkedRun::NotObserved)
                ),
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
                    OutcomePart::Unlinked(UnlinkedRun::Sighted),
                    OutcomePart::Unlinked(UnlinkedRun::Sighted),
                    OutcomePart::Unlinked(UnlinkedRun::NotObserved),
                ],
            ),
            // A session looked at alone is told by the sightings of the whole
            // ledger: s4 is not observed whether or not s1 is in the range.
            (
                Some(session("s4")),
                vec![OutcomePart::Unlinked(UnlinkedRun::NotObserved)],
            ),
            (
                Some(session("s2")),
                vec![OutcomePart::Unlinked(UnlinkedRun::Sighted)],
            ),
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
                OutcomePart::Unlinked(UnlinkedRun::NotObserved)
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
            vec![
                OutcomePart::State(OutcomeState::Yield),
                OutcomePart::Unlinked(UnlinkedRun::Sighted)
            ]
        );
        assert!(
            account
                .runs()
                .runs()
                .all(|(run, _, _)| run.session() == &s1)
        );
    }

    #[test]
    fn the_outcome_of_a_call_holds_the_commits_of_its_run_and_the_part_the_split_has() {
        let calls = ledger(&[
            ("s1", RunRef::Main),
            ("s2", RunRef::Main),
            ("s3", RunRef::Main),
            ("s4", RunRef::Main),
            ("s5", RunRef::Main),
            ("s6", RunRef::Main),
        ]);
        let sightings = kept_sightings(vec![
            record(3, &seen("s1"), "t1"),
            // Run s2 has two commits in one state, run s3 two in two states.
            record(4, &seen("s2"), "t2"),
            record(5, &seen("s2"), "t3"),
            record(6, &seen("s3"), "t4"),
            record(7, &seen("s3"), "t5"),
            // Runs s4 and s5 only name a commit that both name: neither is
            // linked to it, and the hook was seen in both sessions.
            estimate(8, &seen("s4"), "t6"),
            estimate(8, &seen("s5"), "t7"),
            // A commit linked to a run with no calls is on no call.
            record(9, &seen("s9"), "t8"),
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
                if [3u8, 4, 5, 6].iter().any(|byte| *hash == commit(*byte)) {
                    Answer::Holds(Strength::Record)
                } else {
                    Answer::DoesNotHold
                }
            },
        )
        .expect("fits");
        let by_session: BTreeMap<String, (Vec<CommitHash>, OutcomePart)> = account
            .range_calls()
            .iter()
            .map(|call| {
                let outcome = account.outcome_of_call(call);
                let commits = match outcome {
                    RunOutcome::Linked(run) => run.commits().cloned().collect(),
                    RunOutcome::Unlinked(_) => Vec::new(),
                };
                // The part of the call is the part of its run in the split.
                assert_eq!(Some(outcome.part()), account.part_of(&call.in_run()));
                // It is linked exactly when the links say the run has a link.
                assert_eq!(
                    matches!(outcome, RunOutcome::Linked(_)),
                    account.linkage.part(&call.in_run()) == RunPart::WithLink,
                    "{:?}",
                    call.in_run()
                );
                (
                    call.session().as_str().to_owned(),
                    (commits, outcome.part()),
                )
            })
            .collect();
        let yielded = OutcomePart::State(OutcomeState::Yield);
        let expected: BTreeMap<String, (Vec<CommitHash>, OutcomePart)> = [
            ("s1", vec![commit(3)], yielded),
            ("s2", vec![commit(4), commit(5)], yielded),
            ("s3", vec![commit(6), commit(7)], OutcomePart::Mixed),
            ("s4", vec![], OutcomePart::Unlinked(UnlinkedRun::Sighted)),
            ("s5", vec![], OutcomePart::Unlinked(UnlinkedRun::Sighted)),
            (
                "s6",
                vec![],
                OutcomePart::Unlinked(UnlinkedRun::NotObserved),
            ),
        ]
        .into_iter()
        .map(|(session, commits, part)| (session.to_owned(), (commits, part)))
        .collect();
        assert_eq!(by_session, expected);
        // The commits of a run are exactly the judged units linked to it, in
        // the order of the units; a run with none is the unlinked one.
        for call in account.range_calls().iter() {
            let run = call.in_run();
            let of_units: Vec<CommitHash> = account
                .units()
                .iter()
                .filter(|unit| matches!(unit.run(), LinkedRun::Ledger(linked) if *linked == run))
                .map(|unit| unit.commit().clone())
                .collect();
            let named: Vec<CommitHash> = match account.outcome_of_call(call) {
                RunOutcome::Linked(judged) => judged.commits().cloned().collect(),
                RunOutcome::Unlinked(_) => Vec::new(),
            };
            assert_eq!(named, of_units, "{run:?}");
        }
        let unlinked = |session: &str| {
            let call = account
                .range_calls()
                .iter()
                .find(|call| call.session().as_str() == session)
                .expect("a call");
            account.outcome_of_call(call)
        };
        assert_eq!(unlinked("s4"), RunOutcome::Unlinked(UnlinkedRun::Sighted));
        assert_eq!(
            unlinked("s6"),
            RunOutcome::Unlinked(UnlinkedRun::NotObserved)
        );
        assert!(
            by_session
                .values()
                .all(|(commits, _)| !commits.contains(&commit(9)))
        );
    }

    #[test]
    fn a_run_with_no_claim_linked_only_by_a_correction_is_linked_with_that_commit() {
        let calls = ledger(&[("s1", RunRef::Main), ("s2", RunRef::Main)]);
        // Run s1 only names commit 4, and a person says run s2 made it. The
        // hook was never seen in s2: its only link is the correction.
        let sightings = kept_sightings(vec![estimate(4, &seen("s1"), "t1")]);
        let correction = Correction::new(
            commit(4),
            None,
            seen("s2"),
            Says::Made,
            Timestamp::from_unix_nanos(1),
        );
        let corrections = Corrections::new(vec![KeptCorrection::new(
            CorrectionKey::from_sha256(&[1; 32]),
            correction,
        )])
        .expect("one chain");
        let definition = Definition::new(
            reference("1"),
            Unit::Run,
            EvidencePolicy::WithEstimates,
            vec![Rule::new(
                Condition::Reachable(RefTarget::Exact(main_ref())),
                OutcomeState::Yield,
            )],
            OutcomeState::Pending,
        )
        .expect("rows");
        let account = OutcomeAccount::of(
            calls,
            &sightings,
            &corrections,
            &definition,
            None,
            &Pricing::NoTable,
            Timestamp::from_unix_nanos(2),
            present,
            |_, _| Answer::Holds(Strength::Record),
        )
        .expect("fits");
        let outcome_of = |session: &str| {
            let call = account
                .range_calls()
                .iter()
                .find(|call| call.session().as_str() == session)
                .expect("a call");
            account.outcome_of_call(call)
        };
        match outcome_of("s2") {
            RunOutcome::Linked(run) => {
                assert_eq!(run.commits().cloned().collect::<Vec<_>>(), vec![commit(4)]);
            }
            RunOutcome::Unlinked(unlinked) => panic!("s2 has a link, not {unlinked:?}"),
        }
        assert_eq!(outcome_of("s1"), RunOutcome::Unlinked(UnlinkedRun::Sighted));
    }

    #[test]
    fn a_run_whose_only_claim_is_an_estimate_names_its_commit_only_when_estimates_count() {
        let calls = ledger(&[("s1", RunRef::Main)]);
        let sightings = kept_sightings(vec![estimate(3, &seen("s1"), "t1")]);
        for (estimates, wanted) in [
            (EvidencePolicy::RecordsOnly, vec![]),
            (EvidencePolicy::WithEstimates, vec![commit(3)]),
        ] {
            let definition = Definition::new(
                reference("1"),
                Unit::Run,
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
                |_, _| Answer::Holds(Strength::Estimate),
            )
            .expect("fits");
            let call = account.range_calls().iter().next().expect("a call");
            let commits: Vec<CommitHash> = match account.outcome_of_call(call) {
                RunOutcome::Linked(run) => run.commits().cloned().collect(),
                RunOutcome::Unlinked(unlinked) => {
                    assert_eq!(unlinked, UnlinkedRun::Sighted);
                    Vec::new()
                }
            };
            assert_eq!(commits, wanted, "{estimates:?}");
        }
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
                Unit::Run,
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

    #[test]
    fn the_parts_of_outcomes_are_ordered_as_the_output_lists_them() {
        let listed = OutcomePart::ALL;
        assert!(
            listed.windows(2).all(|pair| pair[0] < pair[1]),
            "{listed:?}"
        );
    }

    // ---- the two accounts name the same runs ------------------------------------

    /// Where a run stands by its link, in no word of either account: the one
    /// value the two partitions are compared by. Each of the three functions
    /// below reads one type, so a change of those types changes them alone.
    #[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
    enum Place {
        /// One or more counted links.
        Linked,
        /// No counted link, and a commit sighting of the session is kept.
        Sighted,
        /// No counted link, and no commit sighting of the session is kept.
        NotObserved,
    }

    fn place_of_run_part(part: RunPart) -> Place {
        match part {
            RunPart::WithLink => Place::Linked,
            RunPart::Unlinked(UnlinkedRun::Sighted) => Place::Sighted,
            RunPart::Unlinked(UnlinkedRun::NotObserved) => Place::NotObserved,
        }
    }

    fn place_of_outcome_part(part: OutcomePart) -> Place {
        match part {
            OutcomePart::State(_) | OutcomePart::Mixed => Place::Linked,
            OutcomePart::Unlinked(UnlinkedRun::Sighted) => Place::Sighted,
            OutcomePart::Unlinked(UnlinkedRun::NotObserved) => Place::NotObserved,
        }
    }

    fn place_of_outcome(outcome: RunOutcome<'_>) -> Place {
        match outcome {
            RunOutcome::Linked(_) => Place::Linked,
            RunOutcome::Unlinked(UnlinkedRun::Sighted) => Place::Sighted,
            RunOutcome::Unlinked(UnlinkedRun::NotObserved) => Place::NotObserved,
        }
    }

    /// One ledger of eight runs, one call each, and what the hook kept:
    ///
    /// | run | what the ledger holds of it |
    /// |-----|-----------------------------|
    /// | s1 | a record: a link whatever the switch |
    /// | s2 | only an estimate: a link only when estimates count |
    /// | s3 | no claim, and an agent of its session with a record: sighted, no link |
    /// | s4 | nothing: no sighting of its session |
    /// | s5 | no claim, and a correction that says it made what s6 only names |
    /// | s6 | an estimate of a commit a correction gives to s5 |
    /// | s7, s8 | an estimate of one commit each: the claim is shared |
    struct EveryPlace {
        calls: Calls,
        sightings: KeptSightings,
        corrections: Corrections,
    }

    fn every_place() -> EveryPlace {
        let calls = ledger(&[
            ("s1", RunRef::Main),
            ("s2", RunRef::Main),
            ("s3", RunRef::Main),
            ("s4", RunRef::Main),
            ("s5", RunRef::Main),
            ("s6", RunRef::Main),
            ("s7", RunRef::Main),
            ("s8", RunRef::Main),
        ]);
        let sightings = kept_sightings(vec![
            record(3, &seen("s1"), "t1"),
            estimate(4, &seen("s2"), "t2"),
            // The agent a1 of s3 has no call in the ledger: s3's main run has no
            // claim, and the hook was seen in its session.
            record(5, &seen_agent("s3", "a1"), "t3"),
            estimate(7, &seen("s6"), "t4"),
            estimate(8, &seen("s7"), "t5"),
            estimate(8, &seen("s8"), "t6"),
        ]);
        let correction = Correction::new(
            commit(7),
            None,
            seen("s5"),
            Says::Made,
            Timestamp::from_unix_nanos(1),
        );
        let corrections = Corrections::new(vec![KeptCorrection::new(
            CorrectionKey::from_sha256(&[1; 32]),
            correction,
        )])
        .expect("one chain");
        EveryPlace {
            calls,
            sightings,
            corrections,
        }
    }

    fn reachable_under(estimates: EvidencePolicy) -> Definition {
        Definition::new(
            reference("1"),
            Unit::Run,
            estimates,
            vec![Rule::new(
                Condition::Reachable(RefTarget::Exact(main_ref())),
                OutcomeState::Yield,
            )],
            OutcomeState::Pending,
        )
        .expect("rows")
    }

    /// The account of the links and the account of the outcomes of one ledger,
    /// one range and one switch of estimates.
    fn both_accounts(
        fixture: &EveryPlace,
        estimates: EvidencePolicy,
        range: Option<&SessionId>,
    ) -> (LinkAccount, OutcomeAccount) {
        let links = LinkAccount::of(
            fixture.calls.clone(),
            &fixture.sightings,
            &fixture.corrections,
            estimates,
            range,
            &Pricing::NoTable,
        )
        .expect("fits");
        let outcomes = OutcomeAccount::of(
            fixture.calls.clone(),
            &fixture.sightings,
            &fixture.corrections,
            &reachable_under(estimates),
            range,
            &Pricing::NoTable,
            Timestamp::from_unix_nanos(9),
            present,
            |_, _| Answer::Holds(Strength::Record),
        )
        .expect("fits");
        (links, outcomes)
    }

    /// The sessions of the runs in each place; every run here is a main run.
    fn by_place(runs: impl IntoIterator<Item = (Run, Place)>) -> BTreeMap<Place, BTreeSet<String>> {
        let mut found: BTreeMap<Place, BTreeSet<String>> = BTreeMap::new();
        for (run, place) in runs {
            found
                .entry(place)
                .or_default()
                .insert(run.session().as_str().to_owned());
        }
        found
    }

    /// The runs of the range in each place, as the links, the split of the
    /// outcomes and the outcome of each call say it: the three are one answer.
    fn places_of_both(
        links: &LinkAccount,
        outcomes: &OutcomeAccount,
        what: &str,
    ) -> BTreeMap<Place, BTreeSet<String>> {
        let of_links = by_place(
            links
                .runs()
                .runs()
                .map(|(run, part, _)| (run.clone(), place_of_run_part(part))),
        );
        let of_split = by_place(
            outcomes
                .runs()
                .runs()
                .map(|(run, part, _)| (run.clone(), place_of_outcome_part(part))),
        );
        let of_calls = by_place(outcomes.range_calls().iter().map(|call| {
            (
                call.in_run(),
                place_of_outcome(outcomes.outcome_of_call(call)),
            )
        }));
        assert_eq!(of_links, of_split, "{what}: the split of the outcomes");
        assert_eq!(of_links, of_calls, "{what}: the outcome of each call");
        for (run, part, _) in links.runs().runs() {
            let in_outcomes = outcomes.part_of(run).expect("a run of the range");
            assert_eq!(
                place_of_run_part(part),
                place_of_outcome_part(in_outcomes),
                "{what}: {run:?}"
            );
            assert_eq!(links.run_part(run), Some(part), "{what}: {run:?}");
        }
        of_links
    }

    #[test]
    fn the_runs_without_a_link_are_the_runs_no_link_of_outcomes_under_one_switch() {
        let fixture = every_place();
        let known = |places: &BTreeMap<Place, BTreeSet<String>>, wanted: &[(&str, Place)]| {
            for (session, place) in wanted {
                assert!(
                    places
                        .get(place)
                        .is_some_and(|runs| runs.contains(*session)),
                    "{session} is not {place:?} in {places:?}"
                );
            }
        };
        let mut whole = BTreeMap::new();
        for estimates in [EvidencePolicy::RecordsOnly, EvidencePolicy::WithEstimates] {
            let (links, outcomes) = both_accounts(&fixture, estimates, None);
            let places = places_of_both(&links, &outcomes, &format!("{estimates:?}"));
            // Every place has a run, so that no equality above holds of nothing.
            for place in [Place::Linked, Place::Sighted, Place::NotObserved] {
                assert!(places.contains_key(&place), "{estimates:?}: {place:?}");
            }
            let sure: &[(&str, Place)] = match estimates {
                EvidencePolicy::RecordsOnly => &[
                    ("s1", Place::Linked),
                    ("s2", Place::Sighted),
                    ("s3", Place::Sighted),
                    ("s4", Place::NotObserved),
                    ("s7", Place::Sighted),
                    ("s8", Place::Sighted),
                ],
                EvidencePolicy::WithEstimates => &[
                    ("s1", Place::Linked),
                    ("s2", Place::Linked),
                    ("s3", Place::Sighted),
                    ("s4", Place::NotObserved),
                    ("s5", Place::Linked),
                    ("s6", Place::Sighted),
                    ("s7", Place::Sighted),
                    ("s8", Place::Sighted),
                ],
            };
            known(&places, sure);
            whole.insert(format!("{estimates:?}"), places);
        }
        // The one case that differs across switches, and why: a run linked only
        // by an estimate has no link, and a commit sighting of its session, when
        // estimates do not count, and a link when they do. In both accounts.
        assert_ne!(whole["RecordsOnly"], whole["WithEstimates"]);

        // Each range of one session is told by the sightings of the whole ledger,
        // and the two accounts name the same run in it.
        for estimates in [EvidencePolicy::RecordsOnly, EvidencePolicy::WithEstimates] {
            for text in ["s1", "s2", "s3", "s4", "s5", "s6", "s7", "s8"] {
                let session = SessionId::try_from(text).expect("valid");
                let (links, outcomes) = both_accounts(&fixture, estimates, Some(&session));
                let alone = places_of_both(&links, &outcomes, &format!("{estimates:?} {text}"));
                let in_whole = &whole[&format!("{estimates:?}")];
                let wanted = in_whole
                    .iter()
                    .filter(|(_, runs)| runs.contains(text))
                    .map(|(place, _)| *place)
                    .collect::<Vec<_>>();
                assert_eq!(wanted.len(), 1, "{estimates:?} {text}");
                assert_eq!(
                    alone,
                    BTreeMap::from([(wanted[0], BTreeSet::from([text.to_owned()]))]),
                    "{estimates:?} {text}"
                );
            }
        }
    }
}
