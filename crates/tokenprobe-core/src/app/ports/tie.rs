//! The ports of the records that place a call on the axis of work through its
//! run: the records of tool calls, the starts of subagents' runs, and the
//! instructions the calls of a subagent's run answer.
//!
//! ```text
//! hook    ──put_tie──────────> ToolCallStore     the tie the hook keeps before a tool call
//!         ──put_work_tool_call> ToolCallStore    before a call of tokenprobe's tools: its
//!                                                 session, named by the call id alone
//! server  ──work_tool_call, tie_of ──> one record each, read by its name (ADR-112)
//! import  ──put_tool_use─────> ToolCallStore     the line of a tool call in a transcript
//!         ──put_run_start────> RunStartStore     the start of a subagent's run (metadata)
//!         ──put_instruction──> InstructionStore  the instruction a call answers
//! place   ──tool_call_records, run_starts, call_instructions ──> every record, by key,
//!                                                 with the keys disputed
//! ```
//!
//! Invariants:
//!
//! - A record is written once under the name of its key and never changed
//!   (ADR-38). A second record of the key equal to the first is
//!   [`PutOutcome::Exists`]; one that is not equal (by the value's own equality,
//!   whatever reader wrote it) is kept apart as a dispute of the key and is
//!   [`PutOutcome::Disputed`]: the first is not replaced (ADR-43).
//! - A read gives every record by its key and every key that has a dispute, so
//!   that a disputed key is read as [`Read::Disputed`](crate::domain::tie::Read)
//!   and no record of it is chosen. A file that cannot be read is beside them, as
//!   a damaged file (ADR-85).
//! - A ledger with none of these records gives empty values, never an error.
//!
//! # Errors
//!
//! The stores fail with [`StoreError`]; see [`super`].

use super::{AdapterId, Gathered, PutOutcome, StoreError};
use crate::domain::ids::ToolCallId;
use crate::domain::instruction::{CallInstruction, CallInstructions};
use crate::domain::link::sighting::CallKey;
use crate::domain::tie::{
    RunStart, RunStarts, ToolCallRecords, ToolCallTie, TranscriptToolUse, WorkToolCall,
};
use crate::domain::uncounted::DamagedFile;

/// The keeper of the records of tool calls: the hook's ties and the
/// transcripts' tool uses.
pub trait ToolCallStore {
    /// Keeps `tie` under the name of its session and tool call id.
    ///
    /// The first record of a kind of format 2 a ledger keeps raises the ledger's
    /// format before the file is made; when that cannot be done nothing is
    /// written.
    fn put_tie(
        &self,
        tie: &ToolCallTie,
        adapter: &AdapterId,
    ) -> Result<PutOutcome<ToolCallTie>, StoreError>;

    /// Keeps `used` under the name of its session, tool call id and the run of
    /// its file, as [`ToolCallStore::put_tie`] keeps a tie.
    fn put_tool_use(
        &self,
        used: &TranscriptToolUse,
        adapter: &AdapterId,
    ) -> Result<PutOutcome<TranscriptToolUse>, StoreError>;

    /// Every tie and tool use kept, by key, with the keys disputed, and the
    /// files that could not be read.
    fn tool_call_records(&self) -> Result<Gathered<ToolCallRecords>, StoreError>;

    /// The tie kept under `key`, read by its name alone (ADR-112): the server
    /// of tokenprobe's tools reads one tie and never walks them all.
    fn tie_of(&self, key: &CallKey) -> Result<Lookup<ToolCallTie>, StoreError>;

    /// Keeps `call`, the session a call of one of tokenprobe's tools was made
    /// in, under the name of the id of the call alone, as
    /// [`ToolCallStore::put_tie`] keeps a tie: written once, a second that
    /// differs kept apart as a dispute (ADR-112).
    fn put_work_tool_call(
        &self,
        call: &WorkToolCall,
        adapter: &AdapterId,
    ) -> Result<PutOutcome<WorkToolCall>, StoreError>;

    /// The work tool call kept under the id `call`, read by its name alone.
    fn work_tool_call(&self, call: &ToolCallId) -> Result<Lookup<WorkToolCall>, StoreError>;
}

/// One record read by its name: kept, disputed, not there, or a file that
/// cannot be read. "Not there" and "cannot be read" are two answers.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Lookup<T> {
    /// The record kept under the name, with no dispute.
    Kept(T),
    /// A second, different record was received for the name: none is chosen.
    Disputed,
    /// No record is kept under the name.
    NotSeen,
    /// The file under the name, or a dispute of it, cannot be read.
    Damaged(DamagedFile),
}

/// The keeper of the starts of subagents' runs.
pub trait RunStartStore {
    /// Keeps `start` under the name of its session and agent id, as
    /// [`ToolCallStore::put_tie`] keeps a tie.
    fn put_run_start(
        &self,
        start: &RunStart,
        adapter: &AdapterId,
    ) -> Result<PutOutcome<RunStart>, StoreError>;

    /// Every start kept, by session and agent id, with the keys disputed, and
    /// the files that could not be read.
    fn run_starts(&self) -> Result<Gathered<RunStarts>, StoreError>;
}

/// The keeper of the instructions the calls of subagents' runs answer.
pub trait InstructionStore {
    /// Keeps `given` under the name of its session, agent id and request id, as
    /// [`ToolCallStore::put_tie`] keeps a tie.
    fn put_instruction(
        &self,
        given: &CallInstruction,
        adapter: &AdapterId,
    ) -> Result<PutOutcome<CallInstruction>, StoreError>;

    /// Every instruction kept, by session, agent id and request id, with the
    /// keys disputed, and the files that could not be read.
    fn call_instructions(&self) -> Result<Gathered<CallInstructions>, StoreError>;
}
