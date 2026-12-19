//! Work: keep the mark that starts, continues or stops a piece of work, and
//! stamp a prompt with the work open when it is submitted (REQ-40; ADR-106).
//!
//! ```text
//! mark(asked, scope, made_in)                    stamp(prompt, dir)
//!   scope_of ──────> WorkScope                     read_marks ── Err ─> Undecided
//!     a directory in no worktree ─> NoWorktree     worktree_of(dir) ─ Err ─> Undecided
//!   keep_mark(.., Command { made_in })              process.work()
//!                                                  Stamped::decide(..)
//! mark_by_tool(asked, scope, call id)  (ADR-112)    put_stamp
//!   tool_call_of(call id, Mark(tool))                 Created ─> Receipt::Stored
//!     (tool: start | continue | stop, as `asked` is)
//!     work_tool_call(id) ─> session ─ tie_of(session, id) ─> run, tool, worktree
//!     not kept | disputed | unread (the file named) | another tool, another
//!     marking tool among them ─> WorkError::ToolCall: nothing written
//!   Session ─> the call's session; Worktree ─> the tie's In(worktree), else WorktreeNotTied
//!   keep_mark(.., Tool { call, run })               Exists(first)
//!                                                     ─> Receipt::Found(first.compare)
//! keep_mark(asked, scope, by)   the one place a mark is kept
//!   read_marks ────> WorkMarks::new(store.marks())
//!   a tool's: marks.made_by_call(call) ─ Some ─> Kept::Already, nothing written
//!   clock.now() once ─> made_at
//!   CheckedMark::of(asked, scope, by, .., marks)
//!     Err(refused) ─> WorkError::Refused
//!     Ok(checked)
//!       put_mark  Created ─> read back ─> Kept::New
//!                 Exists(kept) ─ checked.against(&kept)
//!                    Ok ──> Kept::Already  (a tool's: its own mark, sent again)
//!                    Err ─> WorkError::Refused(RecordedAtOnce)
//!                           (says otherwise, or a tool's mark and another writer's kept)
//!
//! read_place_facts ── submissions, stamps, tool call records, run starts,
//!                      instructions, placements, and the marks read each file
//!                      by itself: ToolMarks::of (no chain, no declarations)
//!                      ─> PlaceFacts: the lines of the calls (export, the
//!                      sorted entries); an unreadable mark file is a file of
//!                      the place
//!   read_placements(KnownSubjects::subjects: every call of the ledger by its
//!                   request id and the prompt it carries, the submissions' and
//!                   stamps' prompts, the prompts the tool call records and the
//!                   instructions name) + KnownCommits (ADR-114): the commits
//!                   of the sightings and corrections on a path that places
//!                   commits, none on a path that places none
//!     an unread file under a subject's name ─> that subject broken (Unread)
//!     every unread placement file ─> the damaged files of the place
//!                   (the same count on every path, named or not)
//! read_work_facts ─── store.marks() once ─> the place facts (as read_place_facts)
//!                      and the chains (the cut left out: FOLLOWS_UNREAD, or
//!                      FOLLOWS_UNREAD_TOOL for a tool's), read_declarations
//!                      ─> WorkFacts: report --by work
//!                      damaged: place (unreadable marks among them), cut, declarations
//! read_statements ─── the statements (ADR-111), one chain per piece of work
//!                      an unread file under a known work's name ─> that work broken
//!
//! place(asked, calls)  (work place, one line or a batch; ADR-110)
//!   read_marks, read_declarations ─> DeclaredWork      read_stamps, submissions, calls,
//!                                                      tool call records, instructions
//!   a line naming a commit ─> repository.presence, once per commit
//!                              ─> CommitPresence ─> KnownSubjects::with_presence (ADR-114)
//!   read_placements(the subjects asked) ─> Placements  ─> KnownSubjects
//!   sent_key(key) for each key ─> the keys' files       clock.now() once
//!   CheckedBatch::of ── Err(results) ─> PlaceOutcome { results, Written::None }: nothing written
//!                    └─ Ok(batch) ─> each line in order:
//!                         put_sent_key (a new key) ─ Exists ─ against_sent ─ Err ─> Refused, stop
//!                         put_placement ─ Created ─> Kept (read back when a later line follows)
//!                                        └ Exists ─ against ─ Ok ─> Already / Err ─> Refused, stop
//!                         KeyOnly: put_sent_key alone ─ Created ─> Already
//!                                        └ Exists ─ against ─ Ok ─> Already / Err ─> Refused, stop
//!                         a store that fails ─> NotWritten, stop ─> PlaceOutcome { .., stopped_by }
//! declare(work, label)  (work declare; ADR-110)
//!   CheckedDeclaration::of ─ Already ─> the declaration kept
//!                          └ New ─> put_declaration ─> keep_once (against)
//! say(work, says, made_in)  (work say; ADR-111) ─> keep_statement(.., Command)
//! say_by_tool(work, says, call id)  (ADR-112)
//!   tool_call_of(call id, Say) ─ refused ─> SayError::ToolCall: nothing written
//!   keep_statement(.., Tool { call, run }) ─> SaidByTool { wrote: this call's? }
//! keep_statement(work, says, by)
//!   read_marks, read_declarations ─> DeclaredWork (the work known)
//!   read_statements(the work known) ─> WorkStatements    clock.now() once
//!   a tool's: statements.made_by_call(work, call) ─ Some ─> Already, nothing written
//!   CheckedStatement::of ─ Err ─> SayError::Refused: nothing written
//!                        ├ Already(last) ─> the last statement, nothing written
//!                        └ New ─> put_statement ─> keep_once (against: the
//!                                 work, says and after; never the writer)
//! ```
//!
//! Invariants:
//!
//! - Every judgement is the domain's: whether a mark is accepted and which mark
//!   it follows is `CheckedMark::of`, whether the marks make one chain per scope
//!   is `WorkMarks::new`, and what a prompt is stamped with is `Stamped::decide`.
//!   The store never compares (ADR-38).
//! - Nothing is written for a mark that is refused. A mark written stays.
//! - Whether the records of a tool call let one of tokenprobe's tools write is
//!   `tool_call_of` alone, for a mark and for a statement; the session, the run
//!   and the worktree come from those records and never from the server's
//!   environment or directory (ADR-112). A tool call keeps at most one mark
//!   and one statement of a piece of work.
//! - A stamp is written for every prompt the hook takes, whatever could be read:
//!   what could not be read is the stamp's own value (`Undecided`), so a hook
//!   that ran and could not decide is told apart from no hook.
//! - A stamp received again leaves the first one as the stamp of the prompt;
//!   the receipt says whether the second said the same.
//!
//! # Errors
//!
//! [`WorkError`] says which step failed: `Marks` ([`ReadMarksError`]), `Store`
//! and `Clock` ([`crate::app::ports`]), `Repository` (the worktree could not be
//! asked), `NoWorktree` (the directory is in none), `Refused` (the message says
//! why and what to do; nothing was written), and `KeptUnread` and `Lost`, after
//! the mark was written ([`WorkError::was_written`]). [`stamp`] fails only with
//! [`StoreError`], when the stamp itself cannot be written. [`read_place_facts`]
//! fails with [`StoreError`] alone; [`read_work_facts`] with [`ReadWorkError`].
//! [`say`] fails with [`SayError`]: `Refused` (the message says why and what to
//! do; nothing was written), and `KeptUnread` and `Lost` after the statement
//! was written ([`SayError::was_written`]). [`mark_by_tool`] and
//! [`say_by_tool`] fail as [`mark`] and [`say`] do, and with `ToolCall`
//! ([`ToolCallRefused`]) when the records the hook kept before the call do not
//! let the tool write: nothing was written.

use std::collections::{BTreeMap, BTreeSet};

use crate::app::calls::ReadError;
use crate::app::hook::{Receipt, receive_once};
use crate::app::kept::{KeepOutcome, Kept, keep_once};
use crate::app::ports::hook::{RepositoryError, WorkingDir};
use crate::app::ports::outcome::RepositoryEvidence;
use crate::app::ports::placement::PlacementStore;
use crate::app::ports::statement::StatementStore;
use crate::app::ports::tie::{InstructionStore, Lookup, RunStartStore, ToolCallStore};
use crate::app::ports::work::{ProcessWork, WorkStore, Worktrees};
use crate::app::ports::{AdapterId, Clock, ClockError, PutOutcome, StoreError, SubmissionStore};
use crate::domain::call::Calls;
use crate::domain::commit::CommitHash;
use crate::domain::ids::{BatchId, SessionId, ToolCallId, WriterName};
use crate::domain::link::correction::Corrections;
use crate::domain::link::links::KeptSightings;
use crate::domain::link::sighting::CallKey;
use crate::domain::nonempty::NonEmpty;
use crate::domain::observation::SeenPlace;
use crate::domain::place::{PlaceFacts, ToolMarks};
use crate::domain::placement::{
    Checked, CheckedBatch, CheckedDeclaration, CheckedPlacement, CommitPresence,
    DeclarationChecked, DeclaredWork, KnownSubjects, LineResult, PlacementAsked, PlacementKey,
    PlacementSubject, Placements, SentKey, SubjectAsked, WorkDeclaration, WorkDeclarations,
    Written,
};
use crate::domain::prompt::{PromptRef, Submissions};
use crate::domain::tie::{CarriedPrompt, MarkTool, NoCallWorktree, TiedCall, ToolCallTie};
use crate::domain::uncounted::{Damaged, DamagedFile, cut_after_unread};
use crate::domain::work::WorkLabel;
use crate::domain::work::{
    BrokenWorkMarks, CheckedMark, CheckedStatement, KeptWorkMark, KeptWorkStatement, MadeBy,
    PromptStamp, StampField, Stamped, Stamps, StatementChecked, StatementRefused, StatementsOf,
    Undecided, WorkAsked, WorkId, WorkMarks, WorkRefused, WorkScope, WorkStated, WorkStatements,
    WorktreeSeen,
};

/// The ports a work mark is kept through, and the adapter it is kept as.
pub struct WorkPorts<'a> {
    /// The work marks.
    pub store: &'a dyn WorkStore,
    /// The work declarations, whose labels a start is checked against.
    pub declarations: &'a dyn PlacementStore,
    /// What tells the worktree of a directory.
    pub worktrees: &'a dyn Worktrees,
    /// The time a mark is made at.
    pub clock: &'a dyn Clock,
    /// The adapter the mark is kept as.
    pub adapter: &'a AdapterId,
}

/// The ports a prompt is stamped through, and the adapter it is kept as.
pub struct StampPorts<'a> {
    /// The work marks and the stamps.
    pub store: &'a dyn WorkStore,
    /// What tells the worktree of a directory.
    pub worktrees: &'a dyn Worktrees,
    /// The variable of the agent's environment.
    pub process: &'a dyn ProcessWork,
    /// The adapter the stamp is kept as.
    pub adapter: &'a AdapterId,
}

/// The scope a command names, before the worktree of its directory is told.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ScopeAsked {
    /// The prompts of this session.
    Session(SessionId),
    /// The worktree this directory is in.
    WorktreeOf(WorkingDir),
}

/// Why the work marks could not be read.
#[derive(Debug, thiserror::Error)]
pub enum ReadMarksError {
    /// The store failed.
    #[error(transparent)]
    Store(#[from] StoreError),
    /// The marks of a scope are not one chain. The message names the marks to
    /// move out of the ledger.
    #[error(transparent)]
    Broken(#[from] BrokenWorkMarks),
}

/// Why a work mark could not be kept, or a scope could not be told.
#[derive(Debug, thiserror::Error)]
pub enum WorkError {
    /// The work marks could not be read.
    #[error(transparent)]
    Marks(#[from] ReadMarksError),
    /// A store failed.
    #[error(transparent)]
    Store(#[from] StoreError),
    /// The clock could not be read.
    #[error(transparent)]
    Clock(#[from] ClockError),
    /// The worktree of the directory could not be asked.
    #[error(transparent)]
    Repository(#[from] RepositoryError),
    /// The directory is in no worktree, so it names no scope.
    #[error(
        "this directory is in no worktree; run the command inside a repository, or name a session \
         with `--session`"
    )]
    NoWorktree,
    /// Work mark files cannot be read, so what a scope has open cannot be told
    /// and no mark is added. The scope of an unreadable file is not known, so
    /// any such file stops every mark.
    #[error(
        "{} work mark file(s) of the ledger cannot be read, the first is {}, so what is open cannot \
         be told; `tokenprobe work status` lists them: restore them from a backup, or move them \
         out of the ledger, and run the command again",
        .count,
        .first
    )]
    DamagedMarks {
        /// How many work mark files cannot be read, those left out because they
        /// follow one included.
        count: u64,
        /// Where the first of them is, below the ledger.
        first: String,
    },
    /// The mark is not accepted.
    #[error(transparent)]
    Refused(#[from] WorkRefused),
    /// The records of the tool call do not let one of tokenprobe's tools write
    /// (ADR-112): nothing was written.
    #[error(transparent)]
    ToolCall(#[from] ToolCallRefused),
    /// The mark was written, and the marks could not be read again to find it.
    #[error("the work marks cannot be read again after the mark was written")]
    KeptUnread(#[source] ReadMarksError),
    /// The mark was written and is not among the marks read again.
    #[error("the work mark written is not among the marks read again")]
    Lost,
}

impl WorkError {
    /// Whether the mark was written before this failed.
    pub fn was_written(&self) -> bool {
        matches!(self, Self::KeptUnread(_) | Self::Lost)
    }
}

/// Why the records the hook kept before a call of one of tokenprobe's tools do
/// not let the tool write (ADR-112). Nothing is written for any of them.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum ToolCallRefused {
    /// No work tool call or no tie is kept for the call: the hook did not take
    /// tokenprobe's tool.
    #[error(
        "the hook kept no record of this call of tokenprobe's tool, so it is tied to no prompt; \
         install the settings `tokenprobe setup --print` prints, register the server under the \
         name `tokenprobe`, and call the tool again"
    )]
    NotTied,
    /// The id of the call was kept for two sessions: its session cannot be
    /// told.
    #[error(
        "the id of this tool call was kept for two sessions, so the session it was made in cannot \
         be told; nothing was written"
    )]
    CallIdInSessions,
    /// Two different ties were kept for the call: its run cannot be told.
    #[error(
        "two different records were kept for this tool call, so the run it was made in cannot be \
         told; nothing was written"
    )]
    TieDisputed,
    /// A file that may hold the records of the call cannot be read: the
    /// record of the call itself, or a dispute file of its kind, which may be
    /// of this call (whose call a damaged dispute is of cannot be told, so it
    /// is not guessed). The file is named, below the ledger.
    #[error(
        "a file that may hold the record of this tool call cannot be read: {}; restore it from a \
         backup, or move it out of the ledger, and call the tool again",
        .0.location()
    )]
    TieUnread(DamagedFile),
    /// The tie of the call is of another tool than the one called.
    #[error("the record of this tool call is of another tool; nothing was written")]
    OtherTool,
    /// A mark of the worktree was asked, and the tie names no worktree.
    #[error(
        "the hook found no worktree for the directory of this call; mark the session instead, or \
         call the tool from inside a repository"
    )]
    WorktreeNotTied(NoCallWorktree),
}

