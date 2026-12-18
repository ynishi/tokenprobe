//! The ports and values of the hooks before and after a tool call: what the
//! intake of a hook needs from a repository and from the stores of marks and
//! sightings, and the value a hook's reader hands to the core (ADR-60, ADR-61,
//! ADR-64, ADR-68, ADR-71, ADR-75).
//!
//! The use cases in [`crate::app::hook`] decide with the domain and reach the
//! repository and the stores only through the traits declared here. Neither the
//! repository nor a store decides anything: each returns what is there.
//!
//! ```text
//!   hook's reader ──> HookRead  Before(BeforeInput) | After(AfterInput)
//!                               | Submitted(SubmissionInput)
//!                               | NotTaken | Unreadable(UnreadableInput)
//!
//!   before ──put_tie─────> ToolCallStore  keeps the tie of the tool call, once per key
//!     │                                   (declared in `app::ports::tie`)
//!     │    Bash only:
//!     │    ──open────────> Repositories   the repository of the directory, or none
//!     │    ──marks───────> Repository     the mark of every journal of HEAD
//!     └    ──put_mark────> MarkStore      keeps the mark, once per key
//!
//!   after  ──open────────> Repositories
//!     │    ──candidates──> Repository     what a short hash may name
//!     │    ──now─────────> Repository     the journals now, and the one that lasts
//!     │    ──tail────────> Repository     what a journal holds from a place
//!     │    ──mark────────> MarkStore      the mark the call found
//!     └    ──put_sighting> SightingStore  keeps the sighting, once per identity
//!
//!   read_sightings ──sightings──> SightingStore   each first, with the later ones
//!
//!   submitted ──put_submission──> SubmissionStore  keeps the prompt's name, once
//!                                                  (declared in `app::ports`)
//! ```
//!
//! Invariants:
//!
//! - What a hook hands over holds no command, output, branch name, subject or
//!   author, and no path but one (ADR-64): [`BeforeInput`] and [`AfterInput`]
//!   have no field for the others. The one path is the working directory, and it
//!   goes to [`Repositories::open`] only: the stores take only a [`HeadMark`] and
//!   a [`CommitSighting`], so it reaches nothing else.
//! - "There is none" and "it could not be read" are two answers. A directory in
//!   no repository is [`Opened::NotARepository`]; a repository that could not be
//!   asked is a [`RepositoryError`]; one journal that cannot be read is its
//!   [`Tail`] and stops no other (ADR-68).
//! - A [`Repository`] returns what is there and decides nothing. Whether marks
//!   were taken in it, which short hash names which commit and what a journal
//!   says after a call are decided in the domain.
//! - A store never compares: [`MarkStore::put_mark`] and
//!   [`SightingStore::put_sighting`] return what they find under the key, as
//!   [`FactStore::put`](super::FactStore::put) does, and the use case compares
//!   with [`HeadMark::compare`] and
//!   [`SightingContent::compare`](crate::domain::link::sighting::SightingContent::compare).
//! - The run and the prompt of a [`BeforeInput`] go to the tie of the tool call
//!   only: a [`HeadMark`] has no run to keep them in, so a run that could not be
//!   read ([`BeforeRun::Unreadable`]) costs the tie and not the mark. Only a
//!   [`BeforeTool::Bash`] holds a directory a repository is opened for, so the
//!   hook of another tool cannot open a repository. A
//!   [`BeforeTool::WorkMark`] holds a directory too, which goes to
//!   [`Worktrees::worktree_of`](crate::app::ports::work::Worktrees::worktree_of)
//!   only (ADR-112).
//!
//! # Errors
//!
//! - [`RepositoryError::Unreachable`]: the means of asking the repository is not
//!   there or could not be used; `source` says why. Install or fix it, and make
//!   the hook run again.
//! - [`RepositoryError::Refused`]: the repository was asked and refused; `reason`
//!   is the adapter's sentence, shown to the user and never kept.
//! - [`RepositoryError::Unexpected`]: the repository answered in a form the
//!   adapter does not understand; `reason` says what was wrong with it.
//! - [`RepositoryError::Duplicate`]: one worktree was listed twice, or the
//!   adapter's way of making a [`JournalId`] gave two paths one id. Find where
//!   the id is made.

