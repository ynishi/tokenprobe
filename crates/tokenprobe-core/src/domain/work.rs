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
//! PlaceFacts::works_of(calls)  the pieces of work with a call among them
//! ```
//!
//! A piece of work is received, never worked out: a mark says that work is open
//! in a scope, and the stamp of a prompt, made when the prompt is submitted,
//! says which work the prompt is in. A mark one of tokenprobe's tools makes
//! carries its tool call, and also names the work of the prompt that call's
//! route reaches, as a whole, beside the stamp (ADR-112). A call reaches its
//! work by ids alone: the prompt its place reaches ([`PlaceFacts::place_of`](super::place::PlaceFacts::place_of))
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
//!   subagent's run ([`PlaceFacts::place_of`](super::place::PlaceFacts::place_of)). Every other call is outside
//!   every piece of work, with its reason, or is a call of a main run with no
//!   prompt id: never placed by its time, its session or its neighbours.
//! - Which basis ties a call to its work by estimate is [`PlacedBy::tie`] alone:
//!   a placement of basis estimate. Every other call is tied by record.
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

use super::compare::Comparison;
use super::hex::{from_lower_hex, lower_hex};
use super::ids::{SessionId, id_newtype};
use super::label::Breakage;
use super::link::sighting::CallKey;
use super::observation::SeenPlace;
use super::place::RunStop;
use super::placement::{Basis, DeclaredWork, PathSubject, WorkDeclarations};
use super::prompt::{OutsidePrompt, PromptRef};
use super::time::Timestamp;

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

/// Who wrote a work mark (ADR-112).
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
/// without placements. Decided by [`PlaceFacts::place_of_prompt`](super::place::PlaceFacts::place_of_prompt) alone.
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
    /// The strength of the tie: `estimate` exactly when a placement of basis
    /// estimate put the call there, `record` otherwise (REQ-46). This is the
    /// one place that says which basis is an estimate.
    pub fn tie(&self) -> Tie {
        match self {
            PlacedBy::Placement(Basis::Estimate) => Tie::Estimate,
            PlacedBy::Stamp
            | PlacedBy::ToolMark
            | PlacedBy::Placement(Basis::Stated | Basis::Test) => Tie::Record,
        }
    }
}

/// How something is tied to its work: by record, or by estimate (REQ-46).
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
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::domain::ids::{AgentId, PromptId, ToolCallId};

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
}
