//! Pieces of work: what a person or an agent names with an id, the marks that
//! start, continue and stop one, the stamp a prompt takes when it is submitted,
//! and the place of every call on the axis of work (REQ-40; ADR-106).
//!
//! ```text
//! tokenprobe work start|continue|stop          a prompt is submitted (the hook)
//!   CheckedMark::of(asked, scope, .., marks)     Stamped::decide(session, worktree,
//!     Err(WorkRefused): nothing is written         variable, marks)
//!     Ok: the next mark of the scope's chain       -> Work | NoWork | Disagree
//!                                                   | Undecided
//! WorkMarks::new(kept*)   one chain per scope      PromptStamp(prompt, stamped)
//!   open(scope)           the work a scope has
//!                         open now
//!
//! Stamps::work_of(prompt)  where a prompt stands: the stamp of the prompt
//!   prompt ─> stamp ─ work id ─> the work
//!
//! PlaceFacts::place_of(call) (domain::place)  the one place a call is placed
//!                         -> CallWork: In(work) | Outside(reason)
//!                            | RunStopped(reason) | NoPrompt(path)
//!                                                  the line of each call
//!
//! Calls, PlaceFacts, WorkMarks ──> WorkPlaces::of
//!   split(..)             CallWork::slot: In(work) | Outside | NoPrompt
//!   groups()              each piece of work with a call
//!   outside_calls()       the calls of prompts in no work, per reason
//!   run_stopped_calls()   the calls whose route reached no prompt, per reason
//!   no_prompt()           the calls placed as calls of a main run that carry no prompt id
//!   disagreements(), open_work(), work_without_calls()
//! ```
//!
//! A piece of work is received, never worked out: a mark says that work is open
//! in a scope, and the stamp of a prompt, made when the prompt is submitted,
//! says which work the prompt is in. A call reaches its work by ids alone: the
//! prompt its place reaches ([`PlaceFacts::place_of`]) names a stamp, and the
//! stamp names the work. No time is compared anywhere in this module; the times
//! it holds are data.
//!
//! Invariants:
//!
//! - Whether the marks of a scope are one chain is [`WorkMarks::new`] alone, and
//!   which work a scope has open is [`WorkMarks::open`] alone.
//! - Whether a mark is accepted is [`CheckedMark::of`] alone; a mark that is
//!   refused is never written.
//! - What a prompt is stamped with is [`Stamped::decide`] alone. Sources that
//!   name different work are a disagreement: the prompt is in no work, and no
//!   source is ranked above another.
//! - A stamp is never changed: the work open when a prompt was submitted is the
//!   work of the prompt, whatever was marked later.
//! - A call is in a piece of work exactly when the prompt its place reaches is
//!   stamped with the work: its own prompt for a call of the main run, the
//!   prompt of the instruction it answers for a call of a subagent's run
//!   ([`PlaceFacts::place_of`]). Every other call is outside every piece of
//!   work, with its reason, or is a call of a main run with no prompt id: never
//!   placed by its time, its session or its neighbours, and never left out of
//!   the sums.
//! - A piece of work is a group only when it has a call in range. Work with no
//!   call is named in [`WorkPlaces::work_without_calls`], never a group of
//!   nothing.
//!
//! # Errors
//!
//! - [`WorkRefused`]: a mark is not accepted; each variant's message says what
//!   to do.
//! - [`BrokenWorkMarks`]: the marks of a scope are not one chain. Its message
//!   says which files to move out of the ledger.
//! - [`WorkKeyError`]: a stored key or worktree id is not 64 lowercase
//!   hexadecimal characters.
//! - [`StampError`]: a stored stamp names no source, or a disagreement of fewer
//!   than two pieces of work.

use std::collections::{BTreeMap, BTreeSet};
use std::fmt;

use super::call::{Call, Calls};
use super::compare::Comparison;
use super::hex::{from_lower_hex, lower_hex};
use super::ids::{SessionId, id_newtype};
use super::label::Breakage;
use super::measured::Measured;
use super::observation::{RunRef, SeenPlace};
use super::place::{PlaceFacts, RunStop};
use super::price::Pricing;
use super::prompt::{OutsidePrompt, PromptRef, Submissions};
use super::time::Timestamp;
use super::totals::{CallSplit, Totals, TotalsError};

id_newtype!(
    /// The id of a piece of work, which the person or agent that names it
    /// chooses: an issue key, a task name. It follows the rules of an id.
    WorkId
);

id_newtype!(
    /// The word a piece of work is shown with. It follows the rules of an id.
    WorkLabel
);

/// Why a text is not a key of this module.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum WorkKeyError {
    /// The text is not 64 characters of `0-9` and `a-f`.
    #[error("the key is not 64 lowercase hexadecimal characters")]
    NotLowerHex,
}

/// A worktree, named by a digest made outside the domain from where it is. It
/// is a name and nothing more: no path is kept.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct WorktreeRef([u8; 32]);

impl WorktreeRef {
    /// Wraps a SHA-256 digest made outside the domain.
    pub fn from_sha256(bytes: &[u8; 32]) -> Self {
        Self(*bytes)
    }

    /// The digest as 64 lowercase hexadecimal characters.
    pub fn to_hex(&self) -> String {
        lower_hex(&self.0)
    }

    /// The worktree that `text` writes, as [`WorktreeRef::to_hex`] makes it.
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

/// What a work mark applies to: the prompts of one session, or the prompts
/// submitted in one worktree. The two are not nested and neither ranks above the
/// other.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum WorkScope {
    /// The prompts of this session.
    Session(SessionId),
    /// The prompts submitted in this worktree, of any session.
    Worktree(WorktreeRef),
}

/// The name of a work mark in the ledger: a digest made outside the domain from
/// its scope and the mark it follows, and nothing more.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct WorkMarkKey([u8; 32]);

impl WorkMarkKey {
    /// Wraps a SHA-256 digest made outside the domain.
    pub fn from_sha256(bytes: &[u8; 32]) -> Self {
        Self(*bytes)
    }

    /// The digest as 64 lowercase hexadecimal characters.
    pub fn to_hex(&self) -> String {
        lower_hex(&self.0)
    }

    /// The key that `text` writes, as [`WorkMarkKey::to_hex`] makes it.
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

/// What a work mark says of its scope.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum WorkSays {
    /// This work is open from here on; the work that was open is closed.
    Start {
        /// The work.
        work: WorkId,
        /// The word it is shown with, when one was given.
        label: Option<WorkLabel>,
    },
    /// This work, started before, is open again from here on.
    Continue {
        /// The work.
        work: WorkId,
    },
    /// No work is open from here on.
    Stop,
}

impl WorkSays {
    /// The work the mark opens; none for a stop.
    pub fn opens(&self) -> Option<&WorkId> {
        match self {
            WorkSays::Start { work, .. } | WorkSays::Continue { work } => Some(work),
            WorkSays::Stop => None,
        }
    }
}

/// One mark of a scope, with the mark of the same scope it follows.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WorkMark {
    scope: WorkScope,
    after: Option<WorkMarkKey>,
    says: WorkSays,
    made_at: Timestamp,
    made_in: Option<SessionId>,
}

impl WorkMark {
    /// A mark as a store reads it back. A mark a command makes is made by
    /// [`CheckedMark::of`].
    pub fn new(
        scope: WorkScope,
        after: Option<WorkMarkKey>,
        says: WorkSays,
        made_at: Timestamp,
        made_in: Option<SessionId>,
    ) -> Self {
        Self {
            scope,
            after,
            says,
            made_at,
            made_in,
        }
    }

    /// The scope it applies to.
    pub fn scope(&self) -> &WorkScope {
        &self.scope
    }

    /// The mark of the same scope it follows, none for the first.
    pub fn after(&self) -> Option<&WorkMarkKey> {
        self.after.as_ref()
    }

    /// What it says.
    pub fn says(&self) -> &WorkSays {
        &self.says
    }

    /// When it was made: data, not its order.
    pub fn made_at(&self) -> Timestamp {
        self.made_at
    }