use std::fmt;
use std::path::{Path, PathBuf};

use crate::app::ports::{AdapterId, Found, PutOutcome, StoreError, UnreadableInput};
use crate::domain::commit::{Candidate, ShortHash};
use crate::domain::ids::{AgentId, PromptId, SessionId, ToolCallId};
use crate::domain::journal::{HeadMarks, JournalId, JournalsNow, Tail, TailQuestion};
use crate::domain::link::sighting::{CallKey, CommitSighting, HeadMark, MarkField, SightingField};
use crate::domain::nonempty::NonEmpty;
use crate::domain::observation::SeenPlace;
use crate::domain::tie::{Addressee, CallWorktree, CarriedPrompt, MarkTool, TiedCall, ToolCallTie};

/// The directory the hook ran in, as the agent gave it.
///
/// It is read to find the repository and never kept (ADR-64), and the use cases
/// treat it as opaque: only [`Repositories::open`] takes it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WorkingDir(PathBuf);

impl WorkingDir {
    /// The directory `path`, as it was given.
    pub fn new(path: PathBuf) -> Self {
        Self(path)
    }

    /// The directory, as it was given.
    pub fn as_path(&self) -> &Path {
        &self.0
    }
}

/// What a reader made of one hook input.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum HookRead {
    /// The hook before a tool call (PreToolUse of a tool whose calls are tied).
    Before(BeforeInput),
    /// The hook after it (PostToolUse or PostToolUseFailure of Bash).
    After(AfterInput),
    /// The hook of a prompt submitted (UserPromptSubmit): the two ids that name
    /// the prompt (ADR-101).
    Submitted(SubmissionInput),
    /// Read, and not an input the intake takes: another event or another tool.
    NotTaken,
    /// Could not be read (ADR-42): digest, size and reason, never the bytes.
    Unreadable(UnreadableInput),
}

/// What the hook of a prompt submitted was given: the session and the id of the
/// prompt, which name it together (TERM-2), and the directory it was submitted
/// in, which is read to find its worktree and never kept (ADR-106). It has no
/// field for the text of the prompt or any other member of the input (ADR-101).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SubmissionInput {
    session: SessionId,
    prompt: PromptId,
    dir: Option<WorkingDir>,
}

impl SubmissionInput {
    /// The input of the hook of the prompt `prompt` submitted in `session`, with
    /// no directory.
    pub fn new(session: SessionId, prompt: PromptId) -> Self {
        Self {
            session,
            prompt,
            dir: None,
        }
    }

    /// The same input, submitted in `dir`.
    #[must_use]
    pub fn in_dir(mut self, dir: WorkingDir) -> Self {
        self.dir = Some(dir);
        self
    }

    /// The directory the prompt was submitted in, when the input carried one. It
    /// is read to find the worktree and never kept (ADR-106).
    pub fn dir(&self) -> Option<&WorkingDir> {
        self.dir.as_ref()
    }

    /// The session the prompt was submitted in.
    pub fn session(&self) -> &SessionId {
        &self.session
    }

    /// The id of the prompt.
    pub fn prompt(&self) -> &PromptId {
        &self.prompt
    }
}

/// What the hook before a tool call was given: the session, the id of the tool
/// call when the agent passed one, the run the agent id names, what the input
/// said of the prompt, and the tool, with what each tool needs.
///
/// The run and the prompt go to the tie of the tool call (ADR-109) and never
/// to the mark: a [`HeadMark`] holds a key and the marks of the journals, and no
/// run (ADR-61). So a run that could not be read costs the tie only, and the
/// mark of a Bash call is taken all the same.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BeforeInput {
    session: SessionId,
    call: Option<ToolCallId>,
    run: BeforeRun,
    prompt: CarriedPrompt,
    tool: BeforeTool,
}

