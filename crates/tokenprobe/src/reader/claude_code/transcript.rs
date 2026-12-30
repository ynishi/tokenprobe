//! The session records of Claude Code as a [`TranscriptSource`].
//!
//! [`TranscriptFiles`] reads one `.jsonl` file, or every `.jsonl` file below a
//! directory, and turns each response into facts (ADR-4, ADR-5, ADR-21, ADR-40,
//! ADR-43, ADR-44, REQ-43, REQ-8). The members it reads and the attributes it
//! keeps are listed once, in [`super`].
//!
//! The same read gives what the lines say of the tool calls of every tool:
//! which response asked for which, which prompt a notice of a finished one
//! began, and which commit the result of one names (see `made`). A line says the
//! last whatever else of it can be used, and counts no line of its own. A
//! response says where it was received and the inputs of its tool calls what
//! these worked on (see `site`): of a directory and of an input the names of
//! worktrees and of the repositories the user named alone are kept. It says in
//! which skill it was received too, and the tool call that loaded the skill is
//! found up the chain of lines (see `SkillWays`).
//!
//! ```text
//! path ──> files, in sorted path order        a symlink is not followed;
//!            │                                `.DS_Store`, `._*`, `Thumbs.db` passed over
//!            │   a file gone when it is read ─────────────────────> files_gone
//!          one file: lines in file order
//!            │   a last piece with no line break after it ────────> incomplete_lines
//!            │       (left for the next import, which finds the whole line)
//!            │   each line ── not JSON, not an object, no `type` ──> unreadable input
//!            │            │
//!            │            ├─ every line: uuid, parentUuid, promptId, and its shape
//!            │            │  (type, subtype, isMeta, isCompactSummary,
//!            │            │  origin.kind, origin.from, the ids of tool_use and
//!            │            │  tool_result blocks, the skills they load; of a
//!            │            │  line that marks a compaction, the lines it
//!            │            │  names) ────────────────────────────> index of the file
//!            │            ├─ other type ───────────────────────────> other_kinds
//!            │            └─ assistant, the mark checked first
//!            │                 `isApiErrorMessage` not true or false ─> unreadable input
//!            │                 marked ─────────────────────────────> error_responses
//!            │                   (a count above 0 ─────────────────> unreadable input)
//!            │                 no requestId or no usage ───────────> without_call_key
//!            │                 a value that is not valid ──────────> unreadable input
//!            │                 the run cannot be told ─────────────> unreadable input
//!            │                 else ───────────────────────────────> a call line
//!            v
//!          call lines grouped by (message id, request id)
//!            │   prompt id: parentUuid chain through the index to the first promptId
//!            │               a member it needs that cannot be used ──> no prompt
//!            │   a line whose fact, but for its time, is one of the group's already:
//!            │                                                   ──> repeated
//!            │   any other line ─────────────────────────────────> begins a fact
//!            │   each line, repeated or not: its tool_use blocks of the tools
//!            │     that tie a subagent
//!            │     (id, tool, SendMessage's input.to) ──> a tool use, of the run
//!            │     of the file: the group's prompt (main) or instruction (agent)
//!            │   a subagent's file: the instruction the group answers ──────────>
//!            │     parentUuid chain from the group's first line, on past a
//!            │     compaction, to the first line of the copy, opening,
//!            │     coordinator, peer, or an end
//!            │     a member it needs that cannot be used ─> an end: not told
//!            │   either way ended by such a member ─────────> counted once for
//!            │     the group, as a way that could not be used; its facts are made
//!            v
//!          one Fact per line that begins one  ──> TranscriptBatch
//!          a subagent's meta file: toolUseId, parentAgentId ──> a run start
//!          run starts, tool uses, instructions ──> the batch's records
//! ```
//!
//! A tool call that runs on in the background ends with a notice, which begins
//! a prompt of its own. The record marks such a line by its origin; the tool
//! call it is about stands in its text as `<tool-use-id>`, as measured with
//! Claude Code. When that form changes, no link is made. Of a response's
//! `tool_use` blocks only the id, the name of the tool and the names of the
//! places its input names are kept; a block of a form not known is passed
//! over alone, and counted.
//!
//! The instruction a call of a subagent's run answers (ADR-149). Before any
//! walk, two sets of lines are decided by ids and shape, never by the order of
//! lines: the copy (the lines holding a `tool_use` whose id is the meta file's
//! `toolUseId`, and every line their parent links reach) and the openings (in a
//! file that holds a copy, the user lines holding a `tool_result` of that id; in
//! another, the user lines that are not a compact summary whose parent links
//! pass only `attachment` lines up to a line with no parent, none at all when
//! the user line has no parent (ADR-113): a line of another kind on the way, a
//! parent the file does not hold, or a loop, makes it no opening). The
//! walk follows `parentUuid` from the call's first line and stops at the first
//! line, the call's own included, that is, in this order (a compact summary
//! does not stop it):
//!
//! ```text
//! a line of the copy ────────────────────────────────> Copied
//! an opening, in a file with a line that may be one ──> NotReached(Unusable)
//!   (its own id cannot be used, or, in a file with no copy, its isCompactSummary)
//! an opening, the only one of the file ──────────────> Opening
//! an opening, one of more ───────────────────────────> OpeningNotUnique
//! user, isMeta, origin.kind coordinator ─────────────> MainRun(its promptId)
//! user, isMeta, origin.kind peer ────────────────────> OtherRun(origin.from)
//! any other origin.kind but task-notification ───────> NotReached(UnknownOrigin)
//!   (a kind not known, or coordinator or peer on a line that is not a meta user line)
//! no parent, not a line that marks a compaction ─────> NotReached(NoParent)
//! a parent not in the file, or one the walk came by ─> NotReached(ParentNotInFile)
//! a member the walk needs that cannot be used ───────> NotReached(Unusable)
//! ```
//!
//! A compaction is marked by a line of `type` `system` and `subtype`
//! `compact_boundary`. When it has no parent, the walk goes on from the line it
//! names as the last one before it, by the same rules (ADR-160):
//!
//! ```text
//! compactMetadata.preservedSegment.tailUuid, in the file ──> go on from it
//!   not there, or not in the file
//! logicalParentUuid, in the file ─────────────────────────> go on from it
//! neither ────────────────────────────────────────────────> NotReached(Compaction)
//! a line it names that the walk came by ──────────────────> NotReached(ParentNotInFile)
//! ```
//!
//! When the line that holds the starting `tool_use` has an id of its own that
//! cannot be used, the copy cannot be told from the run's own lines: no call of the
//! file is walked from, and each is `NotReached(Unusable)` and counted (ADR-161).
//!
//! A meta line of a task notification and one with no origin are passed over.
//! No instruction is made in the main run's file: its calls are placed by their
//! own prompt id.
//!
//! Where a run comes from (ADR-21): in a file that is not a subagent's, a line
//! with no agent id is the main run. A subagent's file is `agent-<id>.jsonl` in
//! a directory named `subagents`, with `agent-<id>.meta.json` beside it; there
//! the agent is the one the file is named for, every line must name that agent,
//! and the parent comes from the meta file: a parent agent id there names the
//! parent, none means the main run. The `agentType` the meta file gives, the
//! type the agent was started as, is kept with each of its facts as the
//! attribute `claude_code.agent_name`; a meta file without it gives the facts no such attribute, and no
//! fact of the main run has one. A line that does not fit (an agent id in a
//! file that is not a subagent's, no agent id or another one in a subagent's
//! file, no meta file, or one that cannot be read) cannot be placed, and is an
//! unreadable input that says why. An `agentType` that is not text gives the
//! facts no name, and is counted as a value that could not be used.
//!
//! Invariants:
//!
//! - Every line is accounted for exactly once:
//!   `lines read = lines that began a fact + repeated + other kinds + without
//!   call key + error responses + unreadable inputs`. The facts of a batch are
//!   the lines that began one, and the counts are those of [`IgnoredLines`].
//! - A last piece of a file with no line break after it is not a line yet: the
//!   provider is writing it still. It is not read, and is not an unreadable
//!   input; it is counted apart ([`Skipped::incomplete_lines`]), and the import
//!   after the one that skipped it, which finds its line break, reads it whole
//!   (ADR-132). A file that is gone when it is read, after it was listed, is
//!   skipped and counted apart too ([`Skipped::files_gone`]): it is no error.
//!   A file or a directory below the path that cannot be read is named with the
//!   reason in the batch, and the rest is read.
//! - One fact for each response and each distinct fact in it. One response is
//!   written as several lines that repeat one usage, and a line whose fact is
//!   one the response already has, apart from its time, is a repeat and yields
//!   nothing, so a response is counted once however many lines it took (REQ-2,
//!   ADR-5). Files are not joined: a response in two files is two groups.
//! - The adapter chooses nothing. A line of a response that differs from the
//!   first in anything but the time (the counts, the split, the session, the
//!   model, the run, the attributes) gives a fact of its own, in order of first
//!   appearance, and the import decides what to keep of them (ADR-40).
//! - Nothing about content is kept: the structures that read a line name only the
//!   members used, no member that holds content, a path or an account is read
//!   into a value that outlives the line, and the reason of an unreadable input
//!   states what was wrong with the line, never what it said. Of the blocks of a
//!   line only kinds, ids, the name of a tool and the addressee of a message are
//!   read; of a meta line only the kind and the sender of its origin.
//! - The records of a batch (run starts, tool uses, instructions) count no line:
//!   a line that gives one is counted as what it is beside them.
//! - A member that serves only to find the prompt a call served, or the
//!   instruction it answers, costs the call nothing but that when it cannot be
//!   used (ADR-161): the call is read with its tokens. Such members are `uuid`,
//!   `parentUuid`, a `promptId` that is not text or not an id, `isMeta`,
//!   `isCompactSummary`, `origin`, `origin.kind`, the `origin.from` of a peer
//!   line, and at a compaction `compactMetadata.preservedSegment.tailUuid` and,
//!   when that leads to no line, `logicalParentUuid`. A walk ends at one and goes
//!   no further: the chain of ADR-44 then gives no prompt id, and the walk to an
//!   instruction is `NotReached(Unusable)`. A response line's own `uuid` is not
//!   needed by its own walk, which goes from its parent. A response for which
//!   either walk ended so is counted once, as a way that could not be used.
//! - A `tool_use` block of a tool that ties a subagent whose `id` is not an id
//!   makes its line unreadable; a meta file whose `toolUseId` is not an id makes
//!   every line of its record unreadable. A message's `input.to` that is not an
//!   id costs the addressee alone: the line is read, and the addressee counted
//!   as a value that could not be used.
//! - On a line that yields a fact, a value that is there and is not valid is
//!   never dropped quietly: of the members a call cannot be counted without, a
//!   member of another JSON type, an id the domain refuses, a time that is not a
//!   time, a count that is not a whole number of zero or more, an attribute
//!   member of another type, make an unreadable input that names the member; a
//!   member of the way to a prompt is counted as above. Absent means only that
//!   the member is not there, that the chain of `parentUuid` ends, or loops,
//!   before it reaches a prompt id, or that the way could not be used (REQ-4). A
//!   line without a call key and an error response yield no fact: beside what
//!   every line is read for, only the mark and the counts of an error response
//!   are checked.
//! - The chain of lines is never followed through a member of an unexpected
//!   form. A line, of whatever kind, whose `uuid` or `parentUuid` is there and is
//!   not text (or null, for the parent), or is blank, makes the file's links
//!   unreadable: a chain
//!   that reaches it by its parent, or that ends on a parent the file does not
//!   hold in such a file, cannot be used. "Not reached" is only: the parent is
//!   null or not there, the parent is in no line of a file whose links can all be
//!   read, or the chain loops; at a compaction, the lines it names count as the
//!   parent does. A file in a `subagents` directory named `agent-<x>.jsonl`
//!   is a subagent's file even when `<x>` is not an id the ledger accepts; no
//!   line of it can be placed.
//! - A member that is an object is read from a JSON object only, never by
//!   position from an array.
//! - The time of a line is read to the nanosecond and never rounded, by
//!   [`crate::reader::rfc3339::parse_time`], which is the one place a time text is
//!   read.
//!
//! # Errors
//!
//! See [`super`]: only a file that cannot be read (a file that is gone is not
//! one: it is counted apart), or a path that is not a transcript, fails the
//! read. Everything wrong inside a line is an unreadable input in the batch.

use std::collections::hash_map::Entry;
use std::collections::{BTreeSet, HashMap, HashSet};
use std::fmt;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use serde::de::{self, IgnoredAny, SeqAccess, Visitor};
use serde::{Deserialize, Deserializer};
use serde_json::value::RawValue;

use super::made::{Said, ToolResult, made_by};
use super::shape::{Member, kept, member_of, opens_an_object, unbuffered, unreadable_of};
use super::site::{PlaceInput, branch_of, repo_of, unusable, worktree_of};

use crate::reader::object::Obj;
use crate::reader::repos::Repos;
use crate::reader::rfc3339::parse_time;
use crate::reader::system_files::is_system_file;

use super::tied::{Tied, tied};
use crate::reader::domain::attributes::{AttributeName, AttributeValue, Attributes};
use crate::reader::domain::ids::{
    AgentId, IdError, MessageId, ModelId, PromptId, RequestId, SessionId, ToolCallId, of_a_way,
};
use crate::reader::domain::instruction::{Answers, CallInstruction, WalkEnd};
use crate::reader::domain::measured::{AbsentReason, Measured};
use crate::reader::domain::observation::{Fact, ObservationKey, Parent, RunRef};
use crate::reader::domain::tie::{
    Addressee, CallKey, CarriedPrompt, RunStart, StartedBy, ToolUseRun, TranscriptToolUse, UsedTool,
};
use crate::reader::domain::time::Timestamp;
use crate::reader::domain::tokens::{CacheWriteSplit, TokenCounts};
use crate::reader::ports::{
    AskedToolCall, CallSite, CallSkill, IgnoredLines, Notice, Place, Skipped, SourceError,
    ToolCalls, TranscriptBatch, TranscriptRecords, TranscriptSource, Unopened, UnreadableInput,
    Unused, WorkedByToolCall,
};

/// The session records below a path, as a source of facts.
#[derive(Debug, Clone)]
pub struct TranscriptFiles {
    path: PathBuf,
    repos: Repos,
}

impl TranscriptFiles {
    /// A source over `path`: one `.jsonl` file, or a directory searched
    /// recursively for them. Nothing is read until [`TranscriptSource::read`].
    pub fn new(path: &Path) -> TranscriptFiles {
        TranscriptFiles {
            path: path.to_path_buf(),
            repos: Repos::default(),
        }
    }

    /// The same source, which tells the repositories of the calls by these directories.
    #[must_use]
    pub fn naming(mut self, repos: Repos) -> TranscriptFiles {
        self.repos = repos;
        self
    }
}

impl TranscriptSource for TranscriptFiles {
    fn read(&self) -> Result<TranscriptBatch, SourceError> {
        let mut found = Found::default();
        for file in transcript_files(&self.path, &mut found.unopened)? {
            match read_file(&file, &self.repos, &mut found) {
                Ok(()) => {}
                // The path given itself: there is nothing else to read.
                Err(error) if file == self.path => {
                    return Err(io_error("reading a transcript file", &file, error));
                }
                Err(error) => found.unopened.push(unopened(&file, &error)),
            }
        }
        Ok(TranscriptBatch::new(
            found.facts,
            found.unreadable,
            IgnoredLines::new(
                found.other_kinds,
                found.without_call_key,
                found.error_responses,
                found.repeated,
            ),
        )
        .with_skipped(Skipped::new(found.incomplete_lines, found.files_gone))
        .with_records(TranscriptRecords::new(
            found.run_starts,
            found.tool_uses,
            found.instructions,
        ))
        .with_rest(found.tool_calls, found.unused, found.unopened))
    }
}

/// What the files read so far gave.
#[derive(Default)]
struct Found {
    facts: Vec<Fact>,
    unreadable: Vec<UnreadableInput>,
    other_kinds: u64,
    without_call_key: u64,
    error_responses: u64,
    repeated: u64,
    /// Last pieces of files with no line break after them, left for a later read.
    incomplete_lines: u64,
    /// Files that were listed and gone when they were read.
    files_gone: u64,
    /// The starts of the subagents' runs, from their meta files.
    run_starts: Vec<RunStart>,
    /// The lines of tool calls of the tools whose calls are tied.
    tool_uses: Vec<TranscriptToolUse>,
    /// The instructions the calls of the subagents' runs answer.
    instructions: Vec<CallInstruction>,
    /// What the lines say of tool calls, of every tool.
    tool_calls: ToolCalls,
    /// The values that could not be used.
    unused: Unused,
    /// The files and directories that could not be read.
    unopened: Vec<Unopened>,
}

// ---- which files ----------------------------------------------------------

fn io_error(what: &str, path: &Path, source: io::Error) -> SourceError {
    SourceError::Io {
        context: format!("{what} ({})", path.display()),
        source,
    }
}

fn is_jsonl(path: &Path) -> bool {
    path.extension()
        .is_some_and(|extension| extension == "jsonl")
}

fn unopened(path: &Path, error: &io::Error) -> Unopened {
    Unopened {
        path: path.to_path_buf(),
        reason: error.to_string(),
    }
}

/// The files `path` names, in sorted path order. A directory below it that
/// cannot be listed is added to `failed` and passed over.
fn transcript_files(path: &Path, failed: &mut Vec<Unopened>) -> Result<Vec<PathBuf>, SourceError> {
    let metadata = match fs::metadata(path) {
        Ok(metadata) => metadata,
        Err(error) if error.kind() == io::ErrorKind::NotFound => {
            return Err(SourceError::NotATranscript {
                reason: "the path does not exist".to_owned(),
            });
        }
        Err(error) => return Err(io_error("reading the attributes of the path", path, error)),
    };
    if metadata.is_file() {
        if is_jsonl(path) {
            return Ok(vec![path.to_path_buf()]);
        }
        return Err(SourceError::NotATranscript {
            reason: "the path is a file whose name does not end in .jsonl".to_owned(),
        });
    }
    if metadata.is_dir() {
        let mut found = Vec::new();
        collect_files(path, &mut found, failed)
            .map_err(|error| io_error("listing a directory of transcripts", path, error))?;
        found.sort();
        return Ok(found);
    }
    Err(SourceError::NotATranscript {
        reason: "the path is neither a file nor a directory".to_owned(),
    })
}

/// Adds the `.jsonl` files below `dir`. A symlink is neither a file nor a
/// directory here, so it is not followed; other files are not transcripts, and
/// neither are the files a file manager leaves (`._session.jsonl` among them).
fn collect_files(
    dir: &Path,
    found: &mut Vec<PathBuf>,
    failed: &mut Vec<Unopened>,
) -> io::Result<()> {
    for entry in fs::read_dir(dir)? {
        let entry = entry?;
        if entry.file_name().to_str().is_some_and(is_system_file) {
            continue;
        }
        let path = entry.path();
        let file_type = match entry.file_type() {
            Ok(file_type) => file_type,
            Err(error) => {
                failed.push(unopened(&path, &error));
                continue;
            }
        };
        if file_type.is_dir() {
            if let Err(error) = collect_files(&path, found, failed) {
                failed.push(unopened(&path, &error));
            }
        } else if file_type.is_file() && is_jsonl(&path) {
            found.push(path);
        }
    }
    Ok(())
}

/// What every line is read for: its place in the chain of lines, and the shape
/// that tells, in a subagent's file, the instruction a call answers (ADR-149).
#[derive(Deserialize, Default)]
#[serde(default, rename_all = "camelCase")]
struct Head {
    #[serde(rename = "type")]
    kind: Member<String>,
    uuid: Member<String>,
    parent_uuid: Member<String>,
    prompt_id: Member<String>,
    is_meta: Member<bool>,
    is_compact_summary: Member<bool>,
    subtype: Member<String>,
    logical_parent_uuid: Member<String>,
    compact_metadata: Member<Obj<CompactMetadata>>,
    origin: Member<Obj<Origin>>,
    message: Member<Obj<Blocks>>,
}

