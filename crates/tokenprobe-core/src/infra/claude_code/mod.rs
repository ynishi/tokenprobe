//! The adapter for Claude Code: reads the session records the agent writes, the
//! events it exports and the input of its hooks into facts, and writes the
//! settings that name the hooks (ADR-4, ADR-19, ADR-64, REQ-3, REQ-37).
//!
//! This is the only place that knows the provider's words. What it hands to
//! [`crate::app`] is a [`crate::app::ports::TranscriptBatch`], an
//! [`crate::app::ports::EventBatch`] or a [`crate::app::ports::hook::HookRead`] of
//! domain values, so nothing past this module sees a provider's member name.
//!
//! ```text
//! TranscriptFiles::new(path) ──> TranscriptSource::read()      (see `transcript`)
//!                                      │
//!        files ──> lines ──> facts | unreadable inputs | ignored lines
//!
//! decode(body) ──> EventBatch                                   (see `events`)
//!                                      │
//!        body ──> records ──> facts | unreadable inputs | ignored events
//!
//! read_hook_from(input) ──> HookRead                            (see `hook`)
//!                                      │
//!        bytes ──> a mark's input | a sighting's input | a submission's input
//!                  | not taken | unreadable input
//!
//! hook_settings(command, timeout) ──> HookSettings              (see `hook`)
//! ```
//!
//! What is there:
//!
//! - [`TranscriptFiles`]: the session records of a file or a directory, as a
//!   [`crate::app::ports::TranscriptSource`].
//! - [`decode`]: one request body of the log export in the OTLP JSON encoding,
//!   as an [`crate::app::ports::EventBatch`].
//! - [`read_hook`] and [`read_hook_from`]: one input of a hook of a Bash call or of
//!   a prompt submitted, as a [`crate::app::ports::hook::HookRead`] (see "What a
//!   hook reads and keeps").
//! - [`hook_settings`]: the settings that make Claude Code run a command at the
//!   hooks the reader takes, as a [`HookSettings`].
//! - `adapter_id`, `events_adapter_id` and `hook_adapter_id`: the names and
//!   versions the facts each path reads are received under, built once when a
//!   ledger is opened.
//! - `kind_reader`: the [`crate::app::ports::KindReader`] that reads the kind of
//!   a call from the fact of its event (see "The kind of a call").
//! - `ClaudeCodeTraits`: the [`crate::app::ports::TraitReader`] that reads the
//!   name of the agent of a call from the attribute `claude_code.agent_name` of
//!   a fact, and `GENERIC_AGENT`, the name an event gives every agent the user
//!   defined, which is no name (see `traits`).
//!
//! # What is read
//!
//! A record is JSON lines. Each line is read through small private structures
//! that name only the members used, and every other member is ignored, because
//! the provider adds members between versions. Nothing about content is read:
//! no prompt, no tool input or output, no path, no account or organisation id.
//! A member that is an object is read from a JSON object only, never by
//! position from an array.
//!
//! - Every line: `type`, and `uuid`, `parentUuid` and `promptId` (the chain that
//!   gives a call its prompt, ADR-44); and, for the instruction a call of a
//!   subagent's run answers (ADR-109), `isMeta`, `isCompactSummary`,
//!   `origin.kind`, `origin.from`, and of the blocks of `message.content` their
//!   `type`, the `id` of a `tool_use` and the `tool_use_id` of a `tool_result`.
//! - A response's `tool_use` blocks whose `name` is a tool of `TIED_TOOLS`
//!   (`Bash`, `Agent`, `SendMessage`): `id`, `name`, and of `SendMessage`
//!   `input.to` only.
//! - A line of `type` `assistant`: `timestamp`, `sessionId`, `agentId`,
//!   `requestId`, `version`, `requestedModel`, `effort`, `isSidechain`,
//!   `isApiErrorMessage`, `message.id`, `message.model`, `message.stop_reason`
//!   and, in `message.usage`, `input_tokens`, `output_tokens`,
//!   `cache_read_input_tokens`, `cache_creation_input_tokens`,
//!   `cache_creation.ephemeral_5m_input_tokens`,
//!   `cache_creation.ephemeral_1h_input_tokens`, `service_tier`, `speed`,
//!   `inference_geo`, `output_tokens_details.thinking_tokens` and
//!   `server_tool_use.web_search_requests` and `.web_fetch_requests`.
//! - The meta file beside a subagent's record: `parentAgentId`, `agentType`,
//!   the type the agent was started as (such as `Explore`), and `toolUseId`, the
//!   tool call that started the run (REQ-9).
//!
//! A line of `type` `assistant` whose `isApiErrorMessage` is true is an error
//! response (TERM-23), not a call (ADR-58): it yields no fact and is counted
//! apart. If it states a count above zero, it is an unreadable input.
//!
//! # What is kept
//!
//! A fact keeps the key (`message.id`, `requestId`), the session, the model,
//! the run, the time, the four counts, the cache write split, the prompt id and
//! these attributes, each of the type stated:
//!
//! ```text
//! claude_code.version              text      claude_code.thinking_tokens       integer
//! claude_code.requested_model      text      claude_code.web_search_requests   integer
//! claude_code.effort               text      claude_code.web_fetch_requests    integer
//! claude_code.stop_reason          text      claude_code.sidechain             boolean
//! claude_code.service_tier         text
//! claude_code.speed                text
//! claude_code.inference_geo        text
//! claude_code.agent_name           text
//! ```
//!
//! `claude_code.agent_name` is the `agentType` of the meta file, kept with every
//! fact of that subagent's record, and with no fact of the main run; the rules
//! of classification read it (ADR-27, see `traits`). The other attributes are
//! the line's own members.
//!
//! An attribute whose member is not there is not kept; a member that is there
//! with a value of another JSON type is not left out silently: the line is an
//! unreadable input that names the member, and a meta file whose `agentType` is
//! not text makes every line of its record one. A record carries no cost per
//! call, so the fact's reported cost is absent (REQ-4).
//!
//! Records read before `claude_code.agent_name` was kept gave subagent facts
//! without it. Importing such a record again gives facts that differ from the
//! ones the ledger holds in their attributes, and the intake sets the new ones
//! apart as differing (ADR-40, ADR-43). This is accepted before the first
//! release.
//!
//! # What an event reads and keeps
//!
//! [`decode`] reads a delivery of the log export through private structures
//! that name only the members used, and every other member is ignored. Of a
//! record it reads the key of each attribute, and the value only of the
//! attributes below; the attributes of any other kind of event, and any key not
//! listed, are never read into a value. A record is the call event when its
//! attribute `event.name` is `api_request`.
//!
//! - The record: `timeUnixNano`, and the attributes `event.name`, `request_id`,
//!   `session.id`, `model`, `prompt.id`, `agent_id`, `parent_agent_id`,
//!   `input_tokens`, `output_tokens`, `cache_read_tokens`,
//!   `cache_creation_tokens`, `cache_creation_5m_tokens`,
//!   `cache_creation_1h_tokens`, `cost_usd_micros`, `cost_usd`, `query_source`,
//!   `effort`, `speed`, `agent.name`, `duration_ms`, `ttft_ms` and
//!   `event.sequence`.
//! - The resource: the attribute `service.version`.
//!
//! A fact keeps the key (`request_id`), the session, the model, the run, the
//! prompt, the time, the four counts, the cache write split, the reported cost
//! and these attributes, each of the type stated:
//!
//! ```text
//! claude_code.version          text      claude_code.duration_ms      integer
//! claude_code.query_source     text      claude_code.ttft_ms          integer
//! claude_code.effort           text      claude_code.event_sequence   integer
//! claude_code.speed            text
//! claude_code.agent_name       text
//! ```
//!
//! `claude_code.version` is the resource's `service.version`; the others are the
//! record's `query_source`, `effort`, `speed`, `agent.name`, `duration_ms`,
//! `ttft_ms` and `event.sequence`. An attribute that is not there is not kept; one
//! that is there in another encoding than the type stated makes the record an
//! unreadable input that names the key. Nothing that identifies a person, an
//! account, an organisation, a repository, a host or a client, and nothing about
//! content, is read or kept. The same names are used by the transcript adapter
//! for the attributes both paths have, so a reader of a fact need not know which
//! path it came from.
//!
//! # What a hook reads and keeps
//!
//! The names of the members of a hook's input below are those the inputs of
//! Claude Code v2.1.346 carried, as measured (ADR-64). If a later version names a
//! member the reader needs otherwise, every input is an unreadable input, and the
//! tests on hand-written inputs still pass.
//!
//! [`read_hook`] reads a hook's input through a private structure that names only
//! the members used, and every other member is ignored, because the provider adds
//! members between versions. A member that is there with a value of another JSON
//! type is not taken for one that is not there: it is named in the reason of an
//! unreadable input, except `agent_id` and `prompt_id` before a tool call (below).
//!
//! | member | read as | needed |
//! |--------|---------|--------|
//! | `hook_event_name` | which hook it is | always |
//! | `tool_name` | whether the tool is one of `TIED_TOOLS` (before a call) or Bash (after one) | the hooks of a tool call |
//! | `session_id` | the session | always (after the event is one that is taken) |
//! | `cwd` | the working directory, found to be in a repository and never kept | the hooks of a Bash call, not empty; before a call of tokenprobe's three marking tools, read when it is a text that is not empty, to find its worktree (ADR-112) |
//! | `tool_use_id` | the id of the tool call | when it is there |
//! | `agent_id` | the agent that made the call | when it is there (after a call, an id; before one, the run of the tie, and one that is not an id leaves no tie) |
//! | `tool_response` | an object, or a text | PostToolUse |
//! | `tool_response.stdout`, `tool_response.stderr` | the short hashes of git's summary lines in them, and nothing else | when it is an object |
//! | `prompt_id` | the prompt, named by it together with the session | UserPromptSubmit (needed); PreToolUse (kept as carried, not carried, or `unreadable`) |
//! | `tool_input.to` | the agent a message is addressed to (kept as `prompt_id` is) | PreToolUse of `SendMessage` |
//!
//! Not read, whatever they hold: `transcript_path`, `scratchpad_dir`,
//! `tool_input` (the command and the prompt of a subagent included; of
//! `SendMessage`, `to` only is read), `error`, `is_interrupt`, `prompt` (the
//! text of a prompt), `permission_mode`, `effort`, `agent_type`, `duration_ms`, and
//! in a `tool_response` `interrupted`, `isImage` and `bashEditDiff`; and, of the
//! hook of a prompt submitted, `tool_name` as well, and `prompt_id` of the hooks
//! after a call.
//!
//! Before a call of `Agent` or `SendMessage` no directory is read and no
//! repository is opened. Before a call of tokenprobe's own tools (ADR-112,
//! named `mcp__tokenprobe__work_start`, `…work_continue`, `…work_stop` and
//! `…work_say`; `…work_status` writes nothing and is not taken) no member of
//! `tool_input` is read and no repository is opened: the hook keeps the tie of
//! the call (ADR-109) and, under the id of the call alone, the session it was
//! made in (the work tool call), which the server of the tools reads to find the
//! tie. Before the three that mark, the worktree of `cwd` is asked once, as for
//! a prompt submitted, and kept on the tie as the digest a stamp names it by, or
//! as no worktree, or as unreadable when `cwd` is missing, empty, not a text or
//! git could not be asked; before `work_say` no git is run. No path is kept. A `prompt_id` before a tool call that is not an id does
//! not make the input unreadable: the tie of the call is named by the session
//! and the id of the tool call, and the prompt is kept as `unreadable` on it
//! (ADR-109). Nor does an `agent_id` before a tool call that is not an id: the
//! run is not known, so no tie is kept, and the mark of a Bash call, which holds
//! no run, is taken all the same (ADR-61). The output of a call never leaves the reader: what
//! does is the short hashes of the summary lines in it, in the order printed, the
//! standard output first (ADR-60, ADR-64). Nothing is kept of a command, an
//! output, a branch name, a subject, an author or a path, or of the text of a
//! prompt.
//!
//! A call of a tool of `TIED_TOOLS` is taken at PreToolUse, and a Bash call at
//! PostToolUse and PostToolUseFailure. Any other event and any other tool is
//! [`crate::app::ports::hook::HookRead::NotTaken`], and nothing else of such an
//! input is looked at, so a matcher wider than these leaves nothing in the
//! ledger.
//!
//! A prompt submitted is taken at UserPromptSubmit (ADR-101), which is of no tool:
//! the reader reads `session_id` and `prompt_id`, and each is needed and an
//! id; and `cwd`, which is not needed: a `cwd` that is a text and not empty is
//! handed over as the directory the prompt was submitted in, to find its
//! worktree (ADR-106), and one that is missing, empty or not a text as none. An input without `prompt_id`, or with one that is not a text or not an id,
//! or without a session, is an unreadable input (REQ-31), kept and counted as every
//! unreadable input of a hook is (ADR-42); the reason for a missing prompt id is
//! ``"`prompt_id` is missing"``. The text of the prompt (`prompt`) has no member
//! in the structure the input is read through, so it is skipped and never held.
//! What is kept of a prompt submitted is its session and its prompt id, and, in
//! its stamp, the work it is in; the directory is not kept.
//!
//! - A PostToolUseFailure ends the call as failed, and its output is not read
//!   (ADR-61).
//! - A PostToolUse whose `tool_response` is a text ends the call as failed too,
//!   and the text is not read (ADR-76). A Bash call that exits other than 0
//!   reached PostToolUseFailure, whose input has no `tool_response`, as measured
//!   with Claude Code v2.1.346.
//! - A PostToolUse whose `tool_response` is an object without `stdout` and
//!   `stderr` as texts, or is neither an object nor a text, is an unreadable
//!   input, never a call that printed nothing (REQ-31).
//! - `interrupted` is not read: a call that was interrupted keeps the summary
//!   lines it printed.
//!
//! [`read_hook_from`] holds at most 16 MiB of an input. A longer one is read to
//! its end, not held, and is one unreadable input with the digest and size of all
//! of it.
//!
//! An unreadable input is kept by its digest, its size and a reason (ADR-42),
//! never its bytes, and the reason never quotes a value. To find the input,
//! compute the SHA-256 of its bytes and look for it among the unreadable records
//! of the ledger. The reasons are of these kinds:
//!
//! - ``"`<member>` is missing"``, ``"`<member>` is not a text"``,
//!   ``"`<member>` is not an id: …"`` and ``"`cwd` is empty"``: the member is named
//!   (`tool_response.stdout` for one inside `tool_response`) and what is wrong with
//!   it. If the reasons of every input say that one member is missing, the
//!   provider's name for it is not the one the reader uses. ``"`prompt_id` is
//!   missing"`` is the reason of a UserPromptSubmit that carried none: the hook ran
//!   and had no id, which is told from no hook by this record.
//! - ``"`tool_response` is neither an object nor a text"``: it is a number, a list,
//!   or an object that has a member twice.
//! - "the input is not valid UTF-8 (it stops being so at byte N)": the place where
//!   the bytes stop being text, in whatever member it is, read or not.
//! - "the input is not valid JSON (it stops being so at column N)", "the input is
//!   JSON but not an object": what was passed is not a hook input.
//! - "a member that is read appears more than once (it is found at column N)": two
//!   members of the input have one name that is read.
//! - "the hook input is larger than 16 MiB": the limit above.
//! - "the hook input could not be read to its end (`kind`)": the reading failed,
//!   and the kind is the `io::ErrorKind` alone. The digest and the size are those
//!   of what was read.
//!
//! The record of an unreadable input also names the session it belonged to when
//! the bytes of the input still say it: the `session_id` of a hook input that is
//! structured and names one the ledger accepts, and the `session.id` of an event
//! record whose attributes can be scanned. An input that is too long, cut short,
//! not read to its end or not JSON is of no session (ADR-84).
//!
//! [`hook_settings`] gives the fragment of a settings file that makes the hooks
//! above run a command, `{"hooks": {…}}`: PreToolUse with the matcher
//! `Bash|Agent|SendMessage`, the two after a Bash call with the matcher `Bash`,
//! and UserPromptSubmit, which is of no tool and has no matcher, with the names
//! of the events and of the tools the reader reads by.
//!
//! # The kind of a call
//!
//! The attribute `claude_code.query_source` of an event says what the call was
//! for. When the ledger is read, this adapter reads it into the kind of the call
//! ([`crate::domain::kind::EventKind`]) and nothing else of the provider's words
//! for it leaves this module; nothing is stored of the kind, so the list of kinds
//! applies to a ledger already written. The list is one declaration, in the
//! module `kinds`, and these are its values, which were seen by the events only
//! and not in the session record, as measured with Claude Code v2.1.334:
//!
//! ```text
//! claude_code.query_source   what the call was for
//! generate_session_title     the title of a session
//! agent_summary              the summary a subagent leaves
//! compact                    compaction
//! ```
//!
//! - A value of the attribute that the list names is a kind the record does not
//!   carry. The version the list was measured with is output with the result of a
//!   reconciliation.
//! - Any other value is kept as the label of a kind that is not listed, and is
//!   counted as a kind the record carries. The values seen carried by both paths
//!   are not listed: the list says only what is absent from the record.
//! - An event without the attribute states no kind, and is counted as one the
//!   record carries.
//!
//! # What the path of the transcripts may be
//!
//! A path is one file whose name ends in `.jsonl`, or a directory, searched
//! recursively for such files; other files are not records and are ignored
//! without counting, and a symlink is not followed below the path given.
//!
//! # Errors
//!
//! Reading fails ([`crate::app::ports::SourceError`]) only when the files
//! cannot be read at all:
//!
//! - `Io`: the operating system refused a step on the file named in `context`.
//!   Fix the cause (permissions) and run again. A file that was listed and is
//!   gone when it is read is not this error: it is skipped and counted apart
//!   ([`crate::app::ports::Skipped::files_gone`]), as is a last piece of a file
//!   with no line break after it ([`crate::app::ports::Skipped::incomplete_lines`]),
//!   which the next import reads whole.
//! - `NotATranscript`: the path is neither a `.jsonl` file nor a directory (or
//!   does not exist). Give a record file, or the directory that holds them (the
//!   projects directory of the agent, one project's directory or one session's).
//!
//! A line that cannot be read is not an error: it is recorded as an unreadable
//! input (ADR-42) and the rest of the file is read. The reason in the record
//! says what was wrong with the line and never quotes it; to find the line,
//! compute the SHA-256 of its bytes without the line break and look for it in
//! the record file of that name. The record carries the session the file is of
//! (the first `sessionId` a line of it names), so that a measure of another
//! session is not withheld by it (ADR-84).
//!
//! [`decode`] does not fail at all: a record or a body it cannot read is an
//! unreadable input in the batch (ADR-42), kept by the digest and the size of
//! its own bytes. The reason says which key was wrong and never quotes a value.
//! To find the record, compute the SHA-256 of its bytes as the provider wrote
//! them inside the body and look for that digest among the unreadable records of
//! the ledger.