/// The run a hook before a tool call was made in, as the input's agent id tells
/// it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum BeforeRun {
    /// The agent id was an id (that agent's run) or was not there (the main
    /// run).
    Seen(SeenPlace),
    /// The input held an agent id that is not an id: the run is not known. No
    /// tie is kept, for a tie whose run is not known is not a fact (ADR-109);
    /// the input is read all the same, as for a prompt id that is not an id.
    Unreadable,
}

/// Why no tie is kept for a hook before a tool call.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Untied {
    /// The input had no id of the tool call: the tie is named by it (ADR-61).
    NoCallId,
    /// The input's agent id is not an id: the run of the tie is not known.
    RunUnreadable,
}

/// The tool of a hook before a tool call, and what the hook needs of it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum BeforeTool {
    /// The Bash tool: the hook reads the repositories under `dir` and writes the
    /// head mark (ADR-61).
    Bash {
        /// The directory the hook ran in.
        dir: WorkingDir,
    },
    /// The tool that starts a subagent: no repository is opened, no git is run.
    SubagentStart,
    /// The tool that sends a message to a running agent: no repository is
    /// opened, no git is run.
    SubagentMessage {
        /// The agent the input names as the addressee.
        to: Addressee,
    },
    /// One of tokenprobe's tools that mark work (ADR-112): the hook asks the
    /// worktree of `dir` once, as for a prompt submitted, and keeps it on the
    /// tie; no repository is opened and no head mark is taken.
    WorkMark {
        /// Which marking tool: start, continue or stop.
        tool: MarkTool,
        /// The directory the hook ran in, when the input carried one. It is read
        /// to find the worktree and never kept.
        dir: Option<WorkingDir>,
    },
    /// tokenprobe's tool that states work done or dropped (ADR-112): no
    /// repository is opened, no git is run.
    WorkSay,
}

impl BeforeInput {
    /// The input of the hook before the call `call` of `session`, made in `run`,
    /// with what the input said of the prompt, of `tool`.
    pub fn new(
        session: SessionId,
        call: Option<ToolCallId>,
        run: BeforeRun,
        prompt: CarriedPrompt,
        tool: BeforeTool,
    ) -> Self {
        Self {
            session,
            call,
            run,
            prompt,
            tool,
        }
    }

    /// The session of the call.
    pub fn session(&self) -> &SessionId {
        &self.session
    }

    /// The id of the tool call, when the input carried it.
    pub fn call(&self) -> Option<&ToolCallId> {
        self.call.as_ref()
    }

    /// The run the call was made in, as the input's agent id tells it.
    pub fn run(&self) -> &BeforeRun {
        &self.run
    }

    /// What the input said of the prompt the call was made in.
    pub fn prompt(&self) -> &CarriedPrompt {
        &self.prompt
    }

    /// The tool, and what the hook needs of it.
    pub fn tool(&self) -> &BeforeTool {
        &self.tool
    }

    /// Why no record of the call would be kept, if none would: every record
    /// before a call is named by the id of the tool call (ADR-61), and a tie
    /// holds the run, so with a run that is not known none is kept either.
    ///
    /// # Errors
    ///
    /// [`Untied`]: the input had no id of the call, or its agent id is not an id.
    pub fn untied(&self) -> Result<(), Untied> {
        self.keyed().map(|_| ())
    }

    /// The key and the run of the tie, or why there is none.
    fn keyed(&self) -> Result<(CallKey, &SeenPlace), Untied> {
        let call = self.call.as_ref().ok_or(Untied::NoCallId)?;
        let BeforeRun::Seen(run) = &self.run else {
            return Err(Untied::RunUnreadable);
        };
        Ok((CallKey::new(self.session.clone(), call.clone()), run))
    }

