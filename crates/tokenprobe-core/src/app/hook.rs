//! Hook: take in the hook before a tool call and the hook after it, the hook of a
//! prompt submitted, record an input that cannot be read, and read the sightings
//! back as the links take them (ADR-42, ADR-60, ADR-61, ADR-64, ADR-68, ADR-71,
//! ADR-75, ADR-101; REQ-31, REQ-40).
//!
//! The hook before a call keeps the mark of every journal of HEAD; the hook after
//! it keeps a commit sighting when it is worth keeping; the hook of a prompt
//! submitted keeps the name of the prompt. Every judgement is the domain's: this
//! module asks the ports and puts what they return into the value the domain
//! judges.
//!
//! ```text
//! before:
//!   the tie (every tool; ADR-109):
//!     no id of the call ────────────────────────────> TieOutcome::NoCallId
//!     an agent id that is not an id ────────────────> TieOutcome::RunUnreadable
//!     put_tie  Created ─> Stored ; Exists ─> Same ; Disputed ─> Disputed
//!              (a dispute is kept by the store; the first tie stays)
//!     the tool kept is the input's (BeforeInput::tie): Bash | SubagentStart |
//!     SubagentMessage | WorkSay; WorkMark { tool, worktree }: worktree_of(dir)
//!     once, and only when a tie is kept (ADR-112)
//!       Ok(Some) ─> In   Ok(None) ─> NotInWorktree   Err or no dir ─> Unreadable
//!   the work tool call (tokenprobe's three marking tools and work_say; ADR-112):
//!     no id of the call ────────────────────────────> TieOutcome::NoCallId
//!     an agent id that is not an id (no tie) ───────> TieOutcome::RunUnreadable
//!     put_work_tool_call(call id, session)  Created ─> Stored ; Exists ─> Same
//!                                           Disputed ─> Disputed (the first stays)
//!   the tie, the work tool call and the mark are each tried whatever came of the
//!   others; the first error is returned
//!   the mark (Bash only; for another tool: mark None, no repository opened):
//!   no id of the call ──────────────────────────────> NoCallId
//!   open(dir)  NotARepository | OtherObjectNames ───> NotInRepository | OtherObjectNames
//!              Err ───────────────────────────────> Err(HookError::Repository)
//!              Repository: HeadMark::new(key, marks)
//!                put_mark ─ receive_once:
//!                           Created ───────────────> Receipt::Stored
//!                           Exists(first) ─ first.compare(mark)
//!                                Same ────────────> Found(Same)
//!                                Differs(f) ──────> set_mark_apart ──> Found(Differs(f))
//!
//! after:
//!   open(dir)  NotARepository | OtherObjectNames ───> nothing kept
//!              Err ──────────────> no repository, problem RepositoryNotOpened
//!   end        Failed ───────────> CallEnd::Failed          (no candidates asked)
//!              Succeeded(shorts) ─ candidates(short), in order printed
//!                 HashLookup::new Ok ──> Answered | Err or no repository ──> Unanswered
//!   call       no id ────────────> SightedCall::Unidentified { end }
//!              id: mark(key)  none ─> NoMark
//!                  Some ─ now() Err or no repository ─> RepositoryUnread
//!                         mark.marks().taken_in(lasting)  Elsewhere ─> MarkElsewhere
//!                                                         Here ─> Journals(since(..))
//!   SightingContent::keeping   Empty ─────────────────> NothingSeen
//!                              Keep ─ put_sighting ─ receive_once:
//!                                     Created ─> Receipt::Stored
//!                                     Exists(first) ─ compare ─> Found(Same)
//!                                                     | set_sighting_apart, Found(Differs(f))
//!
//! submitted:
//!   PromptSubmission::new(PromptRef::new(session, prompt))
//!   put_submission ─ receive_once:
//!                    Created ──────────────────────────> Receipt::Stored
//!                    Exists(first) ─ first.compare ────> Found(Same)
//!                    (no field can differ: nothing is set apart)
//!   Err (the store, or the lock of a raise refused) ───> Err(HookError::Store),
//!                    nothing else is written
//!   then app::work::stamp(prompt, dir): the work marks, the worktree of dir and
//!   the variable are read, and the stamp is kept once under the same name;
//!   what could not be read is the stamp's own value, not an error
//!
//! unreadable input ─ clock.now() once ─> Envelope ─> unreadable.record ─> Unreadable
//! read_sightings:   store.sightings() ─> KeptSighting::new each ─> KeptSightings::new
//! ```
//!
//! Invariants:
//!
//! - Only the use cases of this module sit between a port and the domain, and
//!   each judgement has one place in the domain: the candidates are a lookup by
//!   [`HashLookup::new`], the run's place is [`SeenPlace::from_agent`], whether
//!   the marks are of this repository is
//!   [`HeadMarks::taken_in`](crate::domain::journal::HeadMarks::taken_in), what
//!   the journals say is
//!   [`HeadMarks::since`](crate::domain::journal::HeadMarks::since), whether a
//!   sighting is kept is [`SightingContent::keeping`], and whether two marks or
//!   two sightings are the same is [`HeadMark::compare`] and
//!   [`SightingContent::compare`], and whether a submission received again is the
//!   same is [`PromptSubmission::compare`]. The store never compares (ADR-38).
//! - A prompt submitted takes no clock: its submission holds the two ids and no
//!   time, and its stamp the work its sources name. The repository is asked one
//!   thing, the worktree of the directory, through [`Worktrees`]; it is not
//!   opened as the hooks of a tool call open it.
//! - A mark was found for the call and the repository could not be read at the
//!   hook after it: that is one value of the sighting,
//!   [`CallSpan::RepositoryUnread`], made in one place; no journal outcome is
//!   made for it (ADR-75). With no mark the span is `NoMark`, with no id of the
//!   call the call is `Unidentified`, and a short hash the repository could not
//!   be asked about is `Unanswered`.
//! - A hook before a call that cannot ask the repository keeps no mark and
//!   fails; the hook after the call then finds no mark. The tie is kept first:
//!   it needs no repository, so a repository that cannot be asked does not cost
//!   it. The mark is tried whatever came of the tie, so a store that fails for
//!   the tie does not cost the mark either; the first error is returned. An
//!   agent id that is not an id costs the tie only: the mark holds no run.
//! - The hook before a call of a tool that is not Bash opens no repository and
//!   takes no head mark ([`BeforeTool`]). Before a call of one of tokenprobe's
//!   three marking tools it asks the worktree of the call's directory once, as
//!   for a prompt submitted, and keeps it on the tie; before the tools of
//!   subagents and `work_say` it runs no git (ADR-109, ADR-112). It reads no
//!   argument of tokenprobe's tools and keeps no path.
//! - A hook after a call does not fail for a repository that could not be asked:
//!   what could not be told is kept as such, and the failure is a
//!   [`AfterProblem`] shown to the user and never kept.
//! - The clock is read when something is kept or recorded, once.
//!
//! # Errors
//!
//! [`HookError::Repository`] is a mark that could not be taken, because the
//! repository could not be asked before the call; fix the cause it names and
//! the next hook takes the mark. [`HookError::Store`] and [`HookError::Clock`]
//! wrap the errors of the stores and of the clock; the `Errors` section of
//! [`super::ports`] says how to fix each. What was kept before a failure stays.
//! [`ReadSightingsError::Kept`] and [`ReadSightingsError::Twins`] say that the
//! store paired the sightings wrongly; the `Errors` section of
//! [`crate::domain::link`] says where to look.

use crate::app::ports::hook::{
    AfterEnd, AfterInput, BeforeInput, BeforeTool, HookRead, MarkStore, Opened, Repositories,
    Repository, RepositoryError, SightingStore, SubmissionInput, Untied, WorkingDir,
};
use crate::app::ports::tie::ToolCallStore;
use crate::app::ports::work::{ProcessWork, WorkStore, Worktrees};
use crate::app::ports::{
    AdapterId, Clock, ClockError, Envelope, PutOutcome, StoreError, SubmissionStore, UnreadableLog,
};
use crate::app::work::{StampPorts, stamp};
use crate::domain::commit::{HashLookup, HashLookupError, ShortHash};
use crate::domain::compare::Comparison;
use crate::domain::ids::{SessionId, ToolCallId};
use crate::domain::journal::MarkOrigin;
use crate::domain::link::links::{
    KeptSighting, KeptSightingError, KeptSightings, KeptSightingsError,
};
use crate::domain::link::sighting::{
    CallEnd, CallKey, CallSpan, CommitSighting, HeadMark, Keeping, MarkField, Printed, SightedCall,
    SightingContent, SightingField,
};
use crate::domain::nonempty::NonEmpty;
use crate::domain::observation::{SeenPlace, SeenRun};
use crate::domain::prompt::{PromptRef, PromptSubmission, SubmissionField};
use crate::domain::tie::{CallWorktree, WorkToolCall};
use crate::domain::uncounted::Damaged;
use crate::domain::work::StampField;

/// The ports a hook is taken in through, and the adapter it is taken in as.
pub struct HookPorts<'a> {
    /// Opens the repository a hook ran in.
    pub repositories: &'a dyn Repositories,
    /// Keeps the marks taken before a tool call.
    pub marks: &'a dyn MarkStore,
    /// Keeps the ties of tool calls, kept before each (ADR-109).
    pub tool_calls: &'a dyn ToolCallStore,
    /// Keeps the sightings made after it.
    pub sightings: &'a dyn SightingStore,
    /// Keeps the submissions of prompts.
    pub submissions: &'a dyn SubmissionStore,
    /// Keeps the stamps of prompts, and holds the work marks a stamp reads.
    pub work: &'a dyn WorkStore,
    /// Tells the worktree a prompt was submitted in.
    pub worktrees: &'a dyn Worktrees,
    /// The variable of the agent's environment that names work.
    pub process: &'a dyn ProcessWork,
    /// Keeps an input that cannot be read.
    pub unreadable: &'a dyn UnreadableLog,
    /// The time a sighting is seen at, and an unreadable input is received at.
    pub clock: &'a dyn Clock,
    /// The adapter the hook is taken in as.
    pub adapter: &'a AdapterId,
}