mod events;
mod hook;
mod kinds;
mod shape;
mod tied;
mod traits;
mod transcript;

pub use events::decode;
pub use hook::{HookSettings, hook_settings, read_hook, read_hook_from};
pub use transcript::TranscriptFiles;

pub(crate) use events::adapter_id as events_adapter_id;
pub(crate) use hook::hook_adapter_id;
pub(crate) use kinds::{ClaudeCodeKinds, kind_reader};
pub(crate) use traits::{ClaudeCodeTraits, GENERIC_AGENT};

use crate::app::ports::{AdapterId, AdapterIdError};

/// The name the adapter reads facts under.
const ADAPTER_NAME: &str = "claude-code-transcript";

/// The adapter's name and version, which the ledger keeps with every fact and
/// every unreadable input this adapter received.
///
/// It returns the checked result of [`AdapterId::new`]; for the constants used
/// here that result is always `Ok`, which the test below checks, and the ledger
/// builds it once when it is opened.
pub(crate) fn adapter_id() -> Result<AdapterId, AdapterIdError> {
    AdapterId::new(ADAPTER_NAME, env!("CARGO_PKG_VERSION"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_adapter_is_named_and_versioned_from_the_package() {
        let adapter = adapter_id().expect("valid");
        assert_eq!(adapter.name(), "claude-code-transcript");
        assert_eq!(adapter.version(), env!("CARGO_PKG_VERSION"));
    }
}
