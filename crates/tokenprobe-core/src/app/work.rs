//! Work: keep the mark that starts, continues or stops a piece of work, and
//! stamp a prompt with the work open when it is submitted (REQ-40; ADR-106).
//!
//! ```text
//! mark(asked, scope, made_in)                    stamp(prompt, dir)
//!   scope_of ──────> WorkScope                     read_marks ── Err ─> Undecided
//!     a directory in no worktree ─> NoWorktree     worktree_of(dir) ─ Err ─> Undecided
//!   read_marks ────> WorkMarks::new(store.marks())  process.work()
//!   clock.now() once ─> made_at                    Stamped::decide(..)
//!   CheckedMark::of(asked, scope, .., marks)        put_stamp
//!     Err(refused) ─> WorkError::Refused              Created ─> Receipt::Stored
//!     Ok(checked)                                     Exists(first)
//!       put_mark  Created ─> read back ─> Kept::New     ─> Receipt::Found(first.compare)
//!                 Exists(kept) ─ checked.against(&kept)
//!                    Ok ──> Kept::Already
//!                    Err ─> WorkError::Refused(RecordedAtOnce)
//!
//! read_place_facts ── submissions, stamps, tool call records, run starts,
//!                      instructions, placements (no marks, no declarations)
//!                      ─> PlaceFacts: the lines of the calls (export, the
//!                      sorted entries)
//!   read_placements(KnownSubjects::subjects: every call of the ledger by its
//!                   request id and the prompt it carries, the submissions' and
//!                   stamps' prompts, the prompts the tool call records and the
//!                   instructions name)
//!     an unread file under a subject's name ─> that subject broken (Unread)
//!     every unread placement file ─> the damaged files of the place
//! read_work_facts ─── read_place_facts, read_marks, read_declarations ─> WorkFacts
//!                      report --by work; damaged: place, marks, declarations
//! read_statements ─── the statements (ADR-111), one chain per piece of work
//!                      an unread file under a known work's name ─> that work broken
//!
//! place(asked, calls)  (work place, one line or a batch; ADR-110)
//!   read_marks, read_declarations ─> DeclaredWork      read_stamps, submissions, calls,
//!                                                      tool call records, instructions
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
//! say(work, says)  (work say; ADR-111)
//!   read_marks, read_declarations ─> DeclaredWork (the work known)
//!   read_statements(the work known) ─> WorkStatements    clock.now() once
//!   CheckedStatement::of ─ Err ─> SayError::Refused: nothing written
//!                        ├ Already(last) ─> the last statement, nothing written
//!                        └ New ─> put_statement ─> keep_once (against)
//! ```
//!
//! Invariants:
//!
//! - Every judgement is the domain's: whether a mark is accepted and which mark
//!   it follows is `CheckedMark::of`, whether the marks make one chain per scope
//!   is `WorkMarks::new`, and what a prompt is stamped with is `Stamped::decide`.
//!   The store never compares (ADR-38).
//! - Nothing is written for a mark that is refused. A mark written stays.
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
//! was written ([`SayError::was_written`]).

use std::collections::{BTreeMap, BTreeSet};