    /// The tie of the call, or why there is none ([`BeforeInput::untied`]).
    /// The input's tool is the tie's tool; for a marking tool of tokenprobe's,
    /// `worktree_of` is asked the worktree of the input's directory, once, and
    /// for no other tool and not when no tie is kept.
    ///
    /// # Errors
    ///
    /// [`Untied`]: the input had no id of the call, or its agent id is not an id.
    pub fn tie(
        &self,
        worktree_of: impl FnOnce(Option<&WorkingDir>) -> CallWorktree,
    ) -> Result<ToolCallTie, Untied> {
        let (key, run) = self.keyed()?;
        let tool = match &self.tool {
            BeforeTool::Bash { .. } => TiedCall::Bash,
            BeforeTool::SubagentStart => TiedCall::SubagentStart,
            BeforeTool::SubagentMessage { to } => TiedCall::SubagentMessage { to: to.clone() },
            BeforeTool::WorkMark { tool, dir } => TiedCall::WorkMark {
                tool: *tool,
                worktree: worktree_of(dir.as_ref()),
            },
            BeforeTool::WorkSay => TiedCall::WorkSay,
        };
        Ok(ToolCallTie::new(
            key,
            run.clone(),
            tool,
            self.prompt.clone(),
        ))
    }
}

/// What the hook after a tool call was given: the session, the agent id and the
/// id of the tool call when the input carried them, the directory it ran in, and
/// how the call ended.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AfterInput {
    session: SessionId,
    agent: Option<AgentId>,
    call: Option<ToolCallId>,
    dir: WorkingDir,
    end: AfterEnd,
}

impl AfterInput {
    /// The input of the hook after the call `call` of `session`, run in `dir` by
    /// `agent` (none: the main run), and ended as `end`.
    pub fn new(
        session: SessionId,
        agent: Option<AgentId>,
        call: Option<ToolCallId>,
        dir: WorkingDir,
        end: AfterEnd,
    ) -> Self {
        Self {
            session,
            agent,
            call,
            dir,
            end,
        }
    }

    /// The session of the call.
    pub fn session(&self) -> &SessionId {
        &self.session
    }

    /// The agent that made the call, when the input carried its id.
    pub fn agent(&self) -> Option<&AgentId> {
        self.agent.as_ref()
    }

    /// The id of the tool call, when the input carried it.
    pub fn call(&self) -> Option<&ToolCallId> {
        self.call.as_ref()
    }

    /// The directory the hook ran in.
    pub fn dir(&self) -> &WorkingDir {
        &self.dir
    }

    /// How the call ended.
    pub fn end(&self) -> &AfterEnd {
        &self.end
    }
}

/// How the call ended, as the hook after it was named.
///
/// The output is not here: a reader hands over only the short hashes of the lines
/// git prints when it makes a commit, in the order printed (ADR-60, ADR-70).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum AfterEnd {
    /// PostToolUse: the call succeeded, and these are the short hashes it
    /// printed, none when it printed none.
    Succeeded(Vec<ShortHash>),
    /// The call failed (PostToolUseFailure, or a PostToolUse whose result is the
    /// text of an error, ADR-76): the output is not read.
    Failed,
}

/// The opener of the repository a hook ran in: an adapter, the one place the
/// version control system's words are known.
pub trait Repositories {
    /// The repository of `dir`, if there is one the hook reads.
    ///
    /// # Errors
    ///
    /// [`RepositoryError`]: the repository could not be asked whether `dir` is in
    /// one, or could not be opened.
    fn open(&self, dir: &WorkingDir) -> Result<Opened, RepositoryError>;
}

/// What opening the repository of a directory found.
pub enum Opened {
    /// The repository, as it is now.
    Repository(Box<dyn Repository>),
    /// `dir` is in no repository: an answer, not a failure.
    NotARepository,
    /// The repository names its objects otherwise than by the 40-character full
    /// hash of REQ-10: it is not read.
    OtherObjectNames,
}