/// What a line that marks a compaction says was kept of what was before it.
#[derive(Deserialize, Default)]
#[serde(default, rename_all = "camelCase")]
struct CompactMetadata {
    preserved_segment: Member<Obj<PreservedSegment>>,
}

/// Of the kept lines, the last one only.
#[derive(Deserialize, Default)]
#[serde(default, rename_all = "camelCase")]
struct PreservedSegment {
    tail_uuid: Member<String>,
}

/// Where a meta line came from: its kind, and the run that sent it.
#[derive(Deserialize, Default)]
#[serde(default)]
struct Origin {
    kind: Member<String>,
    from: Member<String>,
}

/// The blocks of a line's `message.content`, when it is a list; a text is no
/// block.
#[derive(Deserialize, Default)]
#[serde(default)]
struct Blocks {
    content: Member<Vec<Member<Obj<Block>>>>,
}

/// What a block of `message.content` is read for when its call is read: its kind,
/// the id of a `tool_use` and its tool's name, the id a `tool_result` answers,
/// of a message's input the addressee, and of the input that loads a skill its
/// name. No text, no other member of an input: the members that say a place are
/// read with the tool calls of every tool (`ToolBlock`).
#[derive(Deserialize, Default)]
#[serde(default)]
struct Block {
    #[serde(rename = "type")]
    kind: Member<String>,
    id: Member<String>,
    name: Member<String>,
    tool_use_id: Member<String>,
    input: Member<Obj<BlockInput>>,
}

/// Of the input of a tool call, what ties a subagent, the addressee of a message,
/// and the name of a skill to load.
#[derive(Deserialize, Default)]
#[serde(default)]
struct BlockInput {
    to: Member<String>,
    skill: Member<String>,
}

/// What a line is read for to tell the session of its file: its `sessionId`
/// and nothing else.
#[derive(Deserialize, Default)]
#[serde(default, rename_all = "camelCase")]
struct SessionOf {
    session_id: Member<String>,
}

/// The session a line names, when it names one the ledger accepts. A line that
/// is not JSON, names none, or names one that is not valid says none.
fn session_of(line: &[u8]) -> Option<SessionId> {
    if !opens_an_object(line) {
        return None;
    }
    match serde_json::from_slice::<SessionOf>(line).ok()?.session_id {
        Member::Is(text) => SessionId::try_from(text.as_str()).ok(),
        Member::Missing | Member::Wrong => None,
    }
}

/// What an assistant line is read for, besides its [`Head`].
#[derive(Deserialize, Default)]
#[serde(default, rename_all = "camelCase")]
struct AssistantLine {
    timestamp: Member<String>,
    session_id: Member<String>,
    agent_id: Member<String>,
    request_id: Member<String>,
    version: Member<String>,
    requested_model: Member<String>,
    effort: Member<String>,
    attribution_skill: Member<String>,
    is_sidechain: Member<bool>,
    is_api_error_message: Member<bool>,
    message: Option<Obj<Message>>,
}

#[derive(Deserialize, Default)]
#[serde(default)]
struct Message {
    id: Member<String>,
    model: Member<String>,
    stop_reason: Member<String>,
    usage: Option<Obj<Usage>>,
    content: Member<Vec<Member<Obj<Block>>>>,
}

#[derive(Deserialize, Default)]
#[serde(default)]
struct Usage {
    input_tokens: Member<u64>,
    output_tokens: Member<u64>,
    cache_read_input_tokens: Member<u64>,
    cache_creation_input_tokens: Member<u64>,
    cache_creation: Member<Obj<CacheCreation>>,
    service_tier: Member<String>,
    speed: Member<String>,
    inference_geo: Member<String>,
    output_tokens_details: Member<Obj<OutputDetails>>,
    server_tool_use: Member<Obj<ServerToolUse>>,
}

#[derive(Deserialize, Default)]
#[serde(default)]
struct CacheCreation {
    ephemeral_5m_input_tokens: Member<u64>,
    ephemeral_1h_input_tokens: Member<u64>,
}

#[derive(Deserialize, Default)]
#[serde(default)]
struct OutputDetails {
    thinking_tokens: Member<i64>,
}

#[derive(Deserialize, Default)]
#[serde(default)]
struct ServerToolUse {
    web_search_requests: Member<i64>,
    web_fetch_requests: Member<i64>,
}

/// What the meta file of a subagent is read for.
#[derive(Deserialize, Default)]
#[serde(default, rename_all = "camelCase")]
struct Meta {
    parent_agent_id: Member<String>,
    agent_type: Member<String>,
    tool_use_id: Member<String>,
}

/// What a subagent's meta file says: the parent agent, none for the main run,
/// the type the agent was started as, when it says one, and the tool call that
/// started the run (REQ-9).
struct MetaRead {
    parent: Option<AgentId>,
    agent_type: Option<String>,
    /// The meta file gives a type that is not text.
    agent_type_unusable: bool,
    started_by: StartedBy,
}

/// Reads one line's [`Head`], saying why it cannot when it cannot. The reason
/// states what is wrong, never what the line holds.
fn read_head(line: &[u8]) -> Result<Head, String> {
    if line.iter().all(u8::is_ascii_whitespace) {
        return Err("the line is empty".to_owned());
    }
    if !opens_an_object(line) {
        return match serde_json::from_slice::<IgnoredAny>(line) {
            Ok(_) => Err("the line is JSON but not an object".to_owned()),
            Err(error) => Err(not_json(&error)),
        };
    }
    serde_json::from_slice::<Head>(line).map_err(|error| {
        if error.is_data() {
            "a member of the line cannot be read".to_owned()
        } else {
            not_json(&error)
        }
    })
}

/// The reason for a line that is not JSON: where it stops being JSON, and no
/// word of what it says.
fn not_json(error: &serde_json::Error) -> String {
    format!(
        "the line is not valid JSON (it stops being so at column {})",
        error.column()
    )
}

// ---- values, checked ----------------------------------------------------

fn id_of<T>(member: &Member<String>, name: &str) -> Result<T, String>
where
    T: for<'a> TryFrom<&'a str, Error = IdError>,
{
    match member {
        Member::Is(text) => T::try_from(text.as_str())
            .map_err(|error| format!("`{name}` is not an id the ledger accepts: {error}")),
        Member::Missing => Err(format!("`{name}` is missing")),
        Member::Wrong => Err(format!("`{name}` is not text")),
    }
}

fn optional_id_of<T>(member: &Member<String>, name: &str) -> Result<Option<T>, String>
where
    T: for<'a> TryFrom<&'a str, Error = IdError>,
{
    match member {
        Member::Missing => Ok(None),
        _ => id_of(member, name).map(Some),
    }
}

/// A count that may be missing; one that is there and is not a whole number of
/// zero or more is an error that names it.
fn optional_count_of(member: &Member<u64>, name: &str) -> Result<Option<u64>, String> {
    match member {
        Member::Is(count) => Ok(Some(*count)),
        Member::Missing => Ok(None),
        Member::Wrong => Err(format!("`{name}` is not a whole number of zero or more")),
    }
}

fn count_of(member: &Member<u64>, name: &str) -> Result<u64, String> {
    optional_count_of(member, name)?.ok_or_else(|| format!("`{name}` is missing"))
}

/// The first count of the usage of a line marked as an API error that is above
/// zero, by its name. A count that is missing states nothing; one that is not a
/// whole number of zero or more is an error whichever comes first.
fn first_count_above_zero(usage: &Usage) -> Result<Option<&'static str>, String> {
    let mut counts = vec![
        (&usage.input_tokens, "message.usage.input_tokens"),
        (&usage.output_tokens, "message.usage.output_tokens"),
        (
            &usage.cache_read_input_tokens,
            "message.usage.cache_read_input_tokens",
        ),
        (
            &usage.cache_creation_input_tokens,
            "message.usage.cache_creation_input_tokens",
        ),
    ];
    if let Some(creation) = object_of(&usage.cache_creation, "message.usage.cache_creation")? {
        counts.push((
            &creation.ephemeral_5m_input_tokens,
            "message.usage.cache_creation.ephemeral_5m_input_tokens",
        ));
        counts.push((
            &creation.ephemeral_1h_input_tokens,
            "message.usage.cache_creation.ephemeral_1h_input_tokens",
        ));
    }
    let mut first = None;
    for (member, name) in counts {
        if optional_count_of(member, name)?.is_some_and(|count| count > 0) {
            first = first.or(Some(name));
        }
    }
    Ok(first)
}

/// The object a member holds, if it is there; a member of another type is an
/// error that names it.
fn object_of<'a, T>(member: &'a Member<Obj<T>>, name: &str) -> Result<Option<&'a T>, String> {
    match member {
        Member::Is(object) => Ok(Some(&object.0)),
        Member::Missing => Ok(None),
        Member::Wrong => Err(format!("`{name}` is not an object")),
    }
}

fn attribute_name(name: &str) -> Result<AttributeName, String> {
    AttributeName::try_from(name).map_err(|error| format!("an attribute name is refused: {error}"))
}

/// The attributes of a fact, collected by name and type. A member that is not
/// there is not kept; one that is there with another type is an error that names
/// the member.
#[derive(Default)]
struct Pairs(Vec<(AttributeName, AttributeValue)>);

impl Pairs {
    fn text(&mut self, name: &str, member: &str, value: &Member<String>) -> Result<(), String> {
        match value {
            Member::Is(text) => self
                .0
                .push((attribute_name(name)?, AttributeValue::Text(text.clone()))),
            Member::Missing => {}
            Member::Wrong => return Err(format!("`{member}` is not text")),
        }
        Ok(())
    }

    fn integer(&mut self, name: &str, member: &str, value: &Member<i64>) -> Result<(), String> {
        match value {
            Member::Is(number) => self
                .0
                .push((attribute_name(name)?, AttributeValue::Integer(*number))),
            Member::Missing => {}
            Member::Wrong => return Err(format!("`{member}` is not a whole number")),
        }
        Ok(())
    }

    fn flag(&mut self, name: &str, member: &str, value: &Member<bool>) -> Result<(), String> {
        match value {
            Member::Is(flag) => self
                .0
                .push((attribute_name(name)?, AttributeValue::Boolean(*flag))),
            Member::Missing => {}
            Member::Wrong => return Err(format!("`{member}` is not true or false")),
        }
        Ok(())
    }
}

fn attributes_of(
    line: &AssistantLine,
    message: &Message,
    usage: &Usage,
    agent_type: Option<&str>,
) -> Result<Attributes, String> {
    // A type that cannot be used is counted where the fact is made.
    let mut pairs = Pairs::default();
    if let Some(name) = agent_type {
        pairs.text(kept::AGENT_NAME, "agentType", &Member::Is(name.to_owned()))?;
    }
    pairs.text(kept::VERSION, "version", &line.version)?;
    pairs.text(
        kept::REQUESTED_MODEL,
        "requestedModel",
        &line.requested_model,
    )?;
    pairs.text(kept::EFFORT, "effort", &line.effort)?;
    pairs.text(
        kept::STOP_REASON,
        "message.stop_reason",
        &message.stop_reason,
    )?;
    pairs.text(
        kept::SERVICE_TIER,
        "message.usage.service_tier",
        &usage.service_tier,
    )?;
    pairs.text(kept::SPEED, "message.usage.speed", &usage.speed)?;
    pairs.text(
        kept::INFERENCE_GEO,
        "message.usage.inference_geo",
        &usage.inference_geo,
    )?;
    if let Some(details) = object_of(
        &usage.output_tokens_details,
        "message.usage.output_tokens_details",
    )? {
        pairs.integer(
            kept::THINKING_TOKENS,
            "message.usage.output_tokens_details.thinking_tokens",
            &details.thinking_tokens,
        )?;
    }
    if let Some(tools) = object_of(&usage.server_tool_use, "message.usage.server_tool_use")? {
        pairs.integer(
            kept::WEB_SEARCH_REQUESTS,
            "message.usage.server_tool_use.web_search_requests",
            &tools.web_search_requests,
        )?;
        pairs.integer(
            kept::WEB_FETCH_REQUESTS,
            "message.usage.server_tool_use.web_fetch_requests",
            &tools.web_fetch_requests,
        )?;
    }
    pairs.flag(kept::SIDECHAIN, "isSidechain", &line.is_sidechain)?;
    Attributes::new(pairs.0).map_err(|error| format!("the attributes are refused: {error}"))
}

// ---- the run of a line --------------------------------------------------

/// The agent a subagent's record is of, and where its meta file is.
struct Subagent {
    /// The agent the file is named for; none when the name holds an id the
    /// ledger refuses, and then no line of the file can be placed.
    agent: Option<AgentId>,
    meta_path: PathBuf,
}

/// Where the run of a line is told: for a subagent's record, the agent the file
/// is named for and the parent in the meta file beside it, read once.
struct Placement {
    subagent: Option<Subagent>,
    meta: Option<Result<MetaRead, String>>,
}

impl Placement {
    fn of(file: &Path) -> Placement {
        Placement {
            subagent: subagent_of(file),
            meta: None,
        }
    }

    /// The type the meta file says the agent was started as, once a line of
    /// the subagent's record was placed; none in a file that is not one.
    fn agent_type(&self) -> Option<&str> {
        match &self.meta {
            Some(Ok(meta)) => meta.agent_type.as_deref(),
            _ => None,
        }
    }

    /// Whether the meta file gives a type that is not text.
    fn agent_type_unusable(&self) -> bool {
        matches!(&self.meta, Some(Ok(meta)) if meta.agent_type_unusable)
    }

    /// The agent of a subagent's file and what its meta file says started its
    /// run, reading the meta file if no line has read it yet; none for a file
    /// that is not a subagent's, one named for an id the ledger refuses, or one
    /// whose meta file cannot be read (its lines say why, when they are placed).
    fn start(&mut self) -> Option<(AgentId, StartedBy)> {
        let Placement { subagent, meta } = self;
        let Some(Subagent {
            agent: Some(agent),
            meta_path,
        }) = subagent.as_ref()
        else {
            return None;
        };
        match meta.get_or_insert_with(|| read_meta(meta_path)) {
            Ok(read) => Some((agent.clone(), read.started_by.clone())),
            Err(_) => None,
        }
    }

    /// The run of a line that names `line_agent`, or none.
    fn run(&mut self, line_agent: Option<AgentId>) -> Result<RunRef, String> {
        let cannot = |why: &str| format!("the run of this line cannot be told: {why}");
        let Placement { subagent, meta } = self;
        match (subagent.as_ref(), line_agent) {
            (None, None) => Ok(RunRef::Main),
            (None, Some(_)) => Err(cannot(
                "it names an agent, and the file is not a subagent's record",
            )),
            (Some(Subagent { agent: None, .. }), _) => Err(cannot(
                "the file is named for an agent id the ledger does not accept",
            )),
            (Some(_), None) => Err(cannot(
                "it names no agent, and the file is a subagent's record",
            )),
            (
                Some(Subagent {
                    agent: Some(file_agent),
                    meta_path,
                }),
                Some(agent),
            ) => {
                if &agent != file_agent {
                    return Err(cannot("its agent is not the one the file is named for"));
                }
                match meta.get_or_insert_with(|| read_meta(meta_path)) {
                    Ok(read) => RunRef::from_ids(Some(agent), read.parent.clone())
                        .map_err(|error| cannot(&error.to_string())),
                    Err(reason) => Err(cannot(reason)),
                }
            }
        }
    }
}

/// The agent and the meta file of the subagent record at `file`, when `file` is
/// one: `agent-<id>.jsonl` in a directory named `subagents`, whatever the id.
fn subagent_of(file: &Path) -> Option<Subagent> {
    let name = file.file_name()?.to_str()?;
    let id = name.strip_prefix("agent-")?.strip_suffix(".jsonl")?;
    let dir = file.parent()?;
    if dir.file_name()?.to_str()? != "subagents" {
        return None;
    }
    Some(Subagent {
        // A refused id is kept as none, and no line of the file is then placed.
        agent: AgentId::try_from(id).ok(),
        meta_path: dir.join(format!("agent-{id}.meta.json")),
    })
}

/// What the meta file at `path` says: the parent agent it names, or none for
/// the main run, and the agent's type, when it gives one.
fn read_meta(path: &Path) -> Result<MetaRead, String> {
    let bytes = match fs::read(path) {
        Ok(bytes) => bytes,
        Err(error) if error.kind() == io::ErrorKind::NotFound => {
            return Err("its meta file is missing".to_owned());
        }
        Err(_) => return Err("its meta file cannot be read".to_owned()),
    };
    if !opens_an_object(&bytes) {
        return Err("its meta file is not a JSON object".to_owned());
    }
    let meta: Meta =
        serde_json::from_slice(&bytes).map_err(|_| "its meta file is not valid JSON".to_owned())?;
    let parent = optional_id_of::<AgentId>(&meta.parent_agent_id, "parentAgentId")?;
    let agent_type_unusable = matches!(meta.agent_type, Member::Wrong);
    let agent_type = match meta.agent_type {
        Member::Missing | Member::Wrong => None,
        Member::Is(text) => Some(text),
    };
    // The metadata names the tool call that started the run, and the run it was
    // made in: the parent it names, the main run when it names none.
    let started_by = match optional_id_of::<ToolCallId>(&meta.tool_use_id, "toolUseId")? {
        None => StartedBy::NotCarried,
        Some(tool_call) => StartedBy::ToolCall {
            tool_call,
            parent: parent.clone().map_or(Parent::Main, Parent::Agent),
        },
    };
    Ok(MetaRead {
        parent,
        agent_type_unusable,
        agent_type,
        started_by,
    })
}

// ---- one line -----------------------------------------------------------

/// A response line that can be a fact.
struct Call {
    key: ObservationKey,
    /// The request id of the key, which names the call's instruction (ADR-40).
    request: RequestId,
    /// The tool calls of the tools whose calls are tied that the line holds, in
    /// the order of its blocks. Not part of the fact.
    tool_uses: Vec<(ToolCallId, UsedTool)>,
    /// The messages among them whose addressee cannot be used.
    unused_addressees: u64,
    /// The type of the subagent is there and cannot be used.
    unused_agent_type: bool,
    /// The skill the line says the response was received in. Not part of the fact.
    skill: Member<String>,
    session: SessionId,
    model: ModelId,
    run: RunRef,
    occurred_at: Measured<Timestamp>,
    tokens: TokenCounts,
    split: Measured<CacheWriteSplit>,
    attributes: Attributes,
}

impl Call {
    /// Whether the fact of `other`, a line of the same response, is this one's
    /// but for the time.
    fn same_but_time(&self, other: &Call) -> bool {
        self.session == other.session
            && self.model == other.model
            && self.run == other.run
            && self.tokens == other.tokens
            && self.split == other.split
            && self.attributes == other.attributes
    }

    fn into_fact(self, prompt: Measured<PromptId>) -> Fact {
        Fact::new(
            self.key,
            self.session,
            self.run,
            prompt,
            self.model,
            self.occurred_at,
            self.tokens,
            self.split,
            Measured::Absent(AbsentReason::NotCarried),
            self.attributes,
        )
    }
}

/// What a line that is JSON with a `type` was.
enum Kind {
    /// A line of a kind that carries no call.
    NoCall,
    /// A line of the kind that carries calls, without what identifies a call.
    WithoutCallKey,
    /// A line the provider marks as the answer to a request that failed, and
    /// that states no tokens (ADR-58).
    ErrorResponse,
    /// A response line.
    Call(Box<Call>),
    /// A line that cannot be read, and why.
    Unreadable(String),
}

/// What a line was.
enum Read {
    /// A line that is not JSON, not an object, or has no `type`.
    Refused(String),
    /// A line with a place in the chain of lines of its file.
    Line { start: Box<Start>, kind: Kind },
}