/// Which of tokenprobe's tools the records of a call must be of.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum WantedTool {
    /// This tool that marks work.
    Mark(MarkTool),
    /// The tool that states work done or dropped.
    Say,
}

/// Why the records of a tool call could not be read for a tool.
enum ToolCallError {
    Store(StoreError),
    Refused(ToolCallRefused),
}

impl From<StoreError> for ToolCallError {
    fn from(error: StoreError) -> Self {
        Self::Store(error)
    }
}

impl From<ToolCallError> for WorkError {
    fn from(error: ToolCallError) -> Self {
        match error {
            ToolCallError::Store(error) => Self::Store(error),
            ToolCallError::Refused(refused) => Self::ToolCall(refused),
        }
    }
}

impl From<ToolCallError> for SayError {
    fn from(error: ToolCallError) -> Self {
        match error {
            ToolCallError::Store(error) => Self::Store(error),
            ToolCallError::Refused(refused) => Self::ToolCall(refused),
        }
    }
}

/// The one place that reads a tool call's records for one of tokenprobe's
/// tools (ADR-112): the work tool call of `call`, which gives its session, then
/// the tie of the session and the id, which must be of `wanted`. The tie gives
/// the run, the tool (with the worktree, for a marking tool) and the prompt id
/// the hook's input carried. Nothing of the server's environment is read.
fn tool_call_of(
    call: &ToolCallId,
    wanted: WantedTool,
    store: &dyn ToolCallStore,
) -> Result<ToolCallTie, ToolCallError> {
    let refused = |why| Err(ToolCallError::Refused(why));
    let session = match store.work_tool_call(call)? {
        Lookup::Kept(kept) => kept.session().clone(),
        Lookup::Disputed => return refused(ToolCallRefused::CallIdInSessions),
        Lookup::NotSeen => return refused(ToolCallRefused::NotTied),
        Lookup::Damaged(file) => return refused(ToolCallRefused::TieUnread(file)),
    };
    let key = CallKey::new(session, call.clone());
    let tie = match store.tie_of(&key)? {
        Lookup::Kept(tie) => tie,
        Lookup::Disputed => return refused(ToolCallRefused::TieDisputed),
        Lookup::NotSeen => return refused(ToolCallRefused::NotTied),
        Lookup::Damaged(file) => return refused(ToolCallRefused::TieUnread(file)),
    };
    let fits = match (wanted, tie.tool()) {
        (WantedTool::Mark(wanted), TiedCall::WorkMark { tool, .. }) => wanted == *tool,
        (WantedTool::Say, TiedCall::WorkSay) => true,
        _ => false,
    };
    if !fits {
        return refused(ToolCallRefused::OtherTool);
    }
    Ok(tie)
}

/// What keeping a work mark came to.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Marked {
    kept: KeepOutcome<KeptWorkMark>,
    closed: Option<WorkId>,
}

impl Marked {
    /// The mark as the ledger holds it, and how it was kept.
    pub fn kept(&self) -> &KeepOutcome<KeptWorkMark> {
        &self.kept
    }

    /// The work the mark closed: the work that was open, when the mark stopped
    /// it or started another.
    pub fn closed(&self) -> Option<&WorkId> {
        self.closed.as_ref()
    }
}

/// The reason given for a mark left out because one before it in its chain
/// cannot be read.
const FOLLOWS_UNREAD: &str =
    "it follows a work mark that cannot be read, so it is left out with that one";

/// The reason given for a mark of one of tokenprobe's tools left out of its
/// chain because one before it cannot be read: it still places the prompt its
/// tool call reaches, which reads no chain (ADR-112).
const FOLLOWS_UNREAD_TOOL: &str = "it follows a work mark that cannot be read, so it is left out of \
                                   its scope's chain with that one; as a mark of one of \
                                   tokenprobe's tools it still places the prompt its tool call \
                                   reaches";

/// Every work mark kept, put in one chain for each scope, and the files that
/// could not be read (ADR-85).
///
/// A mark that cannot be read costs itself and every mark that follows it in
/// its chain: each of those is left out of the chain and counted with it as a
/// damaged file.
///
/// # Errors
///
/// [`ReadMarksError`]: the store failed, or the marks of a scope are not one
/// chain.
pub fn read_marks(store: &dyn WorkStore) -> Result<(WorkMarks, Damaged), ReadMarksError> {
    let (kept, mut damaged) = store.marks()?.into_parts();
    let (marks, cut) = chain_marks(kept, &damaged, store)?;
    damaged.absorb(cut);
    Ok((marks, damaged))
}

/// The marks `kept` put in one chain for each scope, and the readable marks
/// left out because one before them, among the files of `unread`, cannot be
/// read (the cut), each with its reason.
fn chain_marks(
    kept: Vec<KeptWorkMark>,
    unread: &Damaged,
    store: &dyn WorkStore,
) -> Result<(WorkMarks, Damaged), BrokenWorkMarks> {
    let unread: BTreeSet<String> = unread
        .files()
        .iter()
        .map(|file| file.location().to_owned())
        .collect();
    let (standing, cut) = cut_after_unread(
        kept,
        KeptWorkMark::key,
        |item| item.mark().after(),
        |key| unread.contains(&store.mark_location(key)),
    );
    let mut damaged = Damaged::default();
    for item in cut {
        let reason = match item.mark().by() {
            MadeBy::Command { .. } => FOLLOWS_UNREAD,
            MadeBy::Tool { .. } => FOLLOWS_UNREAD_TOOL,
        };
        damaged.push(DamagedFile::new(
            store.mark_location(item.key()),
            reason.to_owned(),
        ));
    }
    Ok((WorkMarks::new(standing)?, damaged))
}

/// Every stamp kept, and the files that could not be read.
///
/// # Errors
///
/// [`StoreError`]: the store failed.
pub fn read_stamps(store: &dyn WorkStore) -> Result<(Stamps, Damaged), StoreError> {
    let (kept, damaged) = store.stamps()?.into_parts();
    Ok((Stamps::new(kept), damaged))
}

/// Why the facts of work could not be read.
#[derive(Debug, thiserror::Error)]
pub enum ReadWorkError {
    /// The calls of the whole ledger, whose request ids and prompts name the
    /// subjects of the placements, could not be read (the caller reads them).
    #[error("the calls of the ledger cannot be read")]
    Calls(#[source] ReadError),
    /// The prompt submissions or the prompt stamps could not be read.
    #[error(transparent)]
    Store(#[from] StoreError),
    /// The work marks could not be read.
    #[error(transparent)]
    Marks(#[from] ReadMarksError),
}

/// Reads what a place on the axis of work is decided from: the prompt
/// submissions, the prompt stamps, the records of tool calls, the starts of
/// subagents' runs, the instructions their calls answer, the work placements
/// and the marks of tokenprobe's tools, of the whole ledger, with the files of
/// those kinds that could not be read (ADR-112). The marks are read each file
/// by itself: whether the marks of a scope make one chain is not checked, so
/// marks that are not one chain do not stop the lines of the calls (ADR-108).
/// A work mark file that cannot be read is among the files of the place,
/// since whether a tool made it cannot be read. The work declarations are not
/// read, so a declaration file that cannot be read changes no place (ADR-110).
/// A ledger with none of the records of runs or of the placements gives empty
/// ones.
///
/// A placement file that cannot be read is counted with the others, and the
/// subject whose name it is filed under is broken (ADR-110). `calls` are every
/// call of the ledger, whatever range the caller places, so that the same
/// file breaks the same subject for every command. The subjects looked for
/// are the calls by their request ids, the prompts those calls carry, the
/// prompts of the submissions and of the stamps, and the prompts a route
/// reaches through the records of runs: those the hook's ties and the main
/// run's tool uses carry, and those the instructions of the main run name
/// ([`read_placements`] adds the subjects of the placements read). A file
/// under no such name places nothing and is counted only.
///
/// # Errors
///
/// [`StoreError`]: one of the kinds could not be listed.
#[expect(
    clippy::too_many_arguments,
    reason = "each is a store of a kind the place reads, or the commits it names; grouping them would only move the list"
)]
pub fn read_place_facts(
    calls: &Calls,
    submissions: &dyn SubmissionStore,
    work: &dyn WorkStore,
    records: &dyn ToolCallStore,
    starts: &dyn RunStartStore,
    instructions: &dyn InstructionStore,
    placements: &dyn PlacementStore,
    commits: &KnownCommits,
) -> Result<PlaceFacts, StoreError> {
    let (marks, unread_marks) = work.marks()?.into_parts();
    place_facts_from(
        calls,
        submissions,
        work,
        records,
        starts,
        instructions,
        placements,
        ToolMarks::of(marks),
        unread_marks,
        commits,
    )
}

/// The commits a read of placements can name a file by, apart from the
/// placements read: those the ledger's sightings claim by their full hash and
/// its corrections hold, on a path that places commits; none on a path that
/// places none (ADR-114).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct KnownCommits(BTreeSet<CommitHash>);

impl KnownCommits {
    /// The commits `sightings` claim by their full hash and `corrections`
    /// hold. A short hash names no commit here: it is resolved by the
    /// repository at the hook and not when the ledger is read (ADR-60).
    pub fn of(sightings: &KeptSightings, corrections: &Corrections) -> Self {
        let claimed = sightings
            .iter()
            .flat_map(|claimed| claimed.claims().commits().keys().cloned());
        let corrected = corrections.iter().map(|(commit, _)| commit.clone());
        Self(claimed.chain(corrected).collect())
    }

    /// No commit: what a path that places no commit passes. A commit's chain
    /// decides no place of a call or a prompt, so such a path loses nothing.
    pub fn none() -> Self {
        Self::default()
    }

    /// Each commit as the subject of a placement.
    pub fn subjects(&self) -> impl Iterator<Item = PlacementSubject> + '_ {
        self.0.iter().cloned().map(PlacementSubject::Commit)
    }
}

/// The stores what a ledger holds about work is read from
/// ([`read_work_facts`]): what a use case that places commits reads them
/// through (ADR-114).
pub struct WorkFactPorts<'a> {
    /// The prompt submissions.
    pub submissions: &'a dyn SubmissionStore,
    /// The work marks and the prompt stamps.
    pub work: &'a dyn WorkStore,
    /// The records of tool calls.
    pub records: &'a dyn ToolCallStore,
    /// The run starts.
    pub starts: &'a dyn RunStartStore,
    /// The instructions.
    pub instructions: &'a dyn InstructionStore,
    /// The placements and the declarations.
    pub placements: &'a dyn PlacementStore,
}

impl WorkFactPorts<'_> {
    /// [`read_work_facts`] over these stores.
    ///
    /// # Errors
    ///
    /// [`ReadWorkError`]: a store failed, or the marks of a scope are not one
    /// chain.
    pub fn read(&self, calls: &Calls, commits: &KnownCommits) -> Result<WorkFacts, ReadWorkError> {
        read_work_facts(
            calls,
            self.submissions,
            self.work,
            self.records,
            self.starts,
            self.instructions,
            self.placements,
            commits,
        )
    }
}

/// [`read_place_facts`], over the marks of tools and the unreadable mark files
/// a read of the marks gave, so that [`read_work_facts`] reads the marks once.
#[allow(clippy::too_many_arguments)]
fn place_facts_from(
    calls: &Calls,
    submissions: &dyn SubmissionStore,
    work: &dyn WorkStore,
    records: &dyn ToolCallStore,
    starts: &dyn RunStartStore,
    instructions: &dyn InstructionStore,
    placements: &dyn PlacementStore,
    tool_marks: ToolMarks,
    unread_marks: Damaged,
    commits: &KnownCommits,
) -> Result<PlaceFacts, StoreError> {
    let (kept, mut damaged) = submissions.submissions()?.into_parts();
    let (stamped, damaged_stamps) = work.stamps()?.into_parts();
    damaged.absorb(damaged_stamps);
    let (records, damaged_records) = records.tool_call_records()?.into_parts();
    damaged.absorb(damaged_records);
    let (starts, damaged_starts) = starts.run_starts()?.into_parts();
    damaged.absorb(damaged_starts);
    let (instructions, damaged_instructions) = instructions.call_instructions()?.into_parts();
    damaged.absorb(damaged_instructions);
    let submissions = Submissions::new(kept);
    let stamps = Stamps::new(stamped);
    // The subjects `work place` knows, so that a reader and the intake know
    // the same prompts (ADR-110).
    let known: Vec<PlacementSubject> =
        KnownSubjects::of(calls, &submissions, &stamps, &records, &instructions)
            .subjects()
            .chain(commits.subjects())
            .collect();
    // A placement decides a place, so its file that cannot be read is among
    // the files of the place (ADR-110), whether or not a name of `commits`
    // tells its subject: the count is the same on every path (ADR-114).
    let (placements, damaged_placements) = read_placements(placements, known)?;
    damaged.absorb(damaged_placements);
    // A mark of a tool decides a place, and whether an unreadable mark file was
    // a tool's cannot be read, so every such file is among those of the place
    // (ADR-112).
    damaged.absorb(unread_marks);
    Ok(PlaceFacts::new(
        submissions,
        stamps,
        records,
        starts,
        instructions,
        placements,
        tool_marks,
        damaged,
    ))
}

/// What a ledger holds about work, read once: the facts a call is placed by
/// ([`PlaceFacts`]), the work marks and the work declarations. Each file that
/// could not be read is held once: a file of the place facts in them (the
/// placement files and the work mark files that cannot be read among them), a
/// readable mark left out of its chain (the cut) beside the marks, a
/// declaration file beside the declarations.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WorkFacts {
    placed: PlaceFacts,
    marks: WorkMarks,
    mark_damaged: Damaged,
    declarations: WorkDeclarations,
    declaration_damaged: Damaged,
}

impl WorkFacts {
    /// The facts a call is placed by; [`PlaceFacts::place_of`] says where.
    pub fn placed(&self) -> &PlaceFacts {
        &self.placed
    }

    /// The work marks.
    pub fn marks(&self) -> &WorkMarks {
        &self.marks
    }

    /// The work declarations; one whose file cannot be read is not among them
    /// (ADR-110).
    pub fn declarations(&self) -> &WorkDeclarations {
        &self.declarations
    }

    /// The readable work marks left out of their chain (the cut): a mark file
    /// that could not be read is among the files of `placed`, not here.
    pub fn mark_damaged(&self) -> &Damaged {
        &self.mark_damaged
    }

    /// The work declaration files that could not be read: a declaration
    /// decides no place, so they are not among the files of `placed`
    /// (ADR-110).
    pub fn declaration_damaged(&self) -> &Damaged {
        &self.declaration_damaged
    }

    /// The files of the place facts (the placement files and the work mark
    /// files among them), the readable marks left out of their chain and the
    /// work declaration files of the whole ledger that could not be read: those
    /// of `placed`, then the marks left out, then the declaration files; each
    /// once. A declaration decides no place, so its files are here and not
    /// among those of `placed` (ADR-110).
    pub fn damaged(&self) -> impl Iterator<Item = &DamagedFile> + '_ {
        self.placed
            .damaged()
            .files()
            .iter()
            .chain(self.mark_damaged.files())
            .chain(self.declaration_damaged.files())
    }
}

