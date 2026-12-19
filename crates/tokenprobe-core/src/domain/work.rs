//! Pieces of work: what a person or an agent names with an id, the marks that
//! start, continue and stop one, the stamp a prompt takes when it is submitted,
//! and the place of every call on the axis of work (REQ-40; ADR-106).
//!
//! ```text
//! tokenprobe work start|continue|stop          a prompt is submitted (the hook)
//! or one of tokenprobe's tools (ADR-112)         Stamped::decide(session, worktree,
//!   CheckedMark::of(asked, scope, by, .., marks)   variable, marks)
//!     Err(WorkRefused): nothing is written         -> Work | NoWork | Disagree
//!     Ok: the next mark of the scope's chain        | Undecided
//!   against(kept): a tool's mark also compares     PromptStamp(prompt, stamped)
//!     the tool call that wrote `kept`
//! WorkMarks::new(kept*)   one chain per scope
//!   open(scope)           the work a scope has open now
//!   made_by_call(call)    the mark a tool call made
//!
//! PlaceFacts::place_of_prompt(prompt) (domain::place)  where a prompt stands:
//!   its stamp and the marks of tools that reach it -> PromptWork: In { work,
//!   by: Stamp | ToolMark } | Outside(reason)
//!
//! PlaceFacts::place_of(call) (domain::place)  the one place a call is placed
//!                         -> CallWork: In { work, by: Stamp | ToolMark | Placement(basis) }
//!                            | Outside(reason) | RunStopped(reason) | NoPrompt(path)
//!                            | PlacedNone(basis) | PlacementBroken(subject kind)
//!                                                  the line of each call
//!   PlacedBy::tie         Record | Estimate (only a placement of basis estimate)
//!
//! Calls, PlaceFacts, DeclaredWork, WorkMarks ──> WorkPlaces::of
//!   split(..)             CallWork::slot: In { work, by } | Outside | NoPrompt
//!   groups()              each piece of work with a call
//!   outside_calls()       the calls of prompts in no work, per reason
//!   run_stopped_calls()   the calls whose route reached no prompt, per reason
//!   placed_none_*()       the calls a placement put in no work, per basis
//!   placement_broken_*()  the calls whose placements are not one chain, per subject kind
//!   no_prompt()           the calls placed as calls of a main run that carry no prompt id
//!   disagreements(), held_back()  what was named for the prompts the calls
//!                         outside reached, read from place_of_prompt
//!   tool_marks_unplaced() the marks of tools whose route reached no prompt
//!   open_work(), work_without_calls()
//!
//! tokenprobe work say ID done|dropped  (ADR-111)
//!   CheckedStatement::of(work, says, .., DeclaredWork, WorkStatements)
//!     UnknownWork | ChainBroken: nothing is written
//!     the last statement says the same ─> Already: nothing is written
//!     else New: the next statement of the work's chain
//! WorkStatements::new(kept*, unread)  one chain per piece of work
//!   of(work)   Chain | Broken     last(work)   none when broken
//! ```
//!
//! A piece of work is received, never worked out: a mark says that work is open
//! in a scope, and the stamp of a prompt, made when the prompt is submitted,
//! says which work the prompt is in. A mark one of tokenprobe's tools makes
//! carries its tool call, and also names the work of the prompt that call's
//! route reaches, as a whole, beside the stamp (ADR-112). A call reaches its
//! work by ids alone: the prompt its place reaches ([`PlaceFacts::place_of`])
//! is placed by its stamp and the marks of tools that reach it, unless a work
//! placement received afterwards holds for the call or for that prompt
//! ([`crate::domain::placement`]). No time is compared anywhere in this
//! module; the times it holds are data.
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
//! - A stamp is never changed: what the stamp says is the work open when a
//!   prompt was submitted, whatever was marked later. A mark of a tool reaches
//!   the prompt beside the stamp, never by changing it.
//! - A call is in the piece of work its place names: the last work placement
//!   of the call, else the last work placement of the prompt its route
//!   reaches, else the place of that prompt by its stamp and the marks of
//!   tokenprobe's tools that reach it: its own prompt for a call of the
//!   main run, the prompt of the instruction it answers for a call of a
//!   subagent's run ([`PlaceFacts::place_of`]). Every other call is outside
//!   every piece of work, with its reason, or is a call of a main run with no
//!   prompt id: never placed by its time, its session or its neighbours, and
//!   never left out of the sums.
//! - Which basis puts a call in the part `estimate` of a group is
//!   [`PlacedBy::tie`] alone: a placement of basis estimate. Every other call
//!   of a group is in the part `record`.
//! - A piece of work is a group only when it has a call in range. Work a start
//!   or a work declaration made known with no call is named in
//!   [`WorkPlaces::work_without_calls`], never a group of nothing.
//! - The prompts of the parts are not added up: the calls of one prompt can be
//!   placed apart by the placements of the calls, so one prompt can be among
//!   the prompts of several groups and of the part outside. A call whose route
//!   reaches no prompt adds no prompt; outside, it is counted by its run.
//! - Whether a work statement is accepted is [`CheckedStatement::of`] alone: it
//!   names work a start or a declaration made known ([`DeclaredWork`], the set
//!   a work placement is checked against), and follows the last statement of
//!   the work's chain. A statement that is refused, or that says what the last
//!   one says, is never written. A statement is read by no part of a call and
//!   no definition.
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
//! - [`StatementRefused`]: a work statement is not accepted; each variant's
//!   message says what to do.

use std::collections::{BTreeMap, BTreeSet};
use std::fmt;

use super::call::{Call, Calls};
use super::compare::Comparison;
use super::hex::{from_lower_hex, lower_hex};
use super::ids::{SessionId, id_newtype};
use super::label::Breakage;
use super::link::sighting::CallKey;
use super::measured::Measured;
use super::observation::{RunRef, SeenPlace};
use super::place::{NamedWork, PlaceFacts, RunStop};
use super::placement::{Basis, ChainBreakage, DeclaredWork, PathSubject, WorkDeclarations};
use super::price::Pricing;
use super::prompt::{OutsidePrompt, PromptRef};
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

/// Who wrote a work mark or a work statement (ADR-112).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum MadeBy {
    /// A `work` command, with the session the agent's environment named: data.
    Command {
        /// The session the environment named, none when it named none.
        made_in: Option<SessionId>,
    },
    /// One of tokenprobe's tools: the tool call that made it and the run it
    /// was made in, as the call's tie says.
    Tool {
        /// The session and the id of the tool call.
        call: CallKey,
        /// The run the tool call was made in.
        run: SeenPlace,
    },
}

impl MadeBy {
    /// The session it was made in: the environment's for a command, the tool
    /// call's for a tool. Data, read by no placement.
    pub fn made_in(&self) -> Option<&SessionId> {
        match self {
            MadeBy::Command { made_in } => made_in.as_ref(),
            MadeBy::Tool { call, .. } => Some(call.session()),
        }
    }

    /// The tool call, for a tool; none for a command.
    pub fn tool_call(&self) -> Option<&CallKey> {
        match self {
            MadeBy::Command { .. } => None,
            MadeBy::Tool { call, .. } => Some(call),
        }
    }