/// One repository, as it is now. It returns what is there and decides nothing.
pub trait Repository {
    /// The mark of every worktree's journal of HEAD (ADR-61, ADR-69). A journal
    /// that cannot be read is `NoPosition(Unreadable)`, not an error.
    ///
    /// # Errors
    ///
    /// [`RepositoryError`]: the worktrees could not be listed.
    fn marks(&self) -> Result<HeadMarks, RepositoryError>;

    /// The journals of the worktrees there now, as listed, and the journal of the
    /// worktree that lasts as long as the repository does. A listing that cannot
    /// be made is an error: there is no listing that is "not known".
    ///
    /// # Errors
    ///
    /// [`RepositoryError`]: the worktrees could not be listed.
    fn now(&self) -> Result<RepositoryNow, RepositoryError>;

    /// Every object whose name begins with `short`, in the order the repository
    /// lists them; none is an empty list.
    ///
    /// # Errors
    ///
    /// [`RepositoryError`]: the repository could not be asked.
    fn candidates(&self, short: &ShortHash) -> Result<Vec<Candidate>, RepositoryError>;

    /// What one journal holds from the place asked. Only
    /// [`HeadMarks::since`] asks; what cannot be read is a [`Tail`], not an error.
    fn tail(&self, question: &TailQuestion) -> Tail;
}

/// What a repository is now: its journals, as [`JournalsNow`] says, and the
/// journal of the one worktree that is there for as long as the repository is.
/// Which worktree that is, is the adapter's knowledge.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RepositoryNow {
    lasting: JournalId,
    journals: JournalsNow,
}

impl RepositoryNow {
    /// The repository whose journals now are `journals` and whose lasting
    /// worktree has the journal `lasting`.
    pub fn new(lasting: JournalId, journals: JournalsNow) -> Self {
        Self { lasting, journals }
    }

    /// The journal of the worktree that lasts as long as the repository does.
    pub fn lasting(&self) -> &JournalId {
        &self.lasting
    }

    /// The journals of the worktrees there now.
    pub fn journals(&self) -> &JournalsNow {
        &self.journals
    }
}

/// The step of asking a repository that went wrong.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RepositoryStep {
    /// Finding out whether the directory is in a repository, and opening it.
    Open,
    /// Listing the worktrees, and reading what each journal holds at the mark.
    Worktrees,
    /// Listing the objects a short hash may name.
    Candidates,
}

impl fmt::Display for RepositoryStep {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        let text = match self {
            Self::Open => "opening it",
            Self::Worktrees => "listing its worktrees",
            Self::Candidates => "listing the objects a short hash names",
        };
        formatter.write_str(text)
    }
}

/// Why a repository could not be asked.
#[derive(Debug, thiserror::Error)]
pub enum RepositoryError {
    /// The repository could not be asked at this step: the means of asking it is
    /// not there or could not be used.
    #[error("the repository could not be asked ({step})")]
    Unreachable {
        /// The step that went wrong.
        step: RepositoryStep,
        /// Why the operating system refused.
        #[source]
        source: std::io::Error,
    },
    /// The repository was asked and refused. `reason` is the adapter's sentence;
    /// it is shown to the user and never kept.
    #[error("the repository refused ({step}): {reason}")]
    Refused {
        /// The step that went wrong.
        step: RepositoryStep,
        /// What the repository said, in the adapter's words.
        reason: String,
    },
    /// The repository answered, not in the form expected.
    #[error("the repository's answer is not understood ({step}): {reason}")]
    Unexpected {
        /// The step that went wrong.
        step: RepositoryStep,
        /// What was wrong with the answer.
        reason: String,
    },
    /// One journal was listed twice
    /// ([`HeadMarksError`](crate::domain::journal::HeadMarksError),
    /// [`JournalsNowError`](crate::domain::journal::JournalsNowError)).
    #[error("a journal is listed twice")]
    Duplicate(JournalId),
}