/// Reads what the ledger holds about work: [`read_place_facts`], then the marks
/// and the declarations.
///
/// # Errors
///
/// [`ReadWorkError`]: a store failed, or the marks of a scope are not one chain.
#[expect(
    clippy::too_many_arguments,
    reason = "each is a store of a kind the place reads, or the commits it names; grouping them would only move the list"
)]
pub fn read_work_facts(
    calls: &Calls,
    submissions: &dyn SubmissionStore,
    work: &dyn WorkStore,
    records: &dyn ToolCallStore,
    starts: &dyn RunStartStore,
    instructions: &dyn InstructionStore,
    placements: &dyn PlacementStore,
    commits: &KnownCommits,
) -> Result<WorkFacts, ReadWorkError> {
    // The marks are read once: the place takes the marks of tools and the
    // unreadable files, the chain takes the marks and leaves out the cut.
    let (kept, unread_marks) = work.marks()?.into_parts();
    let (marks, mark_damaged) =
        chain_marks(kept.clone(), &unread_marks, work).map_err(ReadMarksError::from)?;
    let placed = place_facts_from(
        calls,
        submissions,
        work,
        records,
        starts,
        instructions,
        placements,
        ToolMarks::of(kept),
        unread_marks,
        commits,
    )?;
    let (declarations, declaration_damaged) = read_declarations(placements)?;
    Ok(WorkFacts {
        placed,
        marks,
        mark_damaged,
        declarations,
        declaration_damaged,
    })
}

/// The scope `asked` names: a session as it is, a directory as its worktree.
///
/// # Errors
///
/// [`WorkError::Repository`]: the worktree could not be asked;
/// [`WorkError::NoWorktree`]: the directory is in none.
pub fn scope_of(asked: ScopeAsked, worktrees: &dyn Worktrees) -> Result<WorkScope, WorkError> {
    match asked {
        ScopeAsked::Session(session) => Ok(WorkScope::Session(session)),
        ScopeAsked::WorktreeOf(dir) => match worktrees.worktree_of(&dir)? {
            Some(worktree) => Ok(WorkScope::Worktree(worktree)),
            None => Err(WorkError::NoWorktree),
        },
    }
}

/// Keeps the mark a command `asked` makes in `scope`, after the scope's last
/// mark, or says why it is not accepted. `made_in` is the session the agent's
/// environment names for the command, if any: data of the mark, kept as
/// [`MadeBy::Command`].
///
/// # Errors
///
/// [`WorkError`], each variant as its doc says.
pub fn mark(
    asked: WorkAsked,
    scope: ScopeAsked,
    made_in: Option<SessionId>,
    ports: &WorkPorts<'_>,
) -> Result<Marked, WorkError> {
    let scope = scope_of(scope, ports.worktrees)?;
    keep_mark(asked, scope, MadeBy::Command { made_in }, ports)
}

/// The scope one of tokenprobe's marking tools is asked for: the session of
/// the tool call, or the worktree the hook found for its directory (ADR-112).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ToolScope {
    /// The session the tool call was made in.
    Session,
    /// The worktree of the call's directory, as the call's tie names it.
    Worktree,
}

/// The ports a mark of one of tokenprobe's tools is kept through: those of a
/// mark, and the records the hook kept before the call.
pub struct ToolMarkPorts<'a> {
    /// The ports of a mark.
    pub work: WorkPorts<'a>,
    /// The work tool calls and the ties.
    pub tool_calls: &'a dyn ToolCallStore,
}

/// What a mark of one of tokenprobe's tools came to: the mark, and the tool
/// call it is tied to (its session and id, and its run), with the prompt id
/// the hook's input carried. `marked` is `Kept::Already` with no closed work
/// when this tool call's mark was kept before (a call sent again changes
/// nothing).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MarkedByTool {
    marked: Marked,
    call: CallKey,
    run: SeenPlace,
    carried: CarriedPrompt,
}

impl MarkedByTool {
    /// What keeping the mark came to.
    pub fn marked(&self) -> &Marked {
        &self.marked
    }

    /// The tool call the mark is tied to.
    pub fn call(&self) -> &CallKey {
        &self.call
    }

    /// The run the tool call was made in, as its tie says.
    pub fn run(&self) -> &SeenPlace {
        &self.run
    }

    /// What the hook's input said of the prompt the call was made in: data of
    /// the answer, read by no placement (the route decides the prompt).
    pub fn carried(&self) -> &CarriedPrompt {
        &self.carried
    }
}

/// Keeps the mark `asked` makes for one of tokenprobe's tools, tied to the
/// tool call `call` (ADR-112). The session, the run and the worktree are read
/// from the records the hook kept before the call ([`ToolCallRefused`] when
/// they do not let the tool write); never from the server's environment or
/// directory.
///
/// # Errors
///
/// [`WorkError`], each variant as its doc says; `ToolCall` and `Refused`
/// write nothing.
pub fn mark_by_tool(
    asked: WorkAsked,
    scope: ToolScope,
    call: ToolCallId,
    ports: &ToolMarkPorts<'_>,
) -> Result<MarkedByTool, WorkError> {
    let tool = match &asked {
        WorkAsked::Start { .. } => MarkTool::Start,
        WorkAsked::Continue(_) => MarkTool::Continue,
        WorkAsked::Stop => MarkTool::Stop,
    };
    let tie = tool_call_of(&call, WantedTool::Mark(tool), ports.tool_calls)?;
    let scope = match (scope, tie.tool()) {
        (ToolScope::Session, _) => WorkScope::Session(tie.key().session().clone()),
        (ToolScope::Worktree, TiedCall::WorkMark { worktree, .. }) => WorkScope::Worktree(
            worktree
                .worktree()
                .map_err(ToolCallRefused::WorktreeNotTied)?,
        ),
        // `tool_call_of` gave a tie of a marking tool.
        (ToolScope::Worktree, _) => return Err(ToolCallRefused::OtherTool.into()),
    };
    let by = MadeBy::Tool {
        call: tie.key().clone(),
        run: tie.run().clone(),
    };
    let marked = keep_mark(asked, scope, by, &ports.work)?;
    Ok(MarkedByTool {
        marked,
        call: tie.key().clone(),
        run: tie.run().clone(),
        carried: tie.prompt().clone(),
    })
}

/// The one place a mark is kept, for a command and for a tool: after the
/// scope's last mark, or found kept.
///
/// For a tool's mark, the mark this tool call made, when one is kept, is the
/// answer and nothing is written (a call sent again, even after the head of
/// the chain moved on). The mark found under the name the new one would take
/// is judged by [`CheckedMark::against`]: for a tool's mark it is the same only
/// when the same tool call made it, so another writer's mark there refuses it
/// as recorded at once; a command's mark compares what it says alone (ADR-94).
fn keep_mark(
    asked: WorkAsked,
    scope: WorkScope,
    by: MadeBy,
    ports: &WorkPorts<'_>,
) -> Result<Marked, WorkError> {
    let (marks, damaged) = read_marks(ports.store)?;
    if let Some(first) = damaged.files().first() {
        return Err(WorkError::DamagedMarks {
            count: damaged.count(),
            first: first.location().to_owned(),
        });
    }
    if let Some(call) = by.tool_call()
        && let Some(found) = marks.made_by_call(call)
    {
        return Ok(Marked {
            kept: KeepOutcome::of(Kept::Already, found.clone()),
            closed: None,
        });
    }
    // A declaration file that cannot be read is a work not declared (ADR-110).
    let (declarations, _) = read_declarations(ports.declarations)?;
    let made_at = ports.clock.now()?;
    let by_tool = by.tool_call().is_some();
    let checked = CheckedMark::of(asked, scope, by, made_at, &marks, &declarations)?;
    let put = ports.store.put_mark(&checked, ports.adapter)?;
    let kept = keep_once(
        put,
        || {
            let (now, _) = read_marks(ports.store).map_err(WorkError::KeptUnread)?;
            let wanted = checked.mark();
            now.chain(wanted.scope())
                .iter()
                .find(|kept| kept.mark().after() == wanted.after())
                .cloned()
                .ok_or(WorkError::Lost)
        },
        |found| checked.against(found).map_err(WorkError::from),
    )?;
    // A tool's mark found kept was made by this tool call (any other writer's
    // is refused): the call was sent again, and it closed nothing.
    let closed = match kept.kept() {
        Kept::Already if by_tool => None,
        Kept::New | Kept::Already => checked.closed().cloned(),
    };
    Ok(Marked { kept, closed })
}

/// Every work declaration kept, and the declaration files that could not be
/// read. A declaration that cannot be read is a work not declared (ADR-110).
///
/// # Errors
///
/// [`StoreError`]: the store failed.
pub fn read_declarations(
    store: &dyn PlacementStore,
) -> Result<(WorkDeclarations, Damaged), StoreError> {
    let (kept, damaged) = store.declarations()?.into_parts();
    Ok((WorkDeclarations::new(kept), damaged))
}

/// Every work placement kept, put in one chain for each subject, and the
/// placement files that could not be read (ADR-85).
///
/// A file that cannot be read is filed under the name of its subject: the one
/// place that turns that name back into a subject. `subjects` are the subjects
/// the caller knows; with the subjects of the placements read, each is named
/// through [`PlacementStore::subject_name`], and a subject whose name a file
/// that could not be read is under is broken ([`Placements::new`]). A file
/// under a name no subject has places nothing and is counted only.
///
/// # Errors
///
/// [`StoreError`]: the store failed.
pub fn read_placements(
    store: &dyn PlacementStore,
    subjects: impl IntoIterator<Item = PlacementSubject>,
) -> Result<(Placements, Damaged), StoreError> {
    let found = store.placements()?;
    let names: BTreeMap<String, PlacementSubject> = subjects
        .into_iter()
        .chain(
            found
                .kept
                .iter()
                .map(|kept| kept.placement().subject().clone()),
        )
        .map(|subject| (store.subject_name(&subject), subject))
        .collect();
    let mut unread = BTreeSet::new();
    let mut damaged = Damaged::default();
    for (name, file) in found.unread {
        if let Some(subject) = names.get(&name) {
            unread.insert(subject.clone());
        }
        damaged.push(file);
    }
    Ok((Placements::new(found.kept, unread), damaged))
}

/// Every work statement kept, put in one chain for each piece of work, and the
/// statement files that could not be read (ADR-85, ADR-111).
///
/// A file that cannot be read is filed under the name of its work: the one
/// place that turns that name back into a piece of work. `works` are the
/// pieces of work the caller knows; with the works of the statements read, each
/// is named by the store, and a file under one of those names breaks that
/// work's chain. A file under a name no known work has is counted and breaks
/// nothing, since its work cannot be told. A ledger with no statement gives
/// none.
///
/// # Errors
///
/// [`StoreError`]: the store failed.
pub fn read_statements(
    store: &dyn StatementStore,
    works: impl IntoIterator<Item = WorkId>,
) -> Result<(WorkStatements, Damaged), StoreError> {
    let found = store.statements()?;
    let names: BTreeMap<String, WorkId> = works
        .into_iter()
        .chain(
            found
                .kept
                .iter()
                .map(|kept| kept.statement().work().clone()),
        )
        .map(|work| (store.work_name(&work), work))
        .collect();
    let mut unread = BTreeSet::new();
    let mut damaged = Damaged::default();
    for (name, file) in found.unread {
        if let Some(work) = names.get(&name) {
            unread.insert(work.clone());
        }
        damaged.push(file);
    }
    Ok((WorkStatements::new(found.kept, unread), damaged))
}

/// The ports work placements are received through, and the adapter they are
/// kept as.
pub struct PlacePorts<'a> {
    /// The placements, their senders' keys and the declarations.
    pub placements: &'a dyn PlacementStore,
    /// The work marks and the prompt stamps.
    pub work: &'a dyn WorkStore,
    /// The prompt submissions.
    pub submissions: &'a dyn SubmissionStore,
    /// The records of tool calls, whose prompts a route reaches.
    pub records: &'a dyn ToolCallStore,
    /// The instructions, whose prompts a route reaches.
    pub instructions: &'a dyn InstructionStore,
    /// The repository the evidence is read from: asked, when a line names a
    /// commit, whether it has that commit (ADR-114).
    pub repository: &'a dyn RepositoryEvidence,
    /// The time the placements are received at.
    pub clock: &'a dyn Clock,
    /// The adapter they are kept as.
    pub adapter: &'a AdapterId,
}

/// What `work place` asks: its lines (one, or those of standard input), the
/// name its writer gives, the batch it names, and the session the command ran
/// in, as data.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PlaceAsked {
    /// The placements, in the order given.
    pub lines: Vec<PlacementAsked>,
    /// The name the writer gives.
    pub writer: WriterName,
    /// The batch, when one is named.
    pub batch: Option<BatchId>,
    /// The session the agent's environment names for the command, if any.
    pub made_in: Option<SessionId>,
}

