//! What the readers hand over: the facts they read, and what they could not read or passed over.

use crate::reader::domain::instruction::CallInstruction;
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

/// An input that could not be read as a fact, as the ledger keeps it: what it
/// was and why it was refused, never its bytes (ADR-42).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UnreadableInput {
    digest: InputDigest,
    size: u64,
    reason: String,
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
        }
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
/// apart so that nothing is dropped unseen (ADR-84).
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
}

/// The records a [`TranscriptSource`] read beside the facts, which place the
/// calls of a subagent's run (ADR-109): the starts of runs, the lines of tool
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
}

impl TranscriptBatch {
    /// A batch of the facts read, the inputs that could not be read and the
    /// lines that were about no call, with nothing skipped and no records.
    pub fn new(facts: Vec<Fact>, unreadable: Vec<UnreadableInput>, ignored: IgnoredLines) -> Self {
        Self {
            facts,
            unreadable,
            ignored,
            skipped: Skipped::default(),
            records: TranscriptRecords::default(),
        }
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
/// counted here so that nothing is dropped unseen. Together with the facts and
/// the unreadable inputs of a batch, the counts account for every record the
/// batch was made from.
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
}

impl EventBatch {
    /// A batch of the facts read, the inputs that could not be read and the
    /// records that were about no call.
    pub fn new(facts: Vec<Fact>, unreadable: Vec<UnreadableInput>, ignored: IgnoredEvents) -> Self {
        Self {
            facts,
            unreadable,
            ignored,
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
}

/// Why a source could not be read.
#[derive(Debug, thiserror::Error)]
pub enum SourceError {
    /// The operating system refused a step.
    #[error("{context}")]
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