/// The keeper of the marks kept before tool calls: one per key, written once, a
/// later one of a taken key set apart whole (ADR-38, ADR-71).
///
/// It never compares: the use case does, with [`HeadMark::compare`]. The key of
/// the mark [`MarkStore::mark`] returns is equal to the key asked, so the
/// comparison never says the keys differ.
pub trait MarkStore {
    /// Stores `mark` when no mark has its key; else returns the mark stored under
    /// the key and leaves it as it is.
    fn put_mark(
        &self,
        mark: &HeadMark,
        adapter: &AdapterId,
    ) -> Result<PutOutcome<HeadMark>, StoreError>;

    /// Keeps `mark`, which differs from the mark stored under its key in
    /// `fields`, whole and apart from the marks. Setting the same mark apart
    /// twice keeps one.
    ///
    /// When no mark is stored under the key of `mark` there is none to set it
    /// apart from: nothing is written and the answer is [`StoreError::NoFirst`].
    fn set_mark_apart(
        &self,
        mark: &HeadMark,
        adapter: &AdapterId,
        fields: &NonEmpty<MarkField>,
    ) -> Result<(), StoreError>;

    /// The mark stored under `key`, if there is one.
    ///
    /// A mark is looked for by its name and never walked, so one that cannot be
    /// read is an error and not a damaged file: taking it for no mark would give
    /// a sighting a span it did not have.
    fn mark(&self, key: &CallKey) -> Result<Option<HeadMark>, StoreError>;
}

/// The keeper of commit sightings: one per identity
/// ([`SightingContent::identity`](crate::domain::link::sighting::SightingContent::identity)),
/// written once, a later one of a taken identity set apart whole (ADR-43,
/// ADR-71).
///
/// It never compares: the use case does, with
/// [`SightingContent::compare`](crate::domain::link::sighting::SightingContent::compare).
/// What [`SightingStore::put_sighting`] returns under `Exists` has the identity of
/// the sighting given, and each later sighting [`SightingStore::sightings`] returns
/// has the identity of its first.
pub trait SightingStore {
    /// Stores `sighting` when no sighting has its identity; else returns the
    /// sighting stored under it and leaves it as it is.
    fn put_sighting(
        &self,
        sighting: &CommitSighting,
        adapter: &AdapterId,
    ) -> Result<PutOutcome<CommitSighting>, StoreError>;

    /// Keeps `sighting`, which differs from the first of its identity in
    /// `fields`, whole and apart from the sightings. Setting the same sighting
    /// apart twice keeps one.
    ///
    /// It is called only for a sighting identified by its call: two sightings
    /// identified by their content and of one identity have equal contents, so
    /// none of them differs.
    ///
    /// When no sighting is stored under the identity of `sighting` there is none
    /// to set it apart from: nothing is written and the answer is
    /// [`StoreError::NoFirst`].
    fn set_sighting_apart(
        &self,
        sighting: &CommitSighting,
        adapter: &AdapterId,
        fields: &NonEmpty<SightingField>,
    ) -> Result<(), StoreError>;

    /// Every first sighting with the later ones of its identity, and the files
    /// that could not be read.
    ///
    /// A first sighting that cannot be read costs itself, and the later ones of
    /// its identity are then damaged too: there is no first one to set them
    /// apart from (ADR-85).
    fn sightings(&self) -> Result<Found<SightingRecord>, StoreError>;
}

/// A first sighting and the later ones of its identity, as
/// [`KeptSighting::new`](crate::domain::link::links::KeptSighting::new) takes
/// them.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SightingRecord {
    first: CommitSighting,
    later: Vec<CommitSighting>,
}

impl SightingRecord {
    /// The first sighting of an identity, and the later ones put apart for it.
    pub fn new(first: CommitSighting, later: Vec<CommitSighting>) -> Self {
        Self { first, later }
    }

    /// The first sighting and the later ones, apart.
    pub fn into_parts(self) -> (CommitSighting, Vec<CommitSighting>) {
        (self.first, self.later)
    }
}
