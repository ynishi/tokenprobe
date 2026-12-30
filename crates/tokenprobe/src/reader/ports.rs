//! What the readers hand over: the facts they read, and what they could not read or passed over.

use std::path::PathBuf;

use crate::reader::domain::ids::{PromptId, RequestId, SessionId, ToolCallId};
use crate::reader::domain::instruction::CallInstruction;
use crate::reader::domain::made::MadeCommit;
use crate::reader::domain::observation::Fact;
use crate::reader::domain::tie::{RunStart, TranscriptToolUse};

/// The digest of the bytes of an input: their SHA-256, in lowercase
/// hexadecimal.
///
/// The record of an unreadable input is named by it (ADR-42). The
/// adapter that holds the bytes hashes them and hands over the bytes of the
/// hash ([`InputDigest::from_sha256`]).
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct InputDigest(String);

impl InputDigest {
    /// The digest of the bytes of a SHA-256 hash, written in lowercase
    /// hexadecimal. It cannot fail: any such bytes have a text.
    pub fn from_sha256(hash: &[u8; 32]) -> Self {
        Self(crate::reader::domain::hex::lower_hex(hash))
    }

    /// The digest as text.
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

/// Where in a file an input was.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Place {
    /// The file.
    pub path: PathBuf,
    /// The number of the line in the file.
    pub line: u64,
}

/// An input that could not be read as a fact: what it was and why it was
/// refused, never its bytes (ADR-42), and where it was when it was a line of a
/// file.
///
/// The ledger keeps no [`Place`]: a path names the user and the place of the
/// work.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UnreadableInput {
    digest: InputDigest,
    size: u64,
    reason: String,
    place: Option<Place>,
}

impl UnreadableInput {
    /// An input of `size` bytes with `digest`, refused for `reason`.
    ///
    /// `reason` says what was wrong with the input and never quotes it.
    pub fn new(digest: InputDigest, size: u64, reason: String) -> Self {
        Self {
            digest,
            size,
            reason,
            place: None,
        }
    }

    /// The same input, with where it was.
    #[must_use]
    pub fn at(mut self, place: Place) -> Self {
        self.place = Some(place);
        self
    }

    /// Where the input was; `None` when it was no line of a file.
    pub fn place(&self) -> Option<&Place> {
        self.place.as_ref()
    }

    /// The digest of the input's bytes.
    pub fn digest(&self) -> &InputDigest {
        &self.digest
    }

    /// The size of the input in bytes.
    pub fn size(&self) -> u64 {
        self.size
    }

    /// Why the input could not be read.
    pub fn reason(&self) -> &str {
        &self.reason
    }
}

/// What a source skipped, for it is not whole yet or is not there, and counted
/// apart so that nothing is dropped unseen (ADR-132).
///
/// None of it is an [`UnreadableInput`]: a later import reads what an
/// incomplete line will be, and a file that is gone has nothing to read.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Skipped {
    incomplete_lines: u64,
    files_gone: u64,
}

impl Skipped {
    /// Counts `incomplete_lines` and `files_gone`.
    pub fn new(incomplete_lines: u64, files_gone: u64) -> Self {
        Self {
            incomplete_lines,
            files_gone,
        }
    }

    /// Last pieces of a file with no line break after them: the source of the
    /// file is writing them still, and they are read whole by a later import.
    pub fn incomplete_lines(&self) -> u64 {
        self.incomplete_lines
    }

    /// Files that were listed and gone when they were read.
    pub fn files_gone(&self) -> u64 {
        self.files_gone
    }
}

/// How many lines a source read yielded no fact of their own, by why.
///
/// A line that is not about a call, or only repeats what an earlier line of the
/// same call said, is not unreadable: it was read and holds nothing more to
/// count. It is counted here so that nothing is dropped unseen. Together with
/// the facts and the unreadable inputs of a batch, the counts account for every
/// line the source read: `lines read = facts + other kinds + without call key +
/// error responses + repeated + unreadable inputs`.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct IgnoredLines {
    other_kinds: u64,
    without_call_key: u64,
    error_responses: u64,
    repeated: u64,
}

impl IgnoredLines {
    /// Counts `other_kinds`, `without_call_key`, `error_responses` and
    /// `repeated`.
    pub fn new(
        other_kinds: u64,
        without_call_key: u64,
        error_responses: u64,
        repeated: u64,
    ) -> Self {
        Self {
            other_kinds,
            without_call_key,
            error_responses,
            repeated,
        }
    }