use crate::app::calls::ReadError;
use crate::app::hook::{Receipt, receive_once};
use crate::app::kept::{KeepOutcome, Kept, keep_once};
use crate::app::ports::hook::{RepositoryError, WorkingDir};
use crate::app::ports::placement::PlacementStore;
use crate::app::ports::statement::StatementStore;
use crate::app::ports::tie::{InstructionStore, RunStartStore, ToolCallStore};
use crate::app::ports::work::{ProcessWork, WorkStore, Worktrees};
use crate::app::ports::{AdapterId, Clock, ClockError, PutOutcome, StoreError, SubmissionStore};
use crate::domain::call::Calls;
use crate::domain::ids::{BatchId, SessionId, WriterName};
use crate::domain::nonempty::NonEmpty;
use crate::domain::place::PlaceFacts;
use crate::domain::placement::{
    Checked, CheckedBatch, CheckedDeclaration, CheckedPlacement, DeclarationChecked, DeclaredWork,
    KnownSubjects, LineResult, PlacementAsked, PlacementKey, PlacementSubject, Placements, SentKey,
    WorkDeclaration, WorkDeclarations, Written,
};
use crate::domain::prompt::{PromptRef, Submissions};
use crate::domain::uncounted::{Damaged, DamagedFile, cut_after_unread};
use crate::domain::work::WorkLabel;
use crate::domain::work::{
    BrokenWorkMarks, CheckedMark, CheckedStatement, KeptWorkMark, KeptWorkStatement, PromptStamp,
    StampField, Stamped, Stamps, StatementChecked, StatementRefused, StatementsOf, Undecided,
    WorkAsked, WorkId, WorkMarks, WorkRefused, WorkScope, WorkStated, WorkStatements, WorktreeSeen,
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

/// Every work mark kept, put in one chain for each scope, and the files that
/// could not be read (ADR-85).
///
/// A mark that cannot be read costs itself and every mark that follows it in
/// its chain: each of those is left out and counted with it as a damaged file.
///
/// # Errors
///
/// [`ReadMarksError`]: the store failed, or the marks of a scope are not one
/// chain.
pub fn read_marks(store: &dyn WorkStore) -> Result<(WorkMarks, Damaged), ReadMarksError> {
    let (kept, mut damaged) = store.marks()?.into_parts();
    let unread: BTreeSet<String> = damaged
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
    for item in cut {
        damaged.push(DamagedFile::new(
            store.mark_location(item.key()),
            FOLLOWS_UNREAD.to_owned(),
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
/// subagents' runs, the instructions their calls answer and the work
/// placements, of the whole ledger, with the files of those kinds that could
/// not be read. The work marks and the work declarations are not read, so
/// marks that are not one chain do not stop the lines of the calls, and a
/// declaration file that cannot be read changes no place (ADR-110). A ledger
/// with none of the records of runs or of the placements gives empty ones.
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
pub fn read_place_facts(
    calls: &Calls,
    submissions: &dyn SubmissionStore,
    work: &dyn WorkStore,
    records: &dyn ToolCallStore,
    starts: &dyn RunStartStore,
    instructions: &dyn InstructionStore,
    placements: &dyn PlacementStore,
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
            .collect();
    // A placement decides a place, so its file that cannot be read is among
    // the files of the place (ADR-110).
    let (placements, damaged_placements) = read_placements(placements, known)?;
    damaged.absorb(damaged_placements);
    Ok(PlaceFacts::new(
        submissions,
        stamps,
        records,
        starts,
        instructions,
        placements,
        damaged,
    ))
}

/// What a ledger holds about work, read once: the facts a call is placed by
/// ([`PlaceFacts`]), the work marks and the work declarations. Each file that
/// could not be read is held once: a file of the place facts in them (the
/// placement files among them), a mark file beside the marks, a declaration
/// file beside the declarations.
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

    /// The files of the place facts (the placement files among them), the work
    /// mark files and the work declaration files of the whole ledger that could
    /// not be read: those of `placed`, then the mark files, then the
    /// declaration files. A declaration decides no place, so its files are here
    /// and not among those of `placed` (ADR-110).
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
pub fn read_work_facts(
    calls: &Calls,
    submissions: &dyn SubmissionStore,
    work: &dyn WorkStore,
    records: &dyn ToolCallStore,
    starts: &dyn RunStartStore,
    instructions: &dyn InstructionStore,
    placements: &dyn PlacementStore,
) -> Result<WorkFacts, ReadWorkError> {
    let placed = read_place_facts(
        calls,
        submissions,
        work,
        records,
        starts,
        instructions,
        placements,
    )?;
    let (marks, mark_damaged) = read_marks(work)?;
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

/// Keeps the mark `asked` makes in `scope`, after the scope's last mark, or says
/// why it is not accepted. `made_in` is the session the agent's environment
/// names for the command, if any: data of the mark.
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
    let (marks, damaged) = read_marks(ports.store)?;
    if let Some(first) = damaged.files().first() {
        return Err(WorkError::DamagedMarks {
            count: damaged.count(),
            first: first.location().to_owned(),
        });
    }
    // A declaration file that cannot be read is a work not declared (ADR-110).
    let (declarations, _) = read_declarations(ports.declarations)?;
    let made_at = ports.clock.now()?;
    let checked = CheckedMark::of(asked, scope, made_in, made_at, &marks, &declarations)?;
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
    Ok(Marked {
        kept,
        closed: checked.closed().cloned(),
    })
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
    let (marks, _) = read_marks(ports.work)?;
    let (declarations, _) = read_declarations(ports.placements)?;
    let known = DeclaredWork::of(&marks, &declarations);
    let known_work: Vec<WorkId> = known.declared_work().into_iter().cloned().collect();
    // A statement file that cannot be read, under the name of known work,
    // breaks that work's chain, so nothing is put after it.
    let (statements, _) = read_statements(ports.statements, known_work)?;
    let at = ports.clock.now()?;
    match CheckedStatement::of(work.clone(), says, at, made_in, &known, &statements)? {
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
}