fn read_line(line: &[u8], placement: &mut Placement) -> Read {
    let head = match read_head(line) {
        Ok(head) => head,
        Err(reason) => return Read::Refused(reason),
    };
    let kind = match &head.kind {
        Member::Is(kind) if kind == "assistant" => read_assistant(line, placement),
        Member::Is(_) => Kind::NoCall,
        Member::Missing | Member::Wrong => {
            Kind::Unreadable("the line has no member `type` that is text".to_owned())
        }
    };
    let shape = LineShape::of(&head);
    Read::Line {
        start: Box::new(Start {
            uuid: line_id(head.uuid),
            link: Link {
                prompt: head.prompt_id,
                parent: line_id(head.parent_uuid),
                shape,
            },
        }),
        kind,
    }
}

/// The id of a line, as the line itself or another one gives it. A blank one
/// names no line, so it cannot be used, as one that is not text cannot.
fn line_id(member: Member<String>) -> Member<String> {
    match member {
        Member::Is(text) if text.trim().is_empty() => Member::Wrong,
        other => other,
    }
}

fn read_assistant(line: &[u8], placement: &mut Placement) -> Kind {
    let Ok(assistant) = serde_json::from_slice::<AssistantLine>(line) else {
        return Kind::Unreadable("a member of the line has an unexpected shape".to_owned());
    };
    match assistant.is_api_error_message {
        Member::Wrong => {
            return Kind::Unreadable("`isApiErrorMessage` is not true or false".to_owned());
        }
        // The provider states on the line that it answers a failed request. The
        // line yields no fact, only a count, so its session, run, model and ids
        // are deliberately not checked, as for a line without a call key.
        Member::Is(true) => return error_response_of(&assistant),
        Member::Is(false) | Member::Missing => {}
    }
    let Some(Obj(message)) = &assistant.message else {
        return Kind::WithoutCallKey;
    };
    let Some(Obj(usage)) = &message.usage else {
        return Kind::WithoutCallKey;
    };
    if assistant.request_id == Member::Missing {
        return Kind::WithoutCallKey;
    }
    match call_of(&assistant, message, usage, placement) {
        Ok(call) => Kind::Call(Box::new(call)),
        Err(reason) => Kind::Unreadable(reason),
    }
}

/// What a line marked as an API error is: an error response when it states no
/// tokens, an unreadable input when it states any or a count that is not valid.
fn error_response_of(assistant: &AssistantLine) -> Kind {
    let Some(Obj(message)) = &assistant.message else {
        return Kind::ErrorResponse;
    };
    let Some(Obj(usage)) = &message.usage else {
        return Kind::ErrorResponse;
    };
    match first_count_above_zero(usage) {
        Ok(None) => Kind::ErrorResponse,
        Ok(Some(name)) => Kind::Unreadable(format!(
            "`{name}` is above 0 on a line marked as an API error"
        )),
        Err(reason) => Kind::Unreadable(reason),
    }
}

fn call_of(
    line: &AssistantLine,
    message: &Message,
    usage: &Usage,
    placement: &mut Placement,
) -> Result<Call, String> {
    let request = id_of::<RequestId>(&line.request_id, "requestId")?;
    let key = ObservationKey::Transcript(
        id_of::<MessageId>(&message.id, "message.id")?,
        request.clone(),
    );
    let (tool_uses, unused_addressees) = tool_uses_of(&message.content)?;
    let session = id_of::<SessionId>(&line.session_id, "sessionId")?;
    let model = id_of::<ModelId>(&message.model, "message.model")?;
    let occurred_at = match &line.timestamp {
        Member::Missing => Measured::Absent(AbsentReason::NotCarried),
        Member::Wrong => return Err("`timestamp` is not text".to_owned()),
        Member::Is(text) => {
            Measured::Present(parse_time(text).map_err(|reason| format!("`timestamp` {reason}"))?)
        }
    };
    let tokens = TokenCounts::new(
        count_of(&usage.input_tokens, "message.usage.input_tokens")?,
        count_of(&usage.output_tokens, "message.usage.output_tokens")?,
        count_of(
            &usage.cache_read_input_tokens,
            "message.usage.cache_read_input_tokens",
        )?,
        count_of(
            &usage.cache_creation_input_tokens,
            "message.usage.cache_creation_input_tokens",
        )?,
    );
    let split = match object_of(&usage.cache_creation, "message.usage.cache_creation")? {
        None => Measured::Absent(AbsentReason::NotCarried),
        Some(creation) => Measured::Present(CacheWriteSplit::new(
            count_of(
                &creation.ephemeral_5m_input_tokens,
                "message.usage.cache_creation.ephemeral_5m_input_tokens",
            )?,
            count_of(
                &creation.ephemeral_1h_input_tokens,
                "message.usage.cache_creation.ephemeral_1h_input_tokens",
            )?,
        )),
    };
    let agent = optional_id_of::<AgentId>(&line.agent_id, "agentId")?;
    let run = placement.run(agent)?;
    // The meta file is read by the placing of the line, so its type is known
    // here for every line of a subagent's record.
    let attributes = attributes_of(line, message, usage, placement.agent_type())?;
    Ok(Call {
        key,
        request,
        tool_uses,
        unused_addressees,
        unused_agent_type: placement.agent_type_unusable(),
        skill: line.attribution_skill.clone(),
        session,
        model,
        run,
        occurred_at,
        tokens,
        split,
        attributes,
    })
}

/// The tool calls of the tools whose calls are tied among the
/// blocks of a response's `message.content`: the `id` and the tool of each
/// `tool_use` block whose `name` is in the table, and the addressee of a
/// message. A block of another kind, or of a tool not in the table, is not read.
/// An `id` that is not an id makes the line unreadable. An addressee that
/// cannot be used is left out, and counted in the second value.
fn tool_uses_of(
    content: &Member<Vec<Member<Obj<Block>>>>,
) -> Result<(Vec<(ToolCallId, UsedTool)>, u64), String> {
    let Member::Is(blocks) = content else {
        // A text, or no content: no block.
        return Ok((Vec::new(), 0));
    };
    let mut uses = Vec::new();
    let mut unused: u64 = 0;
    for block in blocks {
        let Member::Is(Obj(block)) = block else {
            continue;
        };
        if !matches!(&block.kind, Member::Is(kind) if kind == "tool_use") {
            continue;
        }
        let Some(tool) = (match &block.name {
            Member::Is(name) => tied(name),
            Member::Missing | Member::Wrong => None,
        }) else {
            continue;
        };
        let id = id_of::<ToolCallId>(&block.id, "message.content.id")?;
        let tool = match tool {
            Tied::SubagentStart => UsedTool::SubagentStart,
            Tied::SubagentMessage => UsedTool::SubagentMessage {
                to: addressee_of(&block.input).unwrap_or_else(|| {
                    unused = unused.saturating_add(1);
                    Addressee::NotCarried
                }),
            },
        };
        uses.push((id, tool));
    }
    Ok((uses, unused))
}

/// The addressee of a message's `tool_use`: the agent its `input.to` names, or
/// that it names none; nothing when what it gives cannot be used.
fn addressee_of(input: &Member<Obj<BlockInput>>) -> Option<Addressee> {
    match input {
        Member::Missing => Some(Addressee::NotCarried),
        Member::Wrong => None,
        Member::Is(Obj(BlockInput {
            to: Member::Missing,
            ..
        })) => Some(Addressee::NotCarried),
        Member::Is(Obj(BlockInput { to, .. })) => id_of::<AgentId>(to, "message.content.input.to")
            .ok()
            .map(Addressee::Agent),
    }
}

// ---- the tool calls of every tool ----------------------------------------

/// The origin of a line that a notice of a finished tool call wrote.
const NOTICE: &str = "task-notification";
/// What stands around the id of the tool call in the text of a notice.
const OPEN: &str = "<tool-use-id>";
const CLOSE: &str = "</tool-use-id>";

/// What a line is read for to tell the tool calls it asks for, of a notice the
/// ones it is about, and of a result what its tool call made. A member of
/// another form costs that member alone, and what none of these read, the output
/// of a tool among it, costs nothing: every structure on the way to a member
/// read is taken [`unbuffered`].
#[derive(Deserialize, Default)]
#[serde(default, rename_all = "camelCase")]
struct ToolLine {
    session_id: Member<String>,
    agent_id: Member<String>,
    prompt_id: Member<String>,
    request_id: Member<String>,
    git_branch: Member<String>,
    cwd: Member<String>,
    #[serde(deserialize_with = "unbuffered")]
    origin: Member<Obj<Origin>>,
    #[serde(deserialize_with = "unbuffered")]
    message: Member<Obj<ToolMessage>>,
    #[serde(deserialize_with = "unbuffered")]
    tool_use_result: Member<Obj<ToolResult>>,
}

#[derive(Deserialize, Default)]
#[serde(default)]
struct ToolMessage {
    #[serde(deserialize_with = "unbuffered")]
    content: Member<ToolContent>,
}

/// A text, or a list of blocks. Read by hand: serde's untagged enum would make a
/// value of all that a block holds.
enum ToolContent {
    Text(String),
    Blocks(Vec<Member<Obj<ToolBlock>>>),
}

impl<'de> Deserialize<'de> for ToolContent {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        struct TextOrBlocks;

        impl<'de> Visitor<'de> for TextOrBlocks {
            type Value = ToolContent;

            fn expecting(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
                formatter.write_str("a text or a list of blocks")
            }

            fn visit_str<E: de::Error>(self, text: &str) -> Result<Self::Value, E> {
                Ok(ToolContent::Text(text.to_owned()))
            }

            fn visit_seq<A: SeqAccess<'de>>(self, mut seq: A) -> Result<Self::Value, A::Error> {
                let mut blocks = Vec::new();
                while let Some(written) = seq.next_element::<Option<&'de RawValue>>()? {
                    blocks.push(member_of(written));
                }
                Ok(ToolContent::Blocks(blocks))
            }
        }

        deserializer.deserialize_any(TextOrBlocks)
    }
}

/// A block: its kind, the id and the name of a `tool_use` and the members of its
/// input that say a place (see `site`), the id a `tool_result` answers, and the
/// text, which is looked at in a notice only.
#[derive(Deserialize, Default)]
#[serde(default)]
struct ToolBlock {
    #[serde(rename = "type")]
    kind: Member<String>,
    id: Member<String>,
    name: Member<String>,
    tool_use_id: Member<String>,
    #[serde(deserialize_with = "unbuffered")]
    input: Member<Obj<PlaceInput>>,
    #[serde(deserialize_with = "unbuffered")]
    text: Member<String>,
}

/// The ids the `tool_result` blocks of a message answer.
fn answered(message: &Member<Obj<ToolMessage>>) -> impl Iterator<Item = &Member<String>> {
    let blocks = match message {
        Member::Is(Obj(ToolMessage {
            content: Member::Is(ToolContent::Blocks(blocks)),
        })) => blocks.as_slice(),
        _ => &[],
    };
    blocks.iter().filter_map(|block| match block {
        Member::Is(Obj(block))
            if matches!(&block.kind, Member::Is(kind) if kind == "tool_result") =>
        {
            Some(&block.tool_use_id)
        }
        _ => None,
    })
}

/// Adds what a line says of tool calls and of where it was received, and counts
/// in `unused` a commit, a branch or a directory it names in a form that cannot
/// be used. A line that is not a JSON object gives
/// nothing: the reading of the calls counts it.
fn read_tool_calls(line: &[u8], repos: &Repos, found: &mut ToolCalls, unused: &mut Unused) {
    if !opens_an_object(line) {
        return;
    }
    let Ok(line) = serde_json::from_slice::<ToolLine>(line) else {
        return;
    };
    // Asked before anything of the message can end the reading of the line.
    match made_by(&line.tool_use_result, answered(&line.message)) {
        Said::Made(made) => found.made.push(made),
        Said::Nothing => {}
        Said::Unusable => unused.commits = unused.commits.saturating_add(1),
    }
    if let Ok(call) = id_of::<RequestId>(&line.request_id, "requestId") {
        let (branch, worktree) = (branch_of(&line.git_branch), worktree_of(&line.cwd));
        let wrong = unusable(&line.git_branch, &line.cwd);
        unused.sites = unused.sites.saturating_add(wrong);
        let repo = repo_of(&line.cwd, repos);
        if branch.is_some() || worktree.is_some() || repo.is_some() {
            found.sites.push(CallSite {
                call,
                branch,
                worktree,
                repo,
            });
        }
    }
    let Member::Is(Obj(ToolMessage { content })) = line.message else {
        return;
    };
    let content = match content {
        Member::Is(content) => content,
        Member::Missing => return,
        Member::Wrong => {
            // Of a response alone: the blocks of other lines are no tool calls.
            if id_of::<RequestId>(&line.request_id, "requestId").is_ok() {
                found.blocks_passed_over = found.blocks_passed_over.saturating_add(1);
            }
            return;
        }
    };
    let is_notice = matches!(
        &line.origin,
        Member::Is(Obj(Origin { kind: Member::Is(kind), .. })) if kind == NOTICE
    );
    if is_notice && line.agent_id == Member::Missing {
        found
            .notices
            .extend(notice_of(&line.session_id, &line.prompt_id, content));
        return;
    }
    let Ok(call) = id_of::<RequestId>(&line.request_id, "requestId") else {
        return;
    };
    let ToolContent::Blocks(blocks) = content else {
        return;
    };
    for block in blocks {
        let Member::Is(Obj(block)) = block else {
            found.blocks_passed_over = found.blocks_passed_over.saturating_add(1);
            continue;
        };
        match &block.kind {
            Member::Is(kind) if kind != "tool_use" => continue,
            Member::Is(_) => {}
            Member::Missing | Member::Wrong => {
                found.blocks_passed_over = found.blocks_passed_over.saturating_add(1);
                continue;
            }
        }
        let Ok(tool_call) = id_of::<ToolCallId>(&block.id, "message.content.id") else {
            found.blocks_passed_over = found.blocks_passed_over.saturating_add(1);
            continue;
        };
        if let Member::Is(Obj(input)) = &block.input {
            let worked = input.places(repos, &line.cwd).into_iter();
            found.worked.extend(worked.map(|place| WorkedByToolCall {
                tool_call: tool_call.clone(),
                call: call.clone(),
                place,
            }));
        }
        found.asked.push(AskedToolCall {
            tool_call,
            call: call.clone(),
            tool: match block.name {
                Member::Is(name) => Some(name),
                Member::Missing | Member::Wrong => None,
            },
        });
    }
}

/// The notice of a line, with every tool call its text names; the core follows
/// none when there are several.
fn notice_of(
    session: &Member<String>,
    prompt: &Member<String>,
    content: ToolContent,
) -> Option<Notice> {
    let session = id_of::<SessionId>(session, "sessionId").ok()?;
    let prompt = id_of::<PromptId>(prompt, "promptId").ok()?;
    let text = match content {
        ToolContent::Text(text) => text,
        ToolContent::Blocks(blocks) => blocks
            .into_iter()
            .filter_map(|block| match block {
                Member::Is(Obj(ToolBlock {
                    text: Member::Is(text),
                    ..
                })) => Some(text),
                _ => None,
            })
            .collect(),
    };
    let named = text.split(OPEN).skip(1);
    let tool_calls = named
        .filter_map(|rest| ToolCallId::try_from(rest.split_once(CLOSE)?.0.trim()).ok())
        .collect();
    Some(Notice {
        session,
        prompt,
        tool_calls,
    })
}

// ---- the instruction a call answers ---------------------------------------

/// What a line says that the walk to the instruction a call answers reads: its
/// kind, whether it is a meta line or a compact summary, the kind and the
/// sender of its origin, and the ids of its `tool_use` and `tool_result` blocks
/// (ADR-149), and, of a line that marks a compaction, the lines it names
/// (ADR-160), and the skills its tool calls load (ADR-167). Ids and words only.
#[derive(Clone, Default, PartialEq)]
struct LineShape {
    kind: Member<String>,
    is_meta: Member<bool>,
    is_compact_summary: Member<bool>,
    /// `Wrong` when `origin` is there and is not an object.
    origin_kind: Member<String>,
    origin_from: Member<String>,
    /// The ids, that are texts, of the `tool_use` blocks.
    tool_uses: Vec<String>,
    /// The ids, that are texts, the `tool_result` blocks answer.
    tool_results: Vec<String>,
    /// The tool calls that load a skill.
    loads: Vec<Load>,
    /// Of a line that marks a compaction only.
    compaction: Option<Compaction>,
}

/// The kind and the subtype of the line that marks a compaction.
const SYSTEM: &str = "system";
const COMPACT_BOUNDARY: &str = "compact_boundary";

/// The lines a line that marks a compaction names as the last one before it.
#[derive(Clone, PartialEq)]
struct Compaction {
    /// `Wrong` when it is blank, or it or an object above it is not of its type.
    tail: Member<String>,
    logical_parent: Member<String>,
}

impl Compaction {
    /// None when the line marks no compaction.
    fn of(head: &Head) -> Option<Compaction> {
        let marks = matches!(&head.kind, Member::Is(kind) if kind == SYSTEM)
            && matches!(&head.subtype, Member::Is(subtype) if subtype == COMPACT_BOUNDARY);
        if !marks {
            return None;
        }
        let tail = match &head.compact_metadata {
            Member::Is(Obj(metadata)) => match &metadata.preserved_segment {
                Member::Is(Obj(segment)) => segment.tail_uuid.clone(),
                Member::Missing => Member::Missing,
                Member::Wrong => Member::Wrong,
            },
            Member::Missing => Member::Missing,
            Member::Wrong => Member::Wrong,
        };
        Some(Compaction {
            tail: line_id(tail),
            logical_parent: line_id(head.logical_parent_uuid.clone()),
        })
    }
}

/// Where a walk goes from a line that marks a compaction and has no parent.
enum PastCompaction<'a> {
    /// On to this line, which the file holds.
    To(&'a str),
    /// It names a line, and the file holds none it names.
    NotHeld,
    /// It names no line.
    NotNamed,
    /// A member the walk needs is not of its type, or is blank.
    Wrong,
}

/// The line before the compaction, as its line names it (ADR-160): the last one
/// of the preserved segment, or, when that is not there or the file does not
/// hold it, the logical parent, which is not looked at otherwise.
fn past_compaction<'a>(
    compaction: &'a Compaction,
    index: &HashMap<String, Link>,
) -> PastCompaction<'a> {
    let tail_named = match &compaction.tail {
        Member::Is(tail) if index.contains_key(tail) => return PastCompaction::To(tail),
        Member::Is(_) => true,
        Member::Missing => false,
        Member::Wrong => return PastCompaction::Wrong,
    };
    match &compaction.logical_parent {
        Member::Is(parent) if index.contains_key(parent) => PastCompaction::To(parent),
        Member::Is(_) => PastCompaction::NotHeld,
        Member::Missing if tail_named => PastCompaction::NotHeld,
        Member::Missing => PastCompaction::NotNamed,
        Member::Wrong => PastCompaction::Wrong,
    }
}

impl LineShape {
    fn of(head: &Head) -> LineShape {
        let (origin_kind, origin_from) = match &head.origin {
            Member::Is(Obj(origin)) => (origin.kind.clone(), origin.from.clone()),
            Member::Missing => (Member::Missing, Member::Missing),
            Member::Wrong => (Member::Wrong, Member::Missing),
        };
        let mut tool_uses = Vec::new();
        let mut tool_results = Vec::new();
        let mut loads = Vec::new();
        if let Member::Is(Obj(Blocks {
            content: Member::Is(blocks),
        })) = &head.message
        {
            for block in blocks {
                let Member::Is(Obj(block)) = block else {
                    continue;
                };
                match (&block.kind, &block.id, &block.tool_use_id) {
                    (Member::Is(kind), Member::Is(id), _) if kind == "tool_use" => {
                        tool_uses.push(id.clone());
                        loads.extend(load_of(id, block));
                    }
                    (Member::Is(kind), _, Member::Is(id)) if kind == "tool_result" => {
                        tool_results.push(id.clone());
                    }
                    _ => {}
                }
            }
        }
        LineShape {
            kind: head.kind.clone(),
            is_meta: head.is_meta.clone(),
            is_compact_summary: head.is_compact_summary.clone(),
            origin_kind,
            origin_from,
            tool_uses,
            tool_results,
            loads,
            compaction: Compaction::of(head),
        }
    }