    /// The session the command that made it ran in, when the agent's
    /// environment named one: data, read by no placement.
    pub fn made_in(&self) -> Option<&SessionId> {
        self.made_in.as_ref()
    }
}

/// A work mark as the ledger keeps it: under its key.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct KeptWorkMark {
    key: WorkMarkKey,
    mark: WorkMark,
}

impl KeptWorkMark {
    /// A mark kept under `key`.
    pub fn new(key: WorkMarkKey, mark: WorkMark) -> Self {
        Self { key, mark }
    }

    /// Its key.
    pub fn key(&self) -> &WorkMarkKey {
        &self.key
    }

    /// The mark.
    pub fn mark(&self) -> &WorkMark {
        &self.mark
    }
}

/// Work marks of a scope that are not one chain: they follow a mark that is not
/// kept, or two of them follow the same mark.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BrokenWorkMarks {
    scope: WorkScope,
    breakage: Breakage,
    keys: Vec<WorkMarkKey>,
}

impl BrokenWorkMarks {
    /// The scope whose marks are not one chain.
    pub fn scope(&self) -> &WorkScope {
        &self.scope
    }

    /// The keys of the marks that are not in the chain, or that branch it.
    pub fn keys(&self) -> &[WorkMarkKey] {
        &self.keys
    }

    /// How the chain is broken.
    pub fn breakage(&self) -> Breakage {
        self.breakage
    }
}

impl fmt::Display for BrokenWorkMarks {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let keys = self
            .keys
            .iter()
            .map(WorkMarkKey::to_hex)
            .collect::<Vec<_>>()
            .join(", ");
        match self.breakage {
            Breakage::Unreached => write!(
                f,
                "the work marks of a scope are not one chain: {keys} follow a mark that is not \
                 kept; move these work mark files out of the ledger, or restore the mark they \
                 follow from a backup"
            ),
            Breakage::Branch => write!(
                f,
                "the work marks of a scope are not one chain: {keys} follow the same mark; move \
                 all of these work mark files but one out of the ledger"
            ),
        }
    }
}

impl std::error::Error for BrokenWorkMarks {}

/// The work marks of the ledger, in one chain for each scope.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct WorkMarks {
    chains: BTreeMap<WorkScope, Vec<KeptWorkMark>>,
}

impl WorkMarks {
    /// Puts each scope's marks in one chain, from the one that follows none to
    /// the one no other follows.
    ///
    /// # Errors
    ///
    /// [`BrokenWorkMarks`]: a scope has two marks that follow the same mark
    /// ([`Breakage::Branch`]), or marks that the chain from its first mark does
    /// not reach ([`Breakage::Unreached`]).
    pub fn new(kept: Vec<KeptWorkMark>) -> Result<WorkMarks, BrokenWorkMarks> {
        let mut by_scope: BTreeMap<WorkScope, Vec<KeptWorkMark>> = BTreeMap::new();
        for mark in kept {
            by_scope
                .entry(mark.mark.scope.clone())
                .or_default()
                .push(mark);
        }
        let mut chains = BTreeMap::new();
        for (scope, marks) in by_scope {
            let mut by_after: BTreeMap<Option<WorkMarkKey>, Vec<KeptWorkMark>> = BTreeMap::new();
            for mark in marks {
                by_after.entry(mark.mark.after).or_default().push(mark);
            }
            if let Some(branch) = by_after.values().find(|followers| followers.len() > 1) {
                let keys: BTreeSet<WorkMarkKey> = branch.iter().map(|mark| mark.key).collect();
                return Err(BrokenWorkMarks {
                    scope,
                    breakage: Breakage::Branch,
                    keys: keys.into_iter().collect(),
                });
            }
            let mut next: BTreeMap<Option<WorkMarkKey>, KeptWorkMark> = by_after
                .into_iter()
                .filter_map(|(after, mut followers)| followers.pop().map(|mark| (after, mark)))
                .collect();
            let mut chain = Vec::new();
            let mut after = None;
            while let Some(mark) = next.remove(&after) {
                after = Some(mark.key);
                chain.push(mark);
            }
            if !next.is_empty() {
                let keys: BTreeSet<WorkMarkKey> = next.values().map(|mark| mark.key).collect();
                return Err(BrokenWorkMarks {
                    scope,
                    breakage: Breakage::Unreached,
                    keys: keys.into_iter().collect(),
                });
            }
            chains.insert(scope, chain);
        }
        Ok(WorkMarks { chains })
    }

    /// Every mark of the scope, in the order of the chain.
    pub fn chain(&self, scope: &WorkScope) -> &[KeptWorkMark] {
        self.chains.get(scope).map_or(&[], Vec::as_slice)
    }

    /// The key of the last mark of the scope, none when it has no mark.
    pub fn head(&self, scope: &WorkScope) -> Option<&WorkMarkKey> {
        self.chain(scope).last().map(KeptWorkMark::key)
    }

    /// The work the scope has open now: the work of its last mark, when that
    /// mark is a start or a continue. The one reading of "open".
    pub fn open(&self, scope: &WorkScope) -> Option<&WorkId> {
        self.chain(scope)
            .last()
            .and_then(|kept| kept.mark.says.opens())
    }

    /// The work the last stop of the scope closed, when no mark after that stop
    /// opened work again: what a continue without an id reopens.
    pub fn last_stopped(&self, scope: &WorkScope) -> Option<&WorkId> {
        let chain = self.chain(scope);
        let (last, before) = chain.split_last()?;
        match last.mark.says {
            WorkSays::Stop => before.last().and_then(|kept| kept.mark.says.opens()),
            WorkSays::Start { .. } | WorkSays::Continue { .. } => None,
        }
    }

    /// Whether a start of any scope declared `work`.
    pub fn declared(&self, work: &WorkId) -> bool {
        self.starts().any(|(started, _)| started == work)
    }

    /// The word `work` is shown with: the label a start of it gave. Starts of
    /// one work that give different labels are refused when they are made
    /// ([`WorkRefused::LabelDiffers`]); if two scopes raced, the first in the
    /// order of the words is the one read.
    pub fn label_of(&self, work: &WorkId) -> Option<&WorkLabel> {
        self.starts()
            .filter(|(started, _)| *started == work)
            .filter_map(|(_, label)| label)
            .min()
    }

    /// Every piece of work a start declared, each once, in the order of the ids.
    pub fn declared_work(&self) -> BTreeSet<&WorkId> {
        self.starts().map(|(work, _)| work).collect()
    }

    /// The scopes that have work open now, each with that work, in the order of
    /// the scopes.
    pub fn open_now(&self) -> Vec<(&WorkScope, &WorkId)> {
        self.chains
            .keys()
            .filter_map(|scope| self.open(scope).map(|work| (scope, work)))
            .collect()
    }

    /// The starts of every scope: the work and the label given.
    fn starts(&self) -> impl Iterator<Item = (&WorkId, Option<&WorkLabel>)> + '_ {
        self.chains
            .values()
            .flatten()
            .filter_map(|kept| match &kept.mark.says {
                WorkSays::Start { work, label } => Some((work, label.as_ref())),
                WorkSays::Continue { .. } | WorkSays::Stop => None,
            })
    }
}

/// What a command or an agent asks of a scope.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum WorkAsked {
    /// Start `work`, shown with `label` when one is given.
    Start {
        /// The work.
        work: WorkId,
        /// The word to show it with.
        label: Option<WorkLabel>,
    },
    /// Continue `work`, or, with no id, the work the scope's last stop closed.
    Continue(Option<WorkId>),
    /// Stop the work the scope has open.
    Stop,
}