    /// Response lines with no request id or no usage.
    pub fn without_call_key(&self) -> u64 {
        self.without_call_key
    }

    /// Lines the provider marks as the answer to a request that failed.
    pub fn error_responses(&self) -> u64 {
        self.error_responses
    }
}

/// The records a [`TranscriptSource`] read beside the facts, which place the
/// calls of a subagent's run (ADR-149): the starts of runs, the lines of tool
/// calls, and the instructions the calls of a subagent's run answer.
///
/// They are not facts of calls: they are kept by their own stores, written
/// once under their keys, and they count no line of their own (a line that
/// gives one is counted as the call line or the line of another kind it is).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct TranscriptRecords {
    run_starts: Vec<RunStart>,
    tool_uses: Vec<TranscriptToolUse>,
    instructions: Vec<CallInstruction>,
}

impl TranscriptRecords {
    /// The starts, the tool uses and the instructions read, each in the order
    /// read.
    pub fn new(
        run_starts: Vec<RunStart>,
        tool_uses: Vec<TranscriptToolUse>,
        instructions: Vec<CallInstruction>,
    ) -> Self {
        Self {
            run_starts,
            tool_uses,
            instructions,
        }
    }

    /// The starts of subagents' runs, from their transcripts' metadata.
    pub fn run_starts(&self) -> &[RunStart] {
        &self.run_starts
    }

    /// The lines of tool calls of the tools whose calls are tied.
    pub fn tool_uses(&self) -> &[TranscriptToolUse] {
        &self.tool_uses
    }

    /// The instructions the calls of subagents' runs answer.
    pub fn instructions(&self) -> &[CallInstruction] {
        &self.instructions
    }
}

/// Everything a [`TranscriptSource`] read.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TranscriptBatch {
    facts: Vec<Fact>,
    unreadable: Vec<UnreadableInput>,
    ignored: IgnoredLines,
    skipped: Skipped,
    records: TranscriptRecords,
    tool_calls: ToolCalls,
    unused: Unused,
    unopened: Vec<Unopened>,
}

impl TranscriptBatch {
    /// A batch of the facts read, the inputs that could not be read and the
    /// lines that were about no call, with nothing else.
    pub fn new(facts: Vec<Fact>, unreadable: Vec<UnreadableInput>, ignored: IgnoredLines) -> Self {
        Self {
            facts,
            unreadable,
            ignored,
            skipped: Skipped::default(),
            records: TranscriptRecords::default(),
            tool_calls: ToolCalls::default(),
            unused: Unused::default(),
            unopened: Vec::new(),
        }
    }

    /// The same batch, with what the lines say of tool calls, the values that
    /// could not be used and what could not be opened.
    #[must_use]
    pub fn with_rest(
        mut self,
        tool_calls: ToolCalls,
        unused: Unused,
        unopened: Vec<Unopened>,
    ) -> Self {
        self.tool_calls = tool_calls;
        self.unused = unused;
        self.unopened = unopened;
        self
    }

    /// What the lines say of tool calls.
    pub fn tool_calls(&self) -> &ToolCalls {
        &self.tool_calls
    }

    /// The values of the calls that could not be used.
    pub fn unused(&self) -> Unused {
        self.unused
    }

    /// The files and directories that could not be read.
    pub fn unopened(&self) -> &[Unopened] {
        &self.unopened
    }

    /// The lines that yielded no fact of their own.
    pub fn ignored(&self) -> IgnoredLines {
        self.ignored
    }

    /// The same batch, with the records read beside the facts.
    #[must_use]
    pub fn with_records(mut self, records: TranscriptRecords) -> Self {
        self.records = records;
        self
    }

    /// The records read beside the facts.
    pub fn records(&self) -> &TranscriptRecords {
        &self.records
    }

    /// The same batch, with what the source skipped.
    #[must_use]
    pub fn with_skipped(mut self, skipped: Skipped) -> Self {
        self.skipped = skipped;
        self
    }

    /// What the source skipped.
    pub fn skipped(&self) -> Skipped {
        self.skipped
    }

    /// The facts read, in the order they were read.
    pub fn facts(&self) -> &[Fact] {
        &self.facts
    }