    fn is_user(&self) -> bool {
        matches!(&self.kind, Member::Is(kind) if kind == "user")
    }
}

/// The origins of a meta line that are passed over: a notice of the harness,
/// not an instruction.
const PASSED_ORIGINS: [&str; 1] = ["task-notification"];
/// The origin of a later instruction of the main run.
const COORDINATOR: &str = "coordinator";
/// The origin of a message from another run.
const PEER: &str = "peer";

/// The two sets of lines of a subagent's file the walk stops at by their ids
/// and shape, decided before any walk and never by the order of lines:
/// the lines of the copy of the starting `tool_use`, and the lines of the
/// shape of the run's opening instruction.
struct FileShape {
    copy: HashSet<String>,
    openings: HashSet<String>,
    /// Whether a line that may be an opening, too, cannot be told to be one or
    /// not to: then none is chosen (ADR-161).
    openings_unsure: bool,
}

impl FileShape {
    /// The sets of the file whose lines are `index`, started by the tool call
    /// `started_by` names (none: the metadata named none). `unplaced` are its
    /// lines whose own id cannot be used, which no walk comes to. None when one of
    /// them holds the copy: which lines are copies cannot be told then, and one of
    /// them would pass for a call of this run.
    fn of(
        index: &HashMap<String, Link>,
        unplaced: &[Link],
        started_by: Option<&ToolCallId>,
    ) -> Option<FileShape> {
        let started_by = started_by.map(ToolCallId::as_str);
        let names = |ids: &[String]| ids.iter().any(|id| Some(id.as_str()) == started_by);
        if unplaced.iter().any(|link| names(&link.shape.tool_uses)) {
            return None;
        }
        let mut copy: HashSet<String> = HashSet::new();
        for (uuid, link) in index {
            if !names(&link.shape.tool_uses) {
                continue;
            }
            // The line of the copied `tool_use`, and every line its parent links
            // reach.
            copy.insert(uuid.clone());
            let mut parent = &link.parent;
            while let Member::Is(up) = parent {
                if !copy.insert(up.clone()) {
                    break;
                }
                match index.get(up) {
                    Some(next) => parent = &next.parent,
                    None => break,
                }
            }
        }
        let fork = !copy.is_empty();
        let opens = |link: &Link| {
            link.shape.is_user()
                && if fork {
                    // In a file holding the copy, the user line holding the result
                    // of the starting `tool_use`, whatever else it says.
                    names(&link.shape.tool_results)
                } else {
                    // Else, a user line that is not a compact summary and whose
                    // parent links pass only attachment lines up to a line with no
                    // parent (ADR-113).
                    link.shape.is_compact_summary != Member::Is(true)
                        && root_through_attachments(link, index)
                }
        };
        let openings: HashMap<&String, &Link> = index
            .iter()
            .filter(|(uuid, link)| !copy.contains(*uuid) && opens(link))
            .collect();
        let may_be_summary = |link: &&Link| link.shape.is_compact_summary == Member::Wrong;
        let openings_unsure =
            unplaced.iter().any(opens) || (!fork && openings.values().any(may_be_summary));
        let openings = openings.into_keys().cloned().collect();
        Some(FileShape {
            copy,
            openings,
            openings_unsure,
        })
    }
}

/// The kind of a line the provider writes beside the run's instructions, that
/// can stand above the opening instruction (ADR-113).
const ATTACHMENT: &str = "attachment";

/// Whether the parent links from `link` pass only attachment lines up to a line
/// with no parent: `link` itself has none, or its parent is an attachment line
/// for which this holds (ADR-113). A parent the file does not hold, one that is
/// not text, a line of another kind, or a loop, ends it with no.
fn root_through_attachments(link: &Link, index: &HashMap<String, Link>) -> bool {
    let mut visited: HashSet<&str> = HashSet::new();
    let mut parent = &link.parent;
    loop {
        let up = match parent {
            Member::Missing => return true,
            Member::Wrong => return false,
            Member::Is(up) => up.as_str(),
        };
        if !visited.insert(up) {
            return false;
        }
        let Some(next) = index.get(up) else {
            return false;
        };
        if !matches!(&next.shape.kind, Member::Is(kind) if kind == ATTACHMENT) {
            return false;
        }
        parent = &next.parent;
    }
}

/// What walks along the chain of lines of one file found, by the lines they
/// passed, so that a line is walked from once: without it, a long file takes a
/// time that grows with the square of its length.
struct Walks<T> {
    found: HashMap<String, T>,
}

impl<T: Clone> Walks<T> {
    fn new() -> Walks<T> {
        Walks {
            found: HashMap::new(),
        }
    }

    /// Whether what a walk from `start` finds is what a walk from the line the
    /// index holds under its id finds. Two lines with one id need not agree.
    fn holds_for(start: &Start, index: &HashMap<String, Link>) -> bool {
        match &start.uuid {
            Member::Is(uuid) => index.get(uuid).is_none_or(|link| *link == start.link),
            Member::Missing | Member::Wrong => true,
        }
    }

    /// Keeps what was found for every line passed.
    fn keep(&mut self, passed: impl IntoIterator<Item = String>, result: &T) {
        for uuid in passed {
            self.found.insert(uuid, result.clone());
        }
    }
}

/// Where a walk to an instruction ends at a member it needs and cannot use.
const UNUSABLE: Answers = Answers::NotReached(WalkEnd::Unusable);

/// The instruction the response that starts at `start` answers: the first line,
/// following `parentUuid` through the lines of the file from the response's
/// own, and past a compaction by the line it names, that is a line of the copy,
/// an opening instruction, a later instruction of the main run, a message from
/// another run, or where the links end, or where a member it needs cannot be
/// used. Ids and shapes only: no time and no order of lines is read.
fn instruction_of(
    start: &Start,
    index: &HashMap<String, Link>,
    shape: &FileShape,
    links_unreadable: bool,
    walks: &mut Walks<Answers>,
) -> Answers {
    let memo = Walks::<Answers>::holds_for(start, index);
    let mut passed: Vec<String> = Vec::new();
    if let Member::Is(uuid) = &start.uuid {
        passed.push(uuid.clone());
    }
    let walked = walk_to_instruction(
        start,
        index,
        shape,
        links_unreadable,
        memo.then_some(&walks.found),
        &mut passed,
    );
    if memo {
        walks.keep(passed, &walked);
    }
    walked
}

/// The walk of [`instruction_of`]; `passed` takes the lines it goes on to.
fn walk_to_instruction(
    start: &Start,
    index: &HashMap<String, Link>,
    shape: &FileShape,
    links_unreadable: bool,
    known: Option<&HashMap<String, Answers>>,
    passed: &mut Vec<String>,
) -> Answers {
    let mut visited: HashSet<&str> = HashSet::new();
    let mut uuid: Option<&str> = match &start.uuid {
        Member::Is(uuid) => Some(uuid.as_str()),
        Member::Missing | Member::Wrong => None,
    };
    let mut link = &start.link;
    loop {
        if let Some(uuid) = uuid {
            visited.insert(uuid);
            if shape.copy.contains(uuid) {
                return Answers::Copied;
            }
            if shape.openings.contains(uuid) {
                return if shape.openings_unsure {
                    UNUSABLE
                } else if shape.openings.len() == 1 {
                    Answers::Opening
                } else {
                    Answers::OpeningNotUnique
                };
            }
        }
        let line = &link.shape;
        let is_meta = match line.is_meta {
            Member::Is(is_meta) => is_meta,
            Member::Missing => false,
            Member::Wrong => return UNUSABLE,
        };
        let origin = match &line.origin_kind {
            Member::Is(kind) => Some(kind.as_str()),
            Member::Missing => None,
            Member::Wrong => return UNUSABLE,
        };
        if line.is_user() && is_meta && origin == Some(COORDINATOR) {
            return match &link.prompt {
                Member::Missing => Answers::MainRun(None),
                Member::Is(text) => {
                    of_a_way(text).map_or(UNUSABLE, |id| Answers::MainRun(Some(id)))
                }
                Member::Wrong => UNUSABLE,
            };
        }
        if line.is_user() && is_meta && origin == Some(PEER) {
            return match &line.origin_from {
                Member::Is(sender) => of_a_way(sender).map_or(UNUSABLE, Answers::OtherRun),
                Member::Wrong => UNUSABLE,
                // One that is not there is not one that cannot be used.
                Member::Missing => Answers::NotReached(WalkEnd::UnknownOrigin),
            };
        }
        if line.is_compact_summary == Member::Wrong {
            return UNUSABLE;
        }
        // An origin the walk does not know as an instruction stops it: one of a
        // kind not known, and one of the kind of an instruction on a line that
        // is not of its shape (a user line that is meta, read above). Passing
        // over either would place the call, unsaid, under an instruction before it.
        if let Some(kind) = origin
            && !PASSED_ORIGINS.contains(&kind)
        {
            return Answers::NotReached(WalkEnd::UnknownOrigin);
        }
        let parent = match (&link.parent, &line.compaction) {
            (Member::Is(parent), _) => parent.as_str(),
            (Member::Missing, Some(compaction)) => match past_compaction(compaction, index) {
                PastCompaction::To(before) => before,
                PastCompaction::NotHeld if links_unreadable => return UNUSABLE,
                PastCompaction::NotHeld | PastCompaction::NotNamed => {
                    return Answers::NotReached(WalkEnd::Compaction);
                }
                PastCompaction::Wrong => return UNUSABLE,
            },
            (Member::Missing, None) => return Answers::NotReached(WalkEnd::NoParent),
            (Member::Wrong, _) => return UNUSABLE,
        };
        // A loop names no line outside it to go on to: the links end there as
        // they end on a parent the file does not hold.
        if visited.contains(parent) {
            return Answers::NotReached(WalkEnd::ParentNotInFile);
        }
        let Some(next) = index.get(parent) else {
            return if links_unreadable {
                UNUSABLE
            } else {
                Answers::NotReached(WalkEnd::ParentNotInFile)
            };
        };
        if let Some(walked) = known.and_then(|known| known.get(parent)) {
            return walked.clone();
        }
        passed.push(parent.to_owned());
        uuid = Some(parent);
        link = next;
    }
}

// ---- the tool call that loaded a skill ----------------------------------

/// The tool that loads a skill.
const SKILL: &str = "Skill";

/// A tool call that loads a skill.
#[derive(Clone, PartialEq)]
struct Load {
    /// The id of the tool call.
    id: String,
    /// The skill; none when the input names none that is text.
    skill: Option<String>,
}

/// What a `tool_use` block of this id loads, when it is one that does.
fn load_of(id: &str, block: &Block) -> Option<Load> {
    if !matches!(&block.name, Member::Is(name) if name == SKILL) {
        return None;
    }
    let skill = match &block.input {
        Member::Is(Obj(BlockInput {
            skill: Member::Is(skill),
            ..
        })) => Some(skill.clone()),
        _ => None,
    };
    Some(Load {
        id: id.to_owned(),
        skill,
    })
}

/// What the way up from a line says of what loaded a skill.
#[derive(Clone, Copy, Default)]
struct Loaded<'a> {
    /// The prompt the line is known to be of, in the record of a session.
    prompt: Option<&'a str>,
    /// The tool call that loaded the skill, in that prompt.
    by: Option<&'a str>,
}

/// Whose the lines of a file are.
#[derive(Clone, Copy)]
enum Lines<'a> {
    /// All of the session itself.
    Session,
    /// Of a subagent, but for these, a copy of what the session or the run that
    /// started it had said before (ADR-149).
    Agent { copy: &'a HashSet<String> },
    /// Of a subagent, and which of them are copies cannot be told.
    Unsure,
}

/// The tool calls that loaded skills, by the lines of one file (ADR-167).
///
/// What is done in a skill follows the line of the tool call that loaded it. So
/// the way goes from a response up its parent links, and past a compaction as the
/// walk to an instruction does, to the first line that loads the skill of that
/// name. The lines after that one do not serve: of tool calls that are asked for
/// together, the links pass the result of one alone, and the text of a skill has a
/// line only the first time it is loaded. No order of lines is read, by which a
/// skill a person begins would be taken for one a tool call before had loaded.
///
/// - Among the lines of a session, and in a copy of them, the way ends with the
///   prompt: a skill that a person begins opens one. Where a line cannot be told to
///   be of the same prompt as the tool call, there is none.
/// - Among those of a subagent it goes past every prompt, which are those of the
///   session (ADR-149), and ends at the copy: what the subagent was started in
///   is told by what started it.
/// - A tool call that loads a skill it does not name ends the way, and so do two
///   on one line that load the same one.
struct SkillWays<'a> {
    index: &'a HashMap<String, Link>,
    lines: Lines<'a>,
    /// What is known of each skill, by the lines passed.
    found: HashMap<String, HashMap<&'a str, Loaded<'a>>>,
}

impl<'a> SkillWays<'a> {
    fn new(index: &'a HashMap<String, Link>, lines: Lines<'a>) -> SkillWays<'a> {
        SkillWays {
            index,
            lines,
            found: HashMap::new(),
        }
    }

    /// The tool call that loaded `skill` for the response that starts at `start`.
    fn loaded_by(&mut self, start: &Start, skill: &str) -> Option<ToolCallId> {
        let uuid = match &start.uuid {
            Member::Is(uuid) => Some(uuid.as_str()),
            Member::Missing | Member::Wrong => None,
        };
        // What the response itself loads is loaded after it, so it is not asked.
        let parent = self.parent_of(&start.link)?;
        let above = self.from(parent, skill);
        let by = self.below(above, parent, uuid, &start.link).by?;
        ToolCallId::try_from(by).ok()
    }

    /// The line the way goes on to; none where it ends.
    fn parent_of(&self, link: &Link) -> Option<&'a str> {
        let named = match (&link.parent, &link.shape.compaction) {
            (Member::Is(parent), _) => parent.as_str(),
            (Member::Missing, Some(compaction)) => match past_compaction(compaction, self.index) {
                PastCompaction::To(before) => before,
                PastCompaction::NotHeld | PastCompaction::NotNamed | PastCompaction::Wrong => {
                    return None;
                }
            },
            (Member::Missing | Member::Wrong, _) => return None,
        };
        self.index
            .get_key_value(named)
            .map(|(uuid, _)| uuid.as_str())
    }

    /// What the way from the line `uuid` says. Every line passed is kept, so that a
    /// line is walked from once.
    fn from(&mut self, uuid: &'a str, skill: &str) -> Loaded<'a> {
        let mut known = self.found.remove(skill).unwrap_or_default();
        let mut way: Vec<(&'a str, &'a Link)> = Vec::new();
        let mut visited: HashSet<&'a str> = HashSet::new();
        // The line above the last one of the way, and what is known of it.
        let mut above: Option<(&'a str, Loaded<'a>)> = None;
        let mut next = Some(uuid);
        while let Some(uuid) = next {
            if let Some(told) = known.get(uuid) {
                above = Some((uuid, *told));
                break;
            }
            let Some(link) = self.index.get(uuid) else {
                break;
            };
            // A loop leads to nothing else.
            if !visited.insert(uuid) {
                break;
            }
            way.push((uuid, link));
            next = self.parent_of(link);
        }
        for (uuid, link) in way.into_iter().rev() {
            let (before, told) = above.unwrap_or((uuid, Loaded::default()));
            let mut told = self.below(told, before, Some(uuid), link);
            let loads = &link.shape.loads;
            let mut loads = loads
                .iter()
                .filter(|load| load.skill.as_deref().is_none_or(|loaded| loaded == skill));
            if let Some(load) = loads.next() {
                let alone = load.skill.is_some() && loads.next().is_none();
                told.by = alone.then_some(load.id.as_str());
            }
            known.insert(uuid, told);
            above = Some((uuid, told));
        }
        self.found.insert(skill.to_owned(), known);
        above.map_or_else(Loaded::default, |(_, told)| told)
    }

    /// What the way from a line that loads nothing says, when that from `before`, the
    /// one above it, says `above`.
    fn below<'b>(
        &self,
        above: Loaded<'b>,
        before: &str,
        uuid: Option<&str>,
        link: &'b Link,
    ) -> Loaded<'b> {
        match self.lines {
            Lines::Unsure => return Loaded::default(),
            Lines::Agent { copy } => {
                let copied = uuid.is_some_and(|uuid| copy.contains(uuid));
                if copied != copy.contains(before) {
                    return Loaded::default();
                }
                if !copied {
                    return above;
                }
            }
            Lines::Session => {}
        }
        match &link.prompt {
            Member::Is(own) => Loaded {
                prompt: Some(own),
                by: above.by.filter(|_| above.prompt == Some(own.as_str())),
            },
            Member::Missing => above,
            Member::Wrong => Loaded::default(),
        }
    }
}

// ---- one file -----------------------------------------------------------

/// What a line says about where it sits in a chain of lines.
#[derive(Clone, PartialEq)]
struct Link {
    prompt: Member<String>,
    parent: Member<String>,
    /// What the walk to an instruction reads of the line.
    shape: LineShape,
}

/// A line's own id and its place in the chain. For a response, the chain starts
/// at its first line.
struct Start {
    uuid: Member<String>,
    link: Link,
}

/// The lines of a response with one key.
struct Group {
    /// How many response lines of the file came before its first.
    first_seen: usize,
    start: Start,
    lines: Vec<Call>,
}

/// The line without its line break: `\n`, and the `\r` before it if any.
fn without_break(segment: &[u8]) -> &[u8] {
    match segment.strip_suffix(b"\r") {
        Some(line) => line,
        None => segment,
    }
}

