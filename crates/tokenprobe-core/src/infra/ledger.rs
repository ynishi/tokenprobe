//! The ledger, composed: the file store, the id source and the clock, wired once.
//!
//! A caller outside the crate opens a [`Ledger`] with [`open`] (to write) or
//! [`open_reading`] (to read) and calls
//! [`Ledger::ingest`], [`Ledger::import_transcripts`],
//! [`Ledger::receive_events`], [`Ledger::hook`], [`Ledger::calls`],
//! [`Ledger::links`], [`Ledger::correct`], [`Ledger::label`],
//! [`Ledger::classes`] and [`Ledger::read_submissions`]; it never builds the
//! parts or passes ports itself, so the wiring is written in one place.
//!
//! ```text
//! open(dir)          ──> Ledger { FileLedger::open (lays out, writes ledger.json), ... }
//! open_reading(dir)  ──> Ledger { FileLedger::open_reading (lays out nothing), ... }
//!   Ledger { FileLedger, UuidV7Ids, SystemClock, the adapters' ids,
//!            the reader of kinds, GitRepositories }
//!
//! write path   Ledger::ingest
//!                ──> app::ingest::ingest(files, files, ids, clock, adapter, facts)
//!              Ledger::import_transcripts(path)
//!                ──> app::import::import(TranscriptFiles(path), files, files, files,
//!                                        RecordStores(files ×3), ids, clock,
//!                                        the adapter's id)
//!              Ledger::receive_events(body)
//!                ──> claude_code::decode(body) ──> EventBatch
//!                ──> app::receive::receive(batch, files, files, files,
//!                                          ids, clock, the events adapter's id)
//!              Ledger::hook(input)
//!                ──> claude_code::read_hook_from(input) ──> HookRead
//!                ──> app::hook::take_hook(read, git, files, files, files, files,
//!                                         clock, the hook adapter's id)
//! read path    Ledger::read_calls ──> app::calls::calls(files, files, kinds, scope)
//!              Ledger::calls      ──> read_calls, without what the kinds were read with
//!              Ledger::links      ──> app::links::links(files, files, kinds, files, files,
//!                                                       scope)
//! correction   Ledger::correct(proposal)
//!                ──> app::correction::correct(proposal, files, files, kinds, files, files,
//!                                             clock, the correction adapter's id)
//!              Ledger::unreadable_count  ──> files.count().total()
//!              Ledger::unreadable_counts ──> files.count(), by session
//! labels       Ledger::label(session, text)
//!                ──> app::label::label(session, text, files, files, kinds, files,
//!                                      clock, the label adapter's id)
//!              Ledger::labels  ──> app::label::read_labels(files)
//! prompts      Ledger::read_submissions ──> files.submissions(): the submissions of every
//!                                           session, and the prompt files not read
//! charts       Ledger::{charts, chart, used_chart, open_chart, derive_chart, change_chart, use_chart,
//!                        import_chart} ──> app::charts (files, ids, clock, the chart
//!                                          adapter's id, the provided chart)
//!              Ledger::class_rules    ──> app::charts::rules_for: the chart the rules name
//!              Ledger::rules_template ──> infra::classes::template, for the chart used
//! classes      Ledger::classes ──> app::classes::classes(files, files, kinds, traits,
//!                                                        files, scope, rules)
//! ```
//!
//! Invariants: a ledger is one directory (REQ-34) and sends nothing anywhere
//! (REQ-35). A `&Ledger` can be shared between threads: facts ingested at once
//! are kept once each, because the file store lets exactly one writer create the
//! file of a key (see [`crate::infra::fact_store::files`]).
//!
//! # Errors
//!
//! [`open`] and [`open_reading`] return an [`OpenError`]: [`OpenError::Store`]
//! when the directory cannot be created or read, is not a ledger (a reading open
//! only: [`StoreError::NotALedger`]) or says it is of a later version of the
//! format ([`StoreError::NewerLedger`]), and [`OpenError::Adapter`] when the name or
//! version of an adapter is refused, or the provided chart cannot be read, each a defect of the build
//! (unit tests check them). [`Ledger::ingest`] returns an [`IngestError`],
//! [`Ledger::import_transcripts`] an [`ImportError`], [`Ledger::receive_events`]
//! a [`ReceiveError`], [`Ledger::hook`] a [`HookError`], [`Ledger::calls`] a
//! [`ReadError`], [`Ledger::links`] a [`ReadLinksError`], [`Ledger::correct`] a
//! [`CorrectError`], and [`Ledger::unreadable_count`] and
//! [`Ledger::read_submissions`] a [`StoreError`]; the module
//! docs of [`crate::app::ingest`], [`crate::app::import`],
//! [`crate::app::receive`], [`crate::app::hook`], [`crate::app::calls`],
//! [`crate::app::links`], [`crate::app::correction`], [`crate::app::ports`] and
//! [`crate::infra::claude_code`]
//! say what each means and how to fix it. [`Ledger::hook`] never fails for the
//! input it is given: an input that cannot be read is recorded as such and is no
//! error.