    /// Whether both were made by one of tokenprobe's tools, through the same
    /// tool call (its session and id) and in the same run. A command is never
    /// the same tool call, as itself or as another command.
    pub fn same_tool_call(&self, other: &MadeBy) -> bool {
        match (self, other) {
            (
                MadeBy::Tool { call, run },
                MadeBy::Tool {
                    call: other_call,
                    run: other_run,
                },
            ) => call == other_call && run == other_run,
            (MadeBy::Command { .. }, _) | (_, MadeBy::Command { .. }) => false,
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
    by: MadeBy,
}

impl WorkMark {
    /// A mark as a store reads it back. A mark a command or a tool makes is
    /// made by [`CheckedMark::of`].
    pub fn new(
        scope: WorkScope,
        after: Option<WorkMarkKey>,
        says: WorkSays,
        made_at: Timestamp,
        by: MadeBy,
    ) -> Self {
        Self {
            scope,
            after,
            says,
            made_at,
            by,
        }
    }

    /// Who wrote it: a command, or one of tokenprobe's tools through a tool
    /// call.
    pub fn by(&self) -> &MadeBy {
        &self.by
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

    /// The session it was made in: the one the agent's environment named for a
    /// command, the tool call's for a tool. Data, read by no placement.
    pub fn made_in(&self) -> Option<&SessionId> {
        self.by.made_in()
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

    /// The marks of every scope that name `work`, with their scope, in the
    /// order of the scopes and of each chain: each start and continue that
    /// opens it, and each stop whose mark before it in the chain opened it
    /// (the stop that closed it). The one reading of which marks are a piece of
    /// work's (ADR-111).
    pub fn marks_of(&self, work: &WorkId) -> Vec<(&WorkScope, &KeptWorkMark)> {
        let mut named = Vec::new();
        for (scope, chain) in &self.chains {
            let mut open: Option<&WorkId> = None;
            for kept in chain {
                let names = match kept.mark.says.opens() {
                    Some(opened) => opened == work,
                    None => open == Some(work),
                };
                if names {
                    named.push((scope, kept));
                }
                open = kept.mark.says.opens();
            }
        }
        named
    }

    /// The mark the tool call `call` made, if one is kept in a chain: a tool
    /// call makes one mark at most (ADR-112).
    pub fn made_by_call(&self, call: &CallKey) -> Option<&KeptWorkMark> {
        self.chains
            .values()
            .flatten()
            .find(|kept| kept.mark.by.tool_call() == Some(call))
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
    /// A declaration of work a start or a declaration made known with another
    /// label, or with none where it has one (or one where it has none).
    #[error(
        "the work {} is declared with the label {}, not {}; declare it with the label it has",
        .work.as_str(),
        .kept.as_ref().map_or("(none)", WorkLabel::as_str),
        .wanted.as_ref().map_or("(none)", WorkLabel::as_str)
    )]
    DeclarationLabelDiffers {
        /// The work.
        work: WorkId,
        /// The label it has.
        kept: Option<WorkLabel>,
        /// The label the declaration gave.
        wanted: Option<WorkLabel>,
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
    /// nothing but the chain. The label a start gives is checked against the
    /// one a start or a declaration gave ([`DeclaredWork::label_of`]); whether a
    /// continue may name the work is read from the starts alone
    /// ([`WorkMarks::declared`]).
    ///
    /// # Errors
    ///
    /// [`WorkRefused`], each variant as its doc says.
    pub fn of(
        asked: WorkAsked,
        scope: WorkScope,
        by: MadeBy,
        made_at: Timestamp,
        marks: &WorkMarks,
        declarations: &WorkDeclarations,
    ) -> Result<CheckedMark, WorkRefused> {
        let open = marks.open(&scope).cloned();
        let declared = DeclaredWork::of(marks, declarations);
        let says = match asked {
            WorkAsked::Start { work, label } => {
                if let (Some(wanted), Some(kept)) = (&label, declared.label_of(&work))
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
            mark: WorkMark::new(scope, after, says, made_at, by),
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
    /// mark: it says the same, and, when this mark is one a tool makes, it was
    /// made by the same tool call ([`MadeBy::same_tool_call`]). A command's mark
    /// compares what it says alone, whoever wrote `kept`: it places no prompt
    /// it was made in (ADR-94). The time is data and is not compared.
    ///
    /// A tool's mark places the prompt its tool call reaches (ADR-112), so a
    /// mark another writer kept under its name would leave the tool call with
    /// no mark of its own: it is refused, and the agent calls the tool again.
    ///
    /// # Errors
    ///
    /// [`WorkRefused::RecordedAtOnce`]: it says something else, or this mark
    /// is a tool's and another writer (another tool call or a command) wrote
    /// `kept`.
    pub fn against(&self, kept: &KeptWorkMark) -> Result<(), WorkRefused> {
        if kept.mark.says != self.mark.says {
            return Err(WorkRefused::RecordedAtOnce);
        }
        match &self.mark.by {
            MadeBy::Command { .. } => Ok(()),
            MadeBy::Tool { .. } if self.mark.by.same_tool_call(&kept.mark.by) => Ok(()),
            MadeBy::Tool { .. } => Err(WorkRefused::RecordedAtOnce),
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

    /// The prompts a readable stamp names, in the order of their names.
    pub fn prompts(&self) -> impl Iterator<Item = &PromptRef> {
        self.0.keys()
    }
}

/// Where a prompt stands on the axis of work by its stamp and the marks of
/// tokenprobe's tools that reach it, without the work placements: the place
/// without placements. Decided by [`PlaceFacts::place_of_prompt`] alone.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PromptWork<'a> {
    /// In this work, named by `by`.
    In {
        /// The work.
        work: &'a WorkId,
        /// What named it.
        by: BaseBy,
    },
    /// It is in no piece of work, for this reason.
    Outside(OutsideWork),
}

/// What named the work of a prompt that is in one, below the placements.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum BaseBy {
    /// Its stamp alone.
    Stamp,
    /// A mark of one of tokenprobe's tools that reaches it; the stamp named the
    /// same work or none (ADR-112).
    ToolMark,
}

impl<'a> PromptWork<'a> {
    /// The place of a call whose route reached a prompt that stands here, with
    /// no placement over it: in the prompt's work, placed by what named it, or
    /// outside with the prompt's reason.
    pub fn as_call_work(self) -> CallWork<'a> {
        match self {
            PromptWork::In { work, by } => CallWork::In {
                work,
                by: match by {
                    BaseBy::Stamp => PlacedBy::Stamp,
                    BaseBy::ToolMark => PlacedBy::ToolMark,
                },
            },
            PromptWork::Outside(reason) => CallWork::Outside(reason),
        }
    }
}

/// Where one call stands on the axis of work: what its line says of it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CallWork<'a> {
    /// In this piece of work, placed by `by`: the stamp of the prompt its
    /// route reached, a mark of one of tokenprobe's tools that reaches that
    /// prompt, or a work placement.
    In {
        /// The work.
        work: &'a WorkId,
        /// What put the call there.
        by: PlacedBy,
    },
    /// The prompt its place reached is in no piece of work, for this reason.
    Outside(OutsideWork),
    /// The path of a call of a subagent's run stopped before a prompt, for
    /// this reason.
    RunStopped(RunStop),
    /// A call of the main run that carries no prompt id, so its work is not
    /// observed; the path that carried none (ADR-101).
    NoPrompt(OutsidePrompt),
    /// A work placement of this basis put the call, or the prompt its route
    /// reached, in no piece of work.
    PlacedNone(Basis),
    /// The work placements that would decide the place, those of a subject of
    /// this kind, are not one chain, so the place is not known: outside, by
    /// name (ADR-108: nothing stops for it).
    PlacementBroken(PathSubject),
}

impl<'a> CallWork<'a> {
    /// The part of `report --by work` this place is summed in.
    pub fn slot(self) -> WorkSlot<'a> {
        match self {
            CallWork::In { work, by } => WorkSlot::In { work, by },
            CallWork::Outside(_)
            | CallWork::RunStopped(_)
            | CallWork::PlacedNone(_)
            | CallWork::PlacementBroken(_) => WorkSlot::Outside,
            CallWork::NoPrompt(_) => WorkSlot::NoPrompt,
        }
    }
}

/// What put a call in a piece of work.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum PlacedBy {
    /// The stamp of the prompt its route reached, alone (ADR-106, ADR-109).
    Stamp,
    /// A mark of one of tokenprobe's tools that reaches the prompt its route
    /// reached; the stamp named the same work or none (ADR-112).
    ToolMark,
    /// A work placement of this basis, of the call or of that prompt.
    Placement(Basis),
}

impl PlacedBy {
    /// The part of a group the call is summed in: `estimate` exactly when a
    /// placement of basis estimate put it there, `record` otherwise (REQ-4,
    /// REQ-11). This is the one place that says which basis is an estimate's
    /// part.
    pub fn tie(&self) -> Tie {
        match self {
            PlacedBy::Placement(Basis::Estimate) => Tie::Estimate,
            PlacedBy::Stamp
            | PlacedBy::ToolMark
            | PlacedBy::Placement(Basis::Stated | Basis::Test) => Tie::Record,
        }
    }
}

/// A part of a group: the calls tied to the work by record, or by estimate.
/// The two are never added into one figure (REQ-4, REQ-11).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Tie {
    /// By the stamp and the route, by a mark of one of tokenprobe's tools that
    /// reaches the prompt, or by a placement its sender states or puts in to
    /// check the tool.
    Record,
    /// By a placement its sender made by comparing times.
    Estimate,
}

impl Tie {
    /// Every tie, in the order of the type.
    pub const ALL: [Tie; 2] = [Tie::Record, Tie::Estimate];
}

/// Why a call that carries a prompt id is in no piece of work.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum OutsideWork {
    /// The stamp of its prompt found no work open and no variable.
    StampedNone,
    /// The sources of the stamp named different work.
    SourcesDisagree,
    /// The stamp and the marks of tokenprobe's tools that reach the prompt, or
    /// those marks alone, named different work (ADR-112).
    MarksDisagree,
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
    pub const ALL: [OutsideWork; 6] = [
        OutsideWork::StampedNone,
        OutsideWork::SourcesDisagree,
        OutsideWork::MarksDisagree,
        OutsideWork::StampUndecided,
        OutsideWork::StampMissing,
        OutsideWork::SubmissionNotSeen,
    ];

    /// Whether a prompt outside for this reason, with work named for it, is
    /// listed as a disagreement (`sources_disagree`, `marks_disagree`) or as
    /// held back (a stamp that did not decide, while a tool's mark named
    /// work). The one place that says which list a reason goes in.
    pub fn lists(self) -> NamedList {
        match self {
            OutsideWork::SourcesDisagree | OutsideWork::MarksDisagree => NamedList::Disagreement,
            OutsideWork::StampUndecided
            | OutsideWork::StampMissing
            | OutsideWork::SubmissionNotSeen => NamedList::HeldBack,
            OutsideWork::StampedNone => NamedList::None,
        }
    }
}

/// The list of `report --by work` a prompt outside any work is named in, when
/// work was named for it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum NamedList {
    /// Its sources named different work.
    Disagreement,
    /// Its stamp did not decide, and a mark of a tool named work: that work is
    /// held back, not placed.
    HeldBack,
    /// Not listed.
    None,
}

/// A call's key in [`Totals::split_calls`], which [`WorkPlaces::split`] asks
/// for: one part for each piece of work and what put the call there, one for
/// the calls in no work, and one for the calls that carry no prompt id.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum WorkSlot<'a> {
    /// The call is in this work, put there by `by`.
    In {
        /// The work.
        work: &'a WorkId,
        /// What put the call there.
        by: PlacedBy,
    },
    /// The prompt the call's place reached is in no piece of work, its path
    /// reached no prompt, a placement put it in none, or its placements are
    /// not one chain.
    Outside,
    /// A call of the main run that carries no prompt id, so its prompt is not
    /// known.
    NoPrompt,
}

impl<'a> WorkSlot<'a> {
    /// The part of [`WorkPlaces::split_ties`] this slot is summed in: the
    /// tie of what put the call in its work ([`PlacedBy::tie`]), or the same
    /// part outside.
    pub fn tie_slot(self) -> TieSlot<'a> {
        match self {
            WorkSlot::In { work, by } => TieSlot::In {
                work,
                tie: by.tie(),
            },
            WorkSlot::Outside => TieSlot::Outside,
            WorkSlot::NoPrompt => TieSlot::NoPrompt,
        }
    }
}