/// Why a work mark is not accepted.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum WorkRefused {
    /// A stop, and the scope has no work open.
    #[error("no work is open in this scope; `tokenprobe work status` shows what is open")]
    NothingOpen,
    /// A continue without an id, and the scope's last mark is not a stop.
    #[error(
        "this scope has no stopped work to continue; name the work, as in `tokenprobe work \
         continue <ID>`"
    )]
    NothingStopped,
    /// A continue of an id that no start declared.
    #[error(
        "no start declared the work {}; start it with `tokenprobe work start {}`",
        .0.as_str(),
        .0.as_str()
    )]
    UnknownWork(WorkId),
    /// A start of a known id with another label.
    #[error(
        "the work {} has the label {}, not {}; start it without `--label`, or with the label it has",
        .work.as_str(),
        .kept.as_str(),
        .wanted.as_str()
    )]
    LabelDiffers {
        /// The work.
        work: WorkId,
        /// The label it has.
        kept: WorkLabel,
        /// The label the start gave.
        wanted: WorkLabel,
    },
    /// Another command marked the scope after the same mark at the same time,
    /// and said something else.
    #[error(
        "another command marked this scope at the same time; run the command again to put this \
         mark after that one"
    )]
    RecordedAtOnce,
}

/// A mark the check accepted: the next of its scope's chain. Made only by
/// [`CheckedMark::of`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CheckedMark {
    mark: WorkMark,
    closed: Option<WorkId>,
}

impl CheckedMark {
    /// The mark `asked` makes in `scope` after the scope's last mark, or why it
    /// is refused.
    ///
    /// One work is open per scope. A start closes the work that was open; a
    /// start or a continue of the work already open is accepted and changes
    /// nothing but the chain.
    ///
    /// # Errors
    ///
    /// [`WorkRefused`], each variant as its doc says.
    pub fn of(
        asked: WorkAsked,
        scope: WorkScope,
        made_in: Option<SessionId>,
        made_at: Timestamp,
        marks: &WorkMarks,
    ) -> Result<CheckedMark, WorkRefused> {
        let open = marks.open(&scope).cloned();
        let says = match asked {
            WorkAsked::Start { work, label } => {
                if let (Some(wanted), Some(kept)) = (&label, marks.label_of(&work))
                    && wanted != kept
                {
                    return Err(WorkRefused::LabelDiffers {
                        work,
                        kept: kept.clone(),
                        wanted: wanted.clone(),
                    });
                }
                WorkSays::Start { work, label }
            }
            WorkAsked::Continue(Some(work)) => {
                if !marks.declared(&work) {
                    return Err(WorkRefused::UnknownWork(work));
                }
                WorkSays::Continue { work }
            }
            WorkAsked::Continue(None) => match marks.last_stopped(&scope) {
                Some(work) => WorkSays::Continue { work: work.clone() },
                None => return Err(WorkRefused::NothingStopped),
            },
            WorkAsked::Stop => {
                if open.is_none() {
                    return Err(WorkRefused::NothingOpen);
                }
                WorkSays::Stop
            }
        };
        let closed = match (&open, says.opens()) {
            (Some(was), Some(now)) if was == now => None,
            (was, _) => was.clone(),
        };
        let after = marks.head(&scope).copied();
        Ok(CheckedMark {
            mark: WorkMark::new(scope, after, says, made_at, made_in),
            closed,
        })
    }

    /// The mark.
    pub fn mark(&self) -> &WorkMark {
        &self.mark
    }

    /// The work this mark closes: the work that was open, when the mark stops it
    /// or starts another.
    pub fn closed(&self) -> Option<&WorkId> {
        self.closed.as_ref()
    }

    /// Whether `kept`, found under the name this mark would take, is the same
    /// mark: it says the same. The time and the session it was made in are data
    /// and are not compared.
    ///
    /// # Errors
    ///
    /// [`WorkRefused::RecordedAtOnce`]: it says something else.
    pub fn against(&self, kept: &KeptWorkMark) -> Result<(), WorkRefused> {
        if kept.mark.says == self.mark.says {
            Ok(())
        } else {
            Err(WorkRefused::RecordedAtOnce)
        }
    }
}

/// Where a stamp read the work of a prompt from.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum StampSource {
    /// The variable of the agent's environment.
    Variable,
    /// The work open in the scope of the prompt's session.
    SessionScope,
    /// The work open in the scope of the worktree the prompt was submitted in.
    WorktreeScope,
}

impl StampSource {
    /// Every source, in the order they are declared.
    pub const ALL: [StampSource; 3] = [
        StampSource::Variable,
        StampSource::SessionScope,
        StampSource::WorktreeScope,
    ];
}

/// Why a stored stamp is not one.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum StampError {
    /// A stamp of work names no source.
    #[error("a stamp that names work names no source")]
    NoSource,
    /// A disagreement names fewer than two pieces of work.
    #[error("a disagreement names fewer than two pieces of work")]
    NoDisagreement,
}

/// Sources that named different work for one prompt: each piece of work with
/// the sources that named it. It holds two pieces of work or more.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Disagreement(BTreeMap<WorkId, BTreeSet<StampSource>>);

impl Disagreement {
    /// The disagreement `named` holds.
    ///
    /// # Errors
    ///
    /// [`StampError::NoDisagreement`]: fewer than two pieces of work;
    /// [`StampError::NoSource`]: a piece of work with no source.
    pub fn new(named: BTreeMap<WorkId, BTreeSet<StampSource>>) -> Result<Self, StampError> {
        if named.len() < 2 {
            return Err(StampError::NoDisagreement);
        }
        if named.values().any(BTreeSet::is_empty) {
            return Err(StampError::NoSource);
        }
        Ok(Self(named))
    }

    /// Each piece of work named, with the sources that named it.
    pub fn named(&self) -> &BTreeMap<WorkId, BTreeSet<StampSource>> {
        &self.0
    }
}

/// Why the hook could not decide the work of a prompt it took.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Undecided {
    /// The work marks could not be read, or are not one chain per scope.
    MarksNotRead,
    /// The worktree the prompt was submitted in could not be told.
    WorktreeNotRead,
    /// The variable of the agent's environment holds a text that is not an id.
    VariableNotRead,
}

impl Undecided {
    /// Every reason, in the order they are declared.
    pub const ALL: [Undecided; 3] = [
        Undecided::MarksNotRead,
        Undecided::WorktreeNotRead,
        Undecided::VariableNotRead,
    ];
}

/// The worktree a prompt was submitted in, as the hook could tell it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WorktreeSeen {
    /// It was submitted in this worktree.
    In(WorktreeRef),
    /// It was submitted outside every repository.
    Outside,
    /// It could not be told.
    NotRead,
}

/// The variable of the agent's environment that names work, as it was read.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum VariableSeen {
    /// It names this work.
    Work(WorkId),
    /// It is not set, or is empty.
    NotSet,
    /// It is set to a text that is not an id.
    NotAnId,
}

/// The one piece of work the sources of a stamp named, with the sources that
/// named it: at least one. It is made by [`Stamped::work`] and by
/// [`Stamped::decide`] alone, so a stamp of work with no source cannot be held.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StampedWork {
    work: WorkId,
    from: BTreeSet<StampSource>,
}

impl StampedWork {
    /// The work.
    pub fn work(&self) -> &WorkId {
        &self.work
    }

    /// The sources that named it, at least one.
    pub fn from(&self) -> &BTreeSet<StampSource> {
        &self.from
    }
}

/// What a prompt was stamped with when it was submitted.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Stamped {
    /// Every source that named work named this one.
    Work(StampedWork),
    /// No source named work.
    NoWork,
    /// Two sources or more named different work; the prompt is in none.
    Disagree(Disagreement),
    /// The hook could not decide.
    Undecided(Undecided),
}

impl Stamped {
    /// A stamp of `work` as a store reads it back.
    ///
    /// # Errors
    ///
    /// [`StampError::NoSource`]: `from` is empty.
    pub fn work(work: WorkId, from: BTreeSet<StampSource>) -> Result<Self, StampError> {
        if from.is_empty() {
            return Err(StampError::NoSource);
        }
        Ok(Stamped::Work(StampedWork { work, from }))
    }