fn read_file(file: &Path, repos: &Repos, found: &mut Found) -> io::Result<()> {
    let bytes = match fs::read(file) {
        Ok(bytes) => bytes,
        // The file was listed and is gone: the provider removed it, or a tool
        // moved it, between the listing and now. There is nothing to read, and
        // that is no error of the read: it is counted apart (ADR-132).
        Err(error) if error.kind() == io::ErrorKind::NotFound => {
            found.files_gone = found.files_gone.saturating_add(1);
            return Ok(());
        }
        Err(error) => return Err(error),
    };
    let mut segments: Vec<&[u8]> = bytes.split(|byte| *byte == b'\n').collect();
    // A file that ends with a line break has an empty piece after the last one.
    // One that does not has a last piece the provider is writing still: it is
    // not a line yet, so it is not read as one (it would be recorded as
    // unreadable, and read whole by the next import all the same). It is counted
    // apart, and the next import, which finds its line break, reads it (ADR-132).
    match segments.last() {
        Some([]) => {
            segments.pop();
        }
        Some(_) => {
            segments.pop();
            found.incomplete_lines = found.incomplete_lines.saturating_add(1);
        }
        None => {}
    }

    let mut session: Option<SessionId> = None;
    let mut placement = Placement::of(file);
    let mut index: HashMap<String, Link> = HashMap::new();
    let mut groups: HashMap<ObservationKey, Group> = HashMap::new();
    let mut responses: usize = 0;
    let mut links_unreadable = false;
    // The lines whose own id cannot be used.
    let mut unplaced: Vec<Link> = Vec::new();
    // The one place a line is given its number.
    for (number, segment) in (1u64..).zip(segments) {
        let line = without_break(segment);
        if session.is_none() {
            session = session_of(line);
        }
        read_tool_calls(line, repos, &mut found.tool_calls, &mut found.unused);
        let place = || Place {
            path: file.to_path_buf(),
            line: number,
        };
        match read_line(line, &mut placement) {
            Read::Refused(reason) => found
                .unreadable
                .push(unreadable_of(line, reason).at(place())),
            Read::Line { start, kind } => {
                if let Member::Is(uuid) = &start.uuid {
                    index
                        .entry(uuid.clone())
                        .or_insert_with(|| start.link.clone());
                }
                // A line whose own id or parent cannot be used may be a link a chain
                // needs; a chain that ends on a parent the file does not hold cannot
                // then be said not to reach one.
                if start.uuid == Member::Wrong || start.link.parent == Member::Wrong {
                    links_unreadable = true;
                }
                if start.uuid == Member::Wrong {
                    unplaced.push(start.link.clone());
                }
                match kind {
                    Kind::NoCall => {
                        // One step per line of a file: no count can reach `u64::MAX`.
                        found.other_kinds = found.other_kinds.saturating_add(1);
                    }
                    Kind::WithoutCallKey => {
                        found.without_call_key = found.without_call_key.saturating_add(1);
                    }
                    Kind::ErrorResponse => {
                        found.error_responses = found.error_responses.saturating_add(1);
                    }
                    Kind::Unreadable(reason) => {
                        found
                            .unreadable
                            .push(unreadable_of(line, reason).at(place()));
                    }
                    Kind::Call(call) => match groups.entry(call.key.clone()) {
                        Entry::Occupied(mut group) => group.get_mut().lines.push(*call),
                        Entry::Vacant(slot) => {
                            slot.insert(Group {
                                first_seen: responses,
                                start: *start,
                                lines: vec![*call],
                            });
                            responses = responses.saturating_add(1);
                        }
                    },
                }
            }
        }
    }

    // In a subagent's file whose meta file can be read: the start of its run
    // (REQ-9), kept by the session the file is of, and the lines the walk to an
    // instruction stops at, decided once for the file by ids and shape. The
    // session the start is kept by is the one the first line that names a
    // session names, in the order of the lines: a file whose lines name two
    // sessions (none has been seen) keeps its start under the first only, and
    // the calls of the other session find no start of the run.
    let start = placement.start();
    if let (Some((agent, started_by)), Some(session)) = (&start, &session) {
        found.run_starts.push(RunStart::new(
            session.clone(),
            agent.clone(),
            started_by.clone(),
        ));
    }
    let walk = start.map(|(agent, started_by)| {
        let tool_call = match &started_by {
            StartedBy::ToolCall { tool_call, .. } => Some(tool_call),
            StartedBy::NotCarried => None,
        };
        let shape = FileShape::of(&index, &unplaced, tool_call);
        (agent, shape)
    });

    let mut groups: Vec<Group> = groups.into_values().collect();
    groups.sort_by_key(|group| group.first_seen);
    let mut prompts = Walks::new();
    let mut instructions = Walks::new();
    let lines = match &walk {
        None => Lines::Session,
        Some((_, Some(shape))) => Lines::Agent { copy: &shape.copy },
        Some((_, None)) => Lines::Unsure,
    };
    let mut skills = SkillWays::new(&index, lines);
    let loads = index.values().flat_map(|link| &link.shape.loads);
    let unnamed = u64::try_from(loads.filter(|load| load.skill.is_none()).count());
    found.unused.skills = found
        .unused
        .skills
        .saturating_add(unnamed.unwrap_or(u64::MAX));
    for group in groups {
        let reached = prompt_of(&group.start, &index, links_unreadable, &mut prompts);
        let prompt_unusable = matches!(reached, Prompt::Unusable);
        let prompt = match reached {
            Prompt::Found(id) => Measured::Present(id),
            Prompt::NotReached | Prompt::Unusable => Measured::Absent(AbsentReason::NotCarried),
        };
        // The run of the file's lines: the instruction a call of a subagent's
        // run answers, or the prompt of a call of the main run, by the rule that
        // gives the call its prompt (ADR-44).
        let run = match &walk {
            None => ToolUseRun::Main {
                prompt: match &prompt {
                    Measured::Present(id) => CarriedPrompt::Carried(id.clone()),
                    Measured::Absent(_) if prompt_unusable => CarriedPrompt::Unusable,
                    Measured::Absent(_) => CarriedPrompt::NotCarried,
                },
            },
            Some((agent, shape)) => ToolUseRun::Agent {
                agent: agent.clone(),
                answers: shape.as_ref().map_or(UNUSABLE, |shape| {
                    instruction_of(
                        &group.start,
                        &index,
                        shape,
                        links_unreadable,
                        &mut instructions,
                    )
                }),
            },
        };
        let answer_unusable = matches!(
            &run,
            ToolUseRun::Agent {
                answers: UNUSABLE,
                ..
            }
        );
        // Once for the response, whichever of its ways it was, or both.
        if prompt_unusable || answer_unusable {
            found.unused.ways = found.unused.ways.saturating_add(1);
        }
        if let (ToolUseRun::Agent { agent, answers }, Some(first)) = (&run, group.lines.first()) {
            found.instructions.push(CallInstruction::new(
                first.session.clone(),
                agent.clone(),
                first.request.clone(),
                answers.clone(),
            ));
        }
        // Once for the response: each of its lines repeats what the others say.
        if group.lines.iter().any(|line| line.skill == Member::Wrong) {
            found.unused.skills = found.unused.skills.saturating_add(1);
        }
        let named: BTreeSet<&String> = group
            .lines
            .iter()
            .filter_map(|line| match &line.skill {
                Member::Is(skill) => Some(skill),
                Member::Missing | Member::Wrong => None,
            })
            .collect();
        if let Some(first) = group.lines.first() {
            for skill in named {
                found.tool_calls.skills.push(CallSkill {
                    call: first.request.clone(),
                    skill: skill.clone(),
                    loaded_by: skills.loaded_by(&group.start, skill),
                });
            }
        }
        let mut firsts: Vec<Call> = Vec::new();
        for mut line in group.lines {
            // Every line of the response is read for its tool calls, a repeated
            // one too: a response writes each of its blocks on a line of its own.
            found.unused.addressees = found
                .unused
                .addressees
                .saturating_add(line.unused_addressees);
            for (id, tool) in std::mem::take(&mut line.tool_uses) {
                found.tool_uses.push(TranscriptToolUse::new(
                    CallKey::new(line.session.clone(), id),
                    tool,
                    run.clone(),
                ));
            }
            if firsts.iter().any(|first| first.same_but_time(&line)) {
                found.repeated = found.repeated.saturating_add(1);
            } else {
                firsts.push(line);
            }
        }
        for call in firsts {
            if call.unused_agent_type {
                found.unused.agent_names = found.unused.agent_names.saturating_add(1);
            }
            found.facts.push(call.into_fact(prompt.clone()));
        }
    }
    Ok(())
}

/// What the chain from a response reached.
#[derive(Clone)]
enum Prompt {
    /// A line with a prompt id.
    Found(PromptId),
    /// The chain ended, or came back to a line it had seen, before one.
    NotReached,
    /// The chain needs a member that cannot be used: it ends there.
    Unusable,
}

/// The prompt id of the response that starts at `start`: the first `promptId`
/// met following `parentUuid` through the lines of the file.
fn prompt_of(
    start: &Start,
    index: &HashMap<String, Link>,
    links_unreadable: bool,
    walks: &mut Walks<Prompt>,
) -> Prompt {
    let memo = Walks::<Prompt>::holds_for(start, index);
    let mut passed: Vec<String> = Vec::new();
    if let Member::Is(uuid) = &start.uuid {
        passed.push(uuid.clone());
    }
    let reached = walk_to_prompt(
        start,
        index,
        links_unreadable,
        memo.then_some(&walks.found),
        &mut passed,
    );
    if memo {
        walks.keep(passed, &reached);
    }
    reached
}