/// A call's key in [`WorkPlaces::split_ties`]: one part for each piece of work
/// and tie, one for the calls in no work, and one for the calls that carry no
/// prompt id.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum TieSlot<'a> {
    /// The call is in this work, tied to it by `tie`.
    In {
        /// The work.
        work: &'a WorkId,
        /// The part of the group.
        tie: Tie,
    },
    /// As [`WorkSlot::Outside`].
    Outside,
    /// As [`WorkSlot::NoPrompt`].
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

    /// The word it is shown with, when its start or its declaration gave one
    /// ([`DeclaredWork::label_of`]).
    pub fn label(&self) -> Option<&WorkLabel> {
        self.label.as_ref()
    }

    /// The prompts reached by the routes of its calls in range
    /// ([`CallPlace::prompt`](crate::domain::place::CallPlace::prompt)). A
    /// call whose route reached no prompt adds none; a prompt part of whose
    /// calls are placed elsewhere is among the prompts of each part it has a
    /// call in, so the prompts of groups are not added up.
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
    placed_none: LateCounts<Basis>,
    placement_broken: LateCounts<PathSubject>,
    no_prompt: u64,
    disagreements: Vec<(PromptRef, OutsideWork, NamedWork)>,
    held_back: Vec<(PromptRef, OutsideWork, NamedWork)>,
    tool_marks_unplaced: BTreeMap<RunStop, usize>,
    open_work: Vec<(WorkScope, WorkId)>,
    work_without_calls: Vec<WorkId>,
}

/// The calls a work placement put outside, counted per key (a basis, or the
/// kind of a subject): every call, the prompts their routes reached, and the
/// runs of the calls whose routes reached no prompt.
#[derive(Debug, Clone, PartialEq, Eq)]
struct LateCounts<K> {
    calls: BTreeMap<K, u64>,
    prompts: BTreeMap<K, u64>,
    runs: BTreeMap<K, u64>,
}

/// A run, named by its session and its agent id, never by its parent.
type RunName<'r> = (&'r SessionId, SeenPlace);

/// The run of `call`: `main`, or its agent id, in its session.
fn run_name(call: &Call) -> RunName<'_> {
    let run = match call.run() {
        RunRef::Main => SeenPlace::Main,
        RunRef::Agent { id, .. } => SeenPlace::Agent(id.clone()),
    };
    (call.session(), run)
}

/// The calls counted outside under one key, and the prompts and runs they
/// were counted by, before the sets are counted.
struct Tally<'r> {
    calls: u64,
    prompts: BTreeSet<PromptRef>,
    runs: BTreeSet<RunName<'r>>,
}

impl<'r> Tally<'r> {
    fn new() -> Self {
        Self {
            calls: 0,
            prompts: BTreeSet::new(),
            runs: BTreeSet::new(),
        }
    }

    /// Counts `call`: by the prompt its route reached, or else by its run.
    fn count(&mut self, call: &'r Call, reached: Option<PromptRef>) {
        self.calls = self.calls.saturating_add(1);
        match reached {
            Some(prompt) => {
                self.prompts.insert(prompt);
            }
            None => {
                self.runs.insert(run_name(call));
            }
        }
    }
}

impl<K: Ord + Copy> LateCounts<K> {
    /// The counts of `tallies`, one for each key of `all`, 0 included.
    fn of(all: &[K], tallies: &BTreeMap<K, Tally<'_>>) -> Self {
        let count_of = |set_len: usize| u64::try_from(set_len).unwrap_or(u64::MAX);
        let mut counts = Self {
            calls: BTreeMap::new(),
            prompts: BTreeMap::new(),
            runs: BTreeMap::new(),
        };
        for key in all {
            let (calls, prompts, runs) = tallies.get(key).map_or((0, 0, 0), |tally| {
                (
                    tally.calls,
                    count_of(tally.prompts.len()),
                    count_of(tally.runs.len()),
                )
            });
            counts.calls.insert(*key, calls);
            counts.prompts.insert(*key, prompts);
            counts.runs.insert(*key, runs);
        }
        counts
    }
}

impl<'c> WorkPlaces<'c> {
    /// Puts each call of `calls` in the work its place names, or outside every
    /// piece of work with its reason, or among the calls of a main run with no
    /// prompt id. The result holds `calls`, which [`WorkPlaces::split`] sums.
    ///
    /// `facts`, `declared` and `marks` are the ledger's. The place of each call
    /// is the one [`PlaceFacts::place_of`] says; what was named for a prompt
    /// outside, listed in [`WorkPlaces::disagreements`] and
    /// [`WorkPlaces::held_back`], is read from [`PlaceFacts::place_of_prompt`]
    /// for the prompts the calls outside reached, and for no other prompt.
    /// `declared` gives only the labels and the work with no call (a start's
    /// or a declaration's), and `marks` what is open.
    pub fn of(
        calls: &'c Calls,
        facts: &'c PlaceFacts,
        declared: &DeclaredWork<'_>,
        marks: &WorkMarks,
    ) -> WorkPlaces<'c> {
        let open: BTreeSet<&WorkId> = marks.open_now().into_iter().map(|(_, work)| work).collect();
        let mut placed: Vec<(&'c Call, WorkSlot<'c>)> = Vec::new();
        let mut by_work: BTreeMap<WorkId, WorkGroup> = BTreeMap::new();
        let mut outside: BTreeMap<OutsideWork, (u64, BTreeSet<PromptRef>)> = OutsideWork::ALL
            .into_iter()
            .map(|reason| (reason, (0, BTreeSet::new())))
            .collect();
        let mut stopped: BTreeMap<RunStop, (u64, BTreeSet<RunName<'c>>)> = RunStop::ALL
            .into_iter()
            .map(|reason| (reason, (0, BTreeSet::new())))
            .collect();
        let mut placed_none: BTreeMap<Basis, Tally<'c>> = BTreeMap::new();
        let mut placement_broken: BTreeMap<PathSubject, Tally<'c>> = BTreeMap::new();
        let mut named_outside: BTreeMap<PromptRef, Option<(OutsideWork, NamedWork)>> =
            BTreeMap::new();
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
                CallWork::In { work: id, .. } => {
                    let group = by_work.entry(id.clone()).or_insert_with(|| WorkGroup {
                        work: id.clone(),
                        label: declared.label_of(id).cloned(),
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
                        // What was named for the prompt is listed beside the
                        // count of its reason, read from the one place that
                        // decided the prompt's place, once per prompt.
                        named_outside.entry(prompt.clone()).or_insert_with(|| {
                            facts
                                .place_of_prompt(&prompt)
                                .base()
                                .named()
                                .map(|named| (reason, named.clone()))
                        });
                        prompts.insert(prompt);
                    }
                }
                CallWork::RunStopped(reason) => {
                    let (count, runs) = stopped.entry(reason).or_default();
                    *count = count.saturating_add(1);
                    runs.insert(run_name(call));
                }
                CallWork::NoPrompt(_) => no_prompt = no_prompt.saturating_add(1),
                // A call whose route reached a prompt is counted by that
                // prompt; one whose route reached none, by its run (ADR-110).
                CallWork::PlacedNone(basis) => placed_none
                    .entry(basis)
                    .or_insert_with(Tally::new)
                    .count(call, reached),
                CallWork::PlacementBroken(kind) => placement_broken
                    .entry(kind)
                    .or_insert_with(Tally::new)
                    .count(call, reached),
            }
        }
        let placed_none = LateCounts::of(&Basis::ALL, &placed_none);
        let placement_broken = LateCounts::of(&PathSubject::ALL, &placement_broken);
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
        let mut disagreements = Vec::new();
        let mut held_back = Vec::new();
        for (prompt, listed) in named_outside {
            if let Some((reason, named)) = listed {
                match reason.lists() {
                    NamedList::Disagreement => disagreements.push((prompt, reason, named)),
                    NamedList::HeldBack => held_back.push((prompt, reason, named)),
                    NamedList::None => {}
                }
            }
        }
        let mut tool_marks_unplaced: BTreeMap<RunStop, usize> =
            RunStop::ALL.into_iter().map(|reason| (reason, 0)).collect();
        for unplaced in facts.unplaced_marks() {
            let count = tool_marks_unplaced.entry(unplaced.why()).or_default();
            *count = count.saturating_add(1);
        }

        let mut groups: Vec<WorkGroup> = by_work.into_values().collect();
        groups.sort_by(|a, b| {
            (a.first_call_at.is_none(), a.first_call_at, &a.work).cmp(&(
                b.first_call_at.is_none(),
                b.first_call_at,
                &b.work,
            ))
        });
        let with_calls: BTreeSet<&WorkId> = groups.iter().map(|group| &group.work).collect();
        let work_without_calls = declared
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
            placed_none,
            placement_broken,
            no_prompt,
            disagreements,
            held_back,
            tool_marks_unplaced,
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