/// Why placements could not be received: nothing was written.
#[derive(Debug, thiserror::Error)]
pub enum PlaceError {
    /// The calls of the ledger could not be read (the caller reads them).
    #[error("the calls of the ledger cannot be read")]
    Calls(#[source] ReadError),
    /// A store failed before anything was written.
    #[error(transparent)]
    Store(#[from] StoreError),
    /// The work marks could not be read.
    #[error(transparent)]
    Marks(#[from] ReadMarksError),
    /// The clock could not be read.
    #[error(transparent)]
    Clock(#[from] ClockError),
}

/// What stopped the writing of a batch after it was accepted.
#[derive(Debug, thiserror::Error)]
pub enum PlaceStop {
    /// A store failed on a line: it and the lines after it are not written.
    #[error(transparent)]
    Store(StoreError),
    /// A placement that a later line follows was written, and the placements
    /// read again could not give its key: the lines after it are not written.
    #[error(
        "the work placement written cannot be read back, so the lines after it are not written"
    )]
    KeptUnread(#[source] StoreError),
    /// A placement that a later line follows was written and is not among the
    /// placements read again.
    #[error("the work placement written is not among the placements read again")]
    Lost,
}

/// What receiving placements came to: the result of every line, how much of
/// the batch was written, and what stopped the writing, if anything did.
#[derive(Debug)]
pub struct PlaceOutcome {
    /// The result of each line, in the order given.
    pub lines: Vec<LineResult>,
    /// How much was written.
    pub written: Written,
    /// What stopped the writing after the batch was accepted, if anything did.
    pub stopped_by: Option<PlaceStop>,
}

/// Receives the placements `asked` makes, checked as a whole and written in
/// order (ADR-110). `calls` are the calls of the whole ledger, which make
/// the calls and the prompts they carry known.
///
/// When a line is refused nothing is written, and every line says what it came
/// to. When every line is accepted they are written in order; a line refused
/// when it is written (another sender wrote between the check and the write),
/// or a store that fails, stops the writing there, and the lines after it are
/// not written: the outcome says which were.
///
/// # Errors
///
/// [`PlaceError`]: what the check needs could not be read; nothing was written.
pub fn place(
    asked: PlaceAsked,
    calls: &Calls,
    ports: &PlacePorts<'_>,
) -> Result<PlaceOutcome, PlaceError> {
    let (marks, _) = read_marks(ports.work)?;
    // A declaration file that cannot be read is a work not declared (ADR-110).
    let (declarations, _) = read_declarations(ports.placements)?;
    let (kept, _) = ports.submissions.submissions()?.into_parts();
    let submissions = Submissions::new(kept);
    let (stamps, _) = read_stamps(ports.work)?;
    let (records, _) = ports.records.tool_call_records()?.into_parts();
    let (instructions, _) = ports.instructions.call_instructions()?.into_parts();
    let known = KnownSubjects::of(calls, &submissions, &stamps, &records, &instructions);
    // The repository is asked only of the commits the lines name, each once:
    // a send of prompts and calls alone never calls git (ADR-114).
    let commits: Vec<&CommitHash> = asked
        .lines
        .iter()
        .filter_map(|line| match &line.subject {
            SubjectAsked::Commit(commit) => Some(commit),
            SubjectAsked::Prompt(_) | SubjectAsked::Call { .. } => None,
        })
        .collect();
    let known = if commits.is_empty() {
        known
    } else {
        known.with_presence(CommitPresence::of(commits, |commit| {
            ports.repository.presence(commit)
        }))
    };
    let subjects: Vec<PlacementSubject> = asked
        .lines
        .iter()
        .filter_map(|line| known.subject(&line.subject).ok())
        .collect();
    let (placements, _) = read_placements(ports.placements, subjects)?;
    let mut files = BTreeMap::new();
    for key in asked.lines.iter().filter_map(|line| line.key.as_ref()) {
        if !files.contains_key(key)
            && let Some(file) = ports.placements.sent_key(key)?
        {
            files.insert(key.clone(), file);
        }
    }
    let at = ports.clock.now()?;
    let declared = DeclaredWork::of(&marks, &declarations);
    match CheckedBatch::of(
        asked.lines,
        asked.writer,
        asked.batch,
        &known,
        &declared,
        &placements,
        &|key| files.get(key).cloned(),
        at,
        asked.made_in,
    ) {
        Ok(batch) => Ok(write_batch(&batch, ports)),
        Err(lines) => Ok(PlaceOutcome {
            written: Written::of(&lines),
            lines,
            stopped_by: None,
        }),
    }
}

/// Writes the lines of an accepted batch in order, and stops at the first that
/// is refused or cannot be written.
fn write_batch(batch: &CheckedBatch, ports: &PlacePorts<'_>) -> PlaceOutcome {
    let count = batch.lines().len();
    let mut lines = Vec::with_capacity(count);
    let mut keys: Vec<Option<PlacementKey>> = vec![None; count];
    let mut stopped_by = None;
    let mut stopped = false;
    for (line, checked) in batch.lines().iter().enumerate() {
        if stopped {
            lines.push(LineResult::NotWritten);
            continue;
        }
        // An earlier line is followed only when it was written or found kept,
        // which gives its key; were it not, nothing after it is written.
        let earlier = match batch.follows(line) {
            None => None,
            Some(earlier) => match keys.get(earlier).copied().flatten() {
                Some(written) => Some(written),
                None => {
                    lines.push(LineResult::NotWritten);
                    stopped = true;
                    continue;
                }
            },
        };
        let checked = match checked {
            Checked::Already(_) => {
                lines.push(LineResult::Already);
                continue;
            }
            Checked::KeyOnly(sent) => {
                let sent = match &earlier {
                    None => sent.as_ref().clone(),
                    Some(written) => sent.following(written),
                };
                match write_key_only(&sent, ports) {
                    Ok(result) => {
                        stopped = matches!(result, LineResult::Refused(_));
                        lines.push(result);
                    }
                    Err((result, stop)) => {
                        lines.push(result);
                        stopped_by = Some(stop);
                        stopped = true;
                    }
                }
                continue;
            }
            Checked::New(checked) => checked.as_ref(),
        };
        let checked = match &earlier {
            None => checked.clone(),
            Some(written) => checked.following(written),
        };
        match write_line(&checked, batch.is_followed(line), ports) {
            Ok((result, key)) => {
                if let Some(slot) = keys.get_mut(line) {
                    *slot = key;
                }
                stopped = matches!(result, LineResult::Refused(_));
                lines.push(result);
            }
            Err((result, stop)) => {
                lines.push(result);
                stopped_by = Some(stop);
                stopped = true;
            }
        }
    }
    PlaceOutcome {
        written: Written::of(&lines),
        lines,
        stopped_by,
    }
}

/// Writes the file of the key of a line whose saying is already kept: the line
/// is already kept once the file is, or one found under the key's name is the
/// same; it is refused when another send took the key with something else.
fn write_key_only(
    sent: &SentKey,
    ports: &PlacePorts<'_>,
) -> Result<LineResult, (LineResult, PlaceStop)> {
    match ports.placements.put_sent_key(sent, ports.adapter) {
        Err(error) => Err((LineResult::NotWritten, PlaceStop::Store(error))),
        Ok(PutOutcome::Created) => Ok(LineResult::Already),
        Ok(PutOutcome::Exists(found) | PutOutcome::Disputed(found)) => {
            Ok(match sent.against(&found) {
                Ok(()) => LineResult::Already,
                Err(refused) => LineResult::Refused(refused),
            })
        }
    }
}

/// Writes one accepted line: the file of its key first when the key is new,
/// then the placement. Gives the result of the line and, when a later line
/// follows it (`followed`) or it was found kept, the key it is kept under; or
/// the result of the line and what stopped the writing.
fn write_line(
    checked: &CheckedPlacement,
    followed: bool,
    ports: &PlacePorts<'_>,
) -> Result<(LineResult, Option<PlacementKey>), (LineResult, PlaceStop)> {
    if let Some(sent) = checked.sent_key() {
        match ports.placements.put_sent_key(sent, ports.adapter) {
            Err(error) => return Err((LineResult::NotWritten, PlaceStop::Store(error))),
            Ok(PutOutcome::Created) => {}
            Ok(PutOutcome::Exists(found) | PutOutcome::Disputed(found)) => {
                if let Err(refused) = checked.against_sent(&found) {
                    return Ok((LineResult::Refused(refused), None));
                }
            }
        }
    }
    match ports.placements.put_placement(checked, ports.adapter) {
        Err(error) => Err((LineResult::NotWritten, PlaceStop::Store(error))),
        Ok(PutOutcome::Exists(found) | PutOutcome::Disputed(found)) => {
            match checked.against(&found) {
                Ok(()) => Ok((LineResult::Already, Some(*found.key()))),
                Err(refused) => Ok((LineResult::Refused(refused), None)),
            }
        }
        Ok(PutOutcome::Created) if !followed => Ok((LineResult::Kept, None)),
        Ok(PutOutcome::Created) => match ports.placements.placements() {
            Err(error) => Err((LineResult::Kept, PlaceStop::KeptUnread(error))),
            Ok(now) => {
                let wanted = checked.placement();
                now.kept
                    .iter()
                    .find(|kept| {
                        kept.placement().subject() == wanted.subject()
                            && kept.placement().after() == wanted.after()
                    })
                    .map(|kept| (LineResult::Kept, Some(*kept.key())))
                    .ok_or((LineResult::Kept, PlaceStop::Lost))
            }
        },
    }
}

/// The ports a work declaration is kept through, and the adapter it is kept
/// as.
pub struct DeclarePorts<'a> {
    /// The declarations.
    pub placements: &'a dyn PlacementStore,
    /// The work marks, whose starts give labels.
    pub work: &'a dyn WorkStore,
    /// The time a declaration is made at.
    pub clock: &'a dyn Clock,
    /// The adapter it is kept as.
    pub adapter: &'a AdapterId,
}

/// Why a work declaration could not be kept.
#[derive(Debug, thiserror::Error)]
pub enum DeclareError {
    /// The work marks could not be read.
    #[error(transparent)]
    Marks(#[from] ReadMarksError),
    /// A store failed before the declaration was written.
    #[error(transparent)]
    Store(#[from] StoreError),
    /// The clock could not be read.
    #[error(transparent)]
    Clock(#[from] ClockError),
    /// The declaration is not accepted.
    #[error(transparent)]
    Refused(#[from] WorkRefused),
    /// The declaration was written, and the declarations could not be read
    /// again to find it.
    #[error("the work declarations cannot be read again after the declaration was written")]
    KeptUnread(#[source] StoreError),
    /// The declaration was written, or found kept, and is not among the
    /// declarations read.
    #[error("the work declaration is not among the declarations read")]
    Lost,
}

impl DeclareError {
    /// Whether the declaration was written before this failed.
    pub fn was_written(&self) -> bool {
        matches!(self, Self::KeptUnread(_) | Self::Lost)
    }
}

/// Keeps the declaration of `work` with `label`, once (ADR-110): a piece of work
/// made known without a scope, which opens and closes nothing. `made_in` is
/// the session the agent's environment names for the command, if any: data.
///
/// # Errors
///
/// [`DeclareError`], each variant as its doc says.
pub fn declare(
    work: WorkId,
    label: Option<WorkLabel>,
    made_in: Option<SessionId>,
    ports: &DeclarePorts<'_>,
) -> Result<KeepOutcome<WorkDeclaration>, DeclareError> {
    let (marks, _) = read_marks(ports.work)?;
    let (declarations, _) = read_declarations(ports.placements)?;
    let at = ports.clock.now()?;
    match CheckedDeclaration::of(work.clone(), label, &marks, &declarations, at, made_in)? {
        DeclarationChecked::Already => declarations
            .of(&work)
            .cloned()
            .map(|kept| KeepOutcome::of(Kept::Already, kept))
            .ok_or(DeclareError::Lost),
        DeclarationChecked::New(checked) => {
            let put = ports.placements.put_declaration(&checked, ports.adapter)?;
            keep_once(
                put,
                || {
                    let (now, _) =
                        read_declarations(ports.placements).map_err(DeclareError::KeptUnread)?;
                    now.of(&work).cloned().ok_or(DeclareError::Lost)
                },
                |found| checked.against(found).map_err(DeclareError::from),
            )
        }
    }
}

/// The ports a work statement is kept through, and the adapter it is kept as.
pub struct SayPorts<'a> {
    /// The statements.
    pub statements: &'a dyn StatementStore,
    /// The declarations, which make work known.
    pub placements: &'a dyn PlacementStore,
    /// The work marks, whose starts make work known.
    pub work: &'a dyn WorkStore,
    /// The time a statement is received at.
    pub clock: &'a dyn Clock,
    /// The adapter it is kept as.
    pub adapter: &'a AdapterId,
}

/// Why a work statement could not be kept.
#[derive(Debug, thiserror::Error)]
pub enum SayError {
    /// The work marks could not be read.
    #[error(transparent)]
    Marks(#[from] ReadMarksError),
    /// A store failed before the statement was written.
    #[error(transparent)]
    Store(#[from] StoreError),
    /// The clock could not be read.
    #[error(transparent)]
    Clock(#[from] ClockError),
    /// The statement is not accepted.
    #[error(transparent)]
    Refused(#[from] StatementRefused),
    /// The records of the tool call do not let tokenprobe's tool write
    /// (ADR-112): nothing was written.
    #[error(transparent)]
    ToolCall(#[from] ToolCallRefused),
    /// The statement was written, and the statements could not be read again
    /// to find it.
    #[error("the work statements cannot be read again after the statement was written")]
    KeptUnread(#[source] StoreError),
    /// The statement was written and is not among the statements read again.
    #[error("the work statement written is not among the statements read again")]
    Lost,
}

impl SayError {
    /// Whether the statement was written before this failed.
    pub fn was_written(&self) -> bool {
        matches!(self, Self::KeptUnread(_) | Self::Lost)
    }
}

/// Keeps the statement that `work` is `says`, after the work's last statement
/// (ADR-111): once, since a statement that says what the last one says is
/// already kept and nothing is written. The work is one a start or a
/// declaration made known, the set a work placement is checked against.
/// `made_in` is the session the agent's environment names for the command, if
/// any: data.
///
/// # Errors
///
/// [`SayError`], each variant as its doc says.
pub fn say(
    work: WorkId,
    says: WorkStated,
    made_in: Option<SessionId>,
    ports: &SayPorts<'_>,
) -> Result<KeepOutcome<KeptWorkStatement>, SayError> {
    keep_statement(work, says, MadeBy::Command { made_in }, ports)
}

/// The ports a statement of tokenprobe's tool is kept through: those of a
/// statement, and the records the hook kept before the call.
pub struct ToolSayPorts<'a> {
    /// The ports of a statement.
    pub say: SayPorts<'a>,
    /// The work tool calls and the ties.
    pub tool_calls: &'a dyn ToolCallStore,
}

/// What a statement of tokenprobe's tool came to: the statement as the ledger
/// holds it, how it was kept, and the tool call it is tied to.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SaidByTool {
    kept: KeepOutcome<KeptWorkStatement>,
    call: CallKey,
    run: SeenPlace,
}

impl SaidByTool {
    /// The statement as the ledger holds it, and how it was kept.
    pub fn kept(&self) -> &KeepOutcome<KeptWorkStatement> {
        &self.kept
    }

    /// The tool call the statement is tied to.
    pub fn call(&self) -> &CallKey {
        &self.call
    }

    /// The run the tool call was made in, as its tie says.
    pub fn run(&self) -> &SeenPlace {
        &self.run
    }

    /// Whether the statement the ledger holds was written by this tool call:
    /// written now, or kept before by this same call (a call sent again). A
    /// statement that says the same and was written by another writer (another
    /// tool call or a command) is already kept, and this call wrote nothing;
    /// [`SaidByTool::written_by`] says who wrote it.
    pub fn wrote(&self) -> bool {
        match self.kept.kept() {
            Kept::New => true,
            Kept::Already => self.written_by().same_tool_call(&MadeBy::Tool {
                call: self.call.clone(),
                run: self.run.clone(),
            }),
        }
    }

    /// The writer of the statement the ledger holds.
    pub fn written_by(&self) -> &MadeBy {
        self.kept.record().statement().by()
    }
}

/// Keeps the statement that `work` is `says` for tokenprobe's tool, tied to the
/// tool call `call` (ADR-112): the statement carries the session, the id and
/// the run of the call, read from the records the hook kept before the call,
/// and none is kept when they are missing. The writer is not compared: a
/// statement that says the same, whoever wrote it, is already kept
/// ([`SaidByTool::wrote`]).
///
/// # Errors
///
/// [`SayError`], each variant as its doc says; `ToolCall` and `Refused` write
/// nothing.
pub fn say_by_tool(
    work: WorkId,
    says: WorkStated,
    call: ToolCallId,
    ports: &ToolSayPorts<'_>,
) -> Result<SaidByTool, SayError> {
    let tie = tool_call_of(&call, WantedTool::Say, ports.tool_calls)?;
    let by = MadeBy::Tool {
        call: tie.key().clone(),
        run: tie.run().clone(),
    };
    let kept = keep_statement(work, says, by, &ports.say)?;
    Ok(SaidByTool {
        kept,
        call: tie.key().clone(),
        run: tie.run().clone(),
    })
}

/// The one place a statement is kept, for a command and for a tool. For a
/// tool's statement, the statement this tool call made of the work, when one is
/// kept, is the answer and nothing is written (a call sent again). Otherwise
/// the rules are those of a command's: what the statement says is compared,
/// never its writer (ADR-111, ADR-94).
fn keep_statement(
    work: WorkId,
    says: WorkStated,
    by: MadeBy,
    ports: &SayPorts<'_>,
) -> Result<KeepOutcome<KeptWorkStatement>, SayError> {
    let (marks, _) = read_marks(ports.work)?;
    let (declarations, _) = read_declarations(ports.placements)?;
    let known = DeclaredWork::of(&marks, &declarations);
    let known_work: Vec<WorkId> = known.declared_work().into_iter().cloned().collect();
    // A statement file that cannot be read, under the name of known work,
    // breaks that work's chain, so nothing is put after it.
    let (statements, _) = read_statements(ports.statements, known_work)?;
    if let Some(call) = by.tool_call()
        && let Some(found) = statements.made_by_call(&work, call)
    {
        return Ok(KeepOutcome::of(Kept::Already, found.clone()));
    }
    let at = ports.clock.now()?;
    match CheckedStatement::of(work.clone(), says, at, by, &known, &statements)? {
        StatementChecked::Already(last) => Ok(KeepOutcome::of(Kept::Already, last)),
        StatementChecked::New(checked) => {
            let put = ports.statements.put_statement(&checked, ports.adapter)?;
            keep_once(
                put,
                || {
                    let (now, _) = read_statements(ports.statements, [work.clone()])
                        .map_err(SayError::KeptUnread)?;
                    match now.of(&work) {
                        StatementsOf::Chain(kept) => kept
                            .iter()
                            .find(|kept| kept.statement().after() == checked.statement().after())
                            .cloned()
                            .ok_or(SayError::Lost),
                        StatementsOf::Broken(_) => Err(SayError::Lost),
                    }
                },
                |found| checked.against(found).map_err(SayError::from),
            )
        }
    }
}

/// Stamps `prompt`, submitted in `dir`, with the work its sources name, and
/// keeps the stamp under the name of the prompt, once.
///
/// What cannot be read does not stop it: marks that cannot be read, a worktree
/// that cannot be told (a missing `dir` included) and a variable that is not an
/// id each make the stamp `Undecided`, which is written as the stamp.
///
/// # Errors
///
/// [`StoreError`]: the stamp could not be written or read back; nothing of it
/// was kept.
pub fn stamp(
    prompt: &PromptRef,
    dir: Option<&WorkingDir>,
    ports: &StampPorts<'_>,
) -> Result<(PromptStamp, Receipt<StampField>), StoreError> {
    let stamped = match read_marks(ports.store) {
        Err(_) => Stamped::Undecided(Undecided::MarksNotRead),
        // A mark that cannot be read is left out with every mark after it, so
        // the chain that is left may say that work is open which a mark not
        // read closed. The scope of an unreadable file is not known, so any
        // such file leaves every stamp undecided.
        Ok((_, damaged)) if damaged.count() > 0 => Stamped::Undecided(Undecided::MarksNotRead),
        Ok((marks, _)) => {
            let worktree = match dir.map(|dir| ports.worktrees.worktree_of(dir)) {
                Some(Ok(Some(worktree))) => WorktreeSeen::In(worktree),
                Some(Ok(None)) => WorktreeSeen::Outside,
                Some(Err(_)) | None => WorktreeSeen::NotRead,
            };
            Stamped::decide(prompt.session(), worktree, &ports.process.work(), &marks)
        }
    };
    let stamp = PromptStamp::new(prompt.clone(), stamped);
    let put = ports.store.put_stamp(&stamp, ports.adapter)?;
    let receipt = receive_once(
        put,
        |first| first.compare(&stamp),
        // The first stamp is the stamp of the prompt; a later one that differs is
        // told by the receipt and kept nowhere.
        |_: &NonEmpty<StampField>| Ok(()),
    )?;
    Ok((stamp, receipt))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::app::fakes::{
        FakePlacementStore, FakeProcessWork, FakeRecordStore, FakeSubmissionStore, FakeWorkStore,
        FakeWorktrees, FixedClock,
    };
    use crate::domain::compare::Comparison;
    use crate::domain::ids::{PromptId, SendKey};
    use crate::domain::placement::{
        Basis, Grounds, KeptPlacement, Placement, PlacementContent, PlacementRefused,
        PlacementSays, SubjectAsked,
    };
    use crate::domain::time::Timestamp;
    use crate::domain::work::{StampSource, VariableSeen, WorktreeRef};

    fn adapter() -> AdapterId {
        AdapterId::new("tokenprobe-work", "1.0.0").expect("valid")
    }

    fn work(text: &str) -> WorkId {
        WorkId::try_from(text).expect("valid")
    }

    fn session(text: &str) -> SessionId {
        SessionId::try_from(text).expect("valid")
    }

    fn dir() -> WorkingDir {
        WorkingDir::new("/srv/tokenprobe-test/repo".into())
    }

    fn tree() -> WorktreeRef {
        WorktreeRef::from_sha256(&[7; 32])
    }

    fn start(id: &str) -> WorkAsked {
        WorkAsked::Start {
            work: work(id),
            label: None,
        }
    }

    fn prompt(session_text: &str, prompt_text: &str) -> PromptRef {
        PromptRef::new(
            session(session_text),
            PromptId::try_from(prompt_text).expect("valid"),
        )
    }

    struct Rig {
        store: FakeWorkStore,
        placements: FakePlacementStore,
        submissions: FakeSubmissionStore,
        records: FakeRecordStore,
        worktrees: FakeWorktrees,
        process: FakeProcessWork,
        clock: FixedClock,
        adapter: AdapterId,
        repository: AskedRepository,
    }

    /// A repository that answers each commit of `answers` as it says and every
    /// other commit present, and keeps the commits it was asked of, in order.
    #[derive(Default)]
    struct AskedRepository {
        asked: std::cell::RefCell<Vec<crate::domain::commit::CommitHash>>,
        answers: BTreeMap<crate::domain::commit::CommitHash, crate::domain::outcome::Presence>,
    }

    impl RepositoryEvidence for AskedRepository {
        fn presence(
            &self,
            commit: &crate::domain::commit::CommitHash,
        ) -> crate::domain::outcome::Presence {
            self.asked.borrow_mut().push(commit.clone());
            self.answers
                .get(commit)
                .cloned()
                .unwrap_or(crate::domain::outcome::Presence::Present)
        }

        fn reachable(
            &self,
            _: &crate::domain::commit::CommitHash,
            _: &crate::domain::outcome::RefTarget,
        ) -> crate::domain::outcome::Answer {
            crate::domain::outcome::Answer::Off
        }

        fn reverted(
            &self,
            _: &crate::domain::commit::CommitHash,
            _: &crate::domain::outcome::RefName,
        ) -> crate::domain::outcome::Answer {
            crate::domain::outcome::Answer::Off
        }
    }

    impl Rig {
        fn new() -> Self {
            Self {
                store: FakeWorkStore::default(),
                placements: FakePlacementStore::default(),
                submissions: FakeSubmissionStore::default(),
                records: FakeRecordStore::default(),
                worktrees: FakeWorktrees::in_worktree(tree()),
                process: FakeProcessWork(VariableSeen::NotSet),
                clock: FixedClock(Ok(Timestamp::from_unix_nanos(5))),
                adapter: adapter(),
                repository: AskedRepository::default(),
            }
        }

        fn mark(&self, asked: WorkAsked, scope: ScopeAsked) -> Result<Marked, WorkError> {
            mark(
                asked,
                scope,
                None,
                &WorkPorts {
                    store: &self.store,
                    declarations: &self.placements,
                    worktrees: &self.worktrees,
                    clock: &self.clock,
                    adapter: &self.adapter,
                },
            )
        }

        fn declare(
            &self,
            id: &str,
            label: Option<&str>,
        ) -> Result<KeepOutcome<WorkDeclaration>, DeclareError> {
            declare(
                work(id),
                label.map(|word| WorkLabel::try_from(word).expect("valid")),
                None,
                &DeclarePorts {
                    placements: &self.placements,
                    work: &self.store,
                    clock: &self.clock,
                    adapter: &self.adapter,
                },
            )
        }

        fn submit(&self, prompt: &PromptRef) {
            use crate::domain::prompt::PromptSubmission;
            self.submissions
                .put_submission(&PromptSubmission::new(prompt.clone()), &self.adapter)
                .expect("kept");
        }

        fn place(&self, lines: Vec<PlacementAsked>) -> PlaceOutcome {
            let calls = Calls::from_evidence(Vec::new(), Vec::new()).expect("no calls");
            place(
                PlaceAsked {
                    lines,
                    writer: WriterName::try_from("reader").expect("valid"),
                    batch: None,
                    made_in: None,
                },
                &calls,
                &PlacePorts {
                    placements: &self.placements,
                    work: &self.store,
                    submissions: &self.submissions,
                    records: &self.records,
                    instructions: &self.records,
                    repository: &self.repository,
                    clock: &self.clock,
                    adapter: &self.adapter,
                },
            )
            .expect("checked")
        }

        fn stamp(
            &self,
            prompt: &PromptRef,
            dir: Option<&WorkingDir>,
        ) -> (PromptStamp, Receipt<StampField>) {
            stamp(
                prompt,
                dir,
                &StampPorts {
                    store: &self.store,
                    worktrees: &self.worktrees,
                    process: &self.process,
                    adapter: &self.adapter,
                },
            )
            .expect("stamped")
        }
    }

    fn on(prompt: &PromptRef, says: PlacementSays, key: Option<&str>) -> PlacementAsked {
        PlacementAsked {
            subject: SubjectAsked::Prompt(prompt.clone()),
            says,
            basis: Basis::Stated,
            method: None,
            key: key.map(|text| SendKey::try_from(text).expect("valid")),
        }
    }

    #[test]
    fn a_placement_is_kept_with_its_key_and_sent_again_is_already_kept() {
        let rig = Rig::new();
        rig.submit(&prompt("s1", "p1"));
        rig.declare("a", None).expect("declared");
        let line = on(
            &prompt("s1", "p1"),
            PlacementSays::Work(work("a")),
            Some("k"),
        );
        let first = rig.place(vec![line.clone()]);
        assert_eq!(first.lines, vec![LineResult::Kept]);
        assert_eq!(first.written, Written::All);
        assert!(first.stopped_by.is_none());
        assert_eq!(rig.placements.placements_kept().len(), 1);
        assert_eq!(rig.placements.keys_kept().len(), 1);
        let again = rig.place(vec![line]);
        assert_eq!(again.lines, vec![LineResult::Already]);
        assert_eq!(again.written, Written::All);
        assert_eq!(rig.placements.placements_kept().len(), 1);
    }

    #[test]
    fn a_batch_with_a_refused_line_writes_nothing_and_one_accepted_follows_its_own_lines() {
        let rig = Rig::new();
        rig.submit(&prompt("s1", "p1"));
        rig.declare("a", None).expect("declared");
        let refused = rig.place(vec![
            on(&prompt("s1", "p1"), PlacementSays::Work(work("a")), None),
            on(&prompt("s1", "p9"), PlacementSays::NoWork, None),
        ]);
        assert_eq!(
            refused.lines,
            vec![
                LineResult::NotWritten,
                LineResult::Refused(PlacementRefused::UnknownPrompt)
            ]
        );
        assert_eq!(refused.written, Written::None);
        assert!(rig.placements.placements_kept().is_empty());

        let accepted = rig.place(vec![
            on(&prompt("s1", "p1"), PlacementSays::Work(work("a")), None),
            on(&prompt("s1", "p1"), PlacementSays::Withdraw, None),
        ]);
        assert_eq!(accepted.lines, vec![LineResult::Kept, LineResult::Kept]);
        let kept = rig.placements.placements_kept();
        let first = kept.first().expect("the first line");
        let second = kept.get(1).expect("the second line");
        assert_eq!(first.placement().after(), None);
        assert_eq!(second.placement().after(), Some(first.key()));
    }

    fn send(text: &str) -> SendKey {
        SendKey::try_from(text).expect("valid")
    }

    /// What another sender, `other`, says of `prompt` with no key.
    fn others(prompt: &PromptRef, says: PlacementSays) -> PlacementContent {
        PlacementContent::new(
            PlacementSubject::Prompt(prompt.clone()),
            says,
            Grounds::Stated(None),
            WriterName::try_from("other").expect("valid"),
        )
    }

    /// A line accepted at the check and refused when it is written, because
    /// another sender placed its subject in between, stops the writing: the
    /// lines before it stay written, those after it are not written.
    #[test]
    fn a_line_refused_when_it_is_written_stops_the_lines_after_it() {
        let (p1, p2) = (prompt("s1", "p1"), prompt("s1", "p2"));
        let between = KeptPlacement::new(
            PlacementKey::from_sha256(&[0xee; 32]),
            Placement::new(
                others(&p2, PlacementSays::NoWork),
                None,
                None,
                None,
                Timestamp::from_unix_nanos(1),
                None,
            ),
        );
        let mut rig = Rig::new();
        rig.placements = FakePlacementStore::default().racing(vec![between.clone()], Vec::new());
        rig.submit(&p1);
        rig.submit(&p2);
        rig.declare("a", None).expect("declared");
        let outcome = rig.place(vec![
            on(&p1, PlacementSays::Work(work("a")), None),
            on(&p2, PlacementSays::Work(work("a")), None),
            on(&p1, PlacementSays::Withdraw, None),
        ]);
        assert_eq!(
            outcome.lines,
            vec![
                LineResult::Kept,
                LineResult::Refused(PlacementRefused::Differs),
                LineResult::NotWritten
            ]
        );
        assert_eq!(outcome.written, Written::Part);
        assert!(outcome.stopped_by.is_none());
        let kept = rig.placements.placements_kept();
        assert_eq!(kept.len(), 2, "the first line and the other sender's");
        assert!(kept.contains(&between));
        assert!(
            kept.iter()
                .all(|one| !matches!(one.placement().says(), PlacementSays::Withdraw)),
            "the line after the refused one is not written"
        );
    }

    /// A key another sender took with something else between the check and
    /// the write refuses its line when the key's file is written: nothing of
    /// that line is placed, and the lines after it are not written.
    #[test]
    fn a_key_taken_by_another_send_in_between_refuses_its_line_when_it_is_written() {
        let (p1, p2) = (prompt("s1", "p1"), prompt("s1", "p2"));
        let taken = SentKey::new(send("k"), others(&p1, PlacementSays::NoWork), None);
        let mut rig = Rig::new();
        rig.placements = FakePlacementStore::default().racing(Vec::new(), vec![taken.clone()]);
        rig.submit(&p1);
        rig.submit(&p2);
        rig.declare("a", None).expect("declared");
        let outcome = rig.place(vec![
            on(&p2, PlacementSays::Work(work("a")), None),
            on(&p1, PlacementSays::Work(work("a")), Some("k")),
            on(&p2, PlacementSays::Withdraw, None),
        ]);
        assert_eq!(
            outcome.lines,
            vec![
                LineResult::Kept,
                LineResult::Refused(PlacementRefused::KeyDiffers(send("k"))),
                LineResult::NotWritten
            ]
        );
        assert_eq!(outcome.written, Written::Part);
        assert_eq!(rig.placements.keys_kept(), vec![taken]);
        let kept = rig.placements.placements_kept();
        assert_eq!(kept.len(), 1, "the first line only");
        assert_eq!(
            kept.first().map(|one| one.placement().subject()),
            Some(&PlacementSubject::Prompt(p2))
        );
    }

    /// A keyed withdraw that finds the prompt withdrawn already keeps its key,
    /// so the same send made again after a person placed the prompt elsewhere
    /// is refused and leaves that placement holding.
    #[test]
    fn a_keyed_withdraw_already_kept_keeps_its_key_and_is_refused_after_the_chain_moved() {
        let p1 = prompt("s1", "p1");
        let rig = Rig::new();
        rig.submit(&p1);
        rig.declare("a", None).expect("declared");
        rig.declare("b", None).expect("declared");
        let placed = rig.place(vec![
            on(&p1, PlacementSays::Work(work("a")), None),
            on(&p1, PlacementSays::Withdraw, None),
        ]);
        assert_eq!(placed.lines, vec![LineResult::Kept, LineResult::Kept]);
        let keyed = on(&p1, PlacementSays::Withdraw, Some("k"));

        let first = rig.place(vec![keyed.clone()]);
        assert_eq!(first.lines, vec![LineResult::Already]);
        assert_eq!(first.written, Written::All);
        let kept = rig.placements.placements_kept();
        assert_eq!(kept.len(), 2, "nothing is placed");
        let keys = rig.placements.keys_kept();
        assert_eq!(keys.len(), 1);
        assert_eq!(
            keys.first().and_then(SentKey::after),
            kept.get(1).map(KeptPlacement::key),
            "the key's file keeps the last placement of the chain"
        );
        // Sent again while the chain stands still: already kept.
        assert_eq!(
            rig.place(vec![keyed.clone()]).lines,
            vec![LineResult::Already]
        );

        let person = rig.place(vec![on(&p1, PlacementSays::Work(work("b")), None)]);
        assert_eq!(person.lines, vec![LineResult::Kept]);
        let again = rig.place(vec![keyed]);
        assert_eq!(
            again.lines,
            vec![LineResult::Refused(PlacementRefused::KeyChainMoved {
                key: send("k")
            })]
        );
        assert_eq!(again.written, Written::None);
        let kept = rig.placements.placements_kept();
        assert_eq!(kept.len(), 3);
        assert_eq!(
            kept.last().map(|one| one.placement().says()),
            Some(&PlacementSays::Work(work("b"))),
            "the person's placement holds"
        );
    }

    /// A keyed withdraw that finds the prompt withdrawn already, in a batch
    /// with a refused line, is not written: its key's file is not kept, so the
    /// sender sends it again with the rest.
    #[test]
    fn a_keyed_withdraw_with_only_its_key_to_write_writes_no_key_in_a_refused_batch() {
        let p1 = prompt("s1", "p1");
        let rig = Rig::new();
        rig.submit(&p1);
        rig.declare("a", None).expect("declared");
        let placed = rig.place(vec![
            on(&p1, PlacementSays::Work(work("a")), None),
            on(&p1, PlacementSays::Withdraw, None),
        ]);
        assert_eq!(placed.lines, vec![LineResult::Kept, LineResult::Kept]);

        let refused = rig.place(vec![
            on(&p1, PlacementSays::Withdraw, Some("k")),
            on(&prompt("s1", "p9"), PlacementSays::NoWork, None),
        ]);
        assert_eq!(
            refused.lines,
            vec![
                LineResult::NotWritten,
                LineResult::Refused(PlacementRefused::UnknownPrompt)
            ]
        );
        assert_eq!(refused.written, Written::None);
        assert!(rig.placements.keys_kept().is_empty());
        assert_eq!(rig.placements.placements_kept().len(), 2);
    }

    /// A keyed withdraw after a withdraw of the same batch keeps only its key's
    /// file, with the placement of that earlier line as the last of the chain.
    #[test]
    fn a_keyed_withdraw_after_a_withdraw_of_its_batch_keeps_that_line_in_its_key() {
        let p1 = prompt("s1", "p1");
        let rig = Rig::new();
        rig.submit(&p1);
        rig.declare("a", None).expect("declared");
        let placed = rig.place(vec![on(&p1, PlacementSays::Work(work("a")), None)]);
        assert_eq!(placed.lines, vec![LineResult::Kept]);

        let outcome = rig.place(vec![
            on(&p1, PlacementSays::Withdraw, None),
            on(&p1, PlacementSays::Withdraw, Some("k")),
        ]);
        assert_eq!(outcome.lines, vec![LineResult::Kept, LineResult::Already]);
        assert_eq!(outcome.written, Written::All);
        let kept = rig.placements.placements_kept();
        assert_eq!(kept.len(), 2, "the second line places nothing");
        let withdraw = kept
            .iter()
            .find(|one| matches!(one.placement().says(), PlacementSays::Withdraw))
            .expect("the first line's withdraw");
        let keys = rig.placements.keys_kept();
        assert_eq!(keys.len(), 1);
        assert_eq!(
            keys.first().and_then(SentKey::after),
            Some(withdraw.key()),
            "the key's file keeps the placement of the first line"
        );
    }

    /// ADR-110: a placement file that cannot be read is among the files of the
    /// place and breaks the chain of the subject it is filed under; one under
    /// the name of no subject the ledger knows is counted only. A declaration
    /// file that cannot be read is among the files of the work, never of the
    /// place.
    #[test]
    fn an_unread_placement_file_is_of_the_place_and_an_unread_declaration_file_of_the_work() {
        use crate::domain::call::Received;
        use crate::domain::ids::RequestId;
        use crate::domain::kind::EventKind;
        use crate::domain::observation::fixtures::FactSpec;
        use crate::domain::placement::{ChainBreakage, Current};

        let specs = [
            FactSpec::event("r1").prompt("p1"),
            FactSpec::event("r2").prompt("p2"),
        ];
        let calls = Calls::from_evidence(
            specs
                .iter()
                .zip(1u128..)
                .map(|(spec, n)| Received::new(spec.observation(n), |_| EventKind::NotStated)),
            Vec::new(),
        )
        .expect("no duplicate key");
        let damaged = |path: &str| DamagedFile::new(path.to_owned(), "not json".to_owned());
        let placements = FakePlacementStore::holding(
            Vec::new(),
            vec![
                ("call-r1".to_owned(), damaged("work_placements/v1/a/1.json")),
                ("nobody".to_owned(), damaged("work_placements/v1/b/2.json")),
            ],
        )
        .with_unread_declarations(vec![damaged("work_declarations/v1/00/3.json")]);
        let rig = Rig::new();
        let records = FakeRecordStore::default();

        let facts = read_work_facts(
            &calls,
            &rig.submissions,
            &rig.store,
            &records,
            &records,
            &records,
            &placements,
            &KnownCommits::none(),
        )
        .expect("read");

        let of_place: Vec<&str> = facts
            .placed()
            .damaged()
            .files()
            .iter()
            .map(DamagedFile::location)
            .collect();
        assert_eq!(
            of_place,
            ["work_placements/v1/a/1.json", "work_placements/v1/b/2.json"]
        );
        let of_work: Vec<&str> = facts.damaged().map(DamagedFile::location).collect();
        assert_eq!(
            of_work,
            [
                "work_placements/v1/a/1.json",
                "work_placements/v1/b/2.json",
                "work_declarations/v1/00/3.json"
            ]
        );
        let placed = facts.placed().placements();
        let r1 = PlacementSubject::Call(RequestId::try_from("r1").expect("valid"));
        assert!(matches!(
            placed.current(&r1),
            Current::Broken(chain) if chain.breakage() == ChainBreakage::Unread
        ));
        let r2 = PlacementSubject::Call(RequestId::try_from("r2").expect("valid"));
        assert_eq!(placed.current(&r2), Current::Nothing);
        assert_eq!(placed.broken().count(), 1);
        assert_eq!(facts.declarations().iter().count(), 0);
    }

    /// ADR-110: a prompt that no call carries and no hook took, which a
    /// subagent's call reaches only through the records of its run (a tie, a
    /// tool use of the main run, an instruction of the main run), is a subject
    /// whose unread placement file breaks it.
    #[test]
    fn a_placement_file_under_a_prompt_reached_only_through_a_route_breaks_that_prompt() {
        use crate::app::ports::tie::{InstructionStore, ToolCallStore};
        use crate::domain::ids::{AgentId, RequestId, ToolCallId};
        use crate::domain::instruction::{Answers, CallInstruction};
        use crate::domain::link::sighting::CallKey;
        use crate::domain::observation::SeenPlace;
        use crate::domain::placement::{ChainBreakage, Current};
        use crate::domain::tie::{
            CarriedPrompt, TiedCall, ToolCallTie, ToolUseRun, TranscriptToolUse,
        };

        let records = FakeRecordStore::default();
        let key = |id: &str| CallKey::new(session("s1"), ToolCallId::try_from(id).expect("valid"));
        let id = |text: &str| PromptId::try_from(text).expect("valid");
        records
            .put_tie(
                &ToolCallTie::new(
                    key("t1"),
                    SeenPlace::Main,
                    TiedCall::SubagentStart,
                    CarriedPrompt::Carried(id("p7")),
                ),
                &adapter(),
            )
            .expect("kept");
        records
            .put_tool_use(
                &TranscriptToolUse::new(
                    key("t2"),
                    TiedCall::SubagentStart,
                    ToolUseRun::Main {
                        prompt: CarriedPrompt::Carried(id("p8")),
                    },
                ),
                &adapter(),
            )
            .expect("kept");
        records
            .put_instruction(
                &CallInstruction::new(
                    session("s1"),
                    AgentId::try_from("a1").expect("valid"),
                    RequestId::try_from("r1").expect("valid"),
                    Answers::MainRun(Some(id("p9"))),
                ),
                &adapter(),
            )
            .expect("kept");
        let damaged = |path: &str| DamagedFile::new(path.to_owned(), "not json".to_owned());
        let placements = FakePlacementStore::holding(
            Vec::new(),
            vec![
                (
                    "prompt-s1-p7".to_owned(),
                    damaged("work_placements/v1/c/7.json"),
                ),
                (
                    "prompt-s1-p8".to_owned(),
                    damaged("work_placements/v1/c/8.json"),
                ),
                (
                    "prompt-s1-p9".to_owned(),
                    damaged("work_placements/v1/c/9.json"),
                ),
            ],
        );
        let rig = Rig::new();
        let calls = Calls::from_evidence(Vec::new(), Vec::new()).expect("no calls");

        let facts = read_place_facts(
            &calls,
            &rig.submissions,
            &rig.store,
            &records,
            &records,
            &records,
            &placements,
            &KnownCommits::none(),
        )
        .expect("read");

        for text in ["p7", "p8", "p9"] {
            let subject = PlacementSubject::Prompt(prompt("s1", text));
            assert!(
                matches!(
                    facts.placements().current(&subject),
                    Current::Broken(chain) if chain.breakage() == ChainBreakage::Unread
                ),
                "{text}"
            );
        }
        assert_eq!(facts.placements().broken().count(), 3);
        assert_eq!(facts.damaged().files().len(), 3);
    }

    /// ADR-110: `work place` knows the prompts a reader knows, so a prompt
    /// that only the records of a run name (a tie, a tool use of the main
    /// run, an instruction of the main run) can be placed.
    #[test]
    fn a_prompt_reached_only_through_a_route_can_be_placed() {
        use crate::app::ports::tie::{InstructionStore, ToolCallStore};
        use crate::domain::ids::{AgentId, RequestId, ToolCallId};
        use crate::domain::instruction::{Answers, CallInstruction};
        use crate::domain::link::sighting::CallKey;
        use crate::domain::observation::SeenPlace;
        use crate::domain::tie::{
            CarriedPrompt, TiedCall, ToolCallTie, ToolUseRun, TranscriptToolUse,
        };

        let rig = Rig::new();
        let key = |id: &str| CallKey::new(session("s1"), ToolCallId::try_from(id).expect("valid"));
        let id = |text: &str| PromptId::try_from(text).expect("valid");
        rig.records
            .put_tie(
                &ToolCallTie::new(
                    key("t1"),
                    SeenPlace::Main,
                    TiedCall::SubagentStart,
                    CarriedPrompt::Carried(id("p7")),
                ),
                &adapter(),
            )
            .expect("kept");
        rig.records
            .put_tool_use(
                &TranscriptToolUse::new(
                    key("t2"),
                    TiedCall::SubagentStart,
                    ToolUseRun::Main {
                        prompt: CarriedPrompt::Carried(id("p8")),
                    },
                ),
                &adapter(),
            )
            .expect("kept");
        rig.records
            .put_instruction(
                &CallInstruction::new(
                    session("s1"),
                    AgentId::try_from("a1").expect("valid"),
                    RequestId::try_from("r1").expect("valid"),
                    Answers::MainRun(Some(id("p9"))),
                ),
                &adapter(),
            )
            .expect("kept");
        rig.declare("a", None).expect("declared");

        let outcome = rig.place(
            ["p7", "p8", "p9"]
                .into_iter()
                .map(|text| on(&prompt("s1", text), PlacementSays::Work(work("a")), None))
                .collect(),
        );
        assert_eq!(outcome.lines, vec![LineResult::Kept; 3]);
        assert_eq!(outcome.written, Written::All);
        let unnamed = rig.place(vec![on(
            &prompt("s1", "p6"),
            PlacementSays::Work(work("a")),
            None,
        )]);
        assert_eq!(
            unnamed.lines,
            vec![LineResult::Refused(PlacementRefused::UnknownPrompt)]
        );
    }

    #[test]
    fn a_declaration_is_kept_once_and_its_label_binds_a_start() {
        let rig = Rig::new();
        let first = rig.declare("d", Some("s2")).expect("declared");
        assert_eq!(first.kept(), Kept::New);
        let again = rig.declare("d", Some("s2")).expect("declared");
        assert_eq!(again.kept(), Kept::Already);
        assert!(matches!(
            rig.declare("d", Some("other")),
            Err(DeclareError::Refused(
                WorkRefused::DeclarationLabelDiffers { .. }
            ))
        ));
        let refused = rig
            .mark(
                WorkAsked::Start {
                    work: work("d"),
                    label: Some(WorkLabel::try_from("other").expect("valid")),
                },
                ScopeAsked::Session(session("s1")),
            )
            .expect_err("refused");
        assert!(matches!(
            refused,
            WorkError::Refused(WorkRefused::LabelDiffers { .. })
        ));
        // A declaration opens nothing in any scope.
        let (marks, _) = read_marks(&rig.store).expect("read");
        assert!(marks.open_now().is_empty());
    }

    #[test]
    fn a_mark_is_kept_after_the_last_one_of_its_scope_and_says_what_it_closed() {
        let rig = Rig::new();
        let first = rig
            .mark(start("a"), ScopeAsked::WorktreeOf(dir()))
            .expect("kept");
        assert_eq!(first.kept().kept(), Kept::New);
        assert_eq!(first.closed(), None);
        assert_eq!(first.kept().record().mark().after(), None);
        let second = rig
            .mark(start("b"), ScopeAsked::WorktreeOf(dir()))
            .expect("kept");
        assert_eq!(second.closed(), Some(&work("a")));
        assert_eq!(
            second.kept().record().mark().after(),
            Some(first.kept().record().key())
        );
        assert_eq!(rig.store.marks_kept().len(), 2);
    }

    #[test]
    fn a_refused_mark_writes_nothing() {
        let rig = Rig::new();
        let refused = rig
            .mark(WorkAsked::Stop, ScopeAsked::Session(session("s1")))
            .expect_err("refused");
        assert!(matches!(
            refused,
            WorkError::Refused(WorkRefused::NothingOpen)
        ));
        assert!(!refused.was_written());
        assert!(rig.store.marks_kept().is_empty());
    }

    #[test]
    fn a_directory_in_no_worktree_names_no_scope() {
        let mut rig = Rig::new();
        rig.worktrees = FakeWorktrees::outside();
        let refused = rig
            .mark(start("a"), ScopeAsked::WorktreeOf(dir()))
            .expect_err("refused");
        assert!(matches!(refused, WorkError::NoWorktree));
        assert!(rig.store.marks_kept().is_empty());
    }

    #[test]
    fn a_prompt_is_stamped_with_the_work_open_in_its_worktree() {
        let rig = Rig::new();
        rig.mark(start("a"), ScopeAsked::WorktreeOf(dir()))
            .expect("kept");
        let (stamp, receipt) = rig.stamp(&prompt("s1", "p1"), Some(&dir()));
        assert_eq!(receipt, Receipt::Stored);
        assert_eq!(
            stamp.stamped(),
            &Stamped::work(work("a"), BTreeSet::from([StampSource::WorktreeScope]))
                .expect("a source")
        );
    }

    #[test]
    fn the_first_stamp_of_a_prompt_stays_when_the_work_changes() {
        let rig = Rig::new();
        let (first, _) = rig.stamp(&prompt("s1", "p1"), Some(&dir()));
        assert_eq!(first.stamped(), &Stamped::NoWork);
        rig.mark(start("a"), ScopeAsked::WorktreeOf(dir()))
            .expect("kept");
        let (_, receipt) = rig.stamp(&prompt("s1", "p1"), Some(&dir()));
        assert!(matches!(receipt, Receipt::Found(Comparison::Differs(_))));
        let (stamps, _) = read_stamps(&rig.store).expect("read");
        assert_eq!(stamps.of(&prompt("s1", "p1")), Some(&Stamped::NoWork));
        // A later prompt takes the work.
        let (later, _) = rig.stamp(&prompt("s1", "p2"), Some(&dir()));
        assert!(matches!(later.stamped(), Stamped::Work(_)));
    }

    #[test]
    fn a_mark_file_that_cannot_be_read_leaves_every_stamp_undecided_and_stops_every_mark() {
        // The scope has `start a` and then a stop whose file cannot be read: what
        // is left of the chain says that `a` is open, which the stop closed.
        let rig = Rig::new();
        rig.mark(start("a"), ScopeAsked::WorktreeOf(dir()))
            .expect("kept");
        let stop = rig
            .mark(WorkAsked::Stop, ScopeAsked::WorktreeOf(dir()))
            .expect("kept");
        let mut rig = rig;
        rig.store = FakeWorkStore::holding_unread(
            rig.store.marks_kept(),
            vec![stop.kept().record().clone()],
        );

        let (stamp, _) = rig.stamp(&prompt("s1", "p1"), Some(&dir()));
        assert_eq!(
            stamp.stamped(),
            &Stamped::Undecided(Undecided::MarksNotRead)
        );
        // No mark is added on a chain that cannot be read whole.
        let refused = rig
            .mark(start("b"), ScopeAsked::WorktreeOf(dir()))
            .expect_err("refused");
        assert!(
            matches!(refused, WorkError::DamagedMarks { count: 1, .. }),
            "{refused:?}"
        );
        assert!(!refused.was_written());
        assert_eq!(rig.store.marks_kept().len(), 2);
    }

    #[test]
    fn what_cannot_be_read_is_written_as_an_undecided_stamp() {
        let mut rig = Rig::new();
        rig.worktrees = FakeWorktrees::failing();
        let (stamp, _) = rig.stamp(&prompt("s1", "p1"), Some(&dir()));
        assert_eq!(
            stamp.stamped(),
            &Stamped::Undecided(Undecided::WorktreeNotRead)
        );
        let rig = Rig::new();
        let (stamp, _) = rig.stamp(&prompt("s1", "p2"), None);
        assert_eq!(
            stamp.stamped(),
            &Stamped::Undecided(Undecided::WorktreeNotRead)
        );
        let mut rig = Rig::new();
        rig.store = FakeWorkStore::failing_marks();
        let (stamp, _) = rig.stamp(&prompt("s1", "p3"), Some(&dir()));
        assert_eq!(
            stamp.stamped(),
            &Stamped::Undecided(Undecided::MarksNotRead)
        );
        let (stamps, _) = read_stamps(&rig.store).expect("read");
        assert!(stamps.of(&prompt("s1", "p3")).is_some());
    }

    // ---- tokenprobe's tools (ADR-112) ----

    use crate::app::fakes::FakeStatementStore;
    use crate::domain::tie::{CallWorktree, WorkToolCall};
    use crate::domain::work::{WorkMark, WorkMarkKey, WorkSays, WorkStatement};

    fn call_id(text: &str) -> ToolCallId {
        ToolCallId::try_from(text).expect("valid")
    }

    fn call_key(session_text: &str, call: &str) -> CallKey {
        CallKey::new(session(session_text), call_id(call))
    }

    fn by_tool(session_text: &str, call: &str) -> MadeBy {
        MadeBy::Tool {
            call: call_key(session_text, call),
            run: SeenPlace::Main,
        }
    }

    fn worktree_x() -> WorktreeRef {
        WorktreeRef::from_sha256(&[0x58; 32])
    }

    impl Rig {
        /// The records the hook keeps before the call `call` of `session_text`
        /// in the main run, of `tool`.
        fn hooked(&self, session_text: &str, call: &str, tool: TiedCall) {
            let key = call_key(session_text, call);
            self.records
                .put_tie(
                    &ToolCallTie::new(key, SeenPlace::Main, tool, CarriedPrompt::NotCarried),
                    &self.adapter,
                )
                .expect("kept");
            self.records
                .put_work_tool_call(
                    &WorkToolCall::new(call_id(call), session(session_text)),
                    &self.adapter,
                )
                .expect("kept");
        }

        fn ports(&self) -> WorkPorts<'_> {
            WorkPorts {
                store: &self.store,
                declarations: &self.placements,
                worktrees: &self.worktrees,
                clock: &self.clock,
                adapter: &self.adapter,
            }
        }

        fn mark_by_tool(
            &self,
            asked: WorkAsked,
            scope: ToolScope,
            call: &str,
        ) -> Result<MarkedByTool, WorkError> {
            mark_by_tool(
                asked,
                scope,
                call_id(call),
                &ToolMarkPorts {
                    work: self.ports(),
                    tool_calls: &self.records,
                },
            )
        }

        fn say_ports<'a>(&'a self, statements: &'a FakeStatementStore) -> SayPorts<'a> {
            SayPorts {
                statements,
                placements: &self.placements,
                work: &self.store,
                clock: &self.clock,
                adapter: &self.adapter,
            }
        }

        fn say_by_tool(
            &self,
            statements: &FakeStatementStore,
            says: WorkStated,
            call: &str,
        ) -> Result<SaidByTool, SayError> {
            say_by_tool(
                work("a"),
                says,
                call_id(call),
                &ToolSayPorts {
                    say: self.say_ports(statements),
                    tool_calls: &self.records,
                },
            )
        }
    }

    fn marking(tool: MarkTool, worktree: CallWorktree) -> TiedCall {
        TiedCall::WorkMark { tool, worktree }
    }

    /// The tie of a call of `work_start` whose directory is in no worktree.
    fn starting() -> TiedCall {
        marking(MarkTool::Start, CallWorktree::NotInWorktree)
    }

    /// The tie of a call of `work_stop` whose directory is in no worktree.
    fn stopping() -> TiedCall {
        marking(MarkTool::Stop, CallWorktree::NotInWorktree)
    }

    fn in_x() -> CallWorktree {
        CallWorktree::In(worktree_x())
    }

    /// A mark another writer keeps under the name of the first mark of the
    /// session `s2`.
    fn first_of_s2(says: WorkSays, by: MadeBy) -> KeptWorkMark {
        KeptWorkMark::new(
            WorkMarkKey::from_sha256(&[0xA0; 32]),
            WorkMark::new(
                WorkScope::Session(session("s2")),
                None,
                says,
                Timestamp::from_unix_nanos(1),
                by,
            ),
        )
    }

    fn says_start(id: &str) -> WorkSays {
        WorkSays::Start {
            work: work(id),
            label: None,
        }
    }

    #[test]
    fn a_tools_mark_takes_its_session_and_worktree_from_the_records_of_the_call() {
        // The rig's directory is in `tree()`; the tie says `worktree_x()`.
        let rig = Rig::new();
        rig.hooked("s2", "t1", marking(MarkTool::Start, in_x()));
        rig.hooked("s2", "t2", marking(MarkTool::Start, in_x()));

        let by_session = rig
            .mark_by_tool(start("a"), ToolScope::Session, "t1")
            .expect("kept");
        let mark = by_session.marked().kept().record().mark();
        assert_eq!(mark.scope(), &WorkScope::Session(session("s2")));
        assert_eq!(mark.by(), &by_tool("s2", "t1"));
        assert_eq!(mark.made_in(), Some(&session("s2")));
        assert_eq!(by_session.call(), &call_key("s2", "t1"));
        assert_eq!(by_session.run(), &SeenPlace::Main);

        let by_worktree = rig
            .mark_by_tool(start("b"), ToolScope::Worktree, "t2")
            .expect("kept");
        assert_eq!(
            by_worktree.marked().kept().record().mark().scope(),
            &WorkScope::Worktree(worktree_x())
        );
    }

    #[test]
    fn a_tool_writes_nothing_when_the_records_of_its_call_do_not_let_it() {
        type Case = (&'static str, fn(&Rig), ToolScope, ToolCallRefused);
        let cases: [Case; 7] = [
            (
                "no record",
                |_| {},
                ToolScope::Session,
                ToolCallRefused::NotTied,
            ),
            (
                "no tie",
                |rig| {
                    rig.records
                        .put_work_tool_call(
                            &WorkToolCall::new(call_id("t1"), session("s1")),
                            &rig.adapter,
                        )
                        .expect("kept");
                },
                ToolScope::Session,
                ToolCallRefused::NotTied,
            ),
            (
                "the id in two sessions",
                |rig| {
                    rig.hooked("s1", "t1", starting());
                    rig.records
                        .put_work_tool_call(
                            &WorkToolCall::new(call_id("t1"), session("s9")),
                            &rig.adapter,
                        )
                        .expect("kept");
                },
                ToolScope::Session,
                ToolCallRefused::CallIdInSessions,
            ),
            (
                "a disputed tie",
                |rig| {
                    rig.hooked("s1", "t1", starting());
                    rig.records
                        .put_tie(
                            &ToolCallTie::new(
                                call_key("s1", "t1"),
                                SeenPlace::Main,
                                TiedCall::WorkSay,
                                CarriedPrompt::NotCarried,
                            ),
                            &rig.adapter,
                        )
                        .expect("kept");
                },
                ToolScope::Session,
                ToolCallRefused::TieDisputed,
            ),
            (
                "a tie of Bash",
                |rig| rig.hooked("s1", "t1", TiedCall::Bash),
                ToolScope::Session,
                ToolCallRefused::OtherTool,
            ),
            (
                "a worktree asked and none tied",
                |rig| rig.hooked("s1", "t1", starting()),
                ToolScope::Worktree,
                ToolCallRefused::WorktreeNotTied(NoCallWorktree::NotInWorktree),
            ),
            (
                "a tie of another marking tool (ADR-112: the tie is not of the tool called)",
                |rig| rig.hooked("s1", "t1", stopping()),
                ToolScope::Session,
                ToolCallRefused::OtherTool,
            ),
        ];
        for (name, given, scope, expected) in cases {
            let rig = Rig::new();
            given(&rig);
            let refused = rig.mark_by_tool(start("a"), scope, "t1").expect_err(name);
            assert!(
                matches!(&refused, WorkError::ToolCall(why) if why == &expected),
                "{name}: {refused:?}"
            );
            assert!(!refused.was_written(), "{name}");
            assert!(rig.store.marks_kept().is_empty(), "{name}");
        }
    }

    #[test]
    fn a_tie_that_cannot_be_read_writes_nothing() {
        let mut rig = Rig::new();
        rig.records = FakeRecordStore::default().with_unread_tie(call_key("s1", "t1"));
        rig.hooked("s1", "t1", starting());
        let refused = rig
            .mark_by_tool(start("a"), ToolScope::Session, "t1")
            .expect_err("refused");
        let file = DamagedFile::new("tool_call_ties/t1.json".to_owned(), "cut short".to_owned());
        assert!(
            matches!(
                &refused,
                WorkError::ToolCall(ToolCallRefused::TieUnread(unread)) if unread == &file
            ),
            "{refused:?}"
        );
        // The message names the file to restore or move.
        assert!(
            refused.to_string().contains("tool_call_ties/t1.json"),
            "{refused}"
        );
        assert!(rig.store.marks_kept().is_empty());
    }

    #[test]
    fn a_worktree_that_could_not_be_read_still_lets_the_session_be_marked() {
        let rig = Rig::new();
        let unreadable = marking(MarkTool::Start, CallWorktree::Unreadable);
        rig.hooked("s1", "t1", unreadable);
        let refused = rig
            .mark_by_tool(start("a"), ToolScope::Worktree, "t1")
            .expect_err("refused");
        assert!(matches!(
            refused,
            WorkError::ToolCall(ToolCallRefused::WorktreeNotTied(NoCallWorktree::Unreadable))
        ));
        rig.mark_by_tool(start("a"), ToolScope::Session, "t1")
            .expect("kept");
        assert_eq!(rig.store.marks_kept().len(), 1);
    }

    #[test]
    fn a_tool_call_sent_again_writes_no_second_mark_and_closes_nothing() {
        let rig = Rig::new();
        rig.hooked("s1", "t0", starting());
        rig.hooked("s1", "t1", stopping());
        rig.mark_by_tool(start("a"), ToolScope::Session, "t0")
            .expect("kept");
        let first = rig
            .mark_by_tool(WorkAsked::Stop, ToolScope::Session, "t1")
            .expect("kept");
        assert_eq!(first.marked().closed(), Some(&work("a")));
        // Sent again after the head of the chain is its own mark.
        let again = rig
            .mark_by_tool(WorkAsked::Stop, ToolScope::Session, "t1")
            .expect("already");
        assert_eq!(again.marked().kept().kept(), Kept::Already);
        assert_eq!(again.marked().closed(), None);
        assert_eq!(
            again.marked().kept().record(),
            first.marked().kept().record()
        );
        assert_eq!(again.call(), &call_key("s1", "t1"));
        assert_eq!(rig.store.marks_kept().len(), 2);
    }

    #[test]
    fn a_tool_call_and_its_own_mark_put_at_once_is_already_kept() {
        let mut rig = Rig::new();
        rig.store = FakeWorkStore::default()
            .racing(vec![first_of_s2(says_start("a"), by_tool("s2", "t1"))]);
        rig.hooked("s2", "t1", starting());
        let marked = rig
            .mark_by_tool(start("a"), ToolScope::Session, "t1")
            .expect("already");
        assert_eq!(marked.marked().kept().kept(), Kept::Already);
        assert_eq!(marked.marked().closed(), None);
        assert_eq!(rig.store.marks_kept().len(), 1);
    }

    #[test]
    fn another_writers_same_mark_put_first_refuses_a_tools_mark() {
        // CheckedMark::against, the rows of a tool's mark (r5 #1): another tool
        // call, and a command, each put between the check and the put.
        for (name, first) in [
            ("another tool call", by_tool("s2", "t2")),
            (
                "a command",
                MadeBy::Command {
                    made_in: Some(session("s2")),
                },
            ),
        ] {
            let mut rig = Rig::new();
            rig.store =
                FakeWorkStore::default().racing(vec![first_of_s2(says_start("a"), first.clone())]);
            rig.hooked("s2", "t1", starting());
            let refused = rig
                .mark_by_tool(start("a"), ToolScope::Session, "t1")
                .expect_err(name);
            assert!(
                matches!(refused, WorkError::Refused(WorkRefused::RecordedAtOnce)),
                "{name}: {refused:?}"
            );
            let kept = rig.store.marks_kept();
            assert_eq!(kept.len(), 1, "{name}");
            assert_eq!(kept[0].mark().by(), &first, "{name}");
            // Called again (a new tool call), the mark follows the one kept.
            rig.hooked("s2", "t3", starting());
            let again = rig
                .mark_by_tool(start("b"), ToolScope::Session, "t3")
                .expect(name);
            assert_eq!(
                again.marked().kept().record().mark().after(),
                Some(kept[0].key()),
                "{name}"
            );
        }
    }

    #[test]
    fn a_commands_mark_finding_a_tools_same_mark_is_already_kept() {
        // ADR-94 for a command's mark, whoever wrote the one found (r5 #1).
        let mut rig = Rig::new();
        let tools = first_of_s2(says_start("a"), by_tool("s2", "t1"));
        rig.store = FakeWorkStore::default().racing(vec![tools.clone()]);
        let marked = rig
            .mark(start("a"), ScopeAsked::Session(session("s2")))
            .expect("already");
        assert_eq!(marked.kept().kept(), Kept::Already);
        assert_eq!(marked.kept().record(), &tools);
        assert_eq!(rig.store.marks_kept(), vec![tools]);
    }

    #[test]
    fn a_mark_that_says_otherwise_put_first_refuses_either_writer() {
        let mut rig = Rig::new();
        rig.store = FakeWorkStore::default()
            .racing(vec![first_of_s2(says_start("z"), by_tool("s2", "t1"))]);
        let refused = rig
            .mark(start("a"), ScopeAsked::Session(session("s2")))
            .expect_err("refused");
        assert!(matches!(
            refused,
            WorkError::Refused(WorkRefused::RecordedAtOnce)
        ));
    }

    // ---- work_say ----

    fn statement_of(says: WorkStated, by: MadeBy) -> KeptWorkStatement {
        use crate::domain::work::StatementKey;
        KeptWorkStatement::new(
            StatementKey::from_sha256(&[0xB0; 32]),
            WorkStatement::new(work("a"), says, None, Timestamp::from_unix_nanos(1), by),
        )
    }

    /// A rig in which the work `a` is known (started in `s1`) and `t` is a call
    /// of `work_say` of `s2`.
    fn say_rig(call: &str) -> Rig {
        let rig = Rig::new();
        rig.mark(start("a"), ScopeAsked::Session(session("s1")))
            .expect("kept");
        rig.hooked("s2", call, TiedCall::WorkSay);
        rig
    }

    #[test]
    fn a_tools_statement_carries_the_session_and_the_tool_call_of_its_records() {
        let rig = say_rig("t1");
        let statements = FakeStatementStore::default();
        let said = rig
            .say_by_tool(&statements, WorkStated::Done, "t1")
            .expect("kept");
        assert!(said.wrote());
        let statement = said.kept().record().statement();
        assert_eq!(statement.by(), &by_tool("s2", "t1"));
        assert_eq!(statement.by().made_in(), Some(&session("s2")));
        // Sent again: already kept, and this call wrote it.
        let again = rig
            .say_by_tool(&statements, WorkStated::Done, "t1")
            .expect("already");
        assert_eq!(again.kept().kept(), Kept::Already);
        assert!(again.wrote());
        assert_eq!(statements.statements_kept().len(), 1);
    }

    #[test]
    fn work_say_writes_nothing_without_its_records_or_for_a_tie_of_a_mark() {
        let rig = Rig::new();
        rig.mark(start("a"), ScopeAsked::Session(session("s1")))
            .expect("kept");
        let statements = FakeStatementStore::default();
        let refused = rig
            .say_by_tool(&statements, WorkStated::Done, "t1")
            .expect_err("refused");
        assert!(matches!(
            refused,
            SayError::ToolCall(ToolCallRefused::NotTied)
        ));
        rig.hooked("s2", "t1", starting());
        let refused = rig
            .say_by_tool(&statements, WorkStated::Done, "t1")
            .expect_err("refused");
        assert!(matches!(
            refused,
            SayError::ToolCall(ToolCallRefused::OtherTool)
        ));
        assert!(statements.statements_kept().is_empty());
    }

    #[test]
    fn another_writers_same_statement_is_already_kept_at_once_or_in_turn() {
        // r5 #2: the writer is not compared, so a race and a sequence give one
        // answer.
        let command = MadeBy::Command {
            made_in: Some(session("s1")),
        };
        for (name, first) in [
            ("a command", command),
            ("another tool call", by_tool("s2", "t2")),
        ] {
            let kept = statement_of(WorkStated::Done, first.clone());
            let at_once = FakeStatementStore::default().racing(vec![kept.clone()]);
            let in_turn = FakeStatementStore::holding(vec![kept.clone()], Vec::new());
            for (how, statements) in [("at once", at_once), ("in turn", in_turn)] {
                let rig = say_rig("t1");
                let said = rig
                    .say_by_tool(&statements, WorkStated::Done, "t1")
                    .expect("already");
                assert_eq!(said.kept().kept(), Kept::Already, "{name} {how}");
                assert!(!said.wrote(), "{name} {how}");
                assert_eq!(said.written_by(), &first, "{name} {how}");
                assert_eq!(
                    statements.statements_kept(),
                    vec![kept.clone()],
                    "{name} {how}"
                );
            }
        }
    }

    #[test]
    fn a_statement_that_says_otherwise_put_first_still_refuses() {
        let rig = say_rig("t1");
        let statements = FakeStatementStore::default()
            .racing(vec![statement_of(WorkStated::Dropped, by_tool("s2", "t2"))]);
        let refused = rig
            .say_by_tool(&statements, WorkStated::Done, "t1")
            .expect_err("refused");
        assert!(matches!(refused, SayError::Refused(_)), "{refused:?}");
        assert_eq!(statements.statements_kept().len(), 1);
    }

    #[test]
    fn a_commands_statement_after_a_tools_same_one_is_already_kept() {
        let rig = say_rig("t1");
        let statements = FakeStatementStore::default();
        rig.say_by_tool(&statements, WorkStated::Done, "t1")
            .expect("kept");
        let said = say(
            work("a"),
            WorkStated::Done,
            Some(session("s1")),
            &rig.say_ports(&statements),
        )
        .expect("already");
        assert_eq!(said.kept(), Kept::Already);
        assert_eq!(said.record().statement().by(), &by_tool("s2", "t1"));
    }

    // ---- the place reads the marks of tools ----

    fn no_calls() -> Calls {
        Calls::from_evidence(Vec::new(), Vec::new()).expect("no calls")
    }

    fn read_place(rig: &Rig) -> Result<PlaceFacts, StoreError> {
        read_place_facts(
            &no_calls(),
            &rig.submissions,
            &rig.store,
            &rig.records,
            &rig.records,
            &rig.records,
            &rig.placements,
            &KnownCommits::none(),
        )
    }

    fn read_work(rig: &Rig) -> Result<WorkFacts, ReadWorkError> {
        read_work_facts(
            &no_calls(),
            &rig.submissions,
            &rig.store,
            &rig.records,
            &rig.records,
            &rig.records,
            &rig.placements,
            &KnownCommits::none(),
        )
    }

    // ---- commits (ADR-114) ----

    fn on_commit(commit: &CommitHash, says: PlacementSays) -> PlacementAsked {
        PlacementAsked {
            subject: SubjectAsked::Commit(commit.clone()),
            says,
            basis: Basis::Stated,
            method: None,
            key: None,
        }
    }

    #[test]
    fn a_send_of_prompts_alone_never_asks_the_repository() {
        let rig = Rig::new();
        rig.submit(&prompt("s1", "p1"));
        rig.declare("a", None).expect("declared");
        let placed = rig.place(vec![on(
            &prompt("s1", "p1"),
            PlacementSays::Work(work("a")),
            None,
        )]);
        assert_eq!(placed.lines, vec![LineResult::Kept]);
        assert!(rig.repository.asked.borrow().is_empty());
    }

    #[test]
    fn a_commit_the_repository_has_is_placed_and_asked_once() {
        use crate::domain::commit::fixtures::commit;

        let rig = Rig::new();
        rig.declare("a", None).expect("declared");
        rig.declare("b", None).expect("declared");
        let placed = rig.place(vec![
            on_commit(&commit(1), PlacementSays::Work(work("a"))),
            on_commit(&commit(1), PlacementSays::Work(work("b"))),
        ]);
        assert_eq!(placed.lines, vec![LineResult::Kept, LineResult::Kept]);
        assert_eq!(*rig.repository.asked.borrow(), vec![commit(1)]);
        assert_eq!(rig.placements.placements_kept().len(), 2);
    }

    #[test]
    fn a_commit_the_repository_lacks_or_cannot_tell_refuses_the_batch_with_its_reason() {
        use crate::domain::commit::fixtures::commit;
        use crate::domain::outcome::Presence;

        let git_says = "fatal: not a git repository (or any of the parent directories): .git";
        let mut rig = Rig::new();
        rig.repository.answers = BTreeMap::from([
            (commit(1), Presence::Missing),
            (commit(2), Presence::Unreadable(git_says.to_owned())),
        ]);
        rig.submit(&prompt("s1", "p1"));
        rig.submit(&prompt("s1", "p2"));
        rig.declare("a", None).expect("declared");
        let mut missing = on_commit(&commit(1), PlacementSays::Work(work("a")));
        missing.key = Some(send("k1"));
        let placed = rig.place(vec![
            missing,
            on_commit(&commit(2), PlacementSays::Work(work("a"))),
            // Its key is the refused first line's: what it rests on cannot be
            // told.
            on(
                &prompt("s1", "p1"),
                PlacementSays::Work(work("a")),
                Some("k1"),
            ),
            on(&prompt("s1", "p2"), PlacementSays::Work(work("a")), None),
        ]);

        assert_eq!(
            placed.lines,
            vec![
                LineResult::Refused(PlacementRefused::CommitNotInRepository(commit(1))),
                LineResult::Refused(PlacementRefused::RepositoryUnreadable {
                    commit: commit(2),
                    reason: git_says.to_owned(),
                }),
                LineResult::NotChecked,
                LineResult::NotWritten,
            ]
        );
        assert_eq!(placed.written, Written::None);
        assert!(placed.stopped_by.is_none());
        assert!(rig.placements.placements_kept().is_empty());
        assert!(rig.placements.keys_kept().is_empty());
        assert_eq!(*rig.repository.asked.borrow(), vec![commit(1), commit(2)]);
    }

    #[test]
    fn an_unread_placement_file_breaks_a_known_commit_and_is_counted_alike_on_every_path() {
        use crate::domain::commit::fixtures::commit;
        use crate::domain::placement::{ChainBreakage, Current};

        let named = PlacementSubject::Commit(commit(1));
        let name = FakePlacementStore::default().subject_name(&named);
        let damaged = |path: &str| DamagedFile::new(path.to_owned(), "not json".to_owned());
        let mut rig = Rig::new();
        rig.placements = FakePlacementStore::holding(
            Vec::new(),
            vec![
                (name, damaged("work_placements/v1/c/1.json")),
                ("nobody".to_owned(), damaged("work_placements/v1/d/2.json")),
            ],
        );
        let read = |commits: &KnownCommits| {
            read_place_facts(
                &no_calls(),
                &rig.submissions,
                &rig.store,
                &rig.records,
                &rig.records,
                &rig.records,
                &rig.placements,
                commits,
            )
            .expect("read")
        };
        let known = read(&KnownCommits(BTreeSet::from([commit(1)])));
        let none = read(&KnownCommits::none());

        assert!(matches!(
            known.placements().current(&named),
            Current::Broken(chain) if chain.breakage() == ChainBreakage::Unread
        ));
        assert_eq!(none.placements().current(&named), Current::Nothing);
        assert_eq!(known.placements().broken().count(), 1);
        assert_eq!(none.placements().broken().count(), 0);
        assert_eq!(known.damaged().files().len(), 2);
        assert_eq!(none.damaged().files().len(), 2);
    }

    #[test]
    fn the_known_commits_are_none_on_a_path_that_places_none() {
        assert_eq!(KnownCommits::none().subjects().count(), 0);
    }

    #[test]
    fn the_place_is_read_when_the_marks_branch_and_the_work_is_not() {
        let scope = WorkScope::Session(session("s1"));
        let mark = |byte: u8, says: WorkSays, by: MadeBy| {
            KeptWorkMark::new(
                WorkMarkKey::from_sha256(&[byte; 32]),
                WorkMark::new(scope.clone(), None, says, Timestamp::from_unix_nanos(1), by),
            )
        };
        let mut rig = Rig::new();
        // Two marks follow the same (no) mark: the chain branches.
        rig.store = FakeWorkStore::holding_unread(
            vec![
                mark(1, says_start("a"), by_tool("s1", "t1")),
                mark(2, says_start("b"), MadeBy::Command { made_in: None }),
            ],
            Vec::new(),
        );
        assert!(read_place(&rig).is_ok());
        assert!(matches!(
            read_work(&rig),
            Err(ReadWorkError::Marks(ReadMarksError::Broken(_)))
        ));
    }

    #[test]
    fn an_unread_mark_file_is_of_the_place_and_a_tools_mark_cut_after_it_says_so() {
        let scope = WorkScope::Session(session("s1"));
        let m1 = KeptWorkMark::new(
            WorkMarkKey::from_sha256(&[1; 32]),
            WorkMark::new(
                scope.clone(),
                None,
                says_start("a"),
                Timestamp::from_unix_nanos(1),
                MadeBy::Command { made_in: None },
            ),
        );
        let m2 = KeptWorkMark::new(
            WorkMarkKey::from_sha256(&[2; 32]),
            WorkMark::new(
                scope,
                Some(*m1.key()),
                says_start("b"),
                Timestamp::from_unix_nanos(2),
                by_tool("s1", "t1"),
            ),
        );
        let mut rig = Rig::new();
        rig.store = FakeWorkStore::holding_unread(vec![m1.clone(), m2.clone()], vec![m1.clone()]);

        let place = read_place(&rig).expect("read");
        let of_place: Vec<&str> = place
            .damaged()
            .files()
            .iter()
            .map(DamagedFile::location)
            .collect();
        let m1_file = rig.store.mark_location(m1.key());
        let m2_file = rig.store.mark_location(m2.key());
        assert_eq!(of_place, [m1_file.as_str()]);

        let facts = read_work(&rig).expect("read");
        let of_work: Vec<(&str, &str)> = facts
            .damaged()
            .map(|file| (file.location(), file.reason()))
            .collect();
        assert_eq!(
            of_work,
            [
                (m1_file.as_str(), "cut short"),
                (m2_file.as_str(), FOLLOWS_UNREAD_TOOL),
            ]
        );
    }
}