    /// The inputs that could not be read, in the order they were met.
    pub fn unreadable(&self) -> &[UnreadableInput] {
        &self.unreadable
    }
}

/// How many records of a body of events yielded no fact of their own, by why.
///
/// A record that is not about a call, or is about one but carries nothing that
/// identifies it, is not unreadable: it was read and holds no fact. It is
/// counted here so that nothing is dropped unseen. Together with the facts, the
/// unreadable inputs, the tool calls asked and the tool results that tied
/// nothing of a batch, the counts account for every record the batch was made
/// from.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct IgnoredEvents {
    other_events: u64,
    without_call_key: u64,
}

impl IgnoredEvents {
    /// Counts `other_events` and `without_call_key`.
    pub fn new(other_events: u64, without_call_key: u64) -> Self {
        Self {
            other_events,
            without_call_key,
        }
    }

    /// Records of the kind that carries a call, without what identifies it.
    pub fn without_call_key(&self) -> u64 {
        self.without_call_key
    }
}

/// Everything an adapter made of what the provider's events sent in one
/// delivery.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EventBatch {
    facts: Vec<Fact>,
    unreadable: Vec<UnreadableInput>,
    ignored: IgnoredEvents,
    unused: Unused,
    asked: Vec<AskedToolCall>,
    untied: u64,
}

impl EventBatch {
    /// A batch of the facts read, the inputs that could not be read and the
    /// records that were about no call, with no value left unused and no tool
    /// result.
    pub fn new(facts: Vec<Fact>, unreadable: Vec<UnreadableInput>, ignored: IgnoredEvents) -> Self {
        Self {
            facts,
            unreadable,
            ignored,
            unused: Unused::default(),
            asked: Vec::new(),
            untied: 0,
        }
    }

    /// The facts read, in the order they were read.
    pub fn facts(&self) -> &[Fact] {
        &self.facts
    }

    /// The inputs that could not be read, in the order they were met.
    pub fn unreadable(&self) -> &[UnreadableInput] {
        &self.unreadable
    }

    /// The records that were about no call.
    pub fn ignored(&self) -> IgnoredEvents {
        self.ignored
    }

    /// The same batch, with the values of its calls that could not be used.
    #[must_use]
    pub fn with_unused(mut self, unused: Unused) -> Self {
        self.unused = unused;
        self
    }

    /// The values of the calls that could not be used.
    pub fn unused(&self) -> Unused {
        self.unused
    }

    /// The same batch, with the tool calls its tool results say were asked for,
    /// and how many of them tied nothing.
    #[must_use]
    pub fn with_asked(mut self, asked: Vec<AskedToolCall>, untied: u64) -> Self {
        self.asked = asked;
        self.untied = untied;
        self
    }

    /// Which call asked for which tool call, in the order of the tool results.
    pub fn asked(&self) -> &[AskedToolCall] {
        &self.asked
    }

    /// The tool results that did not name both a tool call and the call that
    /// asked for it.
    pub fn untied(&self) -> u64 {
        self.untied
    }
}

/// Values that were there and could not be used, by kind. What held one was
/// read all the same, without it: its tokens are kept.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Unused {
    /// The types of subagents, as their calls name them.
    pub agent_names: u64,
    /// The addressees of messages to subagents.
    pub addressees: u64,
    /// Reported costs.
    pub costs: u64,
    /// What calls were for, as their events state it.
    pub purposes: u64,
    /// The ways from calls to their prompts, one for each call: a member of a
    /// record that only leads to the prompt, or the prompt id of an event.
    pub ways: u64,
    /// Commits a record says a tool call made: the record names one in a form
    /// that cannot be used, or the tool call or the hash is none.
    pub commits: u64,
    /// Names of branches, worktrees and repositories that are no word, and members for them of
    /// another type.
    pub sites: u64,
    /// Names of skills that are no word, and members for them of another type: of a response, and
    /// of a tool call that loads one.
    pub skills: u64,
}

impl Unused {
    /// Adds the counts of `other`.
    pub fn add(&mut self, other: Unused) {
        self.agent_names = self.agent_names.saturating_add(other.agent_names);
        self.addressees = self.addressees.saturating_add(other.addressees);
        self.costs = self.costs.saturating_add(other.costs);
        self.purposes = self.purposes.saturating_add(other.purposes);
        self.ways = self.ways.saturating_add(other.ways);
        self.commits = self.commits.saturating_add(other.commits);
        self.sites = self.sites.saturating_add(other.sites);
        self.skills = self.skills.saturating_add(other.skills);
    }
}