    /// The sums of the same calls as [`WorkPlaces::split`], with the calls of a
    /// piece of work put in one part for each tie ([`PlacedBy::tie`]) in
    /// place of one for each `by`: the `record` and `estimate` of a group,
    /// which are never added into one figure (REQ-4, REQ-11). The part of
    /// each call is the slot it was placed in, read through
    /// [`WorkSlot::tie_slot`], so a tie is the sum of its `by` parts of
    /// [`WorkPlaces::split`] in every figure.
    ///
    /// # Errors
    ///
    /// The errors of [`Totals::split_placed`], for the same calls and the same
    /// pricing.
    pub fn split_ties(&self, pricing: &Pricing<'_>) -> Result<CallSplit<TieSlot<'_>>, TotalsError> {
        Totals::split_placed(
            self.placed
                .iter()
                .map(|(call, slot)| (*call, slot.tie_slot())),
            pricing,
        )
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
    /// is present, 0 included. With [`WorkPlaces::outside_calls`],
    /// [`WorkPlaces::placed_none_calls`] and
    /// [`WorkPlaces::placement_broken_calls`] they are the calls of the part
    /// `outside`.
    pub fn run_stopped_calls(&self) -> &BTreeMap<RunStop, u64> {
        &self.run_stopped_calls
    }

    /// The runs (a session and an agent id) of those calls, counted per reason;
    /// every reason is present, 0 included.
    pub fn run_stopped_runs(&self) -> &BTreeMap<RunStop, u64> {
        &self.run_stopped_runs
    }

    /// The calls a work placement put in no piece of work, counted per basis;
    /// every basis is present, 0 included.
    pub fn placed_none_calls(&self) -> &BTreeMap<Basis, u64> {
        &self.placed_none.calls
    }

    /// The prompts the routes of those calls reached, counted per basis; a
    /// call whose route reached no prompt is counted by its run instead
    /// ([`WorkPlaces::placed_none_runs`]). Every basis is present, 0 included.
    pub fn placed_none_prompts(&self) -> &BTreeMap<Basis, u64> {
        &self.placed_none.prompts
    }

    /// The runs (a session and an agent id, or main) of those calls whose route
    /// reached no prompt, counted per basis; every basis is present, 0
    /// included.
    pub fn placed_none_runs(&self) -> &BTreeMap<Basis, u64> {
        &self.placed_none.runs
    }

    /// The calls whose place the work placements of a subject would decide and
    /// that are not one chain, counted per kind of that subject; every kind is
    /// present, 0 included.
    pub fn placement_broken_calls(&self) -> &BTreeMap<PathSubject, u64> {
        &self.placement_broken.calls
    }

    /// The prompts the routes of those calls reached, counted per kind of
    /// subject; a call whose route reached no prompt is counted by its run
    /// instead. Every kind is present, 0 included.
    pub fn placement_broken_prompts(&self) -> &BTreeMap<PathSubject, u64> {
        &self.placement_broken.prompts
    }

    /// The runs of those calls whose route reached no prompt, counted per kind
    /// of subject; every kind is present, 0 included.
    pub fn placement_broken_runs(&self) -> &BTreeMap<PathSubject, u64> {
        &self.placement_broken.runs
    }

    /// How many calls of a main run carry no prompt id: their prompt is not
    /// known, so their work is not observed.
    pub fn no_prompt(&self) -> u64 {
        self.no_prompt
    }

    /// The prompts a call in range outside every piece of work reached whose
    /// sources named different work (`sources_disagree`, `marks_disagree`), in
    /// the order of the prompts, each with its reason and what each source
    /// named. Read from the one place a prompt's place is decided
    /// ([`PlaceFacts::place_of_prompt`]), for the same calls the reasons count.
    pub fn disagreements(
        &self,
    ) -> impl ExactSizeIterator<Item = (&PromptRef, OutsideWork, &NamedWork)> {
        self.disagreements
            .iter()
            .map(|(prompt, reason, named)| (prompt, *reason, named))
    }

    /// The prompts a call in range outside every piece of work reached whose
    /// stamp did not decide (`stamp_undecided`, `stamp_missing`,
    /// `submission_not_seen`) while a mark of one of tokenprobe's tools named
    /// work for them, in the order of the prompts, each with its reason and the
    /// work the marks named: held back, not placed (ADR-112).
    pub fn held_back(
        &self,
    ) -> impl ExactSizeIterator<Item = (&PromptRef, OutsideWork, &NamedWork)> {
        self.held_back
            .iter()
            .map(|(prompt, reason, named)| (prompt, *reason, named))
    }

    /// The marks of tokenprobe's tools of the whole ledger whose tool call's
    /// route reached no prompt, counted per reason the route stopped; every
    /// reason is present, 0 included. A mark is not a call, so the count does
    /// not depend on the calls in range.
    pub fn tool_marks_unplaced(&self) -> impl ExactSizeIterator<Item = (RunStop, usize)> + '_ {
        self.tool_marks_unplaced
            .iter()
            .map(|(reason, count)| (*reason, *count))
    }

    /// The scopes of the whole ledger that have work open now, each with that
    /// work.
    pub fn open_work(&self) -> &[(WorkScope, WorkId)] {
        &self.open_work
    }

    /// The work a start or a work declaration of the whole ledger declared that
    /// has no call in range, in the order of the ids. It is never a group.
    pub fn work_without_calls(&self) -> &[WorkId] {
        &self.work_without_calls
    }
}

// ---- work statements (ADR-111) ---------------------------------------------------

/// What a person or an agent says of a piece of work: that it is done, or that
/// it was dropped. It is kept as said and is read by no part and no definition.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum WorkStated {
    /// The work is done.
    Done,
    /// The work was dropped.
    Dropped,
}

impl WorkStated {
    /// Every word, in the order of the type.
    pub const ALL: [WorkStated; 2] = [WorkStated::Done, WorkStated::Dropped];
}

/// The name of a work statement in the ledger: a digest made outside the
/// domain from its work and the statement it follows, and nothing more.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct StatementKey([u8; 32]);

impl StatementKey {
    /// Wraps a SHA-256 digest made outside the domain.
    pub fn from_sha256(bytes: &[u8; 32]) -> Self {
        Self(*bytes)
    }

    /// The digest as 64 lowercase hexadecimal characters.
    pub fn to_hex(&self) -> String {
        lower_hex(&self.0)
    }

    /// The key that `text` writes, as [`StatementKey::to_hex`] makes it.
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

/// A statement that a piece of work is done or dropped (ADR-111): a fact of
/// its own, written once and never changed, following the statement of the
/// same work before it, so that the statements of a piece of work are one
/// chain and an earlier one is never taken back (REQ-14). The time it was
/// received is data: it neither orders nor names a statement.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WorkStatement {
    work: WorkId,
    says: WorkStated,
    after: Option<StatementKey>,
    made_at: Timestamp,
    by: MadeBy,
}

impl WorkStatement {
    /// A statement of `work` saying `says`, following the statement `after`
    /// (none for the first), received at `made_at`, written by `by`: a command,
    /// or one of tokenprobe's tools through a tool call (ADR-112).
    pub fn new(
        work: WorkId,
        says: WorkStated,
        after: Option<StatementKey>,
        made_at: Timestamp,
        by: MadeBy,
    ) -> Self {
        Self {
            work,
            says,
            after,
            made_at,
            by,
        }
    }

    /// Who wrote it: data, never compared.
    pub fn by(&self) -> &MadeBy {
        &self.by
    }

    /// The piece of work it is said of.
    pub fn work(&self) -> &WorkId {
        &self.work
    }

    /// What it says.
    pub fn says(&self) -> WorkStated {
        self.says
    }

    /// The statement of the same work it follows; none for the first.
    pub fn after(&self) -> Option<&StatementKey> {
        self.after.as_ref()
    }

    /// When it was received: data, never compared.
    pub fn made_at(&self) -> Timestamp {
        self.made_at
    }

    /// The session it was made in: the one the agent's environment named for a
    /// command, when it named one; the tool call's for a tool.
    pub fn made_in(&self) -> Option<&SessionId> {
        self.by.made_in()
    }
}

/// A statement as the ledger keeps it, with its name.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct KeptWorkStatement {
    key: StatementKey,
    statement: WorkStatement,
}

impl KeptWorkStatement {
    /// The statement kept under `key`.
    pub fn new(key: StatementKey, statement: WorkStatement) -> Self {
        Self { key, statement }
    }

    /// Its name in the ledger.
    pub fn key(&self) -> &StatementKey {
        &self.key
    }

    /// The statement.
    pub fn statement(&self) -> &WorkStatement {
        &self.statement
    }
}

/// The statements of one piece of work, as [`WorkStatements::of`] reads them.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StatementsOf<'a> {
    /// One chain, from the statement that follows none to the one no other
    /// follows; empty when the work has no statement.
    Chain(&'a [KeptWorkStatement]),
    /// Not one chain, so no statement is the last one.
    Broken(ChainBreakage),
}

/// The statements of one piece of work, held whole or as broken.
#[derive(Debug, Clone, PartialEq, Eq)]
enum StatementChain {
    Whole(Vec<KeptWorkStatement>),
    Broken(ChainBreakage),
}

/// The statements of the ledger, in one chain for each piece of work; a piece
/// of work whose statements are not one chain is held as broken, never as an
/// error, so that nothing stops for it (ADR-108).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct WorkStatements {
    chains: BTreeMap<WorkId, StatementChain>,
}

impl WorkStatements {
    /// Puts each piece of work's statements in one chain, from the one that
    /// follows none to the one no other follows: the one place that says
    /// whether they are one chain. A piece of work in `unread` (a file under
    /// its name could not be read) is broken whatever was read of it; one with
    /// two statements that follow the same one is a branch; one with
    /// statements the chain from the first does not reach is unreached.
    pub fn new(kept: Vec<KeptWorkStatement>, unread: BTreeSet<WorkId>) -> WorkStatements {
        let mut by_work: BTreeMap<WorkId, Vec<KeptWorkStatement>> = BTreeMap::new();
        for one in kept {
            by_work
                .entry(one.statement.work.clone())
                .or_default()
                .push(one);
        }
        for work in &unread {
            by_work.entry(work.clone()).or_default();
        }
        let chains = by_work
            .into_iter()
            .map(|(work, statements)| {
                let chain = if unread.contains(&work) {
                    StatementChain::Broken(ChainBreakage::Unread)
                } else {
                    statement_chain(statements)
                };
                (work, chain)
            })
            .collect();
        WorkStatements { chains }
    }

    /// The statements of `work`: its chain, empty when it has none, or that
    /// they are not one chain.
    pub fn of(&self, work: &WorkId) -> StatementsOf<'_> {
        match self.chains.get(work) {
            None => StatementsOf::Chain(&[]),
            Some(StatementChain::Whole(kept)) => StatementsOf::Chain(kept),
            Some(StatementChain::Broken(breakage)) => StatementsOf::Broken(*breakage),
        }
    }

    /// The statement of `work` the tool call `call` made, if one is kept in
    /// its chain: a tool call sent again writes none again (ADR-112).
    pub fn made_by_call(&self, work: &WorkId, call: &CallKey) -> Option<&KeptWorkStatement> {
        let kept: &[KeptWorkStatement] = match self.chains.get(work) {
            Some(StatementChain::Whole(kept)) => kept,
            Some(StatementChain::Broken(_)) | None => &[],
        };
        kept.iter()
            .find(|one| one.statement.by.tool_call() == Some(call))
    }

    /// The last statement of `work`: none when it has none, or when its
    /// statements are not one chain (then no statement is the last one).
    pub fn last(&self, work: &WorkId) -> Option<&WorkStatement> {
        match self.of(work) {
            StatementsOf::Chain(kept) => kept.last().map(KeptWorkStatement::statement),
            StatementsOf::Broken(_) => None,
        }
    }
}