    /// What a prompt of `session`, submitted in `worktree` with the variable as
    /// `variable` says, is stamped with: the one work its sources name, none,
    /// their disagreement, or that it cannot be decided.
    ///
    /// The sources are the variable, the work open in the scope of the session,
    /// and the work open in the scope of the worktree. Nothing is compared but
    /// the ids they name.
    pub fn decide(
        session: &SessionId,
        worktree: WorktreeSeen,
        variable: &VariableSeen,
        marks: &WorkMarks,
    ) -> Stamped {
        let mut named: BTreeMap<WorkId, BTreeSet<StampSource>> = BTreeMap::new();
        match variable {
            VariableSeen::Work(work) => {
                named
                    .entry(work.clone())
                    .or_default()
                    .insert(StampSource::Variable);
            }
            VariableSeen::NotSet => {}
            VariableSeen::NotAnId => return Stamped::Undecided(Undecided::VariableNotRead),
        }
        if let Some(work) = marks.open(&WorkScope::Session(session.clone())) {
            named
                .entry(work.clone())
                .or_default()
                .insert(StampSource::SessionScope);
        }
        match worktree {
            WorktreeSeen::In(worktree) => {
                if let Some(work) = marks.open(&WorkScope::Worktree(worktree)) {
                    named
                        .entry(work.clone())
                        .or_default()
                        .insert(StampSource::WorktreeScope);
                }
            }
            WorktreeSeen::Outside => {}
            WorktreeSeen::NotRead => return Stamped::Undecided(Undecided::WorktreeNotRead),
        }
        if named.len() > 1 {
            return Stamped::Disagree(Disagreement(named));
        }
        match named.into_iter().next() {
            // A piece of work is in `named` only with the source that named it.
            Some((work, from)) => Stamped::Work(StampedWork { work, from }),
            None => Stamped::NoWork,
        }
    }
}

/// The compared fields of a stamp.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum StampField {
    /// What the prompt was stamped with.
    Stamped,
}

/// The fact the hook writes when a prompt is submitted: which piece of work, if
/// any, the prompt is in. It is named by the prompt.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PromptStamp {
    prompt: PromptRef,
    stamped: Stamped,
}

impl PromptStamp {
    /// The stamp of `prompt`.
    pub fn new(prompt: PromptRef, stamped: Stamped) -> Self {
        Self { prompt, stamped }
    }

    /// The prompt.
    pub fn prompt(&self) -> &PromptRef {
        &self.prompt
    }

    /// What it was stamped with.
    pub fn stamped(&self) -> &Stamped {
        &self.stamped
    }

    /// Whether this stamp and `other`, received under one name, are the same
    /// (ADR-97). The first one kept is the stamp of the prompt either way.
    pub fn compare(&self, other: &Self) -> Comparison<StampField> {
        let mut differing = BTreeSet::new();
        if self.stamped != other.stamped {
            differing.insert(StampField::Stamped);
        }
        Comparison::of(differing)
    }
}

/// The readable stamps a ledger holds, one for each prompt.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Stamps(BTreeMap<PromptRef, Stamped>);

impl Stamps {
    /// The stamps `kept`; a store keeps one under a name, so each prompt has one.
    pub fn new(kept: impl IntoIterator<Item = PromptStamp>) -> Self {
        Self(
            kept.into_iter()
                .map(|stamp| (stamp.prompt, stamp.stamped))
                .collect(),
        )
    }

    /// What `prompt` was stamped with, none when no readable stamp names it.
    pub fn of(&self, prompt: &PromptRef) -> Option<&Stamped> {
        self.0.get(prompt)
    }

    /// Where `prompt` stands on the axis of work: in the work its stamp names,
    /// or in none, with the reason. `submissions` tells a prompt whose stamp is
    /// missing from one no hook ran for.
    ///
    /// This is the one place that reads a stamp as a place; it is read through
    /// [`PlaceFacts::place_of_prompt`] alone.
    pub fn work_of(&self, prompt: &PromptRef, submissions: &Submissions) -> PromptWork<'_> {
        match self.of(prompt) {
            Some(Stamped::Work(stamped)) => PromptWork::In(stamped.work()),
            Some(Stamped::NoWork) => PromptWork::Outside(OutsideWork::StampedNone),
            Some(Stamped::Disagree(_)) => PromptWork::Outside(OutsideWork::SourcesDisagree),
            Some(Stamped::Undecided(_)) => PromptWork::Outside(OutsideWork::StampUndecided),
            None if submissions.holds(prompt) => PromptWork::Outside(OutsideWork::StampMissing),
            None => PromptWork::Outside(OutsideWork::SubmissionNotSeen),
        }
    }
}

/// Where a prompt stands on the axis of work.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PromptWork<'a> {
    /// Its stamp names this work.
    In(&'a WorkId),
    /// It is in no piece of work, for this reason.
    Outside(OutsideWork),
}

/// Where one call stands on the axis of work: what its line says of it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CallWork<'a> {
    /// The prompt its place reached is stamped with this work.
    In(&'a WorkId),
    /// The prompt its place reached is in no piece of work, for this reason.
    Outside(OutsideWork),
    /// The path of a call of a subagent's run stopped before a prompt, for
    /// this reason.
    RunStopped(RunStop),
    /// A call of the main run that carries no prompt id, so its work is not
    /// observed; the path that carried none (ADR-101).
    NoPrompt(OutsidePrompt),
}

impl<'a> CallWork<'a> {
    /// The part of `report --by work` this place is summed in.
    pub fn slot(self) -> WorkSlot<'a> {
        match self {
            CallWork::In(work) => WorkSlot::In(work),
            CallWork::Outside(_) | CallWork::RunStopped(_) => WorkSlot::Outside,
            CallWork::NoPrompt(_) => WorkSlot::NoPrompt,
        }
    }
}

/// Why a call that carries a prompt id is in no piece of work.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum OutsideWork {
    /// The stamp of its prompt found no work open and no variable.
    StampedNone,
    /// The sources of the stamp named different work.
    SourcesDisagree,
    /// The hook took the prompt and could not decide its work.
    StampUndecided,
    /// The submission of its prompt was seen, and no readable stamp names it.
    StampMissing,
    /// The submission of its prompt was not seen: no hook ran for it, or what it
    /// wrote cannot be read. Not seen is not "had no work".
    SubmissionNotSeen,
}

impl OutsideWork {
    /// Every reason, in the order they are declared.
    pub const ALL: [OutsideWork; 5] = [
        OutsideWork::StampedNone,
        OutsideWork::SourcesDisagree,
        OutsideWork::StampUndecided,
        OutsideWork::StampMissing,
        OutsideWork::SubmissionNotSeen,
    ];
}

/// A call's key in [`Totals::split_calls`], which [`WorkPlaces::split`] asks
/// for: one part for each piece of work, one for the calls of prompts in no
/// work, and one for the calls that carry no prompt id.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum WorkSlot<'a> {
    /// The call's prompt is stamped with this work.
    In(&'a WorkId),
    /// The prompt the call's place reached is in no piece of work, or its path
    /// reached no prompt.
    Outside,
    /// A call of the main run that carries no prompt id, so its prompt is not
    /// known.
    NoPrompt,
}

/// A piece of work with at least one call in range.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WorkGroup {
    work: WorkId,
    label: Option<WorkLabel>,
    prompts: BTreeSet<PromptRef>,
    open: bool,
    first_call_at: Option<Timestamp>,
}

impl WorkGroup {
    /// The work.
    pub fn work(&self) -> &WorkId {
        &self.work
    }

    /// The word it is shown with, when a start gave one.
    pub fn label(&self) -> Option<&WorkLabel> {
        self.label.as_ref()
    }

    /// The prompts stamped with it that a call in range was placed by
    /// ([`CallPlace::prompt`](crate::domain::place::CallPlace::prompt)).
    pub fn prompts(&self) -> &BTreeSet<PromptRef> {
        &self.prompts
    }

    /// The sessions of those prompts, each once.
    pub fn sessions(&self) -> BTreeSet<&SessionId> {
        self.prompts.iter().map(PromptRef::session).collect()
    }

    /// Whether a scope has it open now.
    pub fn open(&self) -> bool {
        self.open
    }

    /// The earliest time a call of the group carries, or none when no call of it
    /// carries one. It is for order and display only: it places no call.
    pub fn first_call_at(&self) -> Option<Timestamp> {
        self.first_call_at
    }
}

/// A prompt whose stamp is a disagreement, with what its sources named.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DisagreedPrompt {
    prompt: PromptRef,
    named: Disagreement,
}