/// The walk of [`prompt_of`]; `passed` takes the lines it goes on to.
fn walk_to_prompt(
    start: &Start,
    index: &HashMap<String, Link>,
    links_unreadable: bool,
    known: Option<&HashMap<String, Prompt>>,
    passed: &mut Vec<String>,
) -> Prompt {
    let mut visited: HashSet<&str> = HashSet::new();
    if let Member::Is(uuid) = &start.uuid {
        visited.insert(uuid.as_str());
    }
    let mut link = &start.link;
    loop {
        match &link.prompt {
            Member::Is(text) => {
                return of_a_way(text).map_or(Prompt::Unusable, Prompt::Found);
            }
            Member::Wrong => return Prompt::Unusable,
            Member::Missing => {}
        }
        let parent = match &link.parent {
            Member::Is(parent) => parent,
            Member::Missing => return Prompt::NotReached,
            Member::Wrong => return Prompt::Unusable,
        };
        if !visited.insert(parent.as_str()) {
            return Prompt::NotReached;
        }
        let Some(next) = index.get(parent.as_str()) else {
            return if links_unreadable {
                Prompt::Unusable
            } else {
                Prompt::NotReached
            };
        };
        if let Some(reached) = known.and_then(|known| known.get(parent.as_str())) {
            return reached.clone();
        }
        passed.push(parent.clone());
        link = next;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_file_that_is_gone_when_it_is_read_is_counted_and_is_no_error() {
        let mut found = Found::default();
        let gone = Path::new("/nonexistent-tokenprobe-test-directory/not-there.jsonl");
        read_file(gone, &Repos::default(), &mut found).expect("no error");
        assert_eq!(found.files_gone, 1);
        assert!(found.facts.is_empty() && found.unreadable.is_empty());
    }

    #[test]
    fn the_session_of_a_file_is_the_first_the_ledger_accepts_that_a_line_names() {
        assert_eq!(session_of(b"not json"), None);
        assert_eq!(session_of(b"[]"), None);
        assert_eq!(session_of(br#"{"type":"user"}"#), None);
        assert_eq!(session_of(br#"{"sessionId":7}"#), None);
        assert_eq!(session_of(br#"{"sessionId":""}"#), None);
        assert_eq!(
            session_of(br#"{"sessionId":"s1","type":"user"}"#),
            Some(SessionId::try_from("s1").expect("valid"))
        );
    }

    #[test]
    fn a_time_that_is_not_a_time_is_an_unreadable_line_that_names_the_member() {
        // The reading of a time is `infra::rfc3339`'s, and is tested there; what
        // this adapter adds is the member's name in front of the reason.
        let mut placement = Placement::of(Path::new("s.jsonl"));
        let line = br#"{"type":"assistant","uuid":"u","parentUuid":null,"timestamp":"2026-12-02","sessionId":"s","requestId":"r","message":{"id":"m","model":"x","usage":{"input_tokens":1,"output_tokens":1,"cache_read_input_tokens":1,"cache_creation_input_tokens":1}}}"#;
        match read_line(line, &mut placement) {
            Read::Line {
                kind: Kind::Unreadable(reason),
                ..
            } => assert_eq!(reason, "`timestamp` is not YYYY-MM-DDTHH:MM:SS[.fraction]Z"),
            _ => panic!("the line should be unreadable"),
        }
    }

    #[test]
    fn a_subagent_record_is_named_agent_id_in_a_directory_named_subagents() {
        let agent = |path: &str| subagent_of(Path::new(path)).map(|sub| (sub.agent, sub.meta_path));
        assert_eq!(
            agent("p/s/subagents/agent-a1.jsonl"),
            Some((
                Some(AgentId::try_from("a1").expect("valid")),
                PathBuf::from("p/s/subagents/agent-a1.meta.json")
            ))
        );
        assert!(agent("p/s/agent-a1.jsonl").is_none());
        assert!(agent("p/s/subagents/other.jsonl").is_none());
        // A name with an id the ledger refuses is still a subagent's file.
        assert_eq!(
            agent("p/s/subagents/agent-.jsonl"),
            Some((None, PathBuf::from("p/s/subagents/agent-.meta.json")))
        );
    }

    #[test]
    fn a_line_is_refused_for_what_is_wrong_with_it_and_without_quoting_it() {
        let mut placement = Placement::of(Path::new("s.jsonl"));
        for (line, wrong) in [
            (&b"secret-text {"[..], "not valid JSON"),
            (&b"[\"secret-text\"]"[..], "not an object"),
            (&b"   "[..], "empty"),
            (&b"{\"secret-text\":1}"[..], "`type`"),
            (&b"{\"type\":7,\"secret-text\":1}"[..], "`type`"),
        ] {
            let reason = match read_line(line, &mut placement) {
                Read::Refused(reason)
                | Read::Line {
                    kind: Kind::Unreadable(reason),
                    ..
                } => reason,
                _ => panic!("{line:?} should be unreadable"),
            };
            assert!(reason.contains(wrong), "{reason}");
            assert!(!reason.contains("secret-text"), "{reason}");
        }
    }

    #[test]
    fn a_wrong_typed_member_is_wrong_and_a_null_one_is_missing() {
        let head: Head =
            serde_json::from_str(r#"{"type":"user","uuid":5,"parentUuid":null,"promptId":"p"}"#)
                .expect("a head");
        assert_eq!(head.kind, Member::Is("user".to_owned()));
        assert_eq!(head.uuid, Member::Wrong);
        assert_eq!(head.parent_uuid, Member::Missing);
        assert_eq!(head.prompt_id, Member::Is("p".to_owned()));
    }

    /// An assistant line with `mark` as the text of `isApiErrorMessage` (none
    /// when empty), `usage` as the text of `message.usage` and a request id.
    fn marked_line(mark: &str, usage: &str) -> String {
        let mark = if mark.is_empty() {
            String::new()
        } else {
            format!(r#""isApiErrorMessage":{mark},"#)
        };
        format!(
            r#"{{"type":"assistant","uuid":"u","parentUuid":null,{mark}"sessionId":"s","requestId":"r","message":{{"id":"m","model":"<synthetic>","usage":{usage}}}}}"#
        )
    }

    const ZEROS: &str = r#"{"input_tokens":0,"output_tokens":0,"cache_read_input_tokens":0,"cache_creation_input_tokens":0,"cache_creation":{"ephemeral_5m_input_tokens":0,"ephemeral_1h_input_tokens":0}}"#;

    fn kind_of(line: &str) -> Kind {
        let mut placement = Placement::of(Path::new("s.jsonl"));
        match read_line(line.as_bytes(), &mut placement) {
            Read::Line { kind, .. } => kind,
            Read::Refused(reason) => panic!("the line is refused: {reason}"),
        }
    }

    fn unreadable_reason(line: &str) -> String {
        match kind_of(line) {
            Kind::Unreadable(reason) => reason,
            _ => panic!("the line should be unreadable"),
        }
    }

    #[test]
    fn a_marked_line_with_zero_counts_is_an_error_response() {
        assert!(matches!(
            kind_of(&marked_line("true", ZEROS)),
            Kind::ErrorResponse
        ));
    }

    #[test]
    fn a_marked_line_with_counts_missing_is_an_error_response() {
        assert!(matches!(
            kind_of(&marked_line("true", "{}")),
            Kind::ErrorResponse
        ));
        assert!(matches!(
            kind_of(&marked_line("true", r#"{"cache_creation":{}}"#)),
            Kind::ErrorResponse
        ));
    }

    #[test]
    fn a_marked_line_without_a_request_id_is_an_error_response() {
        let line = r#"{"type":"assistant","uuid":"u","parentUuid":null,"isApiErrorMessage":true,"message":{"usage":{"input_tokens":0}}}"#;
        assert!(matches!(kind_of(line), Kind::ErrorResponse));
    }

    #[test]
    fn a_marked_line_that_states_a_count_above_zero_is_unreadable() {
        for (usage, name) in [
            (r#"{"input_tokens":1}"#, "message.usage.input_tokens"),
            (r#"{"output_tokens":1}"#, "message.usage.output_tokens"),
            (
                r#"{"cache_read_input_tokens":1}"#,
                "message.usage.cache_read_input_tokens",
            ),
            (
                r#"{"cache_creation_input_tokens":1}"#,
                "message.usage.cache_creation_input_tokens",
            ),
            (
                r#"{"cache_creation":{"ephemeral_5m_input_tokens":1}}"#,
                "message.usage.cache_creation.ephemeral_5m_input_tokens",
            ),
            (
                r#"{"cache_creation":{"ephemeral_1h_input_tokens":1}}"#,
                "message.usage.cache_creation.ephemeral_1h_input_tokens",
            ),
        ] {
            assert_eq!(
                unreadable_reason(&marked_line("true", usage)),
                format!("`{name}` is above 0 on a line marked as an API error"),
                "{usage}"
            );
        }
    }

    #[test]
    fn a_marked_line_with_no_message_or_no_usage_is_an_error_response() {
        let head = r#"{"type":"assistant","uuid":"u","parentUuid":null,"isApiErrorMessage":true"#;
        assert!(matches!(kind_of(&format!("{head}}}")), Kind::ErrorResponse));
        assert!(matches!(
            kind_of(&format!(r#"{head},"message":{{"id":"m"}}}}"#)),
            Kind::ErrorResponse
        ));
    }

    #[test]
    fn a_marked_line_with_a_cache_creation_that_is_not_an_object_is_unreadable() {
        assert_eq!(
            unreadable_reason(&marked_line("true", r#"{"cache_creation":[1]}"#)),
            "`message.usage.cache_creation` is not an object"
        );
    }

    #[test]
    fn a_mark_that_is_not_a_boolean_on_a_line_without_a_request_id_is_unreadable() {
        let line = r#"{"type":"assistant","uuid":"u","parentUuid":null,"isApiErrorMessage":1,"message":{"usage":{}}}"#;
        assert_eq!(
            unreadable_reason(line),
            "`isApiErrorMessage` is not true or false"
        );
    }

    #[test]
    fn a_marked_line_with_a_count_that_is_not_a_number_is_unreadable_and_names_it() {
        for (usage, name) in [
            (r#"{"input_tokens":"1"}"#, "message.usage.input_tokens"),
            (r#"{"output_tokens":-1}"#, "message.usage.output_tokens"),
            (
                r#"{"cache_creation":{"ephemeral_1h_input_tokens":1.5}}"#,
                "message.usage.cache_creation.ephemeral_1h_input_tokens",
            ),
        ] {
            let reason = unreadable_reason(&marked_line("true", usage));
            assert_eq!(
                reason,
                format!("`{name}` is not a whole number of zero or more")
            );
        }
    }

    #[test]
    fn a_mark_that_is_not_true_or_false_is_unreadable_and_names_the_member() {
        assert_eq!(
            unreadable_reason(&marked_line(r#""true""#, ZEROS)),
            "`isApiErrorMessage` is not true or false"
        );
    }

    #[test]
    fn a_line_marked_false_is_a_call_as_a_line_not_marked_is() {
        let usage = r#"{"input_tokens":1,"output_tokens":1,"cache_read_input_tokens":1,"cache_creation_input_tokens":1}"#;
        assert!(matches!(
            kind_of(&marked_line("false", usage)),
            Kind::Call(_)
        ));
        assert!(matches!(kind_of(&marked_line("", usage)), Kind::Call(_)));
    }

    #[test]
    fn an_object_member_is_not_read_from_an_array() {
        let usage: Usage =
            serde_json::from_str(r#"{"cache_creation":[1,2],"speed":"fast"}"#).expect("a usage");
        assert!(matches!(usage.cache_creation, Member::Wrong));
        assert_eq!(usage.speed, Member::Is("fast".to_owned()));
        assert!(serde_json::from_str::<Obj<Usage>>("[1,2]").is_err());
        assert!(serde_json::from_str::<Obj<Usage>>(r#"{"speed":"fast"}"#).is_ok());
    }

    /// A response line of the agent `a1`, or of the main run when `agent` is
    /// false.
    fn agent_line(agent: bool) -> String {
        let agent = if agent { r#""agentId":"a1","# } else { "" };
        format!(
            r#"{{"type":"assistant","uuid":"u","parentUuid":null,"timestamp":"2026-12-02T00:00:00Z","sessionId":"s",{agent}"requestId":"r","message":{{"id":"m","model":"x","usage":{{"input_tokens":1,"output_tokens":1,"cache_read_input_tokens":1,"cache_creation_input_tokens":1}}}}}}"#
        )
    }

    /// The placement of `agent-a1.jsonl` in a fresh `subagents` directory of
    /// the test `name`, with `meta` as the text of its meta file.
    fn subagent_placement(name: &str, meta: &str) -> Placement {
        let dir = std::env::temp_dir()
            .join("tokenprobe-transcript-unit")
            .join(format!("{name}-{}", std::process::id()))
            .join("subagents");
        fs::create_dir_all(&dir).expect("the directory is created");
        fs::write(dir.join("agent-a1.meta.json"), meta).expect("the meta file is written");
        Placement::of(&dir.join("agent-a1.jsonl"))
    }

    fn agent_name_of(call: &Call) -> Option<&AttributeValue> {
        let name = AttributeName::try_from(kept::AGENT_NAME).expect("valid");
        call.attributes
            .iter()
            .find_map(|(of, value)| (*of == name).then_some(value))
    }

    #[test]
    fn the_agent_type_of_the_meta_file_is_kept_as_the_agent_name_of_its_calls() {
        let mut placement = subagent_placement("agent-type", r#"{"agentType":"Explore"}"#);
        match read_line(agent_line(true).as_bytes(), &mut placement) {
            Read::Line {
                kind: Kind::Call(call),
                ..
            } => assert_eq!(
                agent_name_of(&call),
                Some(&AttributeValue::Text("Explore".to_owned()))
            ),
            _ => panic!("the line should be a call"),
        }
        // A meta file without it gives no name, and the main run has none.
        let mut placement = subagent_placement("no-agent-type", "{}");
        match read_line(agent_line(true).as_bytes(), &mut placement) {
            Read::Line {
                kind: Kind::Call(call),
                ..
            } => assert_eq!(agent_name_of(&call), None),
            _ => panic!("the line should be a call"),
        }
        match kind_of(&agent_line(false)) {
            Kind::Call(call) => assert_eq!(agent_name_of(&call), None),
            _ => panic!("the line should be a call"),
        }
    }

    #[test]
    fn an_agent_type_that_is_not_text_gives_no_name_and_keeps_the_call() {
        let mut placement = subagent_placement("agent-type-wrong", r#"{"agentType":7}"#);
        match read_line(agent_line(true).as_bytes(), &mut placement) {
            Read::Line {
                kind: Kind::Call(call),
                ..
            } => {
                assert_eq!(agent_name_of(&call), None);
                assert!(call.unused_agent_type);
            }
            _ => panic!("the line should be a call"),
        }
    }

    // ---- the records beside the facts (ADR-149) ----

    use crate::reader::domain::made::HowMade;
    use serde_json::{Value, json};

    /// A value that must be found in no record and no reason.
    const SECRET: &str = "secret-text-5d1c";

    /// A line of `kind` with its own id, its parent, the session `s`, and the
    /// members of `more`.
    fn line(kind: &str, uuid: &str, parent: Option<&str>, more: Value) -> String {
        let mut value =
            json!({ "type": kind, "uuid": uuid, "parentUuid": parent, "sessionId": "s" });
        if let (Some(object), Value::Object(more)) = (value.as_object_mut(), more) {
            object.extend(more);
        }
        value.to_string()
    }

    /// A response `request` of the agent `agent` (none: the main run), whose
    /// `message.content` is `content`.
    fn response(
        uuid: &str,
        parent: Option<&str>,
        request: &str,
        agent: Option<&str>,
        content: Value,
    ) -> String {
        let mut more = json!({
            "timestamp": "2026-12-02T00:00:00Z",
            "requestId": request,
            "message": {
                "id": format!("m-{request}"),
                "model": "x",
                "usage": { "input_tokens": 1, "output_tokens": 1,
                           "cache_read_input_tokens": 0, "cache_creation_input_tokens": 0 },
                "content": content
            }
        });
        if let Some(agent) = agent {
            more["agentId"] = json!(agent);
        }
        line("assistant", uuid, parent, more)
    }

    /// A response of the agent `a1` with one text block.
    fn said(uuid: &str, parent: Option<&str>, request: &str) -> String {
        response(
            uuid,
            parent,
            request,
            Some("a1"),
            json!([{ "type": "text", "text": SECRET }]),
        )
    }

    /// A meta user line of `origin`, carrying `prompt`.
    fn meta_line(uuid: &str, parent: &str, origin: Value, prompt: Value) -> String {
        line(
            "user",
            uuid,
            Some(parent),
            json!({ "isMeta": true, "origin": origin, "promptId": prompt,
                    "message": { "content": SECRET } }),
        )
    }

    /// Writes `lines` into a fresh directory of the test `name`: as the record
    /// of the agent `a1` beside a meta file `meta`, or, with none, as a main
    /// session's record; reads it, and gives what was found.
    fn read_lines(name: &str, meta: Option<&str>, lines: &[String]) -> Found {
        let base = std::env::temp_dir()
            .join("tokenprobe-transcript-unit")
            .join(format!("{name}-{}", std::process::id()));
        let (dir, file) = match meta {
            Some(_) => (base.join("subagents"), "agent-a1.jsonl"),
            None => (base, "s.jsonl"),
        };
        fs::create_dir_all(&dir).expect("the directory is created");
        if let Some(meta) = meta {
            fs::write(dir.join("agent-a1.meta.json"), meta).expect("the meta file is written");
        }
        let mut text = lines.join("\n");
        text.push('\n');
        fs::write(dir.join(file), text).expect("the record is written");
        let mut found = Found::default();
        read_file(&dir.join(file), &Repos::default(), &mut found).expect("read");
        found
    }

    fn request(text: &str) -> RequestId {
        RequestId::try_from(text).expect("valid")
    }

    fn agent_id(text: &str) -> AgentId {
        AgentId::try_from(text).expect("valid")
    }

    fn prompt_id(text: &str) -> PromptId {
        PromptId::try_from(text).expect("valid")
    }

    fn call_id(text: &str) -> ToolCallId {
        ToolCallId::try_from(text).expect("valid")
    }

    /// The instructions found, by request id, in the order of the request ids.
    fn answers(found: &Found) -> Vec<(RequestId, Answers)> {
        let mut all: Vec<(RequestId, Answers)> = found
            .instructions
            .iter()
            .map(|given| (given.request().clone(), given.answers().clone()))
            .collect();
        all.sort_by(|a, b| a.0.cmp(&b.0));
        all
    }

    /// A subagent's record whose lines reach each kind of line the walk stops
    /// at, and the instruction each response answers.
    fn every_stop() -> (Vec<String>, Vec<(RequestId, Answers)>) {
        let tool_result = json!({ "content": [{ "type": "tool_result", "tool_use_id": "x", "content": SECRET }] });
        let lines = vec![
            // The opening: a user line with no parent, carrying no prompt id.
            line(
                "user",
                "l1",
                None,
                json!({ "message": { "content": SECRET } }),
            ),
            said("a1", Some("l1"), "r1"),
            // A later instruction of the main run, then a tool's result that
            // carries another prompt id: the result is no instruction.
            meta_line("c1", "a1", json!({ "kind": "coordinator" }), json!("p2")),
            line(
                "user",
                "t1",
                Some("c1"),
                json!({ "promptId": "p3", "message": tool_result }),
            ),
            said("a2", Some("t1"), "r2"),
            // A notice is passed over.
            meta_line(
                "n1",
                "a2",
                json!({ "kind": "task-notification" }),
                json!("p4"),
            ),
            line(
                "user",
                "m1",
                Some("n1"),
                json!({ "isMeta": true, "message": { "content": SECRET } }),
            ),
            said("a3", Some("m1"), "r3"),
            meta_line(
                "e1",
                "a3",
                json!({ "kind": "peer", "from": "a2" }),
                json!("p5"),
            ),
            said("a4", Some("e1"), "r4"),
            line(
                "user",
                "s1",
                None,
                json!({ "isCompactSummary": true, "message": { "content": SECRET } }),
            ),
            said("a5", Some("s1"), "r5"),
            meta_line(
                "u1",
                "a1",
                json!({ "kind": "a-kind-not-known" }),
                json!("p6"),
            ),
            said("a6", Some("u1"), "r6"),
            said("a7", Some("not-in-the-file"), "r7"),
            line(
                "system",
                "x1",
                None,
                json!({ "subtype": "compact_boundary" }),
            ),
            said("a8", Some("x1"), "r8"),
        ];
        let expected = vec![
            (request("r1"), Answers::Opening),
            (request("r2"), Answers::MainRun(Some(prompt_id("p2")))),
            (request("r3"), Answers::MainRun(Some(prompt_id("p2")))),
            (request("r4"), Answers::OtherRun(agent_id("a2"))),
            (request("r5"), Answers::NotReached(WalkEnd::NoParent)),
            (request("r6"), Answers::NotReached(WalkEnd::UnknownOrigin)),
            (request("r7"), Answers::NotReached(WalkEnd::ParentNotInFile)),
            (request("r8"), Answers::NotReached(WalkEnd::Compaction)),
        ];
        (lines, expected)
    }

    #[test]
    fn a_call_of_a_subagent_answers_the_first_instruction_its_links_reach() {
        let (lines, expected) = every_stop();
        let found = read_lines("every-stop", Some(r#"{"toolUseId":"t0"}"#), &lines);
        assert!(found.unreadable.is_empty(), "{:?}", found.unreadable);
        assert_eq!(answers(&found), expected);
        for given in &found.instructions {
            assert_eq!(given.session().as_str(), "s");
            assert_eq!(given.agent(), &agent_id("a1"));
        }
        // The start of the run, from the meta file: the main run when it names
        // no parent.
        assert_eq!(
            found.run_starts,
            vec![RunStart::new(
                SessionId::try_from("s").expect("valid"),
                agent_id("a1"),
                StartedBy::ToolCall {
                    tool_call: call_id("t0"),
                    parent: Parent::Main,
                },
            )]
        );
        let kept = format!("{:?}{:?}", found.instructions, found.run_starts);
        assert!(!kept.contains(SECRET), "{kept}");
    }

    #[test]
    fn the_instruction_does_not_change_with_the_order_of_the_lines() {
        let (mut lines, expected) = every_stop();
        lines.reverse();
        let found = read_lines("every-stop-reversed", Some(r#"{"toolUseId":"t0"}"#), &lines);
        assert_eq!(answers(&found), expected);
    }

    #[test]
    fn the_origin_of_an_instruction_on_a_line_not_of_its_shape_stops_the_walk() {
        let lines = vec![
            line(
                "user",
                "l1",
                None,
                json!({ "message": { "content": SECRET } }),
            ),
            said("a1", Some("l1"), "r1"),
            // A user line of the coordinator that is not meta: not passed over,
            // so the call is not put under the opening before it.
            line(
                "user",
                "c1",
                Some("a1"),
                json!({ "origin": { "kind": "coordinator" }, "promptId": "p2",
                        "message": { "content": SECRET } }),
            ),
            said("a2", Some("c1"), "r2"),
            // A meta line of a peer that is not a user line.
            line(
                "system",
                "e1",
                Some("a1"),
                json!({ "isMeta": true, "origin": { "kind": "peer", "from": "a2" } }),
            ),
            said("a3", Some("e1"), "r3"),
        ];
        let found = read_lines("instruction-origin-off-shape", Some("{}"), &lines);
        assert!(found.unreadable.is_empty(), "{:?}", found.unreadable);
        assert_eq!(
            answers(&found),
            vec![
                (request("r1"), Answers::Opening),
                (request("r2"), Answers::NotReached(WalkEnd::UnknownOrigin)),
                (request("r3"), Answers::NotReached(WalkEnd::UnknownOrigin)),
            ]
        );
    }

    /// A line under this prompt: of a person, or with the result of a tool call.
    fn under(uuid: &str, parent: Option<&str>, prompt: &str, result_of: Option<&str>) -> String {
        let content = result_of.map_or_else(
            || json!(SECRET),
            |id| json!([{ "type": "tool_result", "tool_use_id": id, "content": SECRET }]),
        );
        let more = json!({ "promptId": prompt, "message": { "content": content } });
        line("user", uuid, parent, more)
    }

    /// A response received in this skill, which loads others: the tool call and its skill.
    fn in_skill(uuid: &str, parent: &str, skill: &str, loads: &[(&str, &str)]) -> String {
        let loads = loads.iter().map(|(id, skill)| {
            json!({ "type": "tool_use", "id": id, "name": "Skill",
                    "input": { "skill": skill, "args": SECRET } })
        });
        let line = response(
            uuid,
            Some(parent),
            &format!("r-{uuid}"),
            None,
            loads.collect(),
        );
        let mut line: Value = serde_json::from_str(&line).expect("JSON");
        line["attributionSkill"] = json!(skill);
        line.to_string()
    }

    /// The tool call that loaded the skill of each response, in the order of their ids.
    fn loaded(name: &str, meta: Option<&str>, lines: &[String]) -> Vec<(String, Option<String>)> {
        let found = read_lines(name, meta, lines);
        let skills = found.tool_calls.skills.iter().map(|one| {
            let by = one.loaded_by.as_ref().map(|id| id.as_str().to_owned());
            (one.call.as_str().to_owned(), by)
        });
        let mut skills: Vec<_> = skills.collect();
        skills.sort();
        skills
    }

    fn by(told: &[(&str, Option<&str>)]) -> Vec<(String, Option<String>)> {
        told.iter()
            .map(|(uuid, by)| (format!("r-{uuid}"), by.map(str::to_owned)))
            .collect()
    }

    /// Two prompts of a session: in the first a tool call loads `draft`, in which another loads
    /// `cargo`; the second is one in which a person begins `draft`.
    fn skills_of_a_session() -> Vec<String> {
        vec![
            under("u1", None, "p1", None),
            response(
                "a1",
                Some("u1"),
                "r-a1",
                None,
                json!([{ "type": "tool_use", "id": "t1", "name": "Skill",
                         "input": { "skill": "draft" } }]),
            ),
            under("u2", Some("a1"), "p1", Some("t1")),
            in_skill("a2", "u2", "draft", &[("t2", "cargo")]),
            under("u3", Some("a2"), "p1", Some("t2")),
            in_skill("a3", "u3", "cargo", &[]),
            in_skill("a4", "a3", "draft", &[]),
            under("u4", Some("a4"), "p2", None),
            in_skill("a5", "u4", "draft", &[]),
            in_skill("a6", "a5", "draft", &[("t3", "draft")]),
            under("u5", Some("a6"), "p2", Some("t3")),
            in_skill("a7", "u5", "draft", &[]),
        ]
    }

    /// ADR-167.
    #[test]
    fn the_tool_call_that_loaded_a_skill_is_the_nearest_up_the_links_within_the_prompt() {
        let told = by(&[
            ("a2", Some("t1")),
            ("a3", Some("t2")),
            ("a4", Some("t1")),
            ("a5", None),
            ("a6", None),
            ("a7", Some("t3")),
        ]);
        let mut lines = skills_of_a_session();
        assert_eq!(loaded("skills", None, &lines), told);
        lines.reverse();
        assert_eq!(loaded("skills-reversed", None, &lines), told);
    }

    #[test]
    fn of_two_tool_calls_that_load_one_skill_in_a_prompt_the_nearest_counts() {
        let mut lines = vec![
            under("u1", None, "p1", None),
            in_skill("a1", "u1", "review", &[("t1", "draft")]),
            under("u2", Some("a1"), "p1", Some("t1")),
            in_skill("a2", "u2", "draft", &[("t2", "draft")]),
            under("u3", Some("a2"), "p1", Some("t2")),
            in_skill("a3", "u3", "draft", &[("t3", "draft"), ("t4", "draft")]),
            under("u4", Some("a3"), "p1", Some("t4")),
            in_skill("a4", "u4", "draft", &[]),
        ];
        let mut told = [
            ("a1", None),
            ("a2", Some("t1")),
            ("a3", Some("t2")),
            // Two at once: neither is chosen.
            ("a4", None),
        ];
        assert_eq!(loaded("skills-twice", None, &lines), by(&told));
        // Another tool whose input has a member of that name loads nothing.
        lines[3] = lines[3].replace(r#""name":"Skill""#, r#""name":"Other""#);
        told[2].1 = Some("t1");
        assert_eq!(loaded("skills-other-tool", None, &lines), by(&told));
        // One that loads a skill it does not name is taken for no other, nor is the one above.
        lines[3] = lines[3].replace(r#""name":"Other""#, r#""name":"Skill""#);
        lines[3] = lines[3].replace(r#""skill":"draft""#, r#""skill":7"#);
        told[2].1 = None;
        assert_eq!(loaded("skills-unnamed", None, &lines), by(&told));
    }

    /// Where a member that is needed cannot be used, or the prompt of the tool call is not known,
    /// no tool call is told, and never one above.
    #[test]
    fn what_cannot_be_used_ends_the_way_to_what_loaded_a_skill() {
        let session = skills_of_a_session();
        let of = |name: &str, lines: &[String], call: &str| {
            let told = loaded(name, None, lines).into_iter();
            let mut of_call = told.filter(|(id, _)| *id == format!("r-{call}"));
            of_call.next().and_then(|(_, by)| by)
        };
        let changed = |line: usize, from: &str, to: &str| {
            let mut lines = session.clone();
            assert!(lines[line].contains(from), "{}", lines[line]);
            lines[line] = lines[line].replace(from, to);
            lines
        };
        let prompt = changed(7, r#""promptId":"p2""#, r#""promptId":7"#);
        assert_eq!(of("skills-prompt-wrong", &prompt, "a5"), None);
        let mut unknown = session.clone();
        for line in &mut unknown[..7] {
            *line = line.replace(r#""promptId":"p1""#, r#""promptId":null"#);
        }
        assert_eq!(
            of("skills-prompt-unknown", &unknown, "a4"),
            Some("t1".into())
        );
        assert_eq!(of("skills-prompt-unknown-2", &unknown, "a5"), None);
        let input = changed(9, r#""skill":"draft""#, r#""skill":7"#);
        assert_eq!(of("skills-input-wrong", &input, "a7"), None);
        let found = read_lines("skills-input-counted", None, &input);
        assert_eq!(found.unused.skills, 1);
    }

    /// The record of a subagent that was started with a copy of the session: the copy is read as
    /// the session is, and the calls of the subagent do not go up into it.
    #[test]
    fn a_copy_of_the_session_says_of_a_skill_what_the_session_says() {
        let mut lines = skills_of_a_session();
        lines.truncate(9);
        let session = loaded("skills-original", None, &lines);
        let start = json!([{ "type": "tool_use", "id": "t0", "name": "Agent", "input": {} }]);
        lines.push(response("f1", Some("a5"), "r-f1", None, start));
        lines.push(under("f2", Some("f1"), "p2", Some("t0")));
        lines.push(in_skill("f3", "f2", "draft", &[("t9", "cargo")]));
        lines.push(in_skill("f4", "f3", "cargo", &[]));
        for line in &mut lines {
            *line = line.replace(r#""sessionId":"s""#, r#""sessionId":"s","agentId":"a1""#);
        }
        let meta = r#"{"agentType":"fork","toolUseId":"t0"}"#;
        let told = loaded("skills-fork", Some(meta), &lines);
        assert_eq!(told[..4], session[..]);
        assert_eq!(told[4..], by(&[("f3", None), ("f4", Some("t9"))]));

        // Started where a tool call had loaded the skill: what started it leads there.
        lines.retain(|line| !line.contains(r#""p2""#) && !line.contains("r-a5"));
        let start = lines.iter_mut().find(|line| line.contains("r-f1"));
        let start = start.expect("the response that started it");
        *start = start.replace(r#""parentUuid":"a5""#, r#""parentUuid":"a4""#);
        lines.push(
            under("f2", Some("f1"), "p1", Some("t0"))
                .replace(r#""sessionId":"s""#, r#""sessionId":"s","agentId":"a1""#),
        );
        let told = loaded("skills-fork-2", Some(meta), &lines);
        let all = [("a2", Some("t1")), ("a3", Some("t2")), ("a4", Some("t1"))];
        assert_eq!(told[..3], by(&all));
        assert_eq!(told[3..], by(&[("f3", None), ("f4", Some("t9"))]));
    }

    #[test]
    fn the_way_to_what_loaded_a_skill_goes_past_a_compaction() {
        let mut lines = skills_of_a_session();
        lines.truncate(7);
        lines.push(boundary("b1", tail("a4")));
        lines.push(in_skill("a8", "b1", "draft", &[]));
        // One whose line names nothing of the file: the way ends.
        lines.push(boundary("b2", tail("gone")));
        lines.push(in_skill("a9", "b2", "draft", &[]));
        let told = loaded("skills-compacted", None, &lines);
        assert_eq!(told[3..], by(&[("a8", Some("t1")), ("a9", None)]));
    }

    /// The prompts a subagent's record names are those the session was in meanwhile.
    #[test]
    fn a_prompt_ends_no_way_to_what_loaded_a_skill_in_the_record_of_a_subagent() {
        let mut lines = skills_of_a_session();
        // Received in the skill the subagent was started in, and loaded by no tool call of it.
        lines.push(under("u9", None, "p1", None));
        lines.push(in_skill("a9", "u9", "draft", &[]));
        for line in &mut lines {
            *line = line.replace(r#""sessionId":"s""#, r#""sessionId":"s","agentId":"a1""#);
        }
        let meta = r#"{"agentType":"x","toolUseId":"t0"}"#;
        let told = loaded("skills-agent", Some(meta), &lines);
        assert_eq!(told[3], by(&[("a5", Some("t1"))])[0]);
        assert_eq!(told[6], by(&[("a9", None)])[0]);
    }

    /// Of tool calls asked for together, the links pass one result, and it need not be that of the
    /// one that loaded the skill.
    #[test]
    fn what_loaded_a_skill_is_found_where_the_links_pass_the_result_of_another_tool_call() {
        let lines = [
            under("u1", None, "p1", None),
            in_skill("a1", "u1", "review", &[("t1", "draft")]),
            in_skill("a2", "a1", "review", &[]),
            under("u2", Some("a1"), "p1", Some("t1")),
            under("u3", Some("a2"), "p1", Some("t2")),
            in_skill("a3", "u3", "draft", &[]),
        ];
        let told = by(&[("a1", None), ("a2", None), ("a3", Some("t1"))]);
        assert_eq!(loaded("skills-together", None, &lines), told);
    }

    /// Which lines are a copy cannot be told when the one that starts the subagent has no id that
    /// can be used: then a call could be of either.
    #[test]
    fn what_loaded_a_skill_is_not_told_where_the_copy_cannot_be_told() {
        let start = json!([{ "type": "tool_use", "id": "t0", "name": "Agent", "input": {} }]);
        let mut lines = skills_of_a_session();
        lines.truncate(4);
        let sure = [("a2", Some("t1"))];
        let meta = r#"{"agentType":"fork","toolUseId":"t0"}"#;
        for (name, uuid, told) in [
            ("skills-sure", r#""uuid":"f1""#, sure),
            ("skills-unsure", r#""uuid":7"#, [("a2", None)]),
        ] {
            let started = response("f1", None, "r-f1", None, start.clone());
            let mut lines = lines.clone();
            lines.push(started.replace(r#""uuid":"f1""#, uuid));
            for line in &mut lines {
                *line = line.replace(r#""sessionId":"s""#, r#""sessionId":"s","agentId":"a1""#);
            }
            assert_eq!(loaded(name, Some(meta), &lines), by(&told), "{name}");
        }
    }

    #[test]
    fn a_loop_ends_the_way_to_what_loaded_a_skill() {
        let lines = [
            in_skill("a1", "a2", "draft", &[]),
            in_skill("a2", "a1", "draft", &[]),
        ];
        let told = by(&[("a1", None), ("a2", None)]);
        assert_eq!(loaded("skills-loop", None, &lines), told);
    }

    #[test]
    fn a_skill_that_is_no_text_is_counted_and_the_call_is_kept() {
        let line = in_skill("a1", "u1", "draft", &[]);
        let line = line.replace(r#""attributionSkill":"draft""#, r#""attributionSkill":1"#);
        let found = read_lines("skills-wrong", None, &[line]);
        assert_eq!((found.facts.len(), found.unused.skills), (1, 1));
        assert!(found.tool_calls.skills.is_empty());
    }

    /// A line of `uuid` that marks a compaction, with no parent, naming what
    /// `names` holds.
    fn boundary(uuid: &str, names: Value) -> String {
        let mut more = json!({ "subtype": "compact_boundary" });
        if let (Some(object), Value::Object(names)) = (more.as_object_mut(), names) {
            object.extend(names);
        }
        line("system", uuid, None, more)
    }

    /// The names of a compaction whose preserved segment ends at `uuid`.
    fn tail(uuid: &str) -> Value {
        json!({ "compactMetadata": { "preservedSegment": { "tailUuid": uuid } } })
    }

    /// The compact summary `uuid` under `parent`.
    fn summary(uuid: &str, parent: &str) -> String {
        line(
            "user",
            uuid,
            Some(parent),
            json!({ "isCompactSummary": true, "message": { "content": SECRET } }),
        )
    }

    /// An opening `l1` and its response `r1`, a compaction naming what `names`
    /// holds, and the response `r2` after it.
    fn compacted_once(names: Value) -> Vec<String> {
        vec![
            instruction("l1", None),
            said("a1", Some("l1"), "r1"),
            boundary("b1", names),
            attachment("at1", Some("b1")),
            summary("s1", "at1"),
            said("a2", Some("s1"), "r2"),
        ]
    }

    /// What `r2` of [`compacted_once`] answers.
    fn after_compaction(name: &str, names: Value) -> Answers {
        let found = read_lines(name, Some("{}"), &compacted_once(names));
        assert!(found.unreadable.is_empty(), "{:?}", found.unreadable);
        let answers = answers(&found);
        assert_eq!(answers.len(), 2);
        answers[1].1.clone()
    }

    #[test]
    fn a_call_after_a_compaction_answers_what_the_line_it_names_leads_to() {
        assert_eq!(after_compaction("compaction", tail("a1")), Answers::Opening);
    }

    #[test]
    fn a_later_instruction_before_a_compaction_is_the_one_answered_after_it() {
        let lines = vec![
            instruction("l1", None),
            said("a1", Some("l1"), "r1"),
            meta_line("c1", "a1", json!({ "kind": "coordinator" }), json!("p2")),
            said("a2", Some("c1"), "r2"),
            boundary("b1", tail("a2")),
            summary("s1", "b1"),
            said("a3", Some("s1"), "r3"),
        ];
        let found = read_lines("compaction-after-instruction", Some("{}"), &lines);
        let later = Answers::MainRun(Some(prompt_id("p2")));
        assert_eq!(
            answers(&found),
            vec![
                (request("r1"), Answers::Opening),
                (request("r2"), later.clone()),
                (request("r3"), later),
            ]
        );
    }

    #[test]
    fn the_walk_goes_on_past_a_further_compaction() {
        let lines = vec![
            instruction("l1", None),
            said("a1", Some("l1"), "r1"),
            boundary("b1", tail("a1")),
            summary("s1", "b1"),
            said("a2", Some("s1"), "r2"),
            boundary("b2", tail("a2")),
            summary("s2", "b2"),
            said("a3", Some("s2"), "r3"),
        ];
        let found = read_lines("two-compactions", Some("{}"), &lines);
        assert_eq!(
            answers(&found),
            vec![
                (request("r1"), Answers::Opening),
                (request("r2"), Answers::Opening),
                (request("r3"), Answers::Opening),
            ]
        );
    }

    #[test]
    fn the_logical_parent_is_followed_when_the_tail_is_not_in_the_file() {
        let mut names = tail("not-in-the-file");
        names["logicalParentUuid"] = json!("a1");
        assert_eq!(
            after_compaction("compaction-logical-parent", names),
            Answers::Opening
        );
    }

    #[test]
    fn a_compaction_that_names_no_line_of_the_file_ends_the_walk() {
        let ends = Answers::NotReached(WalkEnd::Compaction);
        assert_eq!(after_compaction("compaction-names-none", json!({})), ends);
        let mut names = tail("not-in-the-file");
        names["logicalParentUuid"] = json!("nor-this");
        assert_eq!(after_compaction("compaction-names-not-held", names), ends);
    }

    /// That both calls of `lines` are read, and only the way of `r2` cannot be used.
    fn only_the_way_of_the_later_call_is_untold(name: &str, lines: &[String]) {
        let found = read_lines(name, Some("{}"), lines);
        assert_eq!(
            answers(&found),
            vec![(request("r1"), Answers::Opening), (request("r2"), UNUSABLE)],
            "{name}"
        );
        assert!(found.unreadable.is_empty(), "{:?}", found.unreadable);
        assert_eq!((found.facts.len(), found.unused.ways), (2, 1), "{name}");
    }

    #[test]
    fn a_name_that_is_not_of_its_type_leaves_the_call_after_the_compaction_untold() {
        for (name, names) in [
            (
                "tail",
                json!({ "logicalParentUuid": "a1",
                    "compactMetadata": { "preservedSegment": { "tailUuid": 7 } } }),
            ),
            (
                "segment",
                json!({ "compactMetadata": { "preservedSegment": "a1" } }),
            ),
            ("metadata", json!({ "compactMetadata": ["a1"] })),
            ("logical-parent", json!({ "logicalParentUuid": 7 })),
            ("blank-tail", tail(" ")),
            ("blank-parent", json!({ "logicalParentUuid": "" })),
        ] {
            let lines = compacted_once(names);
            only_the_way_of_the_later_call_is_untold(&format!("compaction-wrong-{name}"), &lines);
        }
    }

    #[test]
    fn a_line_named_and_not_held_may_be_one_whose_id_cannot_be_read() {
        let mut lines = compacted_once(tail("not-in-the-file"));
        lines.push(json!({ "type": "system", "uuid": 7, "sessionId": "s" }).to_string());
        only_the_way_of_the_later_call_is_untold("compaction-unreadable-link", &lines);
    }

    #[test]
    fn a_line_that_marks_a_compaction_and_has_a_parent_is_followed_by_it() {
        // The line it names comes after it, and would end the walk.
        let mut names = tail("s1");
        names["parentUuid"] = json!("a1");
        assert_eq!(
            after_compaction("compaction-with-a-parent", names),
            Answers::Opening
        );
    }

    #[test]
    fn a_compaction_that_names_a_line_after_it_ends_the_walk() {
        assert_eq!(
            after_compaction("compaction-loop", tail("s1")),
            Answers::NotReached(WalkEnd::ParentNotInFile)
        );
    }

    #[test]
    fn two_lines_of_the_shape_of_an_opening_leave_the_opening_not_unique() {
        let lines = vec![
            line("user", "l1", None, json!({ "promptId": "p1" })),
            said("a1", Some("l1"), "r1"),
            line("user", "l2", None, json!({ "promptId": "p1" })),
            said("a2", Some("l2"), "r2"),
        ];
        let found = read_lines("two-openings", Some("{}"), &lines);
        assert_eq!(
            answers(&found),
            vec![
                (request("r1"), Answers::OpeningNotUnique),
                (request("r2"), Answers::OpeningNotUnique),
            ]
        );
        // The metadata named no tool call.
        assert_eq!(
            found.run_starts.first().map(RunStart::by),
            Some(&StartedBy::NotCarried)
        );
    }

    /// An attachment line of `uuid` under `parent`.
    fn attachment(uuid: &str, parent: Option<&str>) -> String {
        line(
            "attachment",
            uuid,
            parent,
            json!({ "attachment": { "content": SECRET } }),
        )
    }

    /// A user line of `uuid` under `parent`, an instruction carrying no prompt id.
    fn instruction(uuid: &str, parent: Option<&str>) -> String {
        line(
            "user",
            uuid,
            parent,
            json!({ "message": { "content": SECRET } }),
        )
    }

    #[test]
    fn an_opening_under_an_attachment_with_no_parent_is_the_opening() {
        let lines = vec![
            attachment("at1", None),
            instruction("l1", Some("at1")),
            said("a1", Some("l1"), "r1"),
        ];
        let found = read_lines("opening-under-attachment", Some("{}"), &lines);
        assert!(found.unreadable.is_empty(), "{:?}", found.unreadable);
        assert_eq!(answers(&found), vec![(request("r1"), Answers::Opening)]);
    }

    #[test]
    fn an_opening_under_two_attachments_is_the_opening() {
        let lines = vec![
            attachment("at1", None),
            attachment("at2", Some("at1")),
            instruction("l1", Some("at2")),
            said("a1", Some("l1"), "r1"),
        ];
        let found = read_lines("opening-under-two-attachments", Some("{}"), &lines);
        assert!(found.unreadable.is_empty(), "{:?}", found.unreadable);
        assert_eq!(answers(&found), vec![(request("r1"), Answers::Opening)]);
    }

    #[test]
    fn an_opening_under_attachments_is_the_same_whatever_the_order_of_lines() {
        let mut lines = vec![
            attachment("at1", None),
            attachment("at2", Some("at1")),
            instruction("l1", Some("at2")),
            said("a1", Some("l1"), "r1"),
        ];
        lines.reverse();
        let found = read_lines("opening-under-attachments-reversed", Some("{}"), &lines);
        assert!(found.unreadable.is_empty(), "{:?}", found.unreadable);
        assert_eq!(answers(&found), vec![(request("r1"), Answers::Opening)]);
    }

    #[test]
    fn attachments_whose_parent_links_loop_make_no_opening_and_the_read_ends() {
        let lines = vec![
            attachment("at1", Some("at2")),
            attachment("at2", Some("at1")),
            instruction("l1", Some("at2")),
            said("a1", Some("l1"), "r1"),
        ];
        let found = read_lines("attachments-in-a-loop", Some("{}"), &lines);
        assert!(found.unreadable.is_empty(), "{:?}", found.unreadable);
        assert_eq!(
            answers(&found),
            vec![(request("r1"), Answers::NotReached(WalkEnd::ParentNotInFile))]
        );
    }

    #[test]
    fn a_user_line_under_a_line_of_another_kind_is_no_opening() {
        let lines = vec![
            line("system", "x1", None, json!({ "subtype": "a-subtype" })),
            instruction("l1", Some("x1")),
            said("a1", Some("l1"), "r1"),
        ];
        let found = read_lines("user-under-system", Some("{}"), &lines);
        assert!(found.unreadable.is_empty(), "{:?}", found.unreadable);
        assert_eq!(
            answers(&found),
            vec![(request("r1"), Answers::NotReached(WalkEnd::NoParent))]
        );
    }

    #[test]
    fn a_user_line_under_an_attachment_whose_parent_is_not_in_the_file_is_no_opening() {
        let lines = vec![
            attachment("at1", Some("not-in-the-file")),
            instruction("l1", Some("at1")),
            said("a1", Some("l1"), "r1"),
        ];
        let found = read_lines("attachment-parent-not-in-file", Some("{}"), &lines);
        assert!(found.unreadable.is_empty(), "{:?}", found.unreadable);
        assert_eq!(
            answers(&found),
            vec![(request("r1"), Answers::NotReached(WalkEnd::ParentNotInFile))]
        );
    }

    #[test]
    fn in_a_file_holding_a_copy_the_result_of_the_starting_tool_call_is_the_opening() {
        let lines = vec![
            // The copy: the top line of the starting run, with a prompt id, and
            // its response holding the starting `tool_use`, written as `a1`'s.
            line("user", "k0", None, json!({ "promptId": "p0" })),
            response(
                "k1",
                Some("k0"),
                "r0",
                Some("a1"),
                json!([{ "type": "tool_use", "id": "t0", "name": "Agent",
                         "input": { "prompt": SECRET } }]),
            ),
            // The run's own instruction: the result of that `tool_use`.
            line(
                "user",
                "o1",
                Some("k1"),
                json!({ "message": { "content": [{ "type": "tool_result", "tool_use_id": "t0" }] } }),
            ),
            said("b1", Some("o1"), "r1"),
        ];
        let meta = r#"{"toolUseId":"t0","parentAgentId":"b0"}"#;
        let found = read_lines("fork", Some(meta), &lines);
        assert_eq!(
            answers(&found),
            vec![
                (request("r0"), Answers::Copied),
                (request("r1"), Answers::Opening),
            ]
        );
        // The copied `tool_use` is a tool use of the copying run, never of the
        // parent's.
        assert_eq!(
            found.tool_uses,
            vec![TranscriptToolUse::new(
                CallKey::new(SessionId::try_from("s").expect("valid"), call_id("t0")),
                UsedTool::SubagentStart,
                ToolUseRun::Agent {
                    agent: agent_id("a1"),
                    answers: Answers::Copied,
                },
            )]
        );
        assert_eq!(
            found.run_starts.first().map(RunStart::by),
            Some(&StartedBy::ToolCall {
                tool_call: call_id("t0"),
                parent: Parent::Agent(agent_id("b0")),
            })
        );
    }

    #[test]
    fn the_tool_calls_of_the_main_run_are_read_with_the_prompt_of_their_response() {
        let lines = vec![
            line("user", "l1", None, json!({ "promptId": "p1" })),
            response(
                "a1",
                Some("l1"),
                "r1",
                None,
                json!([
                    { "type": "text", "text": SECRET },
                    { "type": "tool_use", "id": "t1", "name": "Bash",
                      "input": { "command": SECRET } },
                    { "type": "tool_use", "id": "t3", "name": "Edit",
                      "input": { "file_path": SECRET } }
                ]),
            ),
            // A second line of the same response, a repeat of its fact, holding
            // the next block.
            response(
                "a2",
                Some("a1"),
                "r1",
                None,
                json!([{ "type": "tool_use", "id": "t2", "name": "SendMessage",
                         "input": { "to": "a1", "message": SECRET } }]),
            ),
        ];
        let found = read_lines("main-tool-uses", None, &lines);
        assert!(found.unreadable.is_empty(), "{:?}", found.unreadable);
        assert_eq!(found.repeated, 1);
        let main = ToolUseRun::Main {
            prompt: CarriedPrompt::Carried(prompt_id("p1")),
        };
        let key = |id: &str| CallKey::new(SessionId::try_from("s").expect("valid"), call_id(id));
        assert_eq!(
            found.tool_uses,
            vec![TranscriptToolUse::new(
                key("t2"),
                UsedTool::SubagentMessage {
                    to: Addressee::Agent(agent_id("a1")),
                },
                main,
            ),]
        );
        // No instruction and no start in the main run's file.
        assert!(found.instructions.is_empty() && found.run_starts.is_empty());
        let kept = format!("{:?}", found.tool_uses);
        assert!(!kept.contains(SECRET), "{kept}");
    }

    /// The line of a result: `result` is its `toolUseResult`, and `answered`
    /// the ids its `tool_result` blocks answer. It names the agent `agent`
    /// (none: the main run).
    fn result_line(answered: &[&str], result: &Value, agent: Option<&str>) -> String {
        let blocks: Vec<Value> = answered
            .iter()
            .map(|id| json!({ "type": "tool_result", "tool_use_id": id, "content": SECRET }))
            .collect();
        let mut more = json!({ "toolUseResult": result, "message": { "content": blocks } });
        if let Some(agent) = agent {
            more["agentId"] = json!(agent);
        }
        line("user", "u1", None, more)
    }

    /// The commits a record says tool calls made: the tool call, the hash and
    /// how it came about.
    fn makings(found: &Found) -> Vec<(&str, &str, Option<HowMade>)> {
        let each = found.tool_calls.made.iter();
        each.map(|made| {
            let commit = &made.commit;
            (made.tool_call.as_str(), commit.hash.as_str(), commit.how)
        })
        .collect()
    }

    /// The result of a tool call that says it made this commit, with what else
    /// such a result holds.
    fn made_result(commit: Value) -> Value {
        json!({ "stdout": SECRET, "gitOperation": {
            "commit": commit, "branch": { "action": "merged", "ref": SECRET } } })
    }

    #[test]
    fn the_commit_a_result_names_is_read_with_the_tool_call_the_line_answers() {
        let cases = [
            ("committed", json!("committed"), Some(HowMade::New)),
            ("amended", json!("amended"), Some(HowMade::Amended)),
            (
                "picked",
                json!("cherry-picked"),
                Some(HowMade::CherryPicked),
            ),
            ("unknown", json!("squashed"), None),
            ("not-text", json!(7), None),
            ("no-kind", Value::Null, None),
        ];
        for (name, kind, how) in cases {
            let result = made_result(json!({ "sha": "a1b2c3d", "kind": kind }));
            let lines = vec![result_line(&["t1"], &result, None)];
            let found = read_lines(&format!("made-{name}"), None, &lines);
            assert!(found.unreadable.is_empty(), "{:?}", found.unreadable);
            assert_eq!(makings(&found), vec![("t1", "a1b2c3d", how)], "{name}");
            assert_eq!((found.unused.commits, found.other_kinds), (0, 1), "{name}");
            let kept = format!("{:?}", found.tool_calls);
            assert!(!kept.contains(SECRET), "{kept}");
        }
    }

    #[test]
    fn a_commit_of_a_subagents_record_is_read_the_same_way() {
        let result = made_result(json!({ "sha": "a1b2c3d", "kind": "committed" }));
        let lines = vec![result_line(&["t1"], &result, Some("a1"))];
        let found = read_lines("made-subagent", Some("{}"), &lines);
        assert!(found.unreadable.is_empty(), "{:?}", found.unreadable);
        assert_eq!(makings(&found), vec![("t1", "a1b2c3d", Some(HowMade::New))]);
    }

    /// The hash is handed over as it is given: whether it is one is asked where
    /// it becomes a value of the core.
    #[test]
    fn a_text_that_is_no_hash_is_handed_over_as_it_is() {
        let result = made_result(json!({ "sha": "not a hash" }));
        let lines = vec![result_line(&["  "], &result, None)];
        let found = read_lines("made-as-given", None, &lines);
        assert_eq!(makings(&found), vec![("  ", "not a hash", None)]);
        assert_eq!(found.unused.commits, 0);
    }

    #[test]
    fn a_result_that_names_no_commit_says_nothing_and_one_that_cannot_be_used_is_counted() {
        let commit = json!({ "sha": "a1b2c3d", "kind": "committed" });
        let cases = [
            ("a-text", vec!["t1"], json!("the tool failed"), 0),
            ("no-operation", vec!["t1"], json!({ "stdout": SECRET }), 0),
            (
                "a-branch-alone",
                vec!["t1"],
                json!({ "gitOperation": { "branch": { "ref": SECRET } } }),
                0,
            ),
            (
                "operation-no-object",
                vec!["t1"],
                json!({ "gitOperation": SECRET }),
                1,
            ),
            (
                "commit-no-object",
                vec!["t1"],
                made_result(json!("a1b2c3d")),
                1,
            ),
            (
                "no-sha",
                vec!["t1"],
                made_result(json!({ "kind": "committed" })),
                1,
            ),
            (
                "sha-no-text",
                vec!["t1"],
                made_result(json!({ "sha": 7 })),
                1,
            ),
            ("no-result-block", vec![], made_result(commit.clone()), 1),
            (
                "two-result-blocks",
                vec!["t1", "t2"],
                made_result(commit.clone()),
                1,
            ),
            ("no-id", vec![""], made_result(commit.clone()), 1),
        ];
        for (name, answered, result, unusable) in cases {
            let lines = vec![result_line(&answered, &result, None)];
            let found = read_lines(&format!("made-none-{name}"), None, &lines);
            assert!(found.unreadable.is_empty(), "{:?}", found.unreadable);
            assert_eq!(makings(&found), vec![], "{name}");
            assert_eq!(found.unused.commits, unusable, "{name}");
        }
        // A message that cannot be used answers no tool call.
        let more = json!({ "toolUseResult": made_result(commit), "message": 7 });
        let found = read_lines("made-no-message", None, &[line("user", "u1", None, more)]);
        assert_eq!((makings(&found), found.unused.commits), (vec![], 1));
    }

    /// What JSON can write and serde_json can make no value of.
    const NO_VALUE: [&str; 2] = [r#""\ud800""#, "1e999"];

    /// The line with `written` put, as it is, where it holds the text `?`.
    fn with_written(line: &str, written: &str) -> String {
        line.replace(r#""?""#, written)
    }

    /// ADR-162: what a tool wrote is not read, so it takes nothing off the
    /// fact beside it, and counts as nothing.
    #[test]
    fn what_is_not_read_of_a_result_cannot_take_the_commit_from_it() {
        for (number, written) in NO_VALUE.into_iter().enumerate() {
            let result = json!({ "stdout": "?", "gitOperation": {
                "commit": { "sha": "a1b2c3d", "kind": "committed", "more": "?" },
                "branch": { "ref": "?" } } });
            let lines = vec![with_written(&result_line(&["t1"], &result, None), written)];
            let found = read_lines(&format!("unread-result-{number}"), None, &lines);
            assert!(found.unreadable.is_empty(), "{:?}", found.unreadable);
            assert_eq!(makings(&found), vec![("t1", "a1b2c3d", Some(HowMade::New))]);
            assert_eq!(found.unused.commits, 0, "{written}");
            // How it came about in no text is left unsaid, and the commit kept.
            let result = made_result(json!({ "sha": "a1b2c3d", "kind": "?" }));
            let lines = vec![with_written(&result_line(&["t1"], &result, None), written)];
            let found = read_lines(&format!("unread-kind-{number}"), None, &lines);
            assert_eq!(makings(&found), vec![("t1", "a1b2c3d", None)], "{written}");
            assert_eq!(found.unused.commits, 0, "{written}");
            // A result that is no object says nothing, whatever it is.
            let lines = vec![with_written(
                &result_line(&["t1"], &json!("?"), None),
                written,
            )];
            let found = read_lines(&format!("unread-text-{number}"), None, &lines);
            assert!(found.unreadable.is_empty(), "{:?}", found.unreadable);
            assert_eq!((makings(&found), found.unused.commits), (vec![], 0));
            // The block of the result holds the output as well. The reading of
            // the calls reads the line apart, and is not asked here.
            let commit = json!({ "sha": "a1b2c3d", "kind": "committed" });
            let more = json!({ "toolUseResult": made_result(commit), "message": { "content": [
                { "type": "tool_result", "tool_use_id": "t1", "content": "?" } ] } });
            let lines = vec![with_written(&line("user", "u1", None, more), written)];
            let found = read_lines(&format!("unread-block-{number}"), None, &lines);
            assert_eq!(makings(&found), vec![("t1", "a1b2c3d", Some(HowMade::New))]);
            assert_eq!(found.unused.commits, 0, "{written}");
        }
    }

    #[test]
    fn what_is_not_read_of_a_result_cannot_take_the_tool_calls_of_the_line() {
        for (number, written) in NO_VALUE.into_iter().enumerate() {
            let result = json!({ "stdout": "?" });
            let asking = json!({ "requestId": "r1", "toolUseResult": result, "message": {
                "content": [{ "type": "tool_use", "id": "t1", "name": "Bash" }] } });
            let notice = json!({ "promptId": "p1", "toolUseResult": result,
                "origin": { "kind": NOTICE },
                "message": { "content": format!("{OPEN}t1{CLOSE}") } });
            let lines = vec![
                with_written(&line("assistant", "a1", None, asking), written),
                with_written(&line("user", "u1", None, notice), written),
            ];
            let found = read_lines(&format!("unread-calls-{number}"), None, &lines);
            let asked: Vec<&str> = found
                .tool_calls
                .asked
                .iter()
                .map(|asked| asked.tool_call.as_str())
                .collect();
            assert_eq!(asked, ["t1"], "{written}");
            assert_eq!(found.tool_calls.notices.len(), 1, "{written}");
        }
    }

    #[test]
    fn a_member_the_records_need_that_is_not_an_id_makes_the_line_unreadable() {
        let cases = [(
            "tool-use-id",
            json!([{ "type": "tool_use", "id": 7, "name": "Agent", "input": {} }]),
            "`message.content.id`",
        )];
        for (name, content, member) in cases {
            let lines = vec![
                line("user", "l1", None, json!({ "promptId": "p1" })),
                response("a1", Some("l1"), "r1", None, content),
            ];
            let found = read_lines(name, None, &lines);
            assert!(
                found.facts.is_empty() && found.tool_uses.is_empty(),
                "{name}"
            );
            let reasons: Vec<&str> = found
                .unreadable
                .iter()
                .map(UnreadableInput::reason)
                .collect();
            assert_eq!(reasons.len(), 1, "{name}");
            assert!(reasons[0].contains(member), "{name}: {reasons:?}");
            assert!(!reasons[0].contains(SECRET), "{name}");
        }
        // An addressee that is not an id costs the addressee, not the call.
        let content = json!([{ "type": "tool_use", "id": "t1", "name": "SendMessage",
                               "input": { "to": 7, "message": SECRET } }]);
        let lines = vec![
            line("user", "l1", None, json!({ "promptId": "p1" })),
            response("a1", Some("l1"), "r1", None, content),
        ];
        let found = read_lines("addressee", None, &lines);
        assert!(found.unreadable.is_empty(), "{:?}", found.unreadable);
        assert_eq!((found.facts.len(), found.unused.addressees), (1, 1));
        // The tool call of a meta file that is not an id: no start, and every
        // line of the record unreadable, naming it.
        let lines = vec![
            line("user", "l1", None, json!({})),
            said("a1", Some("l1"), "r1"),
        ];
        let found = read_lines("meta-tool-use-id", Some(r#"{"toolUseId":7}"#), &lines);
        assert!(found.run_starts.is_empty() && found.instructions.is_empty());
        assert_eq!(found.unreadable.len(), 1);
        assert!(found.unreadable[0].reason().contains("`toolUseId`"));
    }

    #[test]
    fn an_instruction_line_whose_ids_cannot_be_used_leaves_the_response_untold() {
        for (name, origin, prompt) in [
            (
                "coordinator-prompt",
                json!({ "kind": "coordinator" }),
                json!(7),
            ),
            (
                "peer-sender",
                json!({ "kind": "peer", "from": "" }),
                json!("p1"),
            ),
            (
                "coordinator-blank",
                json!({ "kind": "coordinator" }),
                json!(" "),
            ),
            (
                "peer-blank",
                json!({ "kind": "peer", "from": " " }),
                json!("p1"),
            ),
        ] {
            let lines = vec![
                line("user", "l1", None, json!({})),
                said("a0", Some("l1"), "r0"),
                meta_line("c1", "a0", origin, prompt),
                said("a1", Some("c1"), "r1"),
            ];
            let found = read_lines(name, Some(r#"{"toolUseId":"t0"}"#), &lines);
            assert_eq!(
                answers(&found),
                vec![(request("r0"), Answers::Opening), (request("r1"), UNUSABLE)],
                "{name}"
            );
            assert!(found.unreadable.is_empty(), "{:?}", found.unreadable);
            assert_eq!((found.facts.len(), found.unused.ways), (2, 1), "{name}");
        }
    }

    #[test]
    fn a_message_that_names_no_sender_is_no_instruction_and_is_not_counted() {
        let lines = vec![
            line("user", "l1", None, json!({})),
            said("a0", Some("l1"), "r0"),
            meta_line("e1", "a0", json!({ "kind": "peer" }), json!("p1")),
            said("a1", Some("e1"), "r1"),
        ];
        let found = read_lines("peer-of-none", Some(r#"{"toolUseId":"t0"}"#), &lines);
        let unknown = Answers::NotReached(WalkEnd::UnknownOrigin);
        assert_eq!(answers(&found)[1], (request("r1"), unknown));
        assert_eq!((found.unreadable.len(), found.unused.ways), (0, 0));
    }

    #[test]
    fn a_copy_on_a_line_whose_id_cannot_be_used_leaves_every_call_of_the_file_untold() {
        let holder = response(
            "k1",
            Some("k0"),
            "r0",
            Some("a1"),
            json!([{ "type": "tool_use", "id": "t0", "name": "Agent", "input": {} }]),
        );
        let mut holder: Value = serde_json::from_str(&holder).expect("a line");
        holder["uuid"] = json!(7);
        // Without the copy, `k0` has the shape of the run's own opening.
        let lines = vec![
            line("user", "k0", None, json!({ "promptId": "p0" })),
            holder.to_string(),
            said("b1", Some("k0"), "r1"),
        ];
        let found = read_lines("unplaced-copy", Some(r#"{"toolUseId":"t0"}"#), &lines);
        assert_eq!(
            answers(&found),
            vec![(request("r0"), UNUSABLE), (request("r1"), UNUSABLE)]
        );
        assert_eq!((found.facts.len(), found.unused.ways), (2, 2));
    }

    #[test]
    fn a_line_that_may_be_a_summary_is_not_taken_for_the_opening() {
        let lines = vec![
            line(
                "user",
                "l1",
                None,
                json!({ "promptId": "p1", "isCompactSummary": "yes" }),
            ),
            said("a1", Some("l1"), "r1"),
        ];
        let found = read_lines("opening-or-summary", Some("{}"), &lines);
        assert_eq!(answers(&found), vec![(request("r1"), UNUSABLE)]);
        assert_eq!((found.facts.len(), found.unused.ways), (1, 1));
    }

    #[test]
    fn no_opening_is_chosen_beside_a_line_that_may_be_one() {
        let lines = vec![
            line("user", "l1", None, json!({ "promptId": "p1" })),
            said("a1", Some("l1"), "r1"),
            line("user", "l2", None, json!({ "isCompactSummary": "yes" })),
            said("a2", Some("l2"), "r2"),
        ];
        let found = read_lines("opening-beside-one", Some("{}"), &lines);
        assert_eq!(
            answers(&found),
            vec![(request("r1"), UNUSABLE), (request("r2"), UNUSABLE)]
        );
        assert_eq!((found.facts.len(), found.unused.ways), (2, 2));
    }

    #[test]
    fn no_opening_is_chosen_beside_a_root_whose_id_cannot_be_used() {
        let mut other: Value =
            serde_json::from_str(&line("user", "l2", None, json!({}))).expect("a line");
        other["uuid"] = json!(7);
        let lines = vec![
            line("user", "l1", None, json!({ "promptId": "p1" })),
            said("a1", Some("l1"), "r1"),
            other.to_string(),
        ];
        let found = read_lines("opening-beside-unplaced", Some("{}"), &lines);
        assert_eq!(answers(&found), vec![(request("r1"), UNUSABLE)]);
        assert_eq!((found.facts.len(), found.unused.ways), (1, 1));
    }

    #[test]
    fn the_opening_of_a_fork_is_told_by_its_result_alone() {
        let holder = json!([{ "type": "tool_use", "id": "t0", "name": "Agent", "input": {} }]);
        let result = json!({ "isCompactSummary": "yes",
            "message": { "content": [{ "type": "tool_result", "tool_use_id": "t0" }] } });
        let lines = vec![
            line("user", "k0", None, json!({ "promptId": "p0" })),
            response("k1", Some("k0"), "r0", Some("a1"), holder),
            line("user", "o1", Some("k1"), result),
            said("b1", Some("o1"), "r1"),
        ];
        let found = read_lines("fork-summary", Some(r#"{"toolUseId":"t0"}"#), &lines);
        assert_eq!(answers(&found)[1], (request("r1"), Answers::Opening));
        assert_eq!(found.unused.ways, 0);
    }

    #[test]
    fn a_response_of_several_lines_whose_way_cannot_be_used_is_counted_once() {
        let lines = vec![
            line("user", "l1", None, json!({})),
            said("a0", Some("l1"), "r0"),
            meta_line("c1", "a0", json!({ "kind": "coordinator" }), json!(7)),
            said("a1", Some("c1"), "r1"),
            said("a2", Some("a0"), "r2"),
            said("a3", Some("a1"), "r1"),
        ];
        let found = read_lines("untold-lines", Some(r#"{"toolUseId":"t0"}"#), &lines);
        assert!(found.unreadable.is_empty(), "{:?}", found.unreadable);
        // Both walks of `r1` end at the line that cannot be used.
        assert_eq!(
            (found.facts.len(), found.repeated, found.unused.ways),
            (3, 1, 1)
        );
    }

    /// The prompt of each fact, by request id.
    fn prompts(found: &Found) -> Vec<(&str, Option<&str>)> {
        found
            .facts
            .iter()
            .map(|fact| {
                let prompt = match fact.prompt() {
                    Measured::Present(id) => Some(id.as_str()),
                    Measured::Absent(_) => None,
                };
                (fact.key().request_id().as_str(), prompt)
            })
            .collect()
    }

    #[test]
    fn a_member_of_the_way_to_a_prompt_that_cannot_be_used_keeps_the_call_with_none() {
        let under = |uuid: &str, more: Value| line("system", uuid, Some("a0"), more);
        for (name, between, parent, own, prompt, ways) in [
            (
                "prompt-type",
                Some(under("x", json!({ "promptId": 7 }))),
                "x",
                None,
                None,
                1,
            ),
            (
                "prompt-id",
                Some(under("x", json!({ "promptId": "" }))),
                "x",
                None,
                None,
                1,
            ),
            (
                "parent",
                Some(under("x", json!({ "parentUuid": 7 }))),
                "x",
                None,
                None,
                1,
            ),
            (
                "uuid",
                Some(under("x", json!({ "uuid": 7 }))),
                "x",
                None,
                None,
                1,
            ),
            (
                "own-parent",
                None,
                "a0",
                Some(("parentUuid", json!(7))),
                None,
                1,
            ),
            (
                "blank-parent",
                Some(under("x", json!({ "parentUuid": " " }))),
                "x",
                None,
                None,
                1,
            ),
            (
                "blank-uuid",
                Some(under("x", json!({ "uuid": " " }))),
                "x",
                None,
                None,
                1,
            ),
            // Its own id is not needed by the way from it.
            (
                "own-uuid",
                None,
                "a0",
                Some(("uuid", json!(7))),
                Some("p1"),
                0,
            ),
        ] {
            let mut later = response("a1", Some(parent), "r1", None, json!([]));
            if let Some((member, value)) = own {
                let mut changed: Value = serde_json::from_str(&later).expect("a line");
                changed[member] = value;
                later = changed.to_string();
            }
            let mut lines = vec![
                line("user", "l1", None, json!({ "promptId": "p1" })),
                response("a0", Some("l1"), "r0", None, json!([])),
            ];
            lines.extend(between);
            lines.push(later);
            let found = read_lines(&format!("prompt-way-{name}"), None, &lines);
            assert!(found.unreadable.is_empty(), "{:?}", found.unreadable);
            assert_eq!(
                prompts(&found),
                vec![("r0", Some("p1")), ("r1", prompt)],
                "{name}"
            );
            assert_eq!(found.unused.ways, ways, "{name}");
        }
    }

    #[test]
    fn a_member_of_the_way_to_an_instruction_that_cannot_be_used_keeps_the_call_untold() {
        let under = |kind: &str, more: Value| line(kind, "x", Some("a0"), more);
        for (name, between) in [
            ("uuid", under("system", json!({ "uuid": 7 }))),
            ("parent", under("system", json!({ "parentUuid": 7 }))),
            ("blank-uuid", under("system", json!({ "uuid": " " }))),
            ("blank-parent", under("system", json!({ "parentUuid": "" }))),
            ("meta", under("user", json!({ "isMeta": "yes" }))),
            (
                "summary",
                under("user", json!({ "isCompactSummary": "yes" })),
            ),
            ("origin", under("user", json!({ "origin": "coordinator" }))),
            (
                "origin-kind",
                under("user", json!({ "origin": { "kind": 7 } })),
            ),
        ] {
            let lines = vec![
                instruction("l1", None),
                said("a0", Some("l1"), "r0"),
                between,
                said("a1", Some("x"), "r1"),
            ];
            let found = read_lines(&format!("answer-way-{name}"), Some("{}"), &lines);
            assert!(found.unreadable.is_empty(), "{:?}", found.unreadable);
            assert_eq!(
                answers(&found),
                vec![(request("r0"), Answers::Opening), (request("r1"), UNUSABLE)],
                "{name}"
            );
            assert_eq!((found.facts.len(), found.unused.ways), (2, 1), "{name}");
        }
    }
}