use std::io::Read;
use std::path::Path;

use crate::app::calls::{ReadCalls, ReadError, calls};
use crate::app::charts::{
    AskedChange, Changing, ChartError, ChartPorts, ChartRef, Charts, Imported, RulesChartError,
    asked_or_used, change, charts, choose, derive, import_chart, lineage, open_chart, rules_for,
    used, used_id,
};
use crate::app::classes::{ClassPorts, ReadClasses, ReadClassesError, classes};
use crate::app::correction::{CorrectError, CorrectPorts, correct};
use crate::app::hook::{HookError, HookOutcome, HookPorts, take_hook};
use crate::app::import::{ImportError, ImportReport, RecordStores, import};
use crate::app::ingest::{IngestError, IngestReport, ingest};
use crate::app::kept::KeepOutcome;
use crate::app::label::{LabelError, LabelPorts, ReadLabelsError, label, read_labels};
use crate::app::links::{ReadLinks, ReadLinksError, links};
use crate::app::ports::repository::CommitLookup;
use crate::app::ports::work::ProcessWork;
use crate::app::ports::{
    AdapterId, AdapterIdError, Scope, StoreError, SubmissionStore, UnreadableLog,
};
use crate::app::receive::{ReceiveError, ReceiveReport, receive};
use crate::app::work::{
    DeclareError, DeclarePorts, KnownCommits, Marked, MarkedByTool, PlaceAsked, PlaceError,
    PlaceOutcome, PlacePorts, ReadMarksError, ReadWorkError, ScopeAsked, ToolMarkPorts, ToolScope,
    WorkError, WorkFactPorts, WorkFacts, WorkPorts, declare, mark, mark_by_tool, place,
    read_declarations, read_marks, read_place_facts, scope_of,
};
use crate::domain::call::Calls;
use crate::domain::chart::{Chart, ChartId, ChartName};
use crate::domain::classify::{ClassRules, WrittenRules};
use crate::domain::ids::{SessionId, ToolCallId, WriterName};
use crate::domain::label::{KeptLabel, LabelText, Labels};
use crate::domain::link::correction::{KeptCorrection, Proposal};
use crate::domain::observation::Fact;
use crate::domain::place::PlaceFacts;
use crate::domain::placement::{WorkDeclaration, WorkDeclarations};
use crate::domain::prompt::Submissions;
use crate::domain::uncounted::{Damaged, UnreadableCounts};
use crate::domain::work::{VariableSeen, WorkAsked, WorkId, WorkLabel, WorkMarks, WorkScope};
use crate::infra::chart_file::{ChartFileError, provided};
use crate::infra::classes::template;
use crate::infra::claude_code::{
    ClaudeCodeKinds, ClaudeCodeTraits, TranscriptFiles, adapter_id, decode, events_adapter_id,
    hook_adapter_id, kind_reader, read_hook_from,
};
use crate::infra::clock::SystemClock;
use crate::infra::fact_store::files::FileLedger;
use crate::infra::git::GitRepositories;
use crate::infra::ids::UuidV7Ids;

/// A ledger kept in one directory, with the ids and the clock it needs.
#[derive(Debug)]
pub struct Ledger {
    files: FileLedger,
    ids: UuidV7Ids,
    clock: SystemClock,
    transcript_adapter: AdapterId,
    events_adapter: AdapterId,
    hook_adapter: AdapterId,
    correction_adapter: AdapterId,
    label_adapter: AdapterId,
    work_adapter: AdapterId,
    chart_adapter: AdapterId,
    provided: Chart,
    kinds: ClaudeCodeKinds,
    traits: ClaudeCodeTraits,
    git: GitRepositories,
    work_variable: GivenWork,
}