/// A statement the intake accepted, ready to be written. Only the intake
/// makes one.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CheckedStatement {
    statement: WorkStatement,
}

impl CheckedStatement {
    /// A statement as given, unchecked, for the tests of a store.
    #[cfg(test)]
    pub(crate) fn unchecked(statement: WorkStatement) -> Self {
        Self { statement }
    }

    /// The statement to write.
    pub fn statement(&self) -> &WorkStatement {
        &self.statement
    }

    /// The statement that `work` is `says`, after the last statement of the
    /// work, or why it is refused (ADR-111). `made_at` is when it is received,
    /// and `by` who wrote it (a command, or a tool through its tool call):
    /// data, neither compared nor ordered.
    ///
    /// The checks, in order: a start or a declaration made the work known
    /// (`known`, the set a work placement is checked against); the work's
    /// statements are one chain. A statement that says what the last one says
    /// is already kept, and nothing is to be written; one that says otherwise
    /// follows the last one, which stays (REQ-14).
    ///
    /// # Errors
    ///
    /// [`StatementRefused::UnknownWork`] and
    /// [`StatementRefused::ChainBroken`].
    pub fn of(
        work: WorkId,
        says: WorkStated,
        made_at: Timestamp,
        by: MadeBy,
        known: &DeclaredWork<'_>,
        statements: &WorkStatements,
    ) -> Result<StatementChecked, StatementRefused> {
        if !known.placeable(&work) {
            return Err(StatementRefused::UnknownWork(work));
        }
        let after = match statements.of(&work) {
            StatementsOf::Broken(breakage) => {
                return Err(StatementRefused::ChainBroken { work, breakage });
            }
            StatementsOf::Chain(kept) => match kept.last() {
                Some(last) if last.statement().says() == says => {
                    return Ok(StatementChecked::Already(last.clone()));
                }
                Some(last) => Some(*last.key()),
                None => None,
            },
        };
        Ok(StatementChecked::New(CheckedStatement {
            statement: WorkStatement::new(work, says, after, made_at, by),
        }))
    }

    /// Whether `kept`, found under the name this statement would take (its
    /// work and the statement it follows), is the same statement: it says the
    /// same of the same work after the same one. The time and the writer
    /// (`by`) are data and are not compared: a statement places nothing
    /// (ADR-111), so one another writer kept first is the same statement.
    ///
    /// # Errors
    ///
    /// [`StatementRefused::Differs`]: another statement of the work was
    /// written after the same one first.
    pub fn against(&self, kept: &KeptWorkStatement) -> Result<(), StatementRefused> {
        let found = kept.statement();
        if found.work() == self.statement.work()
            && found.says() == self.statement.says()
            && found.after() == self.statement.after()
        {
            Ok(())
        } else {
            Err(StatementRefused::Differs)
        }
    }
}

/// What the intake made of a statement asked for.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum StatementChecked {
    /// A new statement, to be written.
    New(CheckedStatement),
    /// The last statement of the work says the same: that one, and nothing is
    /// to be written.
    Already(KeptWorkStatement),
}

/// Why a work statement is not accepted. Nothing is written for it.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum StatementRefused {
    /// No start and no declaration made the work known.
    #[error(
        "no start or declaration made the work {} known; declare it with `tokenprobe work \
         declare {}`",
        .0.as_str(),
        .0.as_str()
    )]
    UnknownWork(WorkId),
    /// The statements of the work are not one chain, so no statement is the
    /// last one to follow.
    #[error(
        "the statements of the work {} are not one chain (a statement file of it cannot be \
         read, or does not follow the others), so nothing is put after them; restore its \
         statement files from a backup, or move the ones that break the chain out of the ledger",
        .work.as_str()
    )]
    ChainBroken {
        /// The work.
        work: WorkId,
        /// How its chain is broken.
        breakage: ChainBreakage,
    },
    /// Another statement of the work was written after the same one at the
    /// same time.
    #[error(
        "another command made a statement of this work at the same time; run the command again \
         to put this statement after that one"
    )]
    Differs,
}