/// What taking one hook input in came to.
#[derive(Debug)]
pub enum HookOutcome {
    /// The hook before a call: what came of the tie, and, for a Bash call, of
    /// the mark (none for another tool, whose hook takes no mark).
    Before {
        /// What came of the tie of the tool call.
        tie: TieOutcome,
        /// What came of the work tool call, the session kept under the id of the
        /// call alone (ADR-112); none when the tool is not one of tokenprobe's
        /// tools that write. `RunUnreadable` is never its answer: it holds no
        /// run.
        work_tool: Option<TieOutcome>,
        /// What came of the mark; none when the tool is not Bash.
        mark: Option<MarkOutcome>,
    },
    /// The hook after a call. Problems happen only after a call, so only this
    /// variant holds them.
    After {
        /// What came of the sighting.
        sighting: SightingOutcome,
        /// What could not be asked of the repository, in the order it was asked.
        problems: Vec<AfterProblem>,
    },
    /// The hook of a prompt submitted: the submission and the stamp of the
    /// prompt were each received under the name of its session and its prompt id.
    Submitted {
        /// What came of the submission.
        submission: Receipt<SubmissionField>,
        /// What came of the stamp: the work the prompt is in (ADR-106).
        stamp: Receipt<StampField>,
    },
    /// An input read, and not one the intake takes: nothing was done.
    NotTaken,
    /// An input that could not be read: it was recorded (ADR-42).
    Unreadable,
}

/// What came of receiving a mark or a sighting under its key or its identity: one
/// rule for both (ADR-43, ADR-71, ADR-97).
///
/// [`Receipt::Stored`] is the store's answer that the name was free.
/// [`Receipt::Found`] carries the domain's comparison with the first one,
/// unchanged; when it differs, the new one was set apart whole and the first
/// stays. A difference received again is `Found(Differs)` again: the store keeps
/// one file for it and does not say that it had one (ADR-97).
///
/// It is not the receipt of an observation. There a difference goes on to
/// [`DifferingLog::record`](crate::app::ports::DifferingLog::record), whose answer
/// says whether it was kept already, and [`ingest`](crate::app::ingest::ingest)
/// counts one that was as the same (ADR-97). It is not a [`Comparison`] either:
/// `Stored` compared nothing.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Receipt<F> {
    /// The name was free, and the value is stored under it.
    Stored,
    /// A value was stored under the name; this is how the new one compares with
    /// it.
    Found(Comparison<F>),
}

/// What came of the mark before a call.
///
/// It is not a comparison carried outward. It is what one hook input before a
/// call came to: receiving the mark ([`Receipt`]) is one result, and the reasons
/// no mark was taken are the others. It is not [`SightingOutcome`] either. A hook
/// input without the id of its call takes no mark, while a sighting without one
/// is kept by its content (ADR-60), and only a sighting can be worth nothing to
/// keep (ADR-75).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum MarkOutcome {
    /// The mark was received under its key.
    Receipt(Receipt<MarkField>),
    /// The input had no id of the tool call: no mark can be found by it later, so
    /// none was taken.
    NoCallId,
    /// The directory is in no repository: no mark was taken (ADR-75).
    NotInRepository,
    /// The repository names its objects otherwise than by 40 hexadecimal
    /// characters: it is not read and no mark was taken.
    OtherObjectNames,
}

/// What came of the tie kept before a tool call (ADR-109).
///
/// A tie is not compared field by field: two ties of one key that are not equal
/// are a dispute, which the store keeps apart, and no tie is chosen (ADR-43).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TieOutcome {
    /// The tie was kept under the key of the call.
    Stored,
    /// The same tie was kept already: nothing was written.
    Same,
    /// Another tie was kept under the key: this one is kept apart as a dispute,
    /// and the first stays.
    Disputed,
    /// The input had no id of the tool call: no tie can be named, so none was
    /// kept.
    NoCallId,
    /// The input's agent id is not an id: the run of the call is not known, so
    /// no tie was kept (a tie whose run is not known is not a fact). The mark of
    /// a Bash call, which holds no run, is taken all the same.
    RunUnreadable,
}

/// What came of the sighting after a call.
///
/// It is not a comparison carried outward. It is what one hook input after a call
/// came to: receiving the sighting ([`Receipt`]) is one result, and the reasons
/// no sighting was kept are the others. It is not [`MarkOutcome`], whose reasons
/// differ.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SightingOutcome {
    /// The sighting was received under its identity.
    Receipt(Receipt<SightingField>),
    /// The call named no short hash, added no entry and left nothing that could
    /// hide a commit untold: no sighting is kept (ADR-75).
    NothingSeen,
    /// The directory is in no repository: no sighting is kept (ADR-75).
    NotInRepository,
    /// The repository names its objects otherwise than by 40 hexadecimal
    /// characters: it is not read and no sighting is kept.
    OtherObjectNames,
}

/// What could not be asked of the repository at the hook after a call, shown to
/// the user by the command; none is kept.
#[derive(Debug)]
pub enum AfterProblem {
    /// The repository could not be opened. No short hash was asked about and no
    /// journal was read.
    RepositoryNotOpened(RepositoryError),
    /// The worktrees could not be listed, so no journal was read, though a mark
    /// was found for the call.
    WorktreesUnread(RepositoryError),
    /// The objects a short hash names could not be listed: it is unanswered.
    LookupFailed {
        /// The short hash that was asked about.
        short: ShortHash,
        /// Why the repository could not be asked.
        error: RepositoryError,
    },
}