/// The variable of the agent's environment that names work, as the caller read
/// it: the core reads no environment.
#[derive(Debug, Clone, PartialEq, Eq)]
struct GivenWork(VariableSeen);

impl ProcessWork for GivenWork {
    fn work(&self) -> VariableSeen {
        self.0.clone()
    }
}

/// The name of the variable of the agent's environment that names the work its
/// prompts are in (ADR-106). The caller reads it; see [`Ledger::with_work_variable`].
pub const WORK_VARIABLE: &str = "TOKENPROBE_WORK";

/// The name of the variable in which the agent names its session for the
/// commands it runs. The caller reads it.
pub const SESSION_VARIABLE: &str = "CLAUDE_CODE_SESSION_ID";

/// Why a ledger could not be opened.
#[derive(Debug, thiserror::Error)]
pub enum OpenError {
    /// The directory could not be created.
    #[error(transparent)]
    Store(#[from] StoreError),
    /// The name or version of an adapter is refused. The adapters' names and
    /// versions are constants of this build, so this is a defect of the build
    /// and not of the directory.
    #[error(transparent)]
    Adapter(#[from] AdapterIdError),
    /// The chart tokenprobe provides is not a chart: a defect of the build, and
    /// not of the directory.
    #[error(transparent)]
    Provided(#[from] ChartFileError),
}

/// Opens the ledger in `dir` to write to it, creating the directory, its layout
/// and the marker `ledger.json` when they are missing (ADR-85).
///
/// Opening removes nothing: a temporary file an interrupted write left stays,
/// is never read and stops no write. A ledger of a later version of the format
/// is refused ([`StoreError::NewerLedger`]) before anything is made.
pub fn open(dir: &Path) -> Result<Ledger, OpenError> {
    with(FileLedger::open(dir)?)
}

/// Opens the ledger in `dir` to read it, and lays out nothing: no directory and
/// no marker, whatever `dir` is (ADR-85).
///
/// What a command that only reads opens with. A directory that is not a ledger
/// is refused ([`StoreError::NotALedger`]) and is as it was, and a ledger of a
/// later version of the format is refused ([`StoreError::NewerLedger`]). A
/// directory without `ledger.json` is not a ledger.
pub fn open_reading(dir: &Path) -> Result<Ledger, OpenError> {
    with(FileLedger::open_reading(dir)?)
}

/// The ledger over `files`, with the ids, the clock and the adapters wired.
fn with(files: FileLedger) -> Result<Ledger, OpenError> {
    Ok(Ledger {
        files,
        ids: UuidV7Ids,
        clock: SystemClock,
        transcript_adapter: adapter_id()?,
        events_adapter: events_adapter_id()?,
        hook_adapter: hook_adapter_id()?,
        correction_adapter: correction_adapter_id()?,
        label_adapter: label_adapter_id()?,
        work_adapter: work_adapter_id()?,
        chart_adapter: chart_adapter_id()?,
        provided: provided()?,
        kinds: kind_reader()?,
        traits: ClaudeCodeTraits,
        git: GitRepositories::new(),
        work_variable: GivenWork(VariableSeen::NotSet),
    })
}

impl Ledger {
    /// The same ledger, taking the repository of a hook through `git` instead of
    /// the opener it was given by [`open`]: another environment or another
    /// deadline.
    #[must_use]
    pub fn with_git(mut self, git: GitRepositories) -> Ledger {
        self.git = git;
        self
    }

    /// The same ledger, with what the variable [`WORK_VARIABLE`] of the caller's
    /// environment holds: `None` when it is not set. An empty text is not set; a
    /// text that is not an id leaves the stamps of the hook undecided.
    #[must_use]
    pub fn with_work_variable(mut self, value: Option<&str>) -> Ledger {
        self.work_variable = GivenWork(match value {
            None | Some("") => VariableSeen::NotSet,
            Some(text) => match WorkId::try_from(text) {
                Ok(work) => VariableSeen::Work(work),
                Err(_) => VariableSeen::NotAnId,
            },
        });
        self
    }

    /// Receives `facts`, read by `adapter`, and reports how many were new, the
    /// same as stored, or different from what is stored.
    pub fn ingest(
        &self,
        adapter: &AdapterId,
        facts: impl IntoIterator<Item = Fact>,
    ) -> Result<IngestReport, IngestError> {
        ingest(
            &self.files,
            &self.files,
            &self.ids,
            &self.clock,
            adapter,
            facts,
        )
    }

    /// Reads the session records at `path` (what the transcript adapter takes,
    /// see [`crate::infra::claude_code`]) and receives what they hold: the facts
    /// into the ledger, and a record of each line that could not be read.
    pub fn import_transcripts(&self, path: &Path) -> Result<ImportReport, ImportError> {
        import(
            &TranscriptFiles::new(path),
            &self.files,
            &self.files,
            &self.files,
            &RecordStores {
                tool_calls: &self.files,
                starts: &self.files,
                instructions: &self.files,
            },
            &self.ids,
            &self.clock,
            &self.transcript_adapter,
        )
    }

    /// Reads one request body of the provider's log export (see
    /// [`crate::infra::claude_code::decode`]) and receives what it holds: the
    /// facts into the ledger, and a record of each input that could not be read.
    pub fn receive_events(&self, body: &[u8]) -> Result<ReceiveReport, ReceiveError> {
        receive(
            decode(body),
            &self.files,
            &self.files,
            &self.files,
            &self.ids,
            &self.clock,
            &self.events_adapter,
        )
    }

    /// Reads one input of a hook (see [`crate::infra::claude_code::read_hook_from`])
    /// from `input`, to its end, and takes it in: keeps the mark before a call,
    /// keeps the sighting after it when it is worth keeping, keeps the submission
    /// of a prompt, and records an input that cannot be read. The repository the
    /// hook ran in is read with [`GitRepositories`], and the outcome says what was
    /// done and what could not be asked of the repository.
    pub fn hook(&self, input: &mut dyn Read) -> Result<HookOutcome, HookError> {
        take_hook(
            read_hook_from(input),
            &HookPorts {
                repositories: &self.git,
                marks: &self.files,
                tool_calls: &self.files,
                sightings: &self.files,
                submissions: &self.files,
                work: &self.files,
                worktrees: &self.git,
                process: &self.work_variable,
                unreadable: &self.files,
                clock: &self.clock,
                adapter: &self.hook_adapter,
            },
        )
    }

    /// How many unreadable inputs the ledger holds a record of, whatever their
    /// session.
    pub fn unreadable_count(&self) -> Result<u64, StoreError> {
        self.files.count().map(|counts| counts.total())
    }

    /// The unreadable inputs the ledger holds a record of, counted by the
    /// session each belonged to, and those of no session that could be told
    /// (ADR-84).
    pub fn unreadable_counts(&self) -> Result<UnreadableCounts, StoreError> {
        self.files.count()
    }

    /// The calls of `scope`, built from what the ledger holds, with what their
    /// kinds were read with.
    pub fn read_calls(&self, scope: &Scope) -> Result<ReadCalls, ReadError> {
        calls(&self.files, &self.files, &self.kinds, scope)
    }

    /// The calls of `scope`, built from what the ledger holds: what
    /// [`Ledger::read_calls`] returns, without what the kinds were read with.
    pub fn calls(&self, scope: &Scope) -> Result<Calls, ReadError> {
        self.read_calls(scope).map(ReadCalls::into_calls)
    }

    /// What `links` reports for `scope`: the links of every call and every
    /// sighting of the ledger, after every correction, kept to the session of
    /// `scope` when it is one.
    pub fn links(&self, scope: &Scope) -> Result<ReadLinks, ReadLinksError> {
        links(
            &self.files,
            &self.files,
            &self.kinds,
            &self.files,
            &self.files,
            scope,
        )
    }

    /// Records the correction `proposal` makes: that a run made a commit, or did
    /// not, as a fact that follows the last correction of the commit. Nothing is
    /// changed or removed; a correction the ledger does not accept writes
    /// nothing.
    pub fn correct(&self, proposal: Proposal) -> Result<KeepOutcome<KeptCorrection>, CorrectError> {
        correct(
            proposal,
            &CorrectPorts {
                store: &self.files,
                differing: &self.files,
                kinds: &self.kinds,
                sightings: &self.files,
                corrections: &self.files,
                clock: &self.clock,
                adapter: &self.correction_adapter,
            },
        )
    }

    /// Gives `session` the label `text`, after the last label of the session.
    /// Nothing is changed or removed; a label the ledger does not accept writes
    /// nothing.
    pub fn label(
        &self,
        session: SessionId,
        text: LabelText,
    ) -> Result<KeepOutcome<KeptLabel>, LabelError> {
        label(
            session,
            text,
            &LabelPorts {
                store: &self.files,
                differing: &self.files,
                kinds: &self.kinds,
                labels: &self.files,
                clock: &self.clock,
                adapter: &self.label_adapter,
            },
        )
    }

    /// Every label of the ledger, in one chain for each session, with the
    /// label files that could not be read.
    pub fn labels(&self) -> Result<(Labels, Damaged), ReadLabelsError> {
        read_labels(&self.files)
    }

    /// Every prompt submission the ledger holds, of every session, with the
    /// prompt files that could not be read (ADR-85). It reads the whole ledger: a
    /// file's name is a digest, so the session of a file that cannot be read
    /// cannot be told, and the range of a command narrows the submissions where
    /// the calls are. A ledger of format 1
    /// holds none.
    pub fn read_submissions(&self) -> Result<(Submissions, Damaged), StoreError> {
        let (kept, damaged) = self.files.submissions()?.into_parts();
        Ok((Submissions::new(kept), damaged))
    }

    /// Keeps the work mark `asked` makes in `scope`, after the scope's last
    /// mark, or says why it is not accepted (ADR-106). `made_in` is the session
    /// the variable [`SESSION_VARIABLE`] of the caller's environment names, if
    /// any.
    pub fn work_mark(
        &self,
        asked: WorkAsked,
        scope: ScopeAsked,
        made_in: Option<SessionId>,
    ) -> Result<Marked, WorkError> {
        mark(
            asked,
            scope,
            made_in,
            &WorkPorts {
                store: &self.files,
                declarations: &self.files,
                worktrees: &self.git,
                clock: &self.clock,
                adapter: &self.work_adapter,
            },
        )
    }

    /// Keeps the work mark `asked` makes for one of tokenprobe's tools, tied to
    /// the tool call `call` (ADR-112): the session, the run and the worktree
    /// are those the hook kept for the call, never the caller's environment or
    /// directory.
    pub fn work_mark_by_tool(
        &self,
        asked: WorkAsked,
        scope: ToolScope,
        call: ToolCallId,
    ) -> Result<MarkedByTool, WorkError> {
        mark_by_tool(
            asked,
            scope,
            call,
            &ToolMarkPorts {
                work: WorkPorts {
                    store: &self.files,
                    declarations: &self.files,
                    worktrees: &self.git,
                    clock: &self.clock,
                    adapter: &self.work_adapter,
                },
                tool_calls: &self.files,
            },
        )
    }

    /// Receives the work placements `asked` makes (ADR-110): one, or the
    /// lines of a batch, checked as a whole on the calls, the prompts (those
    /// a route reaches through the records of runs included) and the
    /// placements of the whole ledger, and written in order. A batch with a
    /// line refused writes nothing; the outcome says what each line came to.
    /// A line that names a commit is checked against `repository` when it is
    /// received (ADR-145); a send of prompts and calls alone never asks it.
    pub fn work_place(
        &self,
        asked: PlaceAsked,
        repository: &dyn CommitLookup,
    ) -> Result<PlaceOutcome, PlaceError> {
        let calls = self.calls(&Scope::All).map_err(PlaceError::Calls)?;
        place(
            asked,
            &calls,
            &PlacePorts {
                placements: &self.files,
                work: &self.files,
                submissions: &self.files,
                records: &self.files,
                instructions: &self.files,
                repository,
                clock: &self.clock,
                adapter: &self.work_adapter,
            },
        )
    }

    /// Keeps the declaration of `work` with `label`, once (ADR-110). `made_in`
    /// is the session the variable [`SESSION_VARIABLE`] of the caller's
    /// environment names, if any.
    pub fn work_declare(
        &self,
        work: WorkId,
        label: Option<WorkLabel>,
        made_in: Option<SessionId>,
    ) -> Result<KeepOutcome<WorkDeclaration>, DeclareError> {
        declare(
            work,
            label,
            made_in,
            &DeclarePorts {
                placements: &self.files,
                work: &self.files,
                clock: &self.clock,
                adapter: &self.work_adapter,
            },
        )
    }

    /// The scope `asked` names: a session as it is, a directory as its worktree.
    pub fn work_scope(&self, asked: ScopeAsked) -> Result<WorkScope, WorkError> {
        scope_of(asked, &self.git)
    }

    /// Every work mark the ledger holds, one chain for each scope, with the mark
    /// files that could not be read (ADR-85). A ledger of format 1 holds none.
    pub fn work_marks(&self) -> Result<(WorkMarks, Damaged), ReadMarksError> {
        read_marks(&self.files)
    }

    /// Every work declaration the ledger holds, with the declaration files that
    /// could not be read (ADR-85). A declaration that cannot be read is a work
    /// not declared (ADR-110). A ledger of format 1 holds none.
    pub fn work_declarations(&self) -> Result<(WorkDeclarations, Damaged), StoreError> {
        read_declarations(&self.files)
    }

    /// What each call's place on the axis of work is decided from: the prompt
    /// submissions, the prompt stamps, the records of tool calls, the starts of
    /// subagents' runs, the instructions their calls answer and the work
    /// placements, of every session, with the files of those kinds that could
    /// not be read (ADR-85). The work marks and the work declarations are not
    /// read. The calls of the whole ledger are read here, whatever range the
    /// caller places, so that a placement file that cannot be read breaks the
    /// chain of the call or the prompt it is filed under for every command
    /// alike, a prompt reached only through a route included
    /// ([`read_place_facts`]). It places no commit, so it names no commit
    /// ([`KnownCommits::none`], ADR-114): a commit's placement file that
    /// cannot be read breaks nothing here, and is counted in the damaged
    /// files of the place as on every path, so the count is the same for every
    /// command. A ledger of format 1 holds none of them: every call of a main
    /// run with a prompt id is then outside any work, its submission not seen,
    /// and every call of a subagent's run is outside, its run's start not
    /// seen.
    pub fn place_facts(&self) -> Result<PlaceFacts, ReadError> {
        let calls = self.calls(&Scope::All)?;
        Ok(read_place_facts(
            &calls,
            &self.files,
            &self.files,
            &self.files,
            &self.files,
            &self.files,
            &self.files,
            &KnownCommits::none(),
        )?)
    }

    /// What the ledger holds about work, read once: [`Ledger::place_facts`],
    /// the work marks of every session and the work declarations, with the
    /// files that could not be read (ADR-85), a placement file named by
    /// `commits` too, `commits` being those of the links that were read
    /// ([`ReadLinks::known_commits`], ADR-145). A ledger of format 1 holds none
    /// of them.
    pub fn work_facts_naming(&self, commits: &KnownCommits) -> Result<WorkFacts, ReadWorkError> {
        let calls = self.calls(&Scope::All).map_err(ReadWorkError::Calls)?;
        self.work_fact_ports().read(&calls, commits)
    }

    /// The stores what the ledger holds about work is read from.
    fn work_fact_ports(&self) -> WorkFactPorts<'_> {
        WorkFactPorts {
            submissions: &self.files,
            work: &self.files,
            records: &self.files,
            starts: &self.files,
            instructions: &self.files,
            placements: &self.files,
        }
    }

    /// The chart tokenprobe provides.
    pub fn provided_chart(&self) -> &Chart {
        &self.provided
    }

    /// Every chart the ledger has, the provided one first, with those that
    /// cannot be read.
    pub fn charts(&self) -> Result<Charts, ChartError> {
        charts(&self.chart_ports())
    }

    /// The chart `asked` names, or the one the ledger uses when it names none.
    pub fn chart(&self, asked: Option<&ChartRef>) -> Result<Chart, ChartError> {
        asked_or_used(&self.chart_ports(), asked)
    }

    /// The chart the ledger uses, by its id.
    pub fn used_chart(&self) -> Result<ChartId, ChartError> {
        used_id(&self.chart_ports())
    }

    /// Opens an empty chart named `name`.
    pub fn open_chart(&self, name: ChartName, writer: WriterName) -> Result<Chart, ChartError> {
        open_chart(&self.chart_ports(), name, writer)
    }

    /// Copies `source` into a chart named `name`, whose accounts have ids of
    /// their own.
    pub fn derive_chart(
        &self,
        source: &Chart,
        name: ChartName,
        writer: WriterName,
    ) -> Result<Chart, ChartError> {
        derive(&self.chart_ports(), source, name, writer)
    }

    /// Makes the changes `asked` one version of `chart`, all or none; with
    /// [`Changing::Try`] nothing is written.
    pub fn change_chart(
        &self,
        chart: &Chart,
        asked: Vec<AskedChange>,
        writer: WriterName,
        changing: Changing,
    ) -> Result<Chart, ChartError> {
        change(&self.chart_ports(), chart, asked, writer, changing)
    }

    /// Chooses `chart` as the one the ledger uses.
    pub fn use_chart(&self, chart: &Chart, writer: WriterName) -> Result<(), ChartError> {
        choose(&self.chart_ports(), chart, writer)
    }

    /// Takes `chart`, read from a file, into the ledger with its ids.
    pub fn import_chart(&self, chart: Chart) -> Result<Imported, ChartError> {
        import_chart(&self.chart_ports(), chart)
    }

    /// The rules `written`, read against the chart they name.
    pub fn class_rules(&self, written: WrittenRules) -> Result<ClassRules, RulesChartError> {
        rules_for(&self.chart_ports(), written)
    }

    /// The template named `name` for the chart the ledger uses; none when there
    /// is no template of that name.
    pub fn rules_template(&self, name: &str) -> Result<Option<RulesTemplate>, ChartError> {
        let ports = self.chart_ports();
        let lineage = lineage(&ports, used(&ports)?)?;
        Ok(
            template(name, self.provided.id(), &lineage).map(|text| RulesTemplate {
                text,
                cut: lineage.cut(),
            }),
        )
    }

    fn chart_ports(&self) -> ChartPorts<'_> {
        ChartPorts {
            charts: &self.files,
            ids: &self.ids,
            clock: &self.clock,
            adapter: &self.chart_adapter,
            provided: &self.provided,
        }
    }

    /// The calls of `scope` classified under `rules`, the account holding the
    /// calls it was made from, and what their kinds were read with (REQ-27).
    /// Nothing is written.
    pub fn classes(
        &self,
        scope: &Scope,
        rules: ClassRules,
    ) -> Result<ReadClasses, ReadClassesError> {
        classes(
            &ClassPorts {
                store: &self.files,
                differing: &self.files,
                kinds: &self.kinds,
                traits: &self.traits,
                labels: &self.files,
            },
            scope,
            rules,
        )
    }
}

/// The name of the command that makes a correction, which the ledger keeps with
/// each (ADR-38); its version is the core's.
const CORRECTION_ADAPTER_NAME: &str = "tokenprobe-correct";

/// The adapter a correction is kept as, from the package.
fn correction_adapter_id() -> Result<AdapterId, AdapterIdError> {
    AdapterId::new(CORRECTION_ADAPTER_NAME, env!("CARGO_PKG_VERSION"))
}

/// A template of rules made for the chart a ledger uses.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RulesTemplate {
    /// The text of the rules file.
    pub text: String,
    /// The chart that the one used, or one before it, was copied from and that
    /// the ledger does not have: the rows that give accounts of the provided
    /// chart could not be made.
    pub cut: Option<ChartId>,
}