/// A tool call a response asked for: its id, the request id of the response and
/// the name of the tool, when a session record gives one that is text. An event
/// gives none.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AskedToolCall {
    /// The id of the tool call.
    pub tool_call: ToolCallId,
    /// The request id of the response that asked for it.
    pub call: RequestId,
    /// The name of the tool.
    pub tool: Option<String>,
}

/// A line that a notice of a finished tool call wrote: the prompt it began, and
/// the tool calls its text names.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Notice {
    /// The session of the line.
    pub session: SessionId,
    /// The prompt the notice began.
    pub prompt: PromptId,
    /// The tool calls it is about.
    pub tool_calls: Vec<ToolCallId>,
}

/// That a record says a tool call made a commit.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MadeByToolCall {
    /// The id of the tool call.
    pub tool_call: ToolCallId,
    /// The commit.
    pub commit: MadeCommit,
}

/// Where a record says a call was made.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CallSite {
    /// The request id of the response.
    pub call: RequestId,
    /// The branch it names.
    pub branch: Option<String>,
    /// The name of the worktree, never the path to it.
    pub worktree: Option<String>,
    /// The name the user gave the repository.
    pub repo: Option<String>,
}

/// The skill a record says a call was made in.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CallSkill {
    /// The request id of the response.
    pub call: RequestId,
    /// The name of the skill.
    pub skill: String,
    /// The tool call that loaded it, when the record leads to one.
    pub loaded_by: Option<ToolCallId>,
}

/// That the input of a tool call names a place: a worktree, a repository, or a worktree of one.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WorkedByToolCall {
    /// The id of the tool call.
    pub tool_call: ToolCallId,
    /// The request id of the response that asked for it.
    pub call: RequestId,
    /// The place, never a path or a command.
    pub place: NamedPlace,
}

/// A place by its names.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub enum NamedPlace {
    /// A worktree.
    Worktree {
        /// Its name.
        name: String,
        /// The name the user gave the repository it is one of, when that is told.
        repo: Option<String>,
    },
    /// A repository, by the name the user gave it, and no worktree of it.
    Repo(String),
}

/// What the lines say of tool calls, of every tool, and of where they stand.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ToolCalls {
    /// The tool calls asked for, in the order of the lines.
    pub asked: Vec<AskedToolCall>,
    /// The commits tool calls made, in the order of the lines.
    pub made: Vec<MadeByToolCall>,
    /// The notices, in the order of the lines.
    pub notices: Vec<Notice>,
    /// Where the responses were received, in the order of the lines.
    pub sites: Vec<CallSite>,
    /// The skills the responses were received in.
    pub skills: Vec<CallSkill>,
    /// The places the inputs of tool calls name, in the order of the lines.
    pub worked: Vec<WorkedByToolCall>,
    /// The blocks of a response's content that are of a form not known, or a
    /// `tool_use` with no id that can be read. The other blocks of their line
    /// are read. A content that is no list of blocks and no text counts as one.
    pub blocks_passed_over: u64,
}

/// A file or a directory below the path that could not be read, and why.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Unopened {
    /// The file or the directory.
    pub path: PathBuf,
    /// Why the operating system refused.
    pub reason: String,
}

/// Why a source could not be read.
#[derive(Debug, thiserror::Error)]
pub enum SourceError {
    /// The operating system refused a step.
    #[error("{context}: {source}")]
    Io {
        /// Which step on which file failed.
        context: String,
        /// Why the operating system refused.
        #[source]
        source: std::io::Error,
    },
    /// The path given is not something the adapter reads.
    #[error("not a transcript: {reason}")]
    NotATranscript {
        /// What the path is instead.
        reason: String,
    },
}

/// The reader of a session record into facts: an adapter, the one place a
/// provider's format is known (ADR-4, REQ-37).
pub trait TranscriptSource {
    /// Reads everything the source holds.
    ///
    /// A line that cannot be read is an [`UnreadableInput`] in the batch, never
    /// an error and never dropped: the source fails only when it cannot be read
    /// at all.
    fn read(&self) -> Result<TranscriptBatch, SourceError>;
}