/// Why taking a hook in failed.
#[derive(Debug, thiserror::Error)]
pub enum HookError {
    /// The repository could not be asked before the call: no mark was taken.
    #[error(transparent)]
    Repository(#[from] RepositoryError),
    /// A store or the unreadable log failed.
    #[error(transparent)]
    Store(#[from] StoreError),
    /// The clock could not be read.
    #[error(transparent)]
    Clock(#[from] ClockError),
}

/// Why the sightings could not be read back.
#[derive(Debug, thiserror::Error)]
pub enum ReadSightingsError {
    /// The store failed.
    #[error(transparent)]
    Store(#[from] StoreError),
    /// A sighting put apart for a first one has another identity.
    #[error(transparent)]
    Kept(#[from] KeptSightingError),
    /// Two sightings have one identity.
    #[error(transparent)]
    Twins(#[from] KeptSightingsError),
}

/// Takes one hook input in: keeps the mark before a call, keeps the sighting
/// after it when it is worth keeping, keeps the submission of a prompt, records an
/// input that could not be read, and does nothing for an input that is not taken.
pub fn take_hook(read: HookRead, ports: &HookPorts<'_>) -> Result<HookOutcome, HookError> {
    match read {
        HookRead::Before(input) => {
            // Each is tried whatever came of the others, so that a store that
            // fails for one does not cost the others; the first error is
            // returned.
            let tie = tie(&input, ports);
            let work_tool = match input.tool() {
                BeforeTool::WorkMark { .. } | BeforeTool::WorkSay => {
                    work_tool_call(&input, ports).map(Some)
                }
                BeforeTool::Bash { .. }
                | BeforeTool::SubagentStart
                | BeforeTool::SubagentMessage { .. } => Ok(None),
            };
            let mark = match input.tool() {
                BeforeTool::Bash { dir } => before(&input, dir, ports).map(Some),
                BeforeTool::SubagentStart
                | BeforeTool::SubagentMessage { .. }
                | BeforeTool::WorkMark { .. }
                | BeforeTool::WorkSay => Ok(None),
            };
            Ok(HookOutcome::Before {
                tie: tie?,
                work_tool: work_tool?,
                mark: mark?,
            })
        }
        HookRead::After(input) => after(&input, ports),
        HookRead::Submitted(input) => {
            let (submission, stamp) = submitted(&input, ports)?;
            Ok(HookOutcome::Submitted { submission, stamp })
        }
        HookRead::NotTaken => Ok(HookOutcome::NotTaken),
        HookRead::Unreadable(input) => {
            let envelope = Envelope::new(ports.clock.now()?, ports.adapter.clone());
            ports.unreadable.record(&input, &envelope)?;
            Ok(HookOutcome::Unreadable)
        }
    }
}

/// Reads every sighting back, each first one with the later ones of its
/// identity, as [`KeptSightings`] takes them, and the files that could not be
/// read (ADR-85).
pub fn read_sightings(
    store: &dyn SightingStore,
) -> Result<(KeptSightings, Damaged), ReadSightingsError> {
    let (records, damaged) = store.sightings()?.into_parts();
    let mut kept = Vec::new();
    for record in records {
        let (first, later) = record.into_parts();
        kept.push(KeptSighting::new(first, later)?);
    }
    Ok((KeptSightings::new(kept)?, damaged))
}

/// The worktree of the directory of a call of a marking tool: the worktree, no
/// worktree, or that it could not be read (no directory in the input, or the
/// repository could not be asked). "None" and "could not be read" stay apart.
fn call_worktree(dir: Option<&WorkingDir>, ports: &HookPorts<'_>) -> CallWorktree {
    let Some(dir) = dir else {
        return CallWorktree::Unreadable;
    };
    match ports.worktrees.worktree_of(dir) {
        Ok(Some(worktree)) => CallWorktree::In(worktree),
        Ok(None) => CallWorktree::NotInWorktree,
        Err(_) => CallWorktree::Unreadable,
    }
}

/// What came of a record before a call that is not kept.
fn untied_outcome(why: Untied) -> TieOutcome {
    match why {
        Untied::NoCallId => TieOutcome::NoCallId,
        Untied::RunUnreadable => TieOutcome::RunUnreadable,
    }
}

/// The hook before a call: its tie, kept under the key of the call, once. For
/// a marking tool of tokenprobe's, the worktree of the call's directory is
/// asked once, through the port a stamp asks it through (ADR-112); no
/// repository is opened.
fn tie(input: &BeforeInput, ports: &HookPorts<'_>) -> Result<TieOutcome, StoreError> {
    let tie = match input.tie(|dir| call_worktree(dir, ports)) {
        Ok(tie) => tie,
        Err(why) => return Ok(untied_outcome(why)),
    };
    Ok(match ports.tool_calls.put_tie(&tie, ports.adapter)? {
        PutOutcome::Created => TieOutcome::Stored,
        PutOutcome::Exists(_) => TieOutcome::Same,
        PutOutcome::Disputed(_) => TieOutcome::Disputed,
    })
}

/// The hook before a call of one of tokenprobe's tools: the session of the
/// call, kept under the id of the call alone, once (ADR-112). It is kept only
/// when a tie is: the server reads the run from the tie, and a work tool call
/// with no tie lets nothing be written. With neither kept, the server finds no
/// record of the call.
fn work_tool_call(input: &BeforeInput, ports: &HookPorts<'_>) -> Result<TieOutcome, StoreError> {
    if let Err(why) = input.untied() {
        return Ok(untied_outcome(why));
    }
    let Some(call) = input.call() else {
        return Ok(TieOutcome::NoCallId);
    };
    let record = WorkToolCall::new(call.clone(), input.session().clone());
    Ok(
        match ports
            .tool_calls
            .put_work_tool_call(&record, ports.adapter)?
        {
            PutOutcome::Created => TieOutcome::Stored,
            PutOutcome::Exists(_) => TieOutcome::Same,
            PutOutcome::Disputed(_) => TieOutcome::Disputed,
        },
    )
}

/// The hook before a Bash call run in `dir`: the mark of every journal of HEAD,
/// kept under the key of the call.
fn before(
    input: &BeforeInput,
    dir: &WorkingDir,
    ports: &HookPorts<'_>,
) -> Result<MarkOutcome, HookError> {
    let Some(call) = input.call() else {
        return Ok(MarkOutcome::NoCallId);
    };
    let repository = match ports.repositories.open(dir)? {
        Opened::Repository(repository) => repository,
        Opened::NotARepository => return Ok(MarkOutcome::NotInRepository),
        Opened::OtherObjectNames => return Ok(MarkOutcome::OtherObjectNames),
    };
    let key = CallKey::new(input.session().clone(), call.clone());
    let mark = HeadMark::new(key, repository.marks()?);
    let put = ports.marks.put_mark(&mark, ports.adapter)?;
    let received = receive_once(
        put,
        |first| first.compare(&mark),
        |fields| ports.marks.set_mark_apart(&mark, ports.adapter, fields),
    )?;
    Ok(MarkOutcome::Receipt(received))
}

/// The hook after a call: what the call named, what its journals said, and the
/// sighting that follows when it is worth keeping.
fn after(input: &AfterInput, ports: &HookPorts<'_>) -> Result<HookOutcome, HookError> {
    let mut problems = Vec::new();
    let repository = match ports.repositories.open(input.dir()) {
        Ok(Opened::Repository(repository)) => Some(repository),
        Ok(Opened::NotARepository) => return Ok(kept_nothing(SightingOutcome::NotInRepository)),
        Ok(Opened::OtherObjectNames) => return Ok(kept_nothing(SightingOutcome::OtherObjectNames)),
        Err(error) => {
            problems.push(AfterProblem::RepositoryNotOpened(error));
            None
        }
    };
    let repository = repository.as_deref();

    let end = end_of(input.end(), repository, &mut problems);
    let call = match input.call() {
        None => SightedCall::Unidentified { end },
        Some(id) => {
            let span = span_of(input.session(), id, repository, ports, &mut problems)?;
            SightedCall::Identified {
                id: id.clone(),
                end,
                span,
            }
        }
    };
    let place = SeenPlace::from_agent(input.agent().cloned());
    let content = SightingContent::new(SeenRun::new(input.session().clone(), place), call);
    let sighting = keep(content, ports)?;
    Ok(HookOutcome::After { sighting, problems })
}

/// The hook of a prompt submitted: the submission, kept under the name of its
/// session and its prompt id, once, and then the stamp of the prompt
/// ([`crate::app::work::stamp`]), kept under the same name, once.
fn submitted(
    input: &SubmissionInput,
    ports: &HookPorts<'_>,
) -> Result<(Receipt<SubmissionField>, Receipt<StampField>), StoreError> {
    let prompt = PromptRef::new(input.session().clone(), input.prompt().clone());
    let submission = PromptSubmission::new(prompt.clone());
    let put = ports
        .submissions
        .put_submission(&submission, ports.adapter)?;
    let received = receive_once(
        put,
        |first| first.compare(&submission),
        // `SubmissionField` has no value: a submission received again is the same,
        // so no difference is ever set apart.
        |fields: &NonEmpty<SubmissionField>| match *fields.first() {},
    )?;
    // The submission is written first: a stamp that cannot be written leaves a
    // prompt whose submission was seen and whose stamp is missing, which is told
    // apart from a prompt no hook ran for.
    let (_, stamp) = stamp(
        &prompt,
        input.dir(),
        &StampPorts {
            store: ports.work,
            worktrees: ports.worktrees,
            process: ports.process,
            adapter: ports.adapter,
        },
    )?;
    Ok((received, stamp))
}

/// What the hook after a call reports when it kept nothing and asked nothing.
fn kept_nothing(sighting: SightingOutcome) -> HookOutcome {
    HookOutcome::After {
        sighting,
        problems: Vec::new(),
    }
}

/// How the call ended, with what the repository answered for each short hash
/// printed, in the order printed. A call that failed has no output read, so no
/// repository is asked.
fn end_of(
    end: &AfterEnd,
    repository: Option<&dyn Repository>,
    problems: &mut Vec<AfterProblem>,
) -> CallEnd {
    match end {
        AfterEnd::Failed => CallEnd::Failed,
        AfterEnd::Succeeded(shorts) => {
            let answers = shorts
                .iter()
                .map(|short| printed(short, repository, problems))
                .collect();
            CallEnd::Succeeded(answers)
        }
    }
}

/// One short hash printed, with the repository's answer: unanswered when there is
/// no repository, when it could not be asked, and when what it listed is not an
/// answer to the short hash ([`HashLookup::new`]).
fn printed(
    short: &ShortHash,
    repository: Option<&dyn Repository>,
    problems: &mut Vec<AfterProblem>,
) -> Printed {
    let Some(repository) = repository else {
        return Printed::Unanswered(short.clone());
    };
    match repository.candidates(short) {
        Ok(candidates) => match HashLookup::new(short.clone(), candidates) {
            Ok(lookup) => Printed::Answered(lookup),
            Err(HashLookupError::NotAPrefix) => Printed::Unanswered(short.clone()),
        },
        Err(error) => {
            problems.push(AfterProblem::LookupFailed {
                short: short.clone(),
                error,
            });
            Printed::Unanswered(short.clone())
        }
    }
}

/// What was read from the journals for the call `id` of `session`: no mark, a mark
/// of another repository, a repository that could not be read, or what each
/// journal said.
fn span_of(
    session: &SessionId,
    id: &ToolCallId,
    repository: Option<&dyn Repository>,
    ports: &HookPorts<'_>,
    problems: &mut Vec<AfterProblem>,
) -> Result<CallSpan, HookError> {
    let key = CallKey::new(session.clone(), id.clone());
    let Some(mark) = ports.marks.mark(&key)? else {
        return Ok(CallSpan::NoMark);
    };
    let listed = match repository {
        None => None,
        Some(repository) => match repository.now() {
            Ok(now) => Some((repository, now)),
            Err(error) => {
                problems.push(AfterProblem::WorktreesUnread(error));
                None
            }
        },
    };
    // The one place a repository that could not be asked becomes a value of the
    // sighting: no `Tail` and no `JournalSpans` is made for it (ADR-75).
    let Some((repository, now)) = listed else {
        return Ok(CallSpan::RepositoryUnread);
    };
    match mark.marks().taken_in(now.lasting()) {
        MarkOrigin::Elsewhere => Ok(CallSpan::MarkElsewhere),
        MarkOrigin::Here => {
            let spans = mark
                .marks()
                .since(now.journals(), |question| repository.tail(question));
            Ok(CallSpan::Journals(spans))
        }
    }
}

/// Keeps the sighting of `content` when it is worth keeping (ADR-75), once per
/// identity: the same one again writes nothing, and a differing one is set apart
/// whole.
fn keep(content: SightingContent, ports: &HookPorts<'_>) -> Result<SightingOutcome, HookError> {
    match content.keeping() {
        Keeping::Empty => Ok(SightingOutcome::NothingSeen),
        Keeping::Keep => {
            let sighting = CommitSighting::new(ports.clock.now()?, content);
            let put = ports.sightings.put_sighting(&sighting, ports.adapter)?;
            let received = receive_once(
                put,
                |first| first.content().compare(sighting.content()),
                |fields| {
                    ports
                        .sightings
                        .set_sighting_apart(&sighting, ports.adapter, fields)
                },
            )?;
            Ok(SightingOutcome::Receipt(received))
        }
    }
}

/// Receives one value once: the one `match` on the store's answer for marks and
/// sightings (ADR-97). `compare` is the domain's; `set_apart` is the store's.
pub(crate) fn receive_once<T, F>(
    put: PutOutcome<T>,
    compare: impl FnOnce(&T) -> Comparison<F>,
    set_apart: impl FnOnce(&NonEmpty<F>) -> Result<(), StoreError>,
) -> Result<Receipt<F>, StoreError> {
    match put {
        PutOutcome::Created => Ok(Receipt::Stored),
        // The stores of marks and sightings never answer `Disputed`; were one
        // to, the domain compares the first one, as for `Exists`.
        PutOutcome::Exists(first) | PutOutcome::Disputed(first) => {
            let comparison = compare(&first);
            if let Comparison::Differs(fields) = &comparison {
                set_apart(fields.fields())?;
            }
            Ok(Receipt::Found(comparison))
        }
    }
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeSet;
    use std::path::PathBuf;

    use super::*;
    use crate::app::fakes::{
        Asked, FakeMarkStore, FakeProcessWork, FakeRecordStore, FakeRepositories, FakeRepository,
        FakeSightingStore, FakeSubmissionStore, FakeUnreadable, FakeWorkStore, FakeWorktrees,
        FixedClock, failure,
    };
    use crate::app::ports::hook::{BeforeRun, RepositoryNow, RepositoryStep, SightingRecord};
    use crate::app::ports::tie::Lookup;
    use crate::app::ports::{Gathered, InputDigest, UnreadableInput};
    use crate::domain::commit::Candidate;
    use crate::domain::commit::fixtures::{commit, made, object, short_of};
    use crate::domain::compare::Differences;
    use crate::domain::ids::PromptId;
    use crate::domain::journal::fixtures::placed;
    use crate::domain::journal::{
        HeadMarks, JournalMark, JournalReading, JournalsNow, Lost, NoPositionAtMark, NotRead,
        NowState, Tail, Unread,
    };
    use crate::domain::link::links::fixtures::{
        gained, identified, journal, kept_at_three, place, seen, session, sighting_at, succeeded,
        tool, unidentified,
    };
    use crate::domain::link::links::{Differing, KeptSightingError, KeptSightingsError};
    use crate::domain::link::sighting::SightingName;
    use crate::domain::observation::fixtures::agent;
    use crate::domain::tie::{
        Addressee, CarriedPrompt, MarkTool, Read, TiedCall, ToolCallRecords, ToolCallTie,
        TranscriptToolUse,
    };
    use crate::domain::time::Timestamp;
    use crate::domain::work::WorktreeRef;
    use crate::domain::work::{PromptStamp, Stamped, VariableSeen};

    fn adapter() -> AdapterId {
        AdapterId::new("hook-adapter", "1").expect("valid")
    }

    fn at(nanos: i64) -> Timestamp {
        Timestamp::from_unix_nanos(nanos)
    }

    /// The short hash of the object whose bytes are all `byte`.
    fn short(byte: u8) -> ShortHash {
        short_of(&object(byte), 7)
    }

    fn dir() -> WorkingDir {
        WorkingDir::new(PathBuf::from("work"))
    }

    fn key(call: &str) -> CallKey {
        CallKey::new(session("s1"), tool(call))
    }

    fn marks_of(list: Vec<(u8, JournalMark)>) -> HeadMarks {
        let list = list
            .into_iter()
            .map(|(id, mark)| (journal(id), mark))
            .collect();
        HeadMarks::new(NonEmpty::new(list).expect("a journal")).expect("each once")
    }

    fn now_of(lasting: u8, listed: Vec<(u8, NowState)>) -> RepositoryNow {
        let listed = listed
            .into_iter()
            .map(|(id, state)| (journal(id), state))
            .collect();
        let journals = JournalsNow::new(listed).expect("each once");
        RepositoryNow::new(journal(lasting), journals)
    }

    /// A repository whose journal 1 lasts, was marked at place 3, and holds
    /// nothing added since.
    fn repository() -> FakeRepository {
        let marks = marks_of(vec![(1, kept_at_three())]);
        let now = now_of(1, vec![(1, NowState::On)]);
        FakeRepository::new(marks, now).reading(journal(1), gained(vec![]))
    }

    /// The mark `repository()` gives for the call `call`.
    fn mark_here(call: &str) -> HeadMark {
        HeadMark::new(key(call), marks_of(vec![(1, kept_at_three())]))
    }

    /// The ports of a hook over doubles, with the clock at 100.
    struct Rig {
        repositories: FakeRepositories,
        marks: FakeMarkStore,
        records: FakeRecordStore,
        sightings: FakeSightingStore,
        submissions: FakeSubmissionStore,
        work: FakeWorkStore,
        worktrees: FakeWorktrees,
        process: FakeProcessWork,
        unreadable: FakeUnreadable,
        clock: FixedClock,
        adapter: AdapterId,
    }

    impl Rig {
        fn over(repositories: FakeRepositories) -> Self {
            Self {
                repositories,
                marks: FakeMarkStore::default(),
                records: FakeRecordStore::default(),
                sightings: FakeSightingStore::default(),
                submissions: FakeSubmissionStore::default(),
                work: FakeWorkStore::default(),
                worktrees: FakeWorktrees::outside(),
                process: FakeProcessWork(VariableSeen::NotSet),
                unreadable: FakeUnreadable::default(),
                clock: FixedClock(Ok(at(100))),
                adapter: adapter(),
            }
        }

        fn in_repository(repository: &FakeRepository) -> Self {
            Self::over(FakeRepositories::holding(repository.clone()))
        }

        fn with_marks(mut self, marks: FakeMarkStore) -> Self {
            self.marks = marks;
            self
        }

        fn with_clock(mut self, clock: FixedClock) -> Self {
            self.clock = clock;
            self
        }

        fn with_submissions(mut self, submissions: FakeSubmissionStore) -> Self {
            self.submissions = submissions;
            self
        }

        fn ports(&self) -> HookPorts<'_> {
            HookPorts {
                repositories: &self.repositories,
                marks: &self.marks,
                tool_calls: &self.records,
                sightings: &self.sightings,
                submissions: &self.submissions,
                work: &self.work,
                worktrees: &self.worktrees,
                process: &self.process,
                unreadable: &self.unreadable,
                clock: &self.clock,
                adapter: &self.adapter,
            }
        }

        fn take(&self, read: HookRead) -> Result<HookOutcome, HookError> {
            take_hook(read, &self.ports())
        }

        /// Takes `read` in with the clock at `nanos`.
        fn take_at(&self, nanos: i64, read: HookRead) -> Result<HookOutcome, HookError> {
            let clock = FixedClock(Ok(at(nanos)));
            let ports = HookPorts {
                clock: &clock,
                ..self.ports()
            };
            take_hook(read, &ports)
        }

        /// The only first sighting stored, if there is one.
        fn the_sighting(&self) -> Option<CommitSighting> {
            let mut kept = self.sightings.kept().into_iter();
            kept.next().map(|(first, _)| first)
        }
    }

    /// The hook before the Bash call `call` of the main run, whose input carried
    /// no prompt id.
    fn hook_before(call: Option<&str>) -> HookRead {
        hook_before_tool(
            call,
            CarriedPrompt::NotCarried,
            BeforeTool::Bash { dir: dir() },
        )
    }

    fn hook_before_tool(call: Option<&str>, prompt: CarriedPrompt, before: BeforeTool) -> HookRead {
        hook_before_in(call, BeforeRun::Seen(SeenPlace::Main), prompt, before)
    }

    fn hook_before_in(
        call: Option<&str>,
        run: BeforeRun,
        prompt: CarriedPrompt,
        before: BeforeTool,
    ) -> HookRead {
        HookRead::Before(BeforeInput::new(
            session("s1"),
            call.map(tool),
            run,
            prompt,
            before,
        ))
    }

    /// The tie of the call `call` of the main run of `s1`, of `tool`.
    fn tie_of(call: &str, prompt: CarriedPrompt, tool: TiedCall) -> ToolCallTie {
        ToolCallTie::new(key(call), SeenPlace::Main, tool, prompt)
    }

    fn before_outcome(result: Result<HookOutcome, HookError>) -> (TieOutcome, Option<MarkOutcome>) {
        match result.expect("taken in") {
            HookOutcome::Before { tie, mark, .. } => (tie, mark),
            other => panic!("not the outcome of a hook before a call: {other:?}"),
        }
    }

    fn hook_after(agent_id: Option<&str>, call: Option<&str>, end: AfterEnd) -> HookRead {
        HookRead::After(AfterInput::new(
            session("s1"),
            agent_id.map(agent),
            call.map(tool),
            dir(),
            end,
        ))
    }

    fn marked(result: Result<HookOutcome, HookError>) -> MarkOutcome {
        match before_outcome(result) {
            (_, Some(mark)) => mark,
            (_, None) => panic!("the hook of a Bash call takes a mark"),
        }
    }

    fn sighted(result: Result<HookOutcome, HookError>) -> (SightingOutcome, Vec<AfterProblem>) {
        match result.expect("taken in") {
            HookOutcome::After { sighting, problems } => (sighting, problems),
            other => panic!("not the outcome of a hook after a call: {other:?}"),
        }
    }

    /// The content of the sighting of call `t1` of session `s1`, by the main run.
    fn content(span: CallSpan, end: CallEnd) -> SightingContent {
        identified(&seen("s1"), "t1", end, span)
    }

    /// The repository's answer for the short hash of object `byte`.
    fn answer(byte: u8, candidates: Vec<Candidate>) -> Printed {
        Printed::Answered(HashLookup::new(short(byte), candidates).expect("a prefix"))
    }

    fn names_commit_three() -> Vec<Candidate> {
        vec![Candidate::Commit(commit(3))]
    }

    fn seen_at(nanos: i64, content: SightingContent) -> CommitSighting {
        CommitSighting::new(at(nanos), content)
    }

    fn one_field<T>(field: T) -> NonEmpty<T> {
        NonEmpty::with_head(field, Vec::new())
    }

    /// The difference in the one field `field`, as the domain's comparison makes it.
    fn one_difference<F: Ord>(field: F) -> Differences<F> {
        match Comparison::of(BTreeSet::from([field])) {
            Comparison::Differs(differences) => differences,
            Comparison::Same => panic!("a field was given, so the values differ"),
        }
    }

    /// What receiving a value that differs in the one field `field` came to.
    fn found_differing<F: Ord>(field: F) -> Receipt<F> {
        Receipt::Found(Comparison::Differs(one_difference(field)))
    }

    // ---- before ------------------------------------------------------------

    #[test]
    fn the_hook_before_a_call_takes_no_mark_where_there_is_nothing_to_mark() {
        let cases = [
            (
                "no id of the call",
                None,
                FakeRepositories::holding(repository()),
                MarkOutcome::NoCallId,
                0,
            ),
            (
                "a directory in no repository",
                Some("t1"),
                FakeRepositories::not_a_repository(),
                MarkOutcome::NotInRepository,
                1,
            ),
            (
                "a repository with other object names",
                Some("t1"),
                FakeRepositories::other_object_names(),
                MarkOutcome::OtherObjectNames,
                1,
            ),
        ];
        assert_eq!(cases.len(), 3);
        for (name, call, repositories, expected, opened) in cases {
            let rig = Rig::over(repositories);
            assert_eq!(marked(rig.take(hook_before(call))), expected, "{name}");
            assert_eq!(rig.repositories.opened().len(), opened, "{name}");
            assert_eq!(rig.marks.calls(), 0, "{name}");
        }
    }

    #[test]
    fn the_mark_of_every_journal_is_kept_under_the_key_of_the_call_by_the_adapter() {
        let repository = repository();
        let rig = Rig::in_repository(&repository);
        let outcome = marked(rig.take(hook_before(Some("t1"))));
        assert_eq!(outcome, MarkOutcome::Receipt(Receipt::Stored));
        assert_eq!(rig.marks.stored(), vec![mark_here("t1")]);
        assert_eq!(rig.marks.adapters(), vec![adapter()]);
        assert_eq!(rig.repositories.opened(), vec![PathBuf::from("work")]);
        assert_eq!(repository.asked().marks, 1);
        assert_eq!(rig.sightings.calls(), 0);
    }

    // ---- the tie before a call ----

    /// The tie the rig's store holds under `call`.
    fn tie_kept(rig: &Rig, call: &str) -> Option<ToolCallTie> {
        let records = rig
            .records
            .tool_call_records()
            .expect("read")
            .into_parts()
            .0;
        match records.tie(&key(call)) {
            Read::Kept(tie) => Some(tie.clone()),
            Read::Disputed | Read::NotSeen => None,
        }
    }

    #[test]
    fn the_tie_of_a_bash_call_is_kept_beside_its_mark() {
        let repository = repository();
        let rig = Rig::in_repository(&repository);
        let read = hook_before_tool(
            Some("t1"),
            CarriedPrompt::Carried(PromptId::try_from("p1").expect("valid")),
            BeforeTool::Bash { dir: dir() },
        );
        let (tie, mark) = before_outcome(rig.take(read));
        assert_eq!(tie, TieOutcome::Stored);
        assert_eq!(mark, Some(MarkOutcome::Receipt(Receipt::Stored)));
        assert_eq!(
            tie_kept(&rig, "t1"),
            Some(tie_of(
                "t1",
                CarriedPrompt::Carried(PromptId::try_from("p1").expect("valid")),
                TiedCall::Bash
            ))
        );
    }

    #[test]
    fn the_hook_before_a_subagent_tool_keeps_the_tie_and_opens_no_repository() {
        let to = Addressee::Agent(agent("a1"));
        for (tool, tied) in [
            (BeforeTool::SubagentStart, TiedCall::SubagentStart),
            (
                BeforeTool::SubagentMessage { to: to.clone() },
                TiedCall::SubagentMessage { to: to.clone() },
            ),
        ] {
            let repository = repository();
            let rig = Rig::in_repository(&repository);
            let read = hook_before_tool(Some("t1"), CarriedPrompt::Unreadable, tool);
            assert_eq!(
                before_outcome(rig.take(read)),
                (TieOutcome::Stored, None),
                "{tied:?}"
            );
            assert!(rig.repositories.opened().is_empty(), "{tied:?}");
            assert_eq!(repository.asked().marks, 0, "{tied:?}");
            assert_eq!(rig.marks.calls(), 0, "{tied:?}");
            // A prompt id that could not be read is kept as such on the tie.
            assert_eq!(
                tie_kept(&rig, "t1"),
                Some(tie_of("t1", CarriedPrompt::Unreadable, tied.clone()))
            );
        }
    }

    #[test]
    fn a_tie_received_again_is_the_same_and_another_one_is_a_dispute() {
        let rig = Rig::over(FakeRepositories::not_a_repository());
        let start = |prompt: &str| {
            hook_before_tool(
                Some("t1"),
                CarriedPrompt::Carried(PromptId::try_from(prompt).expect("valid")),
                BeforeTool::SubagentStart,
            )
        };
        assert_eq!(before_outcome(rig.take(start("p1"))).0, TieOutcome::Stored);
        assert_eq!(before_outcome(rig.take(start("p1"))).0, TieOutcome::Same);
        assert_eq!(
            before_outcome(rig.take(start("p2"))).0,
            TieOutcome::Disputed
        );
        assert_eq!(tie_kept(&rig, "t1"), None, "a disputed key reads as no tie");
    }

    #[test]
    fn a_call_without_an_id_keeps_no_tie() {
        let rig = Rig::over(FakeRepositories::holding(repository()));
        assert_eq!(
            before_outcome(rig.take(hook_before(None))),
            (TieOutcome::NoCallId, Some(MarkOutcome::NoCallId))
        );
        let records = rig
            .records
            .tool_call_records()
            .expect("read")
            .into_parts()
            .0;
        assert_eq!(records.bash_ties().count(), 0);
    }

    #[test]
    fn a_run_that_cannot_be_read_keeps_no_tie_and_the_mark_all_the_same() {
        let repository = repository();
        let rig = Rig::in_repository(&repository);
        let read = hook_before_in(
            Some("t1"),
            BeforeRun::Unreadable,
            CarriedPrompt::NotCarried,
            BeforeTool::Bash { dir: dir() },
        );
        assert_eq!(
            before_outcome(rig.take(read)),
            (
                TieOutcome::RunUnreadable,
                Some(MarkOutcome::Receipt(Receipt::Stored))
            )
        );
        assert_eq!(rig.marks.stored(), vec![mark_here("t1")]);
        let records = rig
            .records
            .tool_call_records()
            .expect("read")
            .into_parts()
            .0;
        assert_eq!(records.tie(&key("t1")), Read::NotSeen);
    }

    /// A keeper of ties that fails for every tie.
    struct FailingTies;

    impl ToolCallStore for FailingTies {
        fn put_tie(
            &self,
            _tie: &ToolCallTie,
            _adapter: &AdapterId,
        ) -> Result<PutOutcome<ToolCallTie>, StoreError> {
            Err(failure())
        }

        fn put_tool_use(
            &self,
            _used: &TranscriptToolUse,
            _adapter: &AdapterId,
        ) -> Result<PutOutcome<TranscriptToolUse>, StoreError> {
            Err(failure())
        }

        fn tool_call_records(&self) -> Result<Gathered<ToolCallRecords>, StoreError> {
            Err(failure())
        }

        fn tie_of(&self, _key: &CallKey) -> Result<Lookup<ToolCallTie>, StoreError> {
            Err(failure())
        }

        fn put_work_tool_call(
            &self,
            _call: &WorkToolCall,
            _adapter: &AdapterId,
        ) -> Result<PutOutcome<WorkToolCall>, StoreError> {
            Err(failure())
        }

        fn work_tool_call(&self, _call: &ToolCallId) -> Result<Lookup<WorkToolCall>, StoreError> {
            Err(failure())
        }
    }

    // ---- tokenprobe's tools (ADR-112) ----

    fn worktree_x() -> WorktreeRef {
        WorktreeRef::from_sha256(&[0x58; 32])
    }

    /// What the hook before a call of one of tokenprobe's tools came to.
    fn tool_outcome(
        result: Result<HookOutcome, HookError>,
    ) -> (TieOutcome, Option<TieOutcome>, Option<MarkOutcome>) {
        match result.expect("taken in") {
            HookOutcome::Before {
                tie,
                work_tool,
                mark,
            } => (tie, work_tool, mark),
            other => panic!("not the outcome of a hook before a call: {other:?}"),
        }
    }

    fn work_tool_kept(rig: &Rig, call: &str) -> Lookup<WorkToolCall> {
        rig.records.work_tool_call(&tool(call)).expect("read")
    }

    #[test]
    fn the_hook_before_a_marking_tool_keeps_the_tie_with_the_worktree_and_the_work_tool_call() {
        let repository = repository();
        let mut rig = Rig::in_repository(&repository);
        rig.worktrees = FakeWorktrees::in_worktree(worktree_x());
        let read = hook_before_tool(
            Some("t1"),
            CarriedPrompt::Carried(PromptId::try_from("p1").expect("valid")),
            BeforeTool::WorkMark {
                tool: MarkTool::Continue,
                dir: Some(dir()),
            },
        );
        assert_eq!(
            tool_outcome(rig.take(read)),
            (TieOutcome::Stored, Some(TieOutcome::Stored), None)
        );
        assert_eq!(
            tie_kept(&rig, "t1"),
            Some(tie_of(
                "t1",
                CarriedPrompt::Carried(PromptId::try_from("p1").expect("valid")),
                TiedCall::WorkMark {
                    tool: MarkTool::Continue,
                    worktree: CallWorktree::In(worktree_x())
                }
            ))
        );
        assert_eq!(
            work_tool_kept(&rig, "t1"),
            Lookup::Kept(WorkToolCall::new(tool("t1"), session("s1")))
        );
        // No repository is opened and no head mark is taken.
        assert!(rig.repositories.opened().is_empty());
        assert_eq!(repository.asked().marks, 0);
        assert_eq!(rig.marks.calls(), 0);
    }

    #[test]
    fn the_worktree_of_a_marking_tool_is_none_or_unreadable_apart() {
        let cases = [
            (
                "no directory",
                None,
                FakeWorktrees::in_worktree(worktree_x()),
                CallWorktree::Unreadable,
            ),
            (
                "in no worktree",
                Some(dir()),
                FakeWorktrees::outside(),
                CallWorktree::NotInWorktree,
            ),
            (
                "git cannot be asked",
                Some(dir()),
                FakeWorktrees::failing(),
                CallWorktree::Unreadable,
            ),
        ];
        for (name, given, worktrees, expected) in cases {
            let mut rig = Rig::over(FakeRepositories::not_a_repository());
            rig.worktrees = worktrees;
            let read = hook_before_tool(
                Some("t1"),
                CarriedPrompt::NotCarried,
                BeforeTool::WorkMark {
                    tool: MarkTool::Start,
                    dir: given,
                },
            );
            assert_eq!(tool_outcome(rig.take(read)).0, TieOutcome::Stored, "{name}");
            assert_eq!(
                tie_kept(&rig, "t1"),
                Some(tie_of(
                    "t1",
                    CarriedPrompt::NotCarried,
                    TiedCall::WorkMark {
                        tool: MarkTool::Start,
                        worktree: expected
                    }
                )),
                "{name}"
            );
        }
    }

    #[test]
    fn a_run_that_cannot_be_read_keeps_neither_the_tie_nor_the_work_tool_call() {
        for before in [
            BeforeTool::WorkMark {
                tool: MarkTool::Stop,
                dir: Some(dir()),
            },
            BeforeTool::WorkSay,
        ] {
            let rig = Rig::over(FakeRepositories::not_a_repository());
            let read = hook_before_in(
                Some("t1"),
                BeforeRun::Unreadable,
                CarriedPrompt::NotCarried,
                before.clone(),
            );
            assert_eq!(
                tool_outcome(rig.take(read)),
                (
                    TieOutcome::RunUnreadable,
                    Some(TieOutcome::RunUnreadable),
                    None
                ),
                "{before:?}"
            );
            assert_eq!(tie_kept(&rig, "t1"), None, "{before:?}");
            assert_eq!(work_tool_kept(&rig, "t1"), Lookup::NotSeen, "{before:?}");
        }
    }

    #[test]
    fn the_hook_before_work_say_keeps_the_tie_and_the_work_tool_call_and_runs_no_git() {
        let repository = repository();
        let mut rig = Rig::in_repository(&repository);
        // A teller that fails would show any ask of the worktree in the tie.
        rig.worktrees = FakeWorktrees::failing();
        let read = hook_before_tool(Some("t1"), CarriedPrompt::NotCarried, BeforeTool::WorkSay);
        assert_eq!(
            tool_outcome(rig.take(read)),
            (TieOutcome::Stored, Some(TieOutcome::Stored), None)
        );
        assert_eq!(
            tie_kept(&rig, "t1"),
            Some(tie_of("t1", CarriedPrompt::NotCarried, TiedCall::WorkSay))
        );
        assert!(rig.repositories.opened().is_empty());
        assert_eq!(rig.marks.calls(), 0);
    }

    #[test]
    fn a_work_tool_call_of_another_session_is_a_dispute_and_the_first_stays() {
        let rig = Rig::over(FakeRepositories::not_a_repository());
        let say_in = |session_id: &str| {
            HookRead::Before(BeforeInput::new(
                session(session_id),
                Some(tool("t1")),
                BeforeRun::Seen(SeenPlace::Main),
                CarriedPrompt::NotCarried,
                BeforeTool::WorkSay,
            ))
        };
        assert_eq!(
            tool_outcome(rig.take(say_in("s1"))).1,
            Some(TieOutcome::Stored)
        );
        assert_eq!(
            tool_outcome(rig.take(say_in("s1"))).1,
            Some(TieOutcome::Same)
        );
        assert_eq!(
            tool_outcome(rig.take(say_in("s2"))).1,
            Some(TieOutcome::Disputed)
        );
        assert_eq!(work_tool_kept(&rig, "t1"), Lookup::Disputed);
    }

    #[test]
    fn a_call_of_tokenprobes_tools_without_an_id_keeps_nothing() {
        let rig = Rig::over(FakeRepositories::not_a_repository());
        let read = hook_before_tool(None, CarriedPrompt::NotCarried, BeforeTool::WorkSay);
        assert_eq!(
            tool_outcome(rig.take(read)),
            (TieOutcome::NoCallId, Some(TieOutcome::NoCallId), None)
        );
    }

    #[test]
    fn the_hooks_of_other_tools_keep_no_work_tool_call() {
        let rig = Rig::in_repository(&repository());
        let (_, work_tool, _) = tool_outcome(rig.take(hook_before(Some("t1"))));
        assert_eq!(work_tool, None);
        assert_eq!(work_tool_kept(&rig, "t1"), Lookup::NotSeen);
    }

    #[test]
    fn a_tie_that_cannot_be_kept_does_not_cost_the_mark_and_its_error_is_returned() {
        let repository = repository();
        let rig = Rig::in_repository(&repository);
        let ports = HookPorts {
            tool_calls: &FailingTies,
            ..rig.ports()
        };
        let result = take_hook(hook_before(Some("t1")), &ports);
        assert!(
            matches!(result, Err(HookError::Store(StoreError::Unreadable { .. }))),
            "{result:?}"
        );
        assert_eq!(rig.marks.stored(), vec![mark_here("t1")]);
    }

    #[test]
    fn the_same_mark_again_is_the_same_and_writes_nothing() {
        let rig = Rig::in_repository(&repository());
        let first = marked(rig.take(hook_before(Some("t1"))));
        let again = marked(rig.take(hook_before(Some("t1"))));
        let stored = MarkOutcome::Receipt(Receipt::Stored);
        let same = MarkOutcome::Receipt(Receipt::Found(Comparison::Same));
        assert_eq!((first, again), (stored, same));
        assert_eq!(rig.marks.stored(), vec![mark_here("t1")]);
        assert!(rig.marks.apart().is_empty());
    }

    #[test]
    fn a_differing_mark_is_set_apart_whole_with_the_journals_that_differ() {
        let off = JournalMark::NoPosition(NoPositionAtMark::Off);
        let other = marks_of(vec![(1, kept_at_three()), (2, off)]);
        let now = now_of(1, vec![(1, NowState::On)]);
        let repository = FakeRepository::new(other.clone(), now);
        let rig =
            Rig::in_repository(&repository).with_marks(FakeMarkStore::holding(mark_here("t1")));

        let outcome = marked(rig.take(hook_before(Some("t1"))));

        let differing = MarkField::Journal(journal(2));
        assert_eq!(outcome, MarkOutcome::Receipt(found_differing(differing)));
        assert_eq!(rig.marks.stored(), vec![mark_here("t1")]);
        let set_apart = HeadMark::new(key("t1"), other);
        assert_eq!(rig.marks.apart(), vec![(set_apart, vec![differing])]);
    }

    #[test]
    fn a_mark_differing_in_two_journals_is_set_apart_with_both_in_the_order_of_the_journals() {
        let off = JournalMark::NoPosition(NoPositionAtMark::Off);
        let stored = HeadMark::new(
            key("t1"),
            marks_of(vec![(1, kept_at_three()), (2, kept_at_three())]),
        );
        let other = marks_of(vec![(1, off.clone()), (2, kept_at_three()), (3, off)]);
        let now = now_of(1, vec![(1, NowState::On)]);
        let repository = FakeRepository::new(other.clone(), now);
        let rig = Rig::in_repository(&repository).with_marks(FakeMarkStore::holding(stored));

        let outcome = marked(rig.take(hook_before(Some("t1"))));

        let expected = [
            MarkField::Journal(journal(1)),
            MarkField::Journal(journal(3)),
        ];
        let MarkOutcome::Receipt(Receipt::Found(Comparison::Differs(fields))) = outcome else {
            panic!("the marks differ");
        };
        assert_eq!(fields.as_slice(), &expected);
        let set_apart = HeadMark::new(key("t1"), other);
        let apart = rig.marks.apart();
        assert_eq!(apart.len(), 1);
        assert_eq!(apart[0].0, set_apart);
        assert_eq!(apart[0].1.as_slice(), &expected);
    }

    #[test]
    fn a_repository_that_cannot_be_asked_before_a_call_is_an_error_and_keeps_no_mark() {
        let cases = [
            (
                "it cannot be opened",
                FakeRepositories::failing(),
                RepositoryStep::Open,
            ),
            (
                "its marks cannot be listed",
                FakeRepositories::holding(repository().failing_marks()),
                RepositoryStep::Worktrees,
            ),
        ];
        assert_eq!(cases.len(), 2);
        for (name, repositories, expected) in cases {
            let rig = Rig::over(repositories);
            let result = rig.take(hook_before(Some("t1")));
            assert!(
                matches!(
                    result,
                    Err(HookError::Repository(RepositoryError::Refused { step, .. }))
                        if step == expected
                ),
                "{name}"
            );
            assert_eq!(rig.marks.calls(), 0, "{name}");
        }
    }

    // ---- after: what is not read ---------------------------------------------

    #[test]
    fn the_hook_after_a_call_keeps_nothing_where_the_repository_is_not_read() {
        let cases = [
            (
                "a directory in no repository",
                FakeRepositories::not_a_repository(),
                SightingOutcome::NotInRepository,
            ),
            (
                "a repository with other object names",
                FakeRepositories::other_object_names(),
                SightingOutcome::OtherObjectNames,
            ),
        ];
        assert_eq!(cases.len(), 2);
        for (name, repositories, expected) in cases {
            let rig = Rig::over(repositories);
            let read = hook_after(None, Some("t1"), AfterEnd::Succeeded(vec![short(3)]));
            let (sighting, problems) = sighted(rig.take(read));
            assert_eq!(sighting, expected, "{name}");
            assert!(problems.is_empty(), "{name}");
            assert_eq!(rig.sightings.calls(), 0, "{name}");
            assert_eq!(rig.marks.calls(), 0, "{name}");
        }
    }

    #[test]
    fn a_call_that_named_nothing_added_nothing_and_left_nothing_untold_leaves_no_sighting() {
        let repository = repository();
        let rig = Rig::in_repository(&repository)
            .with_marks(FakeMarkStore::holding(mark_here("t1")))
            .with_clock(FixedClock(Err(ClockError::BeforeEpoch)));
        let read = hook_after(None, Some("t1"), AfterEnd::Succeeded(vec![]));
        let (sighting, problems) = sighted(rig.take(read));
        assert_eq!(sighting, SightingOutcome::NothingSeen);
        assert!(problems.is_empty());
        assert_eq!(rig.sightings.calls(), 0);
        let asked = Asked {
            now: 1,
            tails: vec![journal(1)],
            ..Asked::default()
        };
        assert_eq!(repository.asked(), asked);
    }

    // ---- after: the short hashes ---------------------------------------------

    #[test]
    fn short_hashes_are_asked_in_the_order_printed_and_answered() {
        let repository = repository()
            .naming(short(3), names_commit_three())
            .naming(short(4), vec![]);
        let rig = Rig::in_repository(&repository);
        let end = AfterEnd::Succeeded(vec![short(4), short(3)]);
        let (sighting, problems) = sighted(rig.take(hook_after(None, Some("t1"), end)));
        assert_eq!(sighting, SightingOutcome::Receipt(Receipt::Stored));
        assert!(problems.is_empty());
        assert_eq!(repository.asked().candidates, vec![short(4), short(3)]);
        let answers = vec![answer(4, vec![]), answer(3, names_commit_three())];
        let expected = content(CallSpan::NoMark, CallEnd::Succeeded(answers));
        assert_eq!(rig.the_sighting(), Some(seen_at(100, expected)));
    }

    #[test]
    fn a_lookup_that_fails_is_unanswered_and_a_problem() {
        let repository = repository()
            .naming(short(3), names_commit_three())
            .failing_on(short(4));
        let rig = Rig::in_repository(&repository);
        let end = AfterEnd::Succeeded(vec![short(3), short(4)]);
        let (sighting, problems) = sighted(rig.take(hook_after(None, Some("t1"), end)));
        assert_eq!(sighting, SightingOutcome::Receipt(Receipt::Stored));
        assert!(
            matches!(
                problems.as_slice(),
                [AfterProblem::LookupFailed {
                    short: asked,
                    error: RepositoryError::Refused {
                        step: RepositoryStep::Candidates,
                        ..
                    },
                }] if asked == &short(4)
            ),
            "{problems:?}"
        );
        let answers = vec![
            answer(3, names_commit_three()),
            Printed::Unanswered(short(4)),
        ];
        let expected = content(CallSpan::NoMark, CallEnd::Succeeded(answers));
        assert_eq!(rig.the_sighting(), Some(seen_at(100, expected)));
    }

    #[test]
    fn candidates_that_do_not_begin_with_the_short_hash_leave_it_unanswered_without_a_problem() {
        let other_commit = vec![Candidate::Commit(commit(4))];
        let repository = repository().naming(short(3), other_commit);
        let rig = Rig::in_repository(&repository);
        let end = AfterEnd::Succeeded(vec![short(3)]);
        let (sighting, problems) = sighted(rig.take(hook_after(None, Some("t1"), end)));
        assert_eq!(sighting, SightingOutcome::Receipt(Receipt::Stored));
        assert!(problems.is_empty());
        let answers = vec![Printed::Unanswered(short(3))];
        let expected = content(CallSpan::NoMark, CallEnd::Succeeded(answers));
        assert_eq!(rig.the_sighting(), Some(seen_at(100, expected)));
    }

    #[test]
    fn a_call_that_failed_asks_the_repository_for_no_candidates() {
        let entry = made(Some(2), 3);
        let repository = repository()
            .naming(short(3), names_commit_three())
            .reading(journal(1), gained(vec![entry.clone()]));
        let rig =
            Rig::in_repository(&repository).with_marks(FakeMarkStore::holding(mark_here("t1")));
        let read = hook_after(None, Some("t1"), AfterEnd::Failed);
        let (sighting, problems) = sighted(rig.take(read));
        assert_eq!(sighting, SightingOutcome::Receipt(Receipt::Stored));
        assert!(problems.is_empty());
        assert!(repository.asked().candidates.is_empty());

        let kept = rig.the_sighting().expect("a sighting is kept");
        let SightedCall::Identified {
            end,
            span: CallSpan::Journals(spans),
            ..
        } = kept.content().call()
        else {
            panic!("a call that failed was not read from its journals: {kept:?}");
        };
        assert_eq!(end, &CallEnd::Failed);
        assert_eq!(spans.added(), vec![placed(journal(1), place(4), entry)]);
    }

    #[test]
    fn a_short_hash_printed_twice_is_asked_twice() {
        let repository = repository().naming(short(3), names_commit_three());
        let rig = Rig::in_repository(&repository);
        let end = AfterEnd::Succeeded(vec![short(3), short(3)]);
        let (sighting, problems) = sighted(rig.take(hook_after(None, Some("t1"), end)));
        assert_eq!(sighting, SightingOutcome::Receipt(Receipt::Stored));
        assert!(problems.is_empty());
        assert_eq!(repository.asked().candidates, vec![short(3), short(3)]);
    }

    // ---- after: the journals -------------------------------------------------

    #[test]
    fn a_journal_that_could_not_be_read_leaves_a_sighting_and_one_read_does_not() {
        let cases = [
            (
                "the worktree is gone",
                Tail::WorktreeGone,
                Some(NotRead::WorktreeGone),
            ),
            ("the journal is off now", Tail::Off, Some(NotRead::OffNow)),
            (
                "the journal cannot be read",
                Tail::Unreadable,
                Some(NotRead::Unreadable),
            ),
            (
                "the journal ends before the position",
                Tail::Entries(vec![]),
                Some(NotRead::Lost(Lost::TooShort)),
            ),
            ("the position held, nothing added", gained(vec![]), None),
        ];
        assert_eq!(cases.len(), 5);
        for (name, tail, why) in cases {
            let repository = repository().reading(journal(1), tail);
            let rig = Rig::in_repository(&repository);
            let rig = rig.with_marks(FakeMarkStore::holding(mark_here("t1")));
            let read = hook_after(None, Some("t1"), AfterEnd::Succeeded(vec![]));
            let (sighting, problems) = sighted(rig.take(read));
            assert!(problems.is_empty(), "{name}");
            let Some(why) = why else {
                assert_eq!(sighting, SightingOutcome::NothingSeen, "{name}");
                assert!(rig.the_sighting().is_none(), "{name}");
                continue;
            };
            assert_eq!(
                sighting,
                SightingOutcome::Receipt(Receipt::Stored),
                "{name}"
            );
            let kept = rig.the_sighting().expect("a sighting is kept");
            let SightedCall::Identified {
                end,
                span: CallSpan::Journals(spans),
                ..
            } = kept.content().call()
            else {
                panic!("{name}: the call was not read from its journals: {kept:?}");
            };
            assert_eq!(end, &CallEnd::Succeeded(vec![]), "{name}");
            assert!(spans.added().is_empty(), "{name}");
            let unread = JournalReading::Unread(Unread::Kept(why));
            assert_eq!(spans.readings(), vec![(journal(1), unread)], "{name}");
        }
    }

    #[test]
    fn a_call_that_found_no_mark_is_kept_as_such_and_no_journal_is_asked() {
        let repository = repository();
        let rig = Rig::in_repository(&repository);
        let read = hook_after(None, Some("t1"), AfterEnd::Succeeded(vec![]));
        let (sighting, problems) = sighted(rig.take(read));
        assert_eq!(sighting, SightingOutcome::Receipt(Receipt::Stored));
        assert!(problems.is_empty());
        let expected = content(CallSpan::NoMark, CallEnd::Succeeded(vec![]));
        assert_eq!(rig.the_sighting(), Some(seen_at(100, expected)));
        assert_eq!(repository.asked(), Asked::default());
    }

    #[test]
    fn a_mark_of_another_repository_is_kept_as_such_and_no_journal_is_read() {
        let elsewhere = HeadMark::new(key("t1"), marks_of(vec![(9, kept_at_three())]));
        let repository = repository();
        let rig = Rig::in_repository(&repository).with_marks(FakeMarkStore::holding(elsewhere));
        let read = hook_after(None, Some("t1"), AfterEnd::Succeeded(vec![]));
        let (sighting, problems) = sighted(rig.take(read));
        assert_eq!(sighting, SightingOutcome::Receipt(Receipt::Stored));
        assert!(problems.is_empty());
        let expected = content(CallSpan::MarkElsewhere, CallEnd::Succeeded(vec![]));
        assert_eq!(rig.the_sighting(), Some(seen_at(100, expected)));
        let asked = Asked {
            now: 1,
            ..Asked::default()
        };
        assert_eq!(repository.asked(), asked);
    }

    #[test]
    fn a_repository_that_cannot_be_opened_still_leaves_what_could_not_be_told() {
        let unanswered = || CallEnd::Succeeded(vec![Printed::Unanswered(short(3))]);
        let no_id = |end: CallEnd| {
            let run = SeenRun::new(session("s1"), SeenPlace::Main);
            SightingContent::new(run, SightedCall::Unidentified { end })
        };
        let cases = [
            (
                "a mark was found",
                Some("t1"),
                true,
                vec![short(3)],
                SightingOutcome::Receipt(Receipt::Stored),
                Some(content(CallSpan::RepositoryUnread, unanswered())),
            ),
            (
                "no mark was found",
                Some("t1"),
                false,
                vec![],
                SightingOutcome::Receipt(Receipt::Stored),
                Some(content(CallSpan::NoMark, CallEnd::Succeeded(vec![]))),
            ),
            (
                "no id of the call, a short hash printed",
                None,
                false,
                vec![short(3)],
                SightingOutcome::Receipt(Receipt::Stored),
                Some(no_id(unanswered())),
            ),
            (
                "no id of the call, nothing printed",
                None,
                false,
                vec![],
                SightingOutcome::NothingSeen,
                None,
            ),
        ];
        assert_eq!(cases.len(), 4);
        for (name, call, has_mark, printed, outcome, kept) in cases {
            let marks = if has_mark {
                FakeMarkStore::holding(mark_here("t1"))
            } else {
                FakeMarkStore::default()
            };
            let rig = Rig::over(FakeRepositories::failing()).with_marks(marks);
            let read = hook_after(None, call, AfterEnd::Succeeded(printed));
            let (sighting, problems) = sighted(rig.take(read));
            assert_eq!(sighting, outcome, "{name}");
            assert!(
                matches!(
                    problems.as_slice(),
                    [AfterProblem::RepositoryNotOpened(
                        RepositoryError::Refused {
                            step: RepositoryStep::Open,
                            ..
                        }
                    )]
                ),
                "{name}: {problems:?}"
            );
            let expected = kept.map(|content| seen_at(100, content));
            assert_eq!(rig.the_sighting(), expected, "{name}");
        }
    }

    #[test]
    fn a_listing_that_fails_after_a_call_leaves_the_repository_unread_and_no_journal_asked() {
        let repository = repository()
            .failing_now()
            .naming(short(3), names_commit_three());
        let rig =
            Rig::in_repository(&repository).with_marks(FakeMarkStore::holding(mark_here("t1")));
        let end = AfterEnd::Succeeded(vec![short(3)]);
        let (sighting, problems) = sighted(rig.take(hook_after(None, Some("t1"), end)));
        assert_eq!(sighting, SightingOutcome::Receipt(Receipt::Stored));
        assert!(
            matches!(
                problems.as_slice(),
                [AfterProblem::WorktreesUnread(RepositoryError::Refused {
                    step: RepositoryStep::Worktrees,
                    ..
                })]
            ),
            "{problems:?}"
        );
        let answers = vec![answer(3, names_commit_three())];
        let expected = content(CallSpan::RepositoryUnread, CallEnd::Succeeded(answers));
        assert_eq!(rig.the_sighting(), Some(seen_at(100, expected)));
        let asked = Asked {
            now: 1,
            candidates: vec![short(3)],
            ..Asked::default()
        };
        assert_eq!(repository.asked(), asked);
    }

    #[test]
    fn a_call_without_an_id_does_not_ask_the_store_of_marks_for_a_mark() {
        let marks = FakeMarkStore::holding(mark_here("t1"));
        let rig = Rig::over(FakeRepositories::failing()).with_marks(marks);
        let end = AfterEnd::Succeeded(vec![short(3)]);
        let (sighting, problems) = sighted(rig.take(hook_after(None, None, end)));
        assert_eq!(sighting, SightingOutcome::Receipt(Receipt::Stored));
        assert_eq!(problems.len(), 1);
        assert_eq!(rig.marks.calls(), 0);
    }

    // ---- after: what is kept ---------------------------------------------------

    #[test]
    fn the_same_sighting_again_writes_nothing_and_a_different_one_is_set_apart() {
        let repository = repository()
            .naming(short(3), names_commit_three())
            .naming(short(4), vec![]);
        let rig = Rig::in_repository(&repository);
        let once = || hook_after(None, Some("t1"), AfterEnd::Succeeded(vec![short(3)]));
        let more = || {
            let shorts = vec![short(3), short(4)];
            hook_after(None, Some("t1"), AfterEnd::Succeeded(shorts))
        };

        let outcomes = [
            sighted(rig.take_at(100, once())).0,
            sighted(rig.take_at(200, once())).0,
            sighted(rig.take_at(300, more())).0,
        ];

        let stored = SightingOutcome::Receipt(Receipt::Stored);
        let same = SightingOutcome::Receipt(Receipt::Found(Comparison::Same));
        let differs = SightingOutcome::Receipt(found_differing(SightingField::End));
        let expected = [stored, same, differs];
        assert_eq!(outcomes, expected);
        let first_end = CallEnd::Succeeded(vec![answer(3, names_commit_three())]);
        let later_end =
            CallEnd::Succeeded(vec![answer(3, names_commit_three()), answer(4, vec![])]);
        let first = seen_at(100, content(CallSpan::NoMark, first_end));
        let later = seen_at(300, content(CallSpan::NoMark, later_end));
        assert_eq!(rig.sightings.kept(), vec![(first, vec![later.clone()])]);
        let apart = vec![(later, vec![SightingField::End])];
        assert_eq!(rig.sightings.apart(), apart);
        assert_eq!(rig.sightings.adapters(), vec![adapter(); 4]);

        // The same difference again, seen at another time: told as differing on the
        // same field again, and the fake keeps the one it has.
        let again = sighted(rig.take_at(400, more())).0;
        assert_eq!(
            again,
            SightingOutcome::Receipt(found_differing(SightingField::End))
        );
        let apart_still = vec![(
            seen_at(
                300,
                content(
                    CallSpan::NoMark,
                    CallEnd::Succeeded(vec![answer(3, names_commit_three()), answer(4, vec![])]),
                ),
            ),
            vec![SightingField::End],
        )];
        assert_eq!(rig.sightings.apart(), apart_still);
    }

    #[test]
    fn a_sighting_without_the_id_of_its_call_is_never_set_apart() {
        let repository = repository().naming(short(3), names_commit_three());
        let rig = Rig::in_repository(&repository);
        let read = || hook_after(None, None, AfterEnd::Succeeded(vec![short(3)]));
        let first = sighted(rig.take_at(100, read())).0;
        let again = sighted(rig.take_at(200, read())).0;
        assert_eq!(first, SightingOutcome::Receipt(Receipt::Stored));
        assert_eq!(
            again,
            SightingOutcome::Receipt(Receipt::Found(Comparison::Same))
        );
        let end = CallEnd::Succeeded(vec![answer(3, names_commit_three())]);
        let run = SeenRun::new(session("s1"), SeenPlace::Main);
        let call = SightedCall::Unidentified { end };
        let kept = seen_at(100, SightingContent::new(run, call));
        assert_eq!(rig.sightings.kept(), vec![(kept, vec![])]);
        assert!(rig.sightings.apart().is_empty());
    }

    #[test]
    fn a_clock_that_cannot_be_read_when_a_sighting_is_kept_is_an_error() {
        let rig =
            Rig::in_repository(&repository()).with_clock(FixedClock(Err(ClockError::BeforeEpoch)));
        let end = AfterEnd::Succeeded(vec![short(3)]);
        let result = rig.take(hook_after(None, Some("t1"), end));
        assert!(matches!(
            result,
            Err(HookError::Clock(ClockError::BeforeEpoch))
        ));
        assert_eq!(rig.sightings.calls(), 0);
    }

    #[test]
    fn the_run_of_a_sighting_is_the_one_the_agent_id_tells() {
        let cases = [
            ("no agent id", None, SeenPlace::Main),
            ("an agent id", Some("a1"), SeenPlace::Agent(agent("a1"))),
        ];
        assert_eq!(cases.len(), 2);
        for (name, agent_id, place) in cases {
            let rig = Rig::in_repository(&repository());
            let read = hook_after(agent_id, Some("t1"), AfterEnd::Succeeded(vec![]));
            let (sighting, _) = sighted(rig.take(read));
            assert_eq!(
                sighting,
                SightingOutcome::Receipt(Receipt::Stored),
                "{name}"
            );
            let kept = rig.the_sighting().expect("a sighting is kept");
            let expected = SeenRun::new(session("s1"), place);
            assert_eq!(kept.content().run(), &expected, "{name}");
        }
    }

    // ---- an input that is not a call ---------------------------------------------

    #[test]
    fn an_input_that_could_not_be_read_is_recorded_once_as_the_hook_and_nothing_else_is_asked() {
        let digest = InputDigest::from_hex(&"0".repeat(64)).expect("valid");
        let input = UnreadableInput::new(digest, 12, "why".to_owned());
        let rig = Rig::in_repository(&repository());
        let result = rig.take(HookRead::Unreadable(input.clone()));
        assert!(matches!(result, Ok(HookOutcome::Unreadable)));
        let envelope = Envelope::new(at(100), adapter());
        assert_eq!(rig.unreadable.records(), vec![(input, envelope)]);
        assert!(rig.repositories.opened().is_empty());
        assert_eq!(rig.marks.calls(), 0);
        assert_eq!(rig.sightings.calls(), 0);
    }

    #[test]
    fn an_input_that_is_not_taken_records_nothing_and_reads_no_clock() {
        let rig =
            Rig::in_repository(&repository()).with_clock(FixedClock(Err(ClockError::OutOfRange)));
        let result = rig.take(HookRead::NotTaken);
        assert!(matches!(result, Ok(HookOutcome::NotTaken)));
        assert!(rig.unreadable.records().is_empty());
        assert!(rig.repositories.opened().is_empty());
        assert_eq!(rig.marks.calls() + rig.sightings.calls(), 0);
    }

    #[test]
    fn a_submission_the_store_cannot_keep_is_a_notice_and_nothing_else() {
        let rig =
            Rig::in_repository(&repository()).with_submissions(FakeSubmissionStore::failing_put());
        let prompt = PromptId::try_from("p1").expect("an id");
        let result = rig.take(HookRead::Submitted(SubmissionInput::new(
            session("s1"),
            prompt,
        )));
        assert!(matches!(result, Err(HookError::Store(_))), "{result:?}");
        // The store was asked once, as the hook's adapter, and kept nothing.
        assert_eq!(rig.submissions.puts(), 1);
        assert_eq!(rig.submissions.adapters(), vec![adapter()]);
        assert!(rig.submissions.kept().is_empty());
        // Nothing else was written or asked: no record of an unreadable input, no
        // repository, no mark, no sighting, no stamp.
        assert!(rig.unreadable.records().is_empty());
        assert!(rig.repositories.opened().is_empty());
        assert_eq!(rig.marks.calls() + rig.sightings.calls(), 0);
        assert!(rig.work.stamps_kept().is_empty());
    }

    #[test]
    fn a_prompt_submitted_is_stamped_after_its_submission_is_kept() {
        let rig = Rig::in_repository(&repository());
        let prompt = PromptId::try_from("p1").expect("an id");
        let input = SubmissionInput::new(session("s1"), prompt).in_dir(dir());
        let outcome = rig.take(HookRead::Submitted(input.clone())).expect("taken");
        assert!(
            matches!(
                outcome,
                HookOutcome::Submitted {
                    submission: Receipt::Stored,
                    stamp: Receipt::Stored,
                }
            ),
            "{outcome:?}"
        );
        // No work is open and the directory is in no worktree: stamped with none.
        let stamps = rig.work.stamps_kept();
        assert_eq!(stamps.len(), 1);
        assert_eq!(
            stamps.first().map(PromptStamp::stamped),
            Some(&Stamped::NoWork)
        );
        // Received again, both are found the same and nothing more is kept.
        let again = rig.take(HookRead::Submitted(input)).expect("taken");
        assert!(
            matches!(
                again,
                HookOutcome::Submitted {
                    submission: Receipt::Found(Comparison::Same),
                    stamp: Receipt::Found(Comparison::Same),
                }
            ),
            "{again:?}"
        );
        assert_eq!(rig.work.stamps_kept().len(), 1);
    }

    // ---- read_sightings --------------------------------------------------------------

    #[test]
    fn the_sightings_are_read_back_each_first_with_what_its_later_ones_differed_in() {
        let s1 = seen("s1");
        let first = sighting_at(1, identified(&s1, "t1", succeeded(&[3]), CallSpan::NoMark));
        let later = sighting_at(2, identified(&s1, "t1", succeeded(&[4]), CallSpan::NoMark));
        let other = sighting_at(3, identified(&s1, "t2", succeeded(&[3]), CallSpan::NoMark));
        let store = FakeSightingStore::holding(vec![
            SightingRecord::new(first, vec![later]),
            SightingRecord::new(other, vec![]),
        ]);

        let (kept, damaged) = read_sightings(&store).expect("read back");
        assert!(damaged.is_empty());

        let read: Vec<_> = kept
            .iter()
            .map(|claimed| {
                let kept = claimed.kept();
                (kept.sighting().name(), kept.differing().clone())
            })
            .collect();
        let expected = vec![
            (
                SightingName::Identified(key("t1")),
                Differing::Received(one_field(SightingField::End)),
            ),
            (SightingName::Identified(key("t2")), Differing::NoneReceived),
        ];
        assert_eq!(read, expected);
    }

    #[test]
    fn the_files_the_store_could_not_read_are_told_beside_the_sightings() {
        let s1 = seen("s1");
        let first = sighting_at(1, identified(&s1, "t1", succeeded(&[3]), CallSpan::NoMark));
        let store = FakeSightingStore::with_damaged(&["sightings/v1/first/ab/ab.json"]);
        // A store of one damaged file and one sighting read.
        let held = FakeSightingStore::holding(vec![SightingRecord::new(first, vec![])]);
        let (kept, damaged) = read_sightings(&store).expect("read back");
        assert_eq!(kept.iter().count(), 0);
        assert_eq!(damaged.count(), 1);
        assert_eq!(
            damaged.files()[0].location(),
            "sightings/v1/first/ab/ab.json"
        );
        let (kept, damaged) = read_sightings(&held).expect("read back");
        assert_eq!(kept.iter().count(), 1);
        assert!(damaged.is_empty());
    }

    #[test]
    fn a_later_sighting_of_another_identity_is_refused() {
        let s1 = seen("s1");
        let first = sighting_at(1, identified(&s1, "t1", succeeded(&[3]), CallSpan::NoMark));
        let other = sighting_at(2, identified(&s1, "t2", succeeded(&[3]), CallSpan::NoMark));
        let store = FakeSightingStore::holding(vec![SightingRecord::new(first, vec![other])]);
        let error = read_sightings(&store).expect_err("refused");
        let ReadSightingsError::Kept(refused) = error else {
            panic!("not the error of a later sighting of another identity: {error:?}");
        };
        assert_eq!(refused, KeptSightingError::OtherIdentity(0));
    }

    #[test]
    fn two_records_of_one_identity_are_refused() {
        let s1 = seen("s1");
        let first = sighting_at(1, unidentified(&s1, succeeded(&[3])));
        let twin = sighting_at(2, unidentified(&s1, succeeded(&[3])));
        let store = FakeSightingStore::holding(vec![
            SightingRecord::new(first, vec![]),
            SightingRecord::new(twin, vec![]),
        ]);
        let error = read_sightings(&store).expect_err("refused");
        let ReadSightingsError::Twins(refused) = error else {
            panic!("not the error of two sightings of one identity: {error:?}");
        };
        assert!(matches!(refused, KeptSightingsError::SameIdentity(_)));
    }
}