/// The chain of one piece of work's statements, or how it is broken.
fn statement_chain(statements: Vec<KeptWorkStatement>) -> StatementChain {
    let mut followers: BTreeMap<Option<StatementKey>, usize> = BTreeMap::new();
    for one in &statements {
        *followers.entry(one.statement.after).or_default() += 1;
    }
    if followers.values().any(|count| *count > 1) {
        return StatementChain::Broken(ChainBreakage::Branch);
    }
    let mut next: BTreeMap<Option<StatementKey>, KeptWorkStatement> = statements
        .into_iter()
        .map(|one| (one.statement.after, one))
        .collect();
    let mut order = Vec::new();
    let mut after = None;
    while let Some(one) = next.remove(&after) {
        after = Some(one.key);
        order.push(one);
    }
    if next.is_empty() {
        StatementChain::Whole(order)
    } else {
        StatementChain::Broken(ChainBreakage::Unreached)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::domain::call::Received;
    use crate::domain::ids::WriterName;
    use crate::domain::ids::{AgentId, PromptId, RequestId, ToolCallId};
    use crate::domain::instruction::{Answers, CallInstructions};
    use crate::domain::kind::EventKind;
    use crate::domain::link::sighting::CallKey;
    use crate::domain::observation::Parent;
    use crate::domain::observation::fixtures::FactSpec;
    use crate::domain::place::{InstructionStopWord, NamedBy, StartStop, ToolCallStop, ToolMarks};
    use crate::domain::placement::{
        KeptPlacement, Placement, PlacementContent, PlacementKey, PlacementSays, PlacementSubject,
        Placements, WorkDeclaration,
    };
    use crate::domain::prompt::{PromptSubmission, Submissions};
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
            Placements::default(),
            ToolMarks::default(),
            Damaged::default(),
        )
    }

    /// The places of `calls`, with the work the starts of `marks` declared and
    /// no work declaration.
    fn places_of<'c>(calls: &'c Calls, facts: &'c PlaceFacts, marks: &WorkMarks) -> WorkPlaces<'c> {
        WorkPlaces::of(
            calls,
            facts,
            &DeclaredWork::of(marks, &WorkDeclarations::default()),
            marks,
        )
    }

    /// The slot of the calls the stamp put in `work`.
    fn stamped_in(work: &WorkId) -> WorkSlot<'_> {
        WorkSlot::In {
            work,
            by: PlacedBy::Stamp,
        }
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
        let checked = CheckedMark::of(
            asked,
            scope.clone(),
            MadeBy::Command { made_in: None },
            at(1),
            marks,
            &WorkDeclarations::default(),
        )
        .expect("accepted");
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
        let second = CheckedMark::of(
            start("b"),
            scope.clone(),
            MadeBy::Command { made_in: None },
            at(2),
            &marks,
            &WorkDeclarations::default(),
        )
        .expect("accepted");
        assert_eq!(second.closed(), Some(&work("a")));
        let again = CheckedMark::of(
            start("a"),
            scope.clone(),
            MadeBy::Command { made_in: None },
            at(2),
            &marks,
            &WorkDeclarations::default(),
        )
        .expect("accepted");
        assert_eq!(again.closed(), None);
        let stop = CheckedMark::of(
            WorkAsked::Stop,
            scope,
            MadeBy::Command { made_in: None },
            at(2),
            &marks,
            &WorkDeclarations::default(),
        )
        .expect("accepted");
        assert_eq!(stop.closed(), Some(&work("a")));
    }

    #[test]
    fn a_mark_the_scope_cannot_take_is_refused() {
        let scope = WorkScope::Session(session("s1"));
        let none = WorkMarks::default();
        let refused = |asked, marks: &WorkMarks| {
            CheckedMark::of(
                asked,
                scope.clone(),
                MadeBy::Command { made_in: None },
                at(1),
                marks,
                &WorkDeclarations::default(),
            )
            .expect_err("refused")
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
        assert!(
            CheckedMark::of(
                start("a"),
                scope.clone(),
                MadeBy::Command { made_in: None },
                at(1),
                &labelled,
                &WorkDeclarations::default()
            )
            .is_ok()
        );
    }

    #[test]
    fn a_start_with_another_label_than_the_declaration_is_refused_and_a_continue_reads_no_declaration()
     {
        use crate::domain::placement::WorkDeclaration;

        let scope = WorkScope::Session(session("s1"));
        let declared = WorkDeclarations::new([WorkDeclaration::new(
            work("d"),
            Some(label("s2")),
            at(1),
            None,
        )]);
        let none = WorkMarks::default();
        assert_eq!(
            CheckedMark::of(
                WorkAsked::Start {
                    work: work("d"),
                    label: Some(label("other")),
                },
                scope.clone(),
                MadeBy::Command { made_in: None },
                at(1),
                &none,
                &declared
            ),
            Err(WorkRefused::LabelDiffers {
                work: work("d"),
                kept: label("s2"),
                wanted: label("other"),
            })
        );
        assert_eq!(
            CheckedMark::of(
                WorkAsked::Continue(Some(work("d"))),
                scope,
                MadeBy::Command { made_in: None },
                at(1),
                &none,
                &declared
            ),
            Err(WorkRefused::UnknownWork(work("d")))
        );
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
        let first = WorkMark::new(
            scope.clone(),
            None,
            WorkSays::Stop,
            at(1),
            MadeBy::Command { made_in: None },
        );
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
        let wanted = CheckedMark::of(
            start("a"),
            scope.clone(),
            MadeBy::Command { made_in: None },
            at(1),
            &none,
            &WorkDeclarations::default(),
        )
        .expect("ok");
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
                MadeBy::Command {
                    made_in: Some(session("s9")),
                },
            ),
        );
        assert_eq!(wanted.against(&same), Ok(()));
        let other = KeptWorkMark::new(
            WorkMarkKey::from_sha256(&[1; 32]),
            WorkMark::new(
                scope,
                None,
                WorkSays::Stop,
                at(1),
                MadeBy::Command { made_in: None },
            ),
        );
        assert_eq!(wanted.against(&other), Err(WorkRefused::RecordedAtOnce));
    }

    fn tool_call(session_text: &str, id: &str) -> CallKey {
        CallKey::new(
            session(session_text),
            ToolCallId::try_from(id).expect("valid tool call id"),
        )
    }

    fn by_tool(session_text: &str, id: &str, run: SeenPlace) -> MadeBy {
        MadeBy::Tool {
            call: tool_call(session_text, id),
            run,
        }
    }

    /// A tool's mark compares the writer of the mark found under its name; a
    /// command's compares what it says alone (ADR-94, ADR-112): put mark ×
    /// mark found.
    #[test]
    fn a_tool_mark_found_under_the_name_is_the_same_only_when_the_same_tool_call_wrote_it() {
        let scope = WorkScope::Session(session("s1"));
        let says = || WorkSays::Start {
            work: work("a"),
            label: None,
        };
        let put = |by: MadeBy| {
            CheckedMark::of(
                start("a"),
                scope.clone(),
                by,
                at(1),
                &WorkMarks::default(),
                &WorkDeclarations::default(),
            )
            .expect("ok")
        };
        let found = |by: MadeBy, says: WorkSays| {
            KeptWorkMark::new(
                WorkMarkKey::from_sha256(&[1; 32]),
                WorkMark::new(scope.clone(), None, says, at(9), by),
            )
        };
        let command = |id: &str| MadeBy::Command {
            made_in: Some(session(id)),
        };
        let t1 = || by_tool("s1", "t1", SeenPlace::Main);
        let founds = [
            found(command("s1"), says()),
            found(command("s2"), says()),
            found(t1(), says()),
            found(by_tool("s1", "t2", SeenPlace::Main), says()),
            found(
                by_tool(
                    "s1",
                    "t1",
                    SeenPlace::Agent(AgentId::try_from("a").expect("valid")),
                ),
                says(),
            ),
            found(t1(), WorkSays::Stop),
        ];
        let ok = Ok(());
        let refused = Err(WorkRefused::RecordedAtOnce);
        let command_row = [&ok, &ok, &ok, &ok, &ok, &refused];
        let tool_row = [&refused, &refused, &ok, &refused, &refused, &refused];
        for ((kept, want_command), want_tool) in founds.iter().zip(command_row).zip(tool_row) {
            assert_eq!(&put(command("s1")).against(kept), want_command, "{kept:?}");
            assert_eq!(&put(t1()).against(kept), want_tool, "{kept:?}");
        }
    }

    #[test]
    fn made_by_says_its_session_and_whether_it_is_the_same_tool_call() {
        let t1 = by_tool("s2", "t1", SeenPlace::Main);
        assert_eq!(t1.made_in(), Some(&session("s2")));
        assert_eq!(t1.tool_call(), Some(&tool_call("s2", "t1")));
        assert!(t1.same_tool_call(&t1.clone()));
        let command = MadeBy::Command {
            made_in: Some(session("s2")),
        };
        assert_eq!(command.made_in(), Some(&session("s2")));
        assert_eq!(command.tool_call(), None);
        assert!(!command.same_tool_call(&command.clone()));
        assert!(!t1.same_tool_call(&command));
        assert!(!t1.same_tool_call(&by_tool("s1", "t1", SeenPlace::Main)));
    }

    #[test]
    fn the_mark_a_tool_call_made_is_found_by_its_call() {
        let scope = WorkScope::Session(session("s1"));
        let mark = KeptWorkMark::new(
            WorkMarkKey::from_sha256(&[1; 32]),
            WorkMark::new(
                scope,
                None,
                WorkSays::Stop,
                at(1),
                by_tool("s1", "t1", SeenPlace::Main),
            ),
        );
        let marks = WorkMarks::new(vec![mark.clone()]).expect("one chain");
        assert_eq!(marks.made_by_call(&tool_call("s1", "t1")), Some(&mark));
        assert_eq!(marks.made_by_call(&tool_call("s1", "t2")), None);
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

        let places = places_of(&calls, &facts, &marks);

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
                (OutsideWork::MarksDisagree, 0),
                (OutsideWork::StampUndecided, 1),
                (OutsideWork::StampMissing, 1),
                (OutsideWork::SubmissionNotSeen, 1),
            ])
        );
        assert_eq!(places.outside_prompts(), places.outside_calls());
        assert_eq!(places.no_prompt(), 1);
        let disagreements: Vec<_> = places.disagreements().collect();
        assert_eq!(disagreements.len(), 1);
        let expected: BTreeMap<WorkId, BTreeSet<NamedBy>> = disagree
            .named()
            .iter()
            .map(|(id, sources)| {
                (
                    id.clone(),
                    sources.iter().copied().map(NamedBy::Stamp).collect(),
                )
            })
            .collect();
        assert_eq!(
            disagreements
                .first()
                .map(|(prompt, reason, named)| (*prompt, *reason, named.named())),
            Some((&named("s1", "p3"), OutsideWork::SourcesDisagree, &expected))
        );
        // No tool's mark named work for the undecided prompt: none is held back.
        assert_eq!(places.held_back().len(), 0);
        assert!(places.tool_marks_unplaced().all(|(_, count)| count == 0));
        assert_eq!(places.tool_marks_unplaced().len(), RunStop::ALL.len());
        assert_eq!(places.work_without_calls(), &[work("idle")]);
        assert_eq!(places.open_work().len(), 2);

        // The parts add up to the whole.
        let split = places.split(&Pricing::NoTable).expect("summed");
        let in_group = split.part(stamped_in(group.work())).totals().calls();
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
                (stamped_in(group.work()), 3),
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

    /// With subagents' calls, the parts add up to the whole, each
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
            Placements::default(),
            ToolMarks::default(),
            Damaged::default(),
        );

        let places = places_of(&calls, &facts, &WorkMarks::default());
        let split = places.split(&Pricing::NoTable).expect("summed");

        let groups: Vec<(&WorkId, usize)> = places
            .groups()
            .map(|group| (group.work(), group.prompts().len()))
            .collect();
        assert_eq!(groups.len(), 2);
        assert!(groups.contains(&(&work("A"), 1)));
        assert!(groups.contains(&(&work("B"), 1)));
        assert_eq!(split.part(stamped_in(&work("A"))).totals().calls(), 3);
        assert_eq!(split.part(stamped_in(&work("B"))).totals().calls(), 1);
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
        let places = places_of(&calls, &facts, &marks);
        assert_eq!(places.groups().len(), 0);
        assert_eq!(places.work_without_calls(), &[work("a")]);
        assert_eq!(
            places.outside_calls().get(&OutsideWork::SubmissionNotSeen),
            Some(&1)
        );
    }

    /// The placements of the subjects given, in order (each follows the last
    /// one of its subject before it), with the subjects of `unread` broken.
    fn placements(
        given: &[(PlacementSubject, PlacementSays, Basis)],
        unread: BTreeSet<PlacementSubject>,
    ) -> Placements {
        let mut kept: Vec<KeptPlacement> = Vec::new();
        for (subject, says, basis) in given {
            let after = kept
                .iter()
                .rfind(|one| one.placement().subject() == subject)
                .map(|one| *one.key());
            let number = u8::try_from(kept.len() + 1).expect("few placements");
            kept.push(KeptPlacement::new(
                PlacementKey::from_sha256(&[number; 32]),
                Placement::new(
                    PlacementContent::new(
                        subject.clone(),
                        says.clone(),
                        // An estimate names its method; the other bases none.
                        crate::domain::placement::Grounds::of(
                            *basis,
                            (*basis == Basis::Estimate).then(|| {
                                crate::domain::ids::MethodId::try_from("window/1").expect("valid")
                            }),
                        )
                        .expect("an estimate names its method"),
                        WriterName::try_from("reader").expect("valid"),
                    ),
                    after,
                    None,
                    None,
                    at(i64::from(number)),
                    None,
                ),
            ));
        }
        Placements::new(kept, unread)
    }

    fn on_call(request: &str) -> PlacementSubject {
        PlacementSubject::Call(RequestId::try_from(request).expect("valid"))
    }

    /// ADR-110: a group sums the calls each placement put in it apart, by what
    /// put them there; the calls a placement put outside are counted per basis
    /// and per kind of subject, by the prompt their route reached or else by
    /// their run; the prompts of the parts are not added up, and the calls and
    /// figures of the parts add up to the whole.
    #[test]
    fn the_calls_placements_move_are_summed_by_what_placed_them() {
        let in_run = |id: &str| RunRef::Agent {
            id: AgentId::try_from(id).expect("valid"),
            parent: Parent::Main,
        };
        let calls = calls_of(&[
            // p1 is stamped with A.
            FactSpec::event("r1").prompt("p1"),
            FactSpec::event("r2").prompt("p1"),
            FactSpec::event("r3").prompt("p1"),
            FactSpec::event("r4").prompt("p1"),
            // A run with no record: its route reaches no prompt.
            FactSpec::event("r5").prompt("p1").run(in_run("c")),
            FactSpec::event("r6").prompt("p1").run(in_run("c")),
            FactSpec::event("r7").prompt("p2"),
            FactSpec::event("r8").no_prompt(),
            FactSpec::event("r9").prompt("p3"),
        ]);
        let stamps = Stamps::new([PromptStamp::new(
            named("s1", "p1"),
            stamped_with("A", &[StampSource::Variable]),
        )]);
        let into = |id: &str| PlacementSays::Work(work(id));
        let facts = PlaceFacts::new(
            Submissions::new([]),
            stamps,
            ToolCallRecords::default(),
            RunStarts::default(),
            CallInstructions::default(),
            placements(
                &[
                    (on_call("r2"), into("A"), Basis::Estimate),
                    (on_call("r3"), into("B"), Basis::Stated),
                    (on_call("r4"), PlacementSays::NoWork, Basis::Test),
                    (on_call("r5"), PlacementSays::NoWork, Basis::Estimate),
                    (on_call("r6"), into("A"), Basis::Test),
                ],
                // The chains of p2 and of r8 cannot be read.
                BTreeSet::from([PlacementSubject::Prompt(named("s1", "p2")), on_call("r8")]),
            ),
            ToolMarks::default(),
            Damaged::default(),
        );

        let places = places_of(&calls, &facts, &WorkMarks::default());
        let split = places.split(&Pricing::NoTable).expect("summed");

        let groups: Vec<(&WorkId, usize)> = places
            .groups()
            .map(|group| (group.work(), group.prompts().len()))
            .collect();
        // p1 is among the prompts of both groups; r6 adds no prompt to A.
        assert_eq!(groups.len(), 2);
        assert!(groups.contains(&(&work("A"), 1)));
        assert!(groups.contains(&(&work("B"), 1)));
        let calls_in = |id: &str, by: PlacedBy| {
            split
                .part(WorkSlot::In {
                    work: &work(id),
                    by,
                })
                .totals()
                .calls()
        };
        assert_eq!(calls_in("A", PlacedBy::Stamp), 1);
        assert_eq!(calls_in("A", PlacedBy::Placement(Basis::Estimate)), 1);
        assert_eq!(calls_in("A", PlacedBy::Placement(Basis::Test)), 1);
        assert_eq!(calls_in("A", PlacedBy::Placement(Basis::Stated)), 0);
        assert_eq!(calls_in("B", PlacedBy::Placement(Basis::Stated)), 1);
        assert_eq!(PlacedBy::Stamp.tie(), Tie::Record);
        assert_eq!(PlacedBy::Placement(Basis::Stated).tie(), Tie::Record);
        assert_eq!(PlacedBy::Placement(Basis::Test).tie(), Tie::Record);
        assert_eq!(PlacedBy::Placement(Basis::Estimate).tie(), Tie::Estimate);

        assert_eq!(
            places.placed_none_calls(),
            &BTreeMap::from([(Basis::Estimate, 1), (Basis::Stated, 0), (Basis::Test, 1)])
        );
        // r4's route reached p1; r5's reached no prompt, so its run is counted.
        assert_eq!(
            places.placed_none_prompts(),
            &BTreeMap::from([(Basis::Estimate, 0), (Basis::Stated, 0), (Basis::Test, 1)])
        );
        assert_eq!(
            places.placed_none_runs(),
            &BTreeMap::from([(Basis::Estimate, 1), (Basis::Stated, 0), (Basis::Test, 0)])
        );
        assert_eq!(
            places.placement_broken_calls(),
            &BTreeMap::from([(PathSubject::Prompt, 1), (PathSubject::Call, 1)])
        );
        assert_eq!(
            places.placement_broken_prompts(),
            &BTreeMap::from([(PathSubject::Prompt, 1), (PathSubject::Call, 0)])
        );
        assert_eq!(
            places.placement_broken_runs(),
            &BTreeMap::from([(PathSubject::Prompt, 0), (PathSubject::Call, 1)])
        );
        // r8 carries no prompt id, and its placements put it outside by name.
        assert_eq!(places.no_prompt(), 0);

        let outside = split.part(WorkSlot::Outside).totals().calls();
        assert_eq!(outside, 5);
        assert_eq!(
            places.outside_calls().values().sum::<u64>()
                + places.run_stopped_calls().values().sum::<u64>()
                + places.placed_none_calls().values().sum::<u64>()
                + places.placement_broken_calls().values().sum::<u64>(),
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

    /// ADR-110: a work declaration gives its work a label and names it among
    /// the work without calls, as a start does.
    #[test]
    fn a_declared_work_has_its_label_and_is_named_without_calls() {
        let calls = calls_of(&[
            FactSpec::event("r1").prompt("p1"),
            FactSpec::event("r2").prompt("p2"),
        ]);
        let marks = mark(
            &WorkMarks::default(),
            &WorkScope::Session(session("s1")),
            WorkAsked::Start {
                work: work("a"),
                label: Some(label("fix")),
            },
        );
        let declarations = WorkDeclarations::new([
            WorkDeclaration::new(work("b"), Some(label("s2")), at(1), None),
            WorkDeclaration::new(work("c"), Some(label("later")), at(1), None),
        ]);
        let stamps = Stamps::new([PromptStamp::new(
            named("s1", "p1"),
            stamped_with("a", &[StampSource::SessionScope]),
        )]);
        let facts = PlaceFacts::new(
            Submissions::new([]),
            stamps,
            ToolCallRecords::default(),
            RunStarts::default(),
            CallInstructions::default(),
            placements(
                &[(
                    PlacementSubject::Prompt(named("s1", "p2")),
                    PlacementSays::Work(work("b")),
                    Basis::Stated,
                )],
                BTreeSet::new(),
            ),
            ToolMarks::default(),
            Damaged::default(),
        );

        let places = WorkPlaces::of(
            &calls,
            &facts,
            &DeclaredWork::of(&marks, &declarations),
            &marks,
        );

        let labels: BTreeMap<&WorkId, Option<&WorkLabel>> = places
            .groups()
            .map(|group| (group.work(), group.label()))
            .collect();
        let (a, b, fix, s2) = (work("a"), work("b"), label("fix"), label("s2"));
        assert_eq!(labels, BTreeMap::from([(&a, Some(&fix)), (&b, Some(&s2))]));
        assert_eq!(places.work_without_calls(), &[work("c")]);
    }

    /// ADR-112: what was named for a prompt outside is listed for the prompts
    /// the calls in range reached and nowhere else, read from the one place
    /// the prompt's base is decided; a placement that puts the prompt in work
    /// takes it off the list, and a withdraw puts it back. The tool marks whose
    /// route reached no prompt are counted per reason, 0 included.
    #[test]
    fn the_prompts_named_outside_are_those_the_calls_outside_reach() {
        let calls = calls_of(&[
            FactSpec::event("r1").session("s1").prompt("p1"),
            FactSpec::event("r2").session("s1").prompt("p2"),
            FactSpec::event("r3").session("s1").prompt("p3"),
        ]);
        let stamps = Stamps::new([
            PromptStamp::new(
                named("s1", "p1"),
                stamped_with("W", &[StampSource::Variable]),
            ),
            PromptStamp::new(
                named("s1", "p2"),
                Stamped::Undecided(Undecided::MarksNotRead),
            ),
            PromptStamp::new(
                named("s1", "p3"),
                stamped_with("W", &[StampSource::Variable]),
            ),
            // Out of range: no call in range reaches it.
            PromptStamp::new(
                named("s2", "p1"),
                stamped_with("W", &[StampSource::Variable]),
            ),
        ]);
        let used = |session_text: &str, id: &str, prompt: &str| {
            TranscriptToolUse::new(
                tool_call(session_text, id),
                TiedCall::WorkMark {
                    tool: crate::domain::tie::MarkTool::Start,
                    worktree: crate::domain::tie::NoWorktree,
                },
                ToolUseRun::Main {
                    prompt: CarriedPrompt::Carried(PromptId::try_from(prompt).expect("valid")),
                },
            )
        };
        let tool_mark = |number: u8, session_text: &str, id: &str, opens: &str| {
            KeptWorkMark::new(
                WorkMarkKey::from_sha256(&[number; 32]),
                WorkMark::new(
                    WorkScope::Session(session(session_text)),
                    None,
                    WorkSays::Start {
                        work: work(opens),
                        label: None,
                    },
                    at(i64::from(number)),
                    by_tool(session_text, id, SeenPlace::Main),
                ),
            )
        };
        let marks = || {
            ToolMarks::of([
                tool_mark(1, "s1", "t1", "V"),
                tool_mark(2, "s1", "t2", "W"),
                tool_mark(3, "s1", "t3", "V"),
                tool_mark(4, "s2", "t4", "V"),
                // No record of t5: its route reaches no prompt.
                tool_mark(5, "s1", "t5", "V"),
            ])
        };
        let records = || {
            ToolCallRecords::new(
                [],
                [],
                [
                    used("s1", "t1", "p1"),
                    used("s1", "t2", "p2"),
                    used("s1", "t3", "p3"),
                    used("s2", "t4", "p1"),
                ],
                [],
            )
        };
        let p3 = || PlacementSubject::Prompt(named("s1", "p3"));
        let facts_with = |given: &[(PlacementSubject, PlacementSays, Basis)]| {
            PlaceFacts::new(
                Submissions::new([]),
                stamps.clone(),
                records(),
                RunStarts::default(),
                CallInstructions::default(),
                placements(given, BTreeSet::new()),
                marks(),
                Damaged::default(),
            )
        };
        let placed = facts_with(&[(p3(), PlacementSays::Work(work("W")), Basis::Stated)]);
        let places = places_of(&calls, &placed, &WorkMarks::default());

        let marked_v = BTreeSet::from([NamedBy::ToolMark(WorkMarkKey::from_sha256(&[1; 32]))]);
        let disagreements: Vec<_> = places
            .disagreements()
            .map(|(prompt, reason, named)| (prompt.clone(), reason, named.named().clone()))
            .collect();
        assert_eq!(
            disagreements,
            vec![(
                named("s1", "p1"),
                OutsideWork::MarksDisagree,
                BTreeMap::from([
                    (
                        work("W"),
                        BTreeSet::from([NamedBy::Stamp(StampSource::Variable)])
                    ),
                    (work("V"), marked_v),
                ]),
            )]
        );
        let held_back: Vec<_> = places
            .held_back()
            .map(|(prompt, reason, named)| (prompt.clone(), reason, named.named().clone()))
            .collect();
        assert_eq!(
            held_back,
            vec![(
                named("s1", "p2"),
                OutsideWork::StampUndecided,
                BTreeMap::from([(
                    work("W"),
                    BTreeSet::from([NamedBy::ToolMark(WorkMarkKey::from_sha256(&[2; 32]))])
                )]),
            )]
        );
        // The counts of the reasons and the lists are made of the same calls.
        assert_eq!(
            places.outside_calls().get(&OutsideWork::MarksDisagree),
            Some(&1)
        );
        assert_eq!(
            places.outside_calls().get(&OutsideWork::StampUndecided),
            Some(&1)
        );
        let unplaced: BTreeMap<RunStop, usize> = places.tool_marks_unplaced().collect();
        assert_eq!(unplaced.len(), RunStop::ALL.len());
        assert_eq!(
            unplaced.get(&RunStop::ToolCall(ToolCallStop::NotSeen)),
            Some(&1)
        );
        assert_eq!(unplaced.values().sum::<usize>(), 1);

        // A withdraw returns p3 to its base, and to the list.
        let withdrawn = facts_with(&[
            (p3(), PlacementSays::Work(work("W")), Basis::Stated),
            (p3(), PlacementSays::Withdraw, Basis::Stated),
        ]);
        let places = places_of(&calls, &withdrawn, &WorkMarks::default());
        let listed: Vec<PromptRef> = places
            .disagreements()
            .map(|(prompt, _, _)| prompt.clone())
            .collect();
        assert_eq!(listed, vec![named("s1", "p1"), named("s1", "p3")]);
        assert_eq!(
            places.outside_calls().get(&OutsideWork::MarksDisagree),
            Some(&2)
        );
    }

    fn statement(work_id: &str, says: WorkStated, key: u8, after: Option<u8>) -> KeptWorkStatement {
        KeptWorkStatement::new(
            StatementKey::from_sha256(&[key; 32]),
            WorkStatement::new(
                work(work_id),
                says,
                after.map(|after| StatementKey::from_sha256(&[after; 32])),
                Timestamp::from_unix_nanos(i64::from(key)),
                MadeBy::Command { made_in: None },
            ),
        )
    }

    #[test]
    fn the_statements_of_a_piece_of_work_are_one_chain_and_the_last_one_is_its_statement() {
        // Given in the reverse order: the chain is made from the names, never
        // from the order read or the time.
        let statements = WorkStatements::new(
            vec![
                statement("a", WorkStated::Dropped, 2, Some(1)),
                statement("a", WorkStated::Done, 1, None),
                statement("b", WorkStated::Done, 3, None),
            ],
            BTreeSet::new(),
        );
        match statements.of(&work("a")) {
            StatementsOf::Chain(kept) => {
                let says: Vec<WorkStated> = kept.iter().map(|one| one.statement().says()).collect();
                assert_eq!(says, [WorkStated::Done, WorkStated::Dropped]);
            }
            other => panic!("expected one chain, got {other:?}"),
        }
        assert_eq!(
            statements.last(&work("a")).map(WorkStatement::says),
            Some(WorkStated::Dropped)
        );
        assert_eq!(
            statements.last(&work("b")).map(WorkStatement::says),
            Some(WorkStated::Done)
        );
        // A piece of work with no statement has an empty chain, and no last one.
        assert_eq!(statements.of(&work("c")), StatementsOf::Chain(&[]));
        assert_eq!(statements.last(&work("c")), None);
    }

    #[test]
    fn statements_that_are_not_one_chain_are_broken_and_none_of_them_is_the_last() {
        let branch = WorkStatements::new(
            vec![
                statement("a", WorkStated::Done, 1, None),
                statement("a", WorkStated::Dropped, 2, None),
            ],
            BTreeSet::new(),
        );
        assert_eq!(
            branch.of(&work("a")),
            StatementsOf::Broken(ChainBreakage::Branch)
        );
        assert_eq!(branch.last(&work("a")), None);

        let unreached = WorkStatements::new(
            vec![
                statement("a", WorkStated::Done, 1, None),
                statement("a", WorkStated::Dropped, 3, Some(2)),
            ],
            BTreeSet::new(),
        );
        assert_eq!(
            unreached.of(&work("a")),
            StatementsOf::Broken(ChainBreakage::Unreached)
        );

        // A file under the work's name that could not be read breaks its chain
        // whatever was read, and leaves the other work as it is.
        let unread = WorkStatements::new(
            vec![
                statement("a", WorkStated::Done, 1, None),
                statement("b", WorkStated::Done, 2, None),
            ],
            BTreeSet::from([work("a"), work("c")]),
        );
        assert_eq!(
            unread.of(&work("a")),
            StatementsOf::Broken(ChainBreakage::Unread)
        );
        assert_eq!(
            unread.of(&work("c")),
            StatementsOf::Broken(ChainBreakage::Unread)
        );
        assert_eq!(unread.last(&work("a")), None);
        assert_eq!(
            unread.last(&work("b")).map(WorkStatement::says),
            Some(WorkStated::Done)
        );
    }

    /// ADR-111: a statement names work a start or a declaration made known,
    /// follows the last statement of the work, and says nothing new when it
    /// says what the last one says.
    #[test]
    fn a_statement_is_checked_against_the_known_work_and_the_last_statement() {
        let marks = mark(
            &WorkMarks::default(),
            &WorkScope::Session(session("s1")),
            WorkAsked::Start {
                work: work("started"),
                label: None,
            },
        );
        let declarations =
            WorkDeclarations::new([WorkDeclaration::new(work("declared"), None, at(1), None)]);
        let known = DeclaredWork::of(&marks, &declarations);
        let statements = WorkStatements::new(
            vec![statement("declared", WorkStated::Done, 1, None)],
            BTreeSet::from([work("unread")]),
        );
        let check = |id: &str, says: WorkStated| {
            CheckedStatement::of(
                work(id),
                says,
                at(5),
                MadeBy::Command { made_in: None },
                &known,
                &statements,
            )
        };

        // Work nothing made known is refused.
        assert_eq!(
            check("nobody", WorkStated::Done),
            Err(StatementRefused::UnknownWork(work("nobody")))
        );
        // The first statement of work a start made known follows none.
        match check("started", WorkStated::Done) {
            Ok(StatementChecked::New(checked)) => {
                assert_eq!(checked.statement().work(), &work("started"));
                assert_eq!(checked.statement().says(), WorkStated::Done);
                assert_eq!(checked.statement().after(), None);
            }
            other => panic!("expected a new statement, got {other:?}"),
        }
        // The same word as the last one is already kept: that one.
        assert_eq!(
            check("declared", WorkStated::Done),
            Ok(StatementChecked::Already(statement(
                "declared",
                WorkStated::Done,
                1,
                None
            )))
        );
        // Another word follows the last one, which stays.
        let next = match check("declared", WorkStated::Dropped) {
            Ok(StatementChecked::New(checked)) => checked,
            other => panic!("expected a new statement, got {other:?}"),
        };
        assert_eq!(
            next.statement().after(),
            Some(&StatementKey::from_sha256(&[1; 32]))
        );
        // Found under its name: the same statement is accepted, another is not.
        let same = KeptWorkStatement::new(
            StatementKey::from_sha256(&[2; 32]),
            WorkStatement::new(
                work("declared"),
                WorkStated::Dropped,
                Some(StatementKey::from_sha256(&[1; 32])),
                at(9),
                MadeBy::Command {
                    made_in: Some(session("s2")),
                },
            ),
        );
        assert_eq!(next.against(&same), Ok(()));
        let other = statement("declared", WorkStated::Done, 2, Some(1));
        assert_eq!(next.against(&other), Err(StatementRefused::Differs));
        // The writer is not compared (ADR-111, ADR-112): the same statement a
        // tool call wrote is the same statement, for a command's statement and
        // for a tool's alike.
        let by_tool_call = KeptWorkStatement::new(
            StatementKey::from_sha256(&[2; 32]),
            WorkStatement::new(
                work("declared"),
                WorkStated::Dropped,
                Some(StatementKey::from_sha256(&[1; 32])),
                at(9),
                by_tool("s2", "t2", SeenPlace::Main),
            ),
        );
        assert_eq!(next.against(&by_tool_call), Ok(()));
        let tool_next = match CheckedStatement::of(
            work("declared"),
            WorkStated::Dropped,
            at(5),
            by_tool("s1", "t1", SeenPlace::Main),
            &known,
            &statements,
        ) {
            Ok(StatementChecked::New(checked)) => checked,
            other => panic!("expected a new statement, got {other:?}"),
        };
        assert_eq!(tool_next.against(&same), Ok(()));
        assert_eq!(tool_next.against(&by_tool_call), Ok(()));
        assert_eq!(tool_next.against(&other), Err(StatementRefused::Differs));

        // Known work whose statements are not one chain takes none after them.
        let broken_known =
            WorkDeclarations::new([WorkDeclaration::new(work("unread"), None, at(1), None)]);
        assert_eq!(
            CheckedStatement::of(
                work("unread"),
                WorkStated::Done,
                at(5),
                MadeBy::Command { made_in: None },
                &DeclaredWork::of(&marks, &broken_known),
                &statements,
            ),
            Err(StatementRefused::ChainBroken {
                work: work("unread"),
                breakage: ChainBreakage::Unread,
            })
        );
    }

    #[test]
    fn the_statement_a_tool_call_made_is_found_by_its_call() {
        let kept = KeptWorkStatement::new(
            StatementKey::from_sha256(&[1; 32]),
            WorkStatement::new(
                work("a"),
                WorkStated::Done,
                None,
                at(1),
                by_tool("s1", "t1", SeenPlace::Main),
            ),
        );
        let statements = WorkStatements::new(vec![kept.clone()], BTreeSet::new());
        assert_eq!(
            statements.made_by_call(&work("a"), &tool_call("s1", "t1")),
            Some(&kept)
        );
        assert_eq!(
            statements.made_by_call(&work("a"), &tool_call("s1", "t2")),
            None
        );
        assert_eq!(
            statements.made_by_call(&work("b"), &tool_call("s1", "t1")),
            None
        );
        assert_eq!(kept.statement().made_in(), Some(&session("s1")));
    }

    #[test]
    fn a_statement_key_is_written_and_read_as_64_lowercase_hexadecimal_characters() {
        let key = StatementKey::from_sha256(&[0xab; 32]);
        assert_eq!(key.to_hex(), "ab".repeat(32));
        assert_eq!(StatementKey::from_hex(&key.to_hex()), Ok(key));
        assert_eq!(
            StatementKey::from_hex(&"AB".repeat(32)),
            Err(WorkKeyError::NotLowerHex)
        );
    }
}