impl DisagreedPrompt {
    /// The prompt.
    pub fn prompt(&self) -> &PromptRef {
        &self.prompt
    }

    /// What its sources named.
    pub fn named(&self) -> &Disagreement {
        &self.named
    }
}

/// Every call's place on the axis of work, decided once, and the calls it was
/// decided of.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WorkPlaces<'c> {
    /// Each call this was made of, in the order of the calls, with the part it
    /// is summed in, decided once.
    placed: Vec<(&'c Call, WorkSlot<'c>)>,
    groups: Vec<WorkGroup>,
    outside_calls: BTreeMap<OutsideWork, u64>,
    outside_prompts: BTreeMap<OutsideWork, u64>,
    run_stopped_calls: BTreeMap<RunStop, u64>,
    run_stopped_runs: BTreeMap<RunStop, u64>,
    no_prompt: u64,
    disagreements: Vec<DisagreedPrompt>,
    open_work: Vec<(WorkScope, WorkId)>,
    work_without_calls: Vec<WorkId>,
}

impl<'c> WorkPlaces<'c> {
    /// Puts each call of `calls` in the work of the prompt its place reaches,
    /// or outside every piece of work with its reason, or among the calls of a
    /// main run with no prompt id. The result holds `calls`, which
    /// [`WorkPlaces::split`] sums.
    ///
    /// `facts` and `marks` are the ledger's. A stamp is found by the session and
    /// the prompt id the place reached together, so a stamp of another session
    /// is never read for it. The place of each call is the one
    /// [`PlaceFacts::place_of`] says; the marks give only the labels, what is
    /// open and the work with no call.
    pub fn of(calls: &'c Calls, facts: &'c PlaceFacts, marks: &WorkMarks) -> WorkPlaces<'c> {
        let stamps = facts.stamps();
        let open: BTreeSet<&WorkId> = marks.open_now().into_iter().map(|(_, work)| work).collect();
        let mut placed: Vec<(&'c Call, WorkSlot<'c>)> = Vec::new();
        let mut by_work: BTreeMap<WorkId, WorkGroup> = BTreeMap::new();
        let mut outside: BTreeMap<OutsideWork, (u64, BTreeSet<PromptRef>)> = OutsideWork::ALL
            .into_iter()
            .map(|reason| (reason, (0, BTreeSet::new())))
            .collect();
        /// A run is named by its session and its agent id, never by its parent.
        type RunName<'r> = (&'r SessionId, SeenPlace);
        let mut stopped: BTreeMap<RunStop, (u64, BTreeSet<RunName<'c>>)> = RunStop::ALL
            .into_iter()
            .map(|reason| (reason, (0, BTreeSet::new())))
            .collect();
        let mut disagreements: BTreeMap<PromptRef, Disagreement> = BTreeMap::new();
        let mut no_prompt = 0_u64;
        for call in calls.iter() {
            // Where a call is is said in one place, for the lines and the sums.
            let place = facts.place_of(call);
            let work = place.work();
            placed.push((call, work.slot()));
            let reached = place
                .prompt()
                .map(|prompt| PromptRef::new(call.session().clone(), prompt.clone()));
            match work {
                CallWork::In(id) => {
                    let group = by_work.entry(id.clone()).or_insert_with(|| WorkGroup {
                        work: id.clone(),
                        label: marks.label_of(id).cloned(),
                        prompts: BTreeSet::new(),
                        open: open.contains(id),
                        first_call_at: None,
                    });
                    group.prompts.extend(reached);
                    let at = match call.occurred_at() {
                        Measured::Present(time) => Some(*time),
                        Measured::Absent(_) => None,
                    };
                    group.first_call_at = [group.first_call_at, at].into_iter().flatten().min();
                }
                CallWork::Outside(reason) => {
                    let (count, prompts) = outside.entry(reason).or_default();
                    *count = count.saturating_add(1);
                    if let Some(prompt) = reached {
                        // What the sources named is listed beside the count of
                        // its reason.
                        if let Some(Stamped::Disagree(named)) = stamps.of(&prompt) {
                            disagreements
                                .entry(prompt.clone())
                                .or_insert_with(|| named.clone());
                        }
                        prompts.insert(prompt);
                    }
                }
                CallWork::RunStopped(reason) => {
                    let (count, runs) = stopped.entry(reason).or_default();
                    *count = count.saturating_add(1);
                    let run = match call.run() {
                        RunRef::Main => SeenPlace::Main,
                        RunRef::Agent { id, .. } => SeenPlace::Agent(id.clone()),
                    };
                    runs.insert((call.session(), run));
                }
                CallWork::NoPrompt(_) => no_prompt = no_prompt.saturating_add(1),
            }
        }
        let count_of = |set_len: usize| u64::try_from(set_len).unwrap_or(u64::MAX);
        let outside_calls = outside
            .iter()
            .map(|(reason, (count, _))| (*reason, *count))
            .collect();
        let outside_prompts = outside
            .iter()
            .map(|(reason, (_, prompts))| (*reason, count_of(prompts.len())))
            .collect();
        let run_stopped_calls = stopped
            .iter()
            .map(|(reason, (count, _))| (*reason, *count))
            .collect();
        let run_stopped_runs = stopped
            .iter()
            .map(|(reason, (_, runs))| (*reason, count_of(runs.len())))
            .collect();
        let disagreements = disagreements
            .into_iter()
            .map(|(prompt, named)| DisagreedPrompt { prompt, named })
            .collect();

        let mut groups: Vec<WorkGroup> = by_work.into_values().collect();
        groups.sort_by(|a, b| {
            (a.first_call_at.is_none(), a.first_call_at, &a.work).cmp(&(
                b.first_call_at.is_none(),
                b.first_call_at,
                &b.work,
            ))
        });
        let with_calls: BTreeSet<&WorkId> = groups.iter().map(|group| &group.work).collect();
        let work_without_calls = marks
            .declared_work()
            .into_iter()
            .filter(|work| !with_calls.contains(work))
            .cloned()
            .collect();
        let open_work = marks
            .open_now()
            .into_iter()
            .map(|(scope, work)| (scope.clone(), work.clone()))
            .collect();

        WorkPlaces {
            placed,
            groups,
            outside_calls,
            outside_prompts,
            run_stopped_calls,
            run_stopped_runs,
            no_prompt,
            disagreements,
            open_work,
            work_without_calls,
        }
    }

    /// The sums of the calls this was made of, each put in its work, outside
    /// every piece of work, or among the calls with no prompt id (REQ-3).
    ///
    /// This is the one way to split by work: the calls are the ones
    /// [`WorkPlaces::of`] placed, each with the part [`PlaceFacts::place_of`]
    /// said when it was placed (the same place the line of the call writes), so
    /// every call is in one part and the parts add up to the whole in every
    /// figure. No part is looked up again, so none can be missed.
    ///
    /// # Errors
    ///
    /// The errors of [`Totals::split_placed`], for the same calls and the same
    /// pricing.
    pub fn split(&self, pricing: &Pricing<'_>) -> Result<CallSplit<WorkSlot<'_>>, TotalsError> {
        Totals::split_placed(self.placed.iter().copied(), pricing)
    }

    /// The pieces of work with a call in range, ordered by first call time
    /// (groups with no time last), then by id. Time orders; it places nothing.
    pub fn groups(&self) -> impl ExactSizeIterator<Item = &WorkGroup> {
        self.groups.iter()
    }

    /// The calls of prompts in no piece of work, counted per reason; every
    /// reason is present, 0 included.
    pub fn outside_calls(&self) -> &BTreeMap<OutsideWork, u64> {
        &self.outside_calls
    }

    /// The prompts in no piece of work that have a call in range, counted per
    /// reason; every reason is present, 0 included.
    pub fn outside_prompts(&self) -> &BTreeMap<OutsideWork, u64> {
        &self.outside_prompts
    }

    /// The calls whose path reached no prompt, counted per reason; every reason
    /// is present, 0 included. With [`WorkPlaces::outside_calls`] they are the
    /// calls of the part `outside`.
    pub fn run_stopped_calls(&self) -> &BTreeMap<RunStop, u64> {
        &self.run_stopped_calls
    }

    /// The runs (a session and an agent id) of those calls, counted per reason;
    /// every reason is present, 0 included.
    pub fn run_stopped_runs(&self) -> &BTreeMap<RunStop, u64> {
        &self.run_stopped_runs
    }

    /// How many calls of a main run carry no prompt id: their prompt is not
    /// known, so their work is not observed.
    pub fn no_prompt(&self) -> u64 {
        self.no_prompt
    }

    /// The prompts with a call in range whose sources named different work, in
    /// the order of the prompts.
    pub fn disagreements(&self) -> &[DisagreedPrompt] {
        &self.disagreements
    }

    /// The scopes of the whole ledger that have work open now, each with that
    /// work.
    pub fn open_work(&self) -> &[(WorkScope, WorkId)] {
        &self.open_work
    }

    /// The work a start of the whole ledger declared that has no call in range,
    /// in the order of the ids. It is never a group.
    pub fn work_without_calls(&self) -> &[WorkId] {
        &self.work_without_calls
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::domain::call::Received;
    use crate::domain::ids::{AgentId, PromptId, RequestId, ToolCallId};
    use crate::domain::instruction::{Answers, CallInstructions};
    use crate::domain::kind::EventKind;
    use crate::domain::link::sighting::CallKey;
    use crate::domain::observation::Parent;
    use crate::domain::observation::fixtures::FactSpec;
    use crate::domain::place::{InstructionStopWord, StartStop, ToolCallStop};
    use crate::domain::prompt::PromptSubmission;
    use crate::domain::tie::{
        CarriedPrompt, Kept, RunStarts, StartedBy, TiedCall, ToolCallRecords, ToolUseRun,
        TranscriptToolUse,
    };
    use crate::domain::uncounted::Damaged;

    /// The facts of `submissions` and `stamps`, with no record of a run.
    fn stamp_facts(submissions: Submissions, stamps: Stamps) -> PlaceFacts {
        PlaceFacts::new(
            submissions,
            stamps,
            ToolCallRecords::default(),
            RunStarts::default(),
            CallInstructions::default(),
            Damaged::default(),
        )
    }

    fn session(text: &str) -> SessionId {
        SessionId::try_from(text).expect("valid session id")
    }

    fn work(text: &str) -> WorkId {
        WorkId::try_from(text).expect("valid work id")
    }

    fn label(text: &str) -> WorkLabel {
        WorkLabel::try_from(text).expect("valid label")
    }

    /// A stamp of the work `id`, named by `from`.
    fn stamped_with(id: &str, from: &[StampSource]) -> Stamped {
        Stamped::work(work(id), from.iter().copied().collect()).expect("a source")
    }

    fn named(session_text: &str, prompt_text: &str) -> PromptRef {
        PromptRef::new(
            session(session_text),
            PromptId::try_from(prompt_text).expect("valid prompt id"),
        )
    }

    fn worktree(byte: u8) -> WorktreeRef {
        WorktreeRef::from_sha256(&[byte; 32])
    }

    fn at(nanos: i64) -> Timestamp {
        Timestamp::from_unix_nanos(nanos)
    }

    /// Keeps `asked` in `scope` after what `marks` holds, under a key made from
    /// how many marks there are, and gives the marks with it.
    fn mark(marks: &WorkMarks, scope: &WorkScope, asked: WorkAsked) -> WorkMarks {
        let checked = CheckedMark::of(asked, scope.clone(), None, at(1), marks).expect("accepted");
        let mut kept: Vec<KeptWorkMark> = marks.chains.values().flatten().cloned().collect();
        let number = u8::try_from(kept.len()).expect("few marks") + 1;
        kept.push(KeptWorkMark::new(
            WorkMarkKey::from_sha256(&[number; 32]),
            checked.mark().clone(),
        ));
        WorkMarks::new(kept).expect("one chain")
    }

    fn start(id: &str) -> WorkAsked {
        WorkAsked::Start {
            work: work(id),
            label: None,
        }
    }

    fn calls_of(specs: &[FactSpec]) -> Calls {
        let stored = specs
            .iter()
            .zip(1u128..)
            .map(|(spec, n)| Received::new(spec.observation(n), |_| EventKind::NotStated));
        Calls::from_evidence(stored, Vec::new()).expect("no duplicate key")
    }

    #[test]
    fn a_start_opens_work_a_stop_closes_it_and_a_continue_reopens_the_stopped_one() {
        let scope = WorkScope::Worktree(worktree(1));
        let marks = WorkMarks::default();
        assert_eq!(marks.open(&scope), None);
        let marks = mark(&marks, &scope, start("issue-1"));
        assert_eq!(marks.open(&scope), Some(&work("issue-1")));
        let marks = mark(&marks, &scope, WorkAsked::Stop);
        assert_eq!(marks.open(&scope), None);
        assert_eq!(marks.last_stopped(&scope), Some(&work("issue-1")));
        let marks = mark(&marks, &scope, WorkAsked::Continue(None));
        assert_eq!(marks.open(&scope), Some(&work("issue-1")));
        assert_eq!(marks.last_stopped(&scope), None);
    }

    #[test]
    fn a_start_closes_the_work_that_was_open_and_one_of_the_open_work_closes_nothing() {
        let scope = WorkScope::Session(session("s1"));
        let marks = mark(&WorkMarks::default(), &scope, start("a"));
        let second =
            CheckedMark::of(start("b"), scope.clone(), None, at(2), &marks).expect("accepted");
        assert_eq!(second.closed(), Some(&work("a")));
        let again =
            CheckedMark::of(start("a"), scope.clone(), None, at(2), &marks).expect("accepted");
        assert_eq!(again.closed(), None);
        let stop = CheckedMark::of(WorkAsked::Stop, scope, None, at(2), &marks).expect("accepted");
        assert_eq!(stop.closed(), Some(&work("a")));
    }

    #[test]
    fn a_mark_the_scope_cannot_take_is_refused() {
        let scope = WorkScope::Session(session("s1"));
        let none = WorkMarks::default();
        let refused = |asked, marks: &WorkMarks| {
            CheckedMark::of(asked, scope.clone(), None, at(1), marks).expect_err("refused")
        };
        assert_eq!(refused(WorkAsked::Stop, &none), WorkRefused::NothingOpen);
        assert_eq!(
            refused(WorkAsked::Continue(None), &none),
            WorkRefused::NothingStopped
        );
        assert_eq!(
            refused(WorkAsked::Continue(Some(work("x"))), &none),
            WorkRefused::UnknownWork(work("x"))
        );
        let labelled = mark(
            &none,
            &scope,
            WorkAsked::Start {
                work: work("a"),
                label: Some(label("fix")),
            },
        );
        assert_eq!(
            refused(
                WorkAsked::Start {
                    work: work("a"),
                    label: Some(label("docs")),
                },
                &labelled
            ),
            WorkRefused::LabelDiffers {
                work: work("a"),
                kept: label("fix"),
                wanted: label("docs"),
            }
        );
        // The same label, or none, is the same work.
        assert!(CheckedMark::of(start("a"), scope.clone(), None, at(1), &labelled).is_ok());
    }

    #[test]
    fn a_continue_names_work_another_scope_started() {
        let tree = WorkScope::Worktree(worktree(1));
        let marks = mark(&WorkMarks::default(), &tree, start("a"));
        let other = WorkScope::Session(session("s2"));
        let marks = mark(&marks, &other, WorkAsked::Continue(Some(work("a"))));
        assert_eq!(marks.open(&other), Some(&work("a")));
    }

    #[test]
    fn two_marks_after_the_same_one_are_not_a_chain() {
        let scope = WorkScope::Session(session("s1"));
        let first = WorkMark::new(scope.clone(), None, WorkSays::Stop, at(1), None);
        let kept = vec![
            KeptWorkMark::new(WorkMarkKey::from_sha256(&[1; 32]), first.clone()),
            KeptWorkMark::new(WorkMarkKey::from_sha256(&[2; 32]), first),
        ];
        let broken = WorkMarks::new(kept).expect_err("a branch");
        assert_eq!(broken.breakage(), Breakage::Branch);
        assert_eq!(broken.keys().len(), 2);
    }

    #[test]
    fn a_mark_found_under_the_name_is_the_same_only_when_it_says_the_same() {
        let scope = WorkScope::Session(session("s1"));
        let none = WorkMarks::default();
        let wanted = CheckedMark::of(start("a"), scope.clone(), None, at(1), &none).expect("ok");
        let same = KeptWorkMark::new(
            WorkMarkKey::from_sha256(&[1; 32]),
            WorkMark::new(
                scope.clone(),
                None,
                WorkSays::Start {
                    work: work("a"),
                    label: None,
                },
                at(9),
                Some(session("s9")),
            ),
        );
        assert_eq!(wanted.against(&same), Ok(()));
        let other = KeptWorkMark::new(
            WorkMarkKey::from_sha256(&[1; 32]),
            WorkMark::new(scope, None, WorkSays::Stop, at(1), None),
        );
        assert_eq!(wanted.against(&other), Err(WorkRefused::RecordedAtOnce));
    }

    #[test]
    fn a_stamp_takes_the_one_work_its_sources_name() {
        let s1 = session("s1");
        let tree = worktree(1);
        let none = WorkMarks::default();
        assert_eq!(
            Stamped::decide(&s1, WorktreeSeen::In(tree), &VariableSeen::NotSet, &none),
            Stamped::NoWork
        );
        let marks = mark(&none, &WorkScope::Worktree(tree), start("a"));
        assert_eq!(
            Stamped::decide(&s1, WorktreeSeen::In(tree), &VariableSeen::NotSet, &marks),
            stamped_with("a", &[StampSource::WorktreeScope])
        );
        // Another worktree, or none, has nothing open.
        assert_eq!(
            Stamped::decide(
                &s1,
                WorktreeSeen::In(worktree(2)),
                &VariableSeen::NotSet,
                &marks
            ),
            Stamped::NoWork
        );
        assert_eq!(
            Stamped::decide(&s1, WorktreeSeen::Outside, &VariableSeen::NotSet, &marks),
            Stamped::NoWork
        );
        // Two sources that name the same work agree.
        let both = mark(&marks, &WorkScope::Session(s1.clone()), start("a"));
        assert_eq!(
            Stamped::decide(
                &s1,
                WorktreeSeen::In(tree),
                &VariableSeen::Work(work("a")),
                &both
            ),
            stamped_with("a", &StampSource::ALL)
        );
    }

    #[test]
    fn sources_that_name_different_work_disagree_and_none_is_ranked_first() {
        let s1 = session("s1");
        let tree = worktree(1);
        let marks = mark(
            &WorkMarks::default(),
            &WorkScope::Worktree(tree),
            start("a"),
        );
        let marks = mark(&marks, &WorkScope::Session(s1.clone()), start("b"));
        let stamped = Stamped::decide(&s1, WorktreeSeen::In(tree), &VariableSeen::NotSet, &marks);
        let Stamped::Disagree(named) = stamped else {
            panic!("expected a disagreement, got {stamped:?}");
        };
        assert_eq!(
            named.named(),
            &BTreeMap::from([
                (work("a"), BTreeSet::from([StampSource::WorktreeScope])),
                (work("b"), BTreeSet::from([StampSource::SessionScope])),
            ])
        );
    }

    #[test]
    fn what_cannot_be_read_leaves_the_stamp_undecided() {
        let s1 = session("s1");
        let none = WorkMarks::default();
        assert_eq!(
            Stamped::decide(&s1, WorktreeSeen::NotRead, &VariableSeen::NotSet, &none),
            Stamped::Undecided(Undecided::WorktreeNotRead)
        );
        assert_eq!(
            Stamped::decide(&s1, WorktreeSeen::Outside, &VariableSeen::NotAnId, &none),
            Stamped::Undecided(Undecided::VariableNotRead)
        );
    }

    #[test]
    fn a_stored_stamp_with_no_source_or_a_disagreement_of_one_is_refused() {
        assert_eq!(
            Stamped::work(work("a"), BTreeSet::new()),
            Err(StampError::NoSource)
        );
        let one = BTreeMap::from([(work("a"), BTreeSet::from([StampSource::Variable]))]);
        assert_eq!(Disagreement::new(one), Err(StampError::NoDisagreement));
        let empty = BTreeMap::from([
            (work("a"), BTreeSet::from([StampSource::Variable])),
            (work("b"), BTreeSet::new()),
        ]);
        assert_eq!(Disagreement::new(empty), Err(StampError::NoSource));
    }

    #[test]
    fn two_stamps_of_one_prompt_differ_when_they_name_different_work() {
        let first = PromptStamp::new(named("s1", "p1"), Stamped::NoWork);
        assert_eq!(first.compare(&first.clone()), Comparison::Same);
        let other = PromptStamp::new(
            named("s1", "p1"),
            Stamped::Undecided(Undecided::MarksNotRead),
        );
        assert!(matches!(first.compare(&other), Comparison::Differs(_)));
    }

    #[test]
    fn every_call_is_in_its_work_outside_with_a_reason_or_without_a_prompt() {
        let calls = calls_of(&[
            FactSpec::event("r1").session("s1").prompt("p1"),
            FactSpec::event("r2").session("s1").prompt("p1"),
            FactSpec::event("r3").session("s2").prompt("p1"),
            FactSpec::event("r4").session("s1").prompt("p2"),
            FactSpec::event("r5").session("s1").prompt("p3"),
            FactSpec::event("r6").session("s1").prompt("p4"),
            FactSpec::event("r7").session("s1").prompt("p5"),
            FactSpec::event("r8").session("s1").prompt("p6"),
            FactSpec::event("r9").session("s1").no_prompt(),
        ]);
        let tree = WorkScope::Worktree(worktree(1));
        let marks = mark(
            &WorkMarks::default(),
            &tree,
            WorkAsked::Start {
                work: work("issue-1"),
                label: Some(label("fix")),
            },
        );
        let marks = mark(&marks, &WorkScope::Session(session("s9")), start("idle"));
        let in_work = |prompt: PromptRef| {
            PromptStamp::new(
                prompt,
                stamped_with("issue-1", &[StampSource::WorktreeScope]),
            )
        };
        let disagree = Disagreement::new(BTreeMap::from([
            (work("a"), BTreeSet::from([StampSource::Variable])),
            (work("b"), BTreeSet::from([StampSource::SessionScope])),
        ]))
        .expect("two pieces of work");
        let stamps = Stamps::new([
            in_work(named("s1", "p1")),
            // The same prompt id in another session is another prompt.
            in_work(named("s2", "p1")),
            PromptStamp::new(named("s1", "p2"), Stamped::NoWork),
            PromptStamp::new(named("s1", "p3"), Stamped::Disagree(disagree.clone())),
            PromptStamp::new(
                named("s1", "p4"),
                Stamped::Undecided(Undecided::MarksNotRead),
            ),
        ]);
        let submissions = Submissions::new([PromptSubmission::new(named("s1", "p5"))]);
        let facts = stamp_facts(submissions, stamps);

        let places = WorkPlaces::of(&calls, &facts, &marks);

        let groups: Vec<&WorkGroup> = places.groups().collect();
        assert_eq!(groups.len(), 1);
        let group = groups.first().expect("one group");
        assert_eq!(group.work(), &work("issue-1"));
        assert_eq!(group.label(), Some(&label("fix")));
        assert_eq!(group.prompts().len(), 2);
        assert_eq!(group.sessions().len(), 2);
        assert!(group.open());
        assert_eq!(
            places.outside_calls(),
            &BTreeMap::from([
                (OutsideWork::StampedNone, 1),
                (OutsideWork::SourcesDisagree, 1),
                (OutsideWork::StampUndecided, 1),
                (OutsideWork::StampMissing, 1),
                (OutsideWork::SubmissionNotSeen, 1),
            ])
        );
        assert_eq!(places.outside_prompts(), places.outside_calls());
        assert_eq!(places.no_prompt(), 1);
        assert_eq!(places.disagreements().len(), 1);
        assert_eq!(
            places.disagreements().first().map(DisagreedPrompt::named),
            Some(&disagree)
        );
        assert_eq!(places.work_without_calls(), &[work("idle")]);
        assert_eq!(places.open_work().len(), 2);

        // The parts add up to the whole.
        let split = places.split(&Pricing::NoTable).expect("summed");
        let in_group = split.part(WorkSlot::In(group.work())).totals().calls();
        let outside = split.part(WorkSlot::Outside).totals().calls();
        let unknown = split.part(WorkSlot::NoPrompt).totals().calls();
        assert_eq!((in_group, outside, unknown), (3, 5, 1));
        assert_eq!(split.all().totals().calls(), 9);

        // Each part is the calls whose own place says it: the sums and the
        // lines are made from one decision.
        let mut recounted: BTreeMap<WorkSlot<'_>, u64> = BTreeMap::new();
        for call in calls.iter() {
            let count = recounted
                .entry(facts.place_of(call).work().slot())
                .or_insert(0);
            *count = count.saturating_add(1);
        }
        for (slot, count) in &recounted {
            assert_eq!(split.part(*slot).totals().calls(), *count);
        }
        assert_eq!(
            recounted,
            BTreeMap::from([
                (WorkSlot::In(group.work()), 3),
                (WorkSlot::Outside, 5),
                (WorkSlot::NoPrompt, 1),
            ])
        );
    }

    #[test]
    fn a_call_with_no_prompt_id_says_the_path_that_carried_none() {
        let calls = calls_of(&[
            FactSpec::event("r1").no_prompt(),
            FactSpec::transcript("m2", "r2").no_prompt(),
            FactSpec::event("r3").no_prompt(),
            FactSpec::transcript("m3", "r3").no_prompt(),
        ]);
        let facts = stamp_facts(Submissions::new([]), Stamps::default());
        let place_of = |request: &str| {
            calls
                .iter()
                .find(|call| call.request_id().as_str() == request)
                .map(|call| facts.place_of(call).work())
        };
        assert_eq!(
            place_of("r1"),
            Some(CallWork::NoPrompt(OutsidePrompt::EventCarriedNone))
        );
        assert_eq!(
            place_of("r2"),
            Some(CallWork::NoPrompt(OutsidePrompt::TranscriptCarriedNone))
        );
        assert_eq!(
            place_of("r3"),
            Some(CallWork::NoPrompt(
                OutsidePrompt::EventCarriedNoneTranscriptNotRead
            ))
        );
    }

    /// R1 and R9: with subagents' calls, the parts add up to the whole, each
    /// part is the calls whose own place says it, and the calls outside are
    /// those of the prompt reasons and of the run reasons together.
    #[test]
    fn the_sums_by_work_and_the_places_of_the_calls_agree_with_subagents() {
        let in_run = |id: &str| RunRef::Agent {
            id: AgentId::try_from(id).expect("valid"),
            parent: Parent::Main,
        };
        let calls = calls_of(&[
            FactSpec::event("r1").prompt("p1"),
            FactSpec::event("r2").prompt("p2"),
            // Answers its opening: the work of T's prompt, p1, whatever it carries.
            FactSpec::event("r3").prompt("p2").run(in_run("a")),
            // Answers a message from another run.
            FactSpec::event("r4").prompt("p1").run(in_run("a")),
            // A run with no record at all: two calls, one run.
            FactSpec::event("r5").prompt("p1").run(in_run("c")),
            FactSpec::event("r6").prompt("p1").run(in_run("c")),
            FactSpec::event("r7").no_prompt(),
            FactSpec::event("r8").prompt("p3"),
            // Carries no prompt id, and answers its opening.
            FactSpec::event("r9").no_prompt().run(in_run("a")),
        ]);
        let stamps = Stamps::new([
            PromptStamp::new(
                named("s1", "p1"),
                stamped_with("A", &[StampSource::Variable]),
            ),
            PromptStamp::new(
                named("s1", "p2"),
                stamped_with("B", &[StampSource::Variable]),
            ),
        ]);
        let a = AgentId::try_from("a").expect("valid");
        let t = ToolCallId::try_from("T").expect("valid");
        let answer = |request: &str, answers: Answers| {
            (
                (
                    session("s1"),
                    a.clone(),
                    RequestId::try_from(request).expect("valid"),
                ),
                answers,
            )
        };
        let used = TranscriptToolUse::new(
            CallKey::new(session("s1"), t.clone()),
            TiedCall::SubagentStart,
            ToolUseRun::Main {
                prompt: CarriedPrompt::Carried(PromptId::try_from("p1").expect("valid")),
            },
        );
        let facts = PlaceFacts::new(
            Submissions::new([]),
            stamps,
            ToolCallRecords::new([], [], [used], []),
            RunStarts::new(Kept::new(
                [(
                    (session("s1"), a.clone()),
                    StartedBy::ToolCall {
                        tool_call: t,
                        parent: Parent::Main,
                    },
                )],
                [],
            )),
            CallInstructions::new(Kept::new(
                [
                    answer("r3", Answers::Opening),
                    answer(
                        "r4",
                        Answers::OtherRun(AgentId::try_from("b").expect("valid")),
                    ),
                    answer("r9", Answers::Opening),
                ],
                [],
            )),
            Damaged::default(),
        );

        let places = WorkPlaces::of(&calls, &facts, &WorkMarks::default());
        let split = places.split(&Pricing::NoTable).expect("summed");

        let groups: Vec<(&WorkId, usize)> = places
            .groups()
            .map(|group| (group.work(), group.prompts().len()))
            .collect();
        assert_eq!(groups.len(), 2);
        assert!(groups.contains(&(&work("A"), 1)));
        assert!(groups.contains(&(&work("B"), 1)));
        assert_eq!(split.part(WorkSlot::In(&work("A"))).totals().calls(), 3);
        assert_eq!(split.part(WorkSlot::In(&work("B"))).totals().calls(), 1);
        assert_eq!(places.no_prompt(), 1);
        assert_eq!(split.part(WorkSlot::NoPrompt).totals().calls(), 1);

        let stopped = places.run_stopped_calls();
        assert_eq!(stopped.len(), RunStop::ALL.len());
        assert_eq!(stopped.get(&RunStop::Start(StartStop::NotSeen)), Some(&2));
        assert_eq!(
            places
                .run_stopped_runs()
                .get(&RunStop::Start(StartStop::NotSeen)),
            Some(&1)
        );
        assert_eq!(
            stopped.get(&RunStop::Instruction(InstructionStopWord::FromRun)),
            Some(&1)
        );
        assert_eq!(
            stopped.get(&RunStop::ToolCall(ToolCallStop::NotSeen)),
            Some(&0)
        );
        assert_eq!(
            places.outside_calls().get(&OutsideWork::SubmissionNotSeen),
            Some(&1)
        );
        let outside = split.part(WorkSlot::Outside).totals().calls();
        assert_eq!(outside, 4);
        assert_eq!(
            places.outside_calls().values().sum::<u64>() + stopped.values().sum::<u64>(),
            outside
        );
        assert_eq!(split.all().totals().calls(), 9);

        let mut recounted: BTreeMap<WorkSlot<'_>, u64> = BTreeMap::new();
        for call in calls.iter() {
            let count = recounted
                .entry(facts.place_of(call).work().slot())
                .or_insert(0);
            *count = count.saturating_add(1);
        }
        for (slot, count) in &recounted {
            assert_eq!(split.part(*slot).totals().calls(), *count);
        }
    }

    #[test]
    fn work_with_no_stamped_call_is_no_group() {
        let calls = calls_of(&[FactSpec::event("r1").session("s1").prompt("p1")]);
        let marks = mark(
            &WorkMarks::default(),
            &WorkScope::Session(session("s1")),
            start("a"),
        );
        let facts = stamp_facts(Submissions::new([]), Stamps::default());
        let places = WorkPlaces::of(&calls, &facts, &marks);
        assert_eq!(places.groups().len(), 0);
        assert_eq!(places.work_without_calls(), &[work("a")]);
        assert_eq!(
            places.outside_calls().get(&OutsideWork::SubmissionNotSeen),
            Some(&1)
        );
    }
}