/// The name of the commands that make and change charts, which the ledger keeps
/// with each version (ADR-38); its version is the core's.
const CHART_ADAPTER_NAME: &str = "tokenprobe-chart";

/// The adapter a version of a chart is kept as, from the package.
fn chart_adapter_id() -> Result<AdapterId, AdapterIdError> {
    AdapterId::new(CHART_ADAPTER_NAME, env!("CARGO_PKG_VERSION"))
}

/// The name of the command that gives a session a label, which the ledger keeps
/// with each (ADR-38); its version is the core's.
const LABEL_ADAPTER_NAME: &str = "tokenprobe-label";

/// The adapter a label is kept as, from the package.
fn label_adapter_id() -> Result<AdapterId, AdapterIdError> {
    AdapterId::new(LABEL_ADAPTER_NAME, env!("CARGO_PKG_VERSION"))
}

/// The name of the adapter a work mark is kept as: `tokenprobe work`, which
/// keeps it. Its version is the core's.
const WORK_ADAPTER_NAME: &str = "tokenprobe-work";

/// The adapter a work mark is kept as, from the package.
fn work_adapter_id() -> Result<AdapterId, AdapterIdError> {
    AdapterId::new(WORK_ADAPTER_NAME, env!("CARGO_PKG_VERSION"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_adapter_of_a_correction_is_named_and_versioned_from_the_package() {
        let adapter = correction_adapter_id().expect("valid");
        assert_eq!(adapter.name(), "tokenprobe-correct");
        assert_eq!(adapter.version(), env!("CARGO_PKG_VERSION"));
        let label = label_adapter_id().expect("valid");
        assert_eq!(label.name(), "tokenprobe-label");
        assert_eq!(label.version(), env!("CARGO_PKG_VERSION"));
    }
}
