//! The adapter for Claude Code: reads the session records the agent writes and
//! the events it exports into facts (ADR-4, ADR-19, REQ-43, REQ-37).
//!
//! This is the only place that knows the provider's words. What it hands to
//! the rest of the program is a [`crate::reader::ports::TranscriptBatch`] or an
//! [`crate::reader::ports::EventBatch`] of domain values, so nothing past this module sees a provider's member name.
//!
//! ```text
//! TranscriptFiles::new(path) ──> TranscriptSource::read()      (see `transcript`)
//!                                      │
//!        files ──> lines ──> facts | unreadable inputs | ignored lines
//!
//! decode(body) ──> EventBatch                                   (see `events`)
//!                                      │
//!        body ──> records ──> facts | tool calls asked | unreadable inputs | ignored events
//!
//! ```
//!
//! What is there:
//!
//! - [`TranscriptFiles`]: the session records of a file or a directory, as a
//!   [`crate::reader::ports::TranscriptSource`].
//! - [`decode`]: one request body of the log export in the OTLP JSON encoding,
//!   as an [`crate::reader::ports::EventBatch`].
//!
//! # What is read
//!
//! A record is JSON lines. Each line is read through small private structures
//! that name only the members used, and every other member is ignored, because
//! the provider adds members between versions. Nothing about content is read:
//! no prompt, no tool output, no account or organisation id, and of the input of
//! a tool call the addressee of a message and the members that say a place
//! alone. Of the directory a response was received in and of those members, the
//! names of worktrees and those the user gave the repositories are handed on, and
//! no path and no command.
//! Of the result of a tool call, the hash of a commit it names and the word for
//! how that came about are read, and nothing else. The one text looked at is
//! that of a notice of a finished tool call, for the id of the tool call alone.
//! A member that is an object is read from a JSON object only, never by
//! position from an array.
//!
//! - Every line: `type`, and `uuid`, `parentUuid` and `promptId` (the chain that
//!   gives a call its prompt, ADR-44); and, for the instruction a call of a
//!   subagent's run answers (ADR-149), `isMeta`, `isCompactSummary`,
//!   `origin.kind`, `origin.from`, and of the blocks of `message.content` their
//!   `type`, the `id` of a `tool_use` and the `tool_use_id` of a `tool_result`;
//!   and, of a line that marks a compaction, `subtype`, `logicalParentUuid` and
//!   `compactMetadata.preservedSegment.tailUuid` (ADR-160).
//! - A response's `tool_use` blocks: `id` and `name`, of every tool; of
//!   `SendMessage` `input.to` besides; and of the `input` of every tool
//!   `file_path`, `path`, `notebook_path` and `command`, when they are texts,
//!   for the names of worktrees and of repositories in them (see `site`).
//! - A line whose `toolUseResult` is an object: of its `gitOperation.commit`,
//!   `sha` and `kind`, and then the `tool_use_id` of the one `tool_result` block
//!   of the line.
//! - A line whose `origin.kind` is `task-notification` and that has no
//!   `agentId`: `sessionId`, `promptId`, and in its text what stands in
//!   `<tool-use-id>`.
//! - A line of `type` `assistant`: `timestamp`, `sessionId`, `agentId`,
//!   `requestId`, `version`, `requestedModel`, `effort`, `isSidechain`,
//!   `isApiErrorMessage`, `message.id`, `message.model`, `message.stop_reason`
//!   and, in `message.usage`, `input_tokens`, `output_tokens`,
//!   `cache_read_input_tokens`, `cache_creation_input_tokens`,
//!   `cache_creation.ephemeral_5m_input_tokens`,
//!   `cache_creation.ephemeral_1h_input_tokens`, `service_tier`, `speed`,
//!   `inference_geo`, `output_tokens_details.thinking_tokens` and
//!   `server_tool_use.web_search_requests` and `.web_fetch_requests`.
//! - A line with a `requestId`: `gitBranch` and `cwd`, where it was received.
//!   A response also: `attributionSkill`, the skill it was received in. Of the
//!   `input` of the tool `Skill` the name of the skill it loads, `skill`, by which
//!   the tool call that loaded the skill of a response is found (ADR-167).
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
//! fact of that subagent's record, and with no fact of the main run. The other attributes are
//! the line's own members.
//!
//! An attribute whose member is not there is not kept; a member that is there
//! with a value of another JSON type is not left out silently: the line is an
//! unreadable input that names the member. A meta file whose `agentType` is not
//! text is one exception: its calls are read with no name, and counted as values
//! that could not be used. The members that only lead to the prompt a call served
//! are the other: one that cannot be used leaves the call with no prompt, or
//! with no instruction told, and the call is counted (ADR-161, see
//! `transcript`). A record carries no cost per call, so the fact's reported cost
//! is absent (REQ-4).
//!
//! # What an event reads and keeps
//!
//! [`decode`] reads a delivery of the log export through private structures
//! that name only the members used, and every other member is ignored. Of a
//! record it reads the key of each attribute, and the value only of the
//! attributes below; the attributes of any other kind of event, and any key not
//! listed, are never read into a value. A record is the call event when its
//! attribute `event.name` is `api_request`, and the result of a tool call when
//! it is `tool_result`.
//!
//! - Of the result of a tool call: the attributes `event.name`, `tool_use_id`
//!   and `request_id`, and no other (ADR-170). They say which call asked for the
//!   tool call; the name of the tool is not read.
//! - The call event: `timeUnixNano`, and the attributes `event.name`, `request_id`,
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
//! unreadable input that names the key; the cost and `agent.name` are left out
//! and counted instead (see `events`). Nothing that identifies a person, an
//! account, an organisation, a repository, a host or a client, and nothing about
//! content, is read or kept. The same names are used by the transcript adapter
//! for the attributes both paths have, so a reader of a fact need not know which
//! path it came from.
//!
//! # What the path of the transcripts may be
//!
//! A path is one file whose name ends in `.jsonl`, or a directory, searched
//! recursively for such files; other files are not records and are ignored
//! without counting, and a symlink is not followed below the path given.
//!
//! # Errors
//!
//! Reading fails ([`crate::reader::ports::SourceError`]) only when the files
//! cannot be read at all:
//!
//! - `Io`: the operating system refused a step on the path given, named in
//!   `context`. Fix the cause (permissions) and run again. A file or a
//!   directory below the path that cannot be read is no error: it is named with
//!   the reason in the batch, and the rest is read. A file that was listed and is
//!   gone when it is read is not this error: it is skipped and counted apart
//!   ([`crate::reader::ports::Skipped::files_gone`]), as is a last piece of a file
//!   with no line break after it ([`crate::reader::ports::Skipped::incomplete_lines`]),
//!   which the next import reads whole.
//! - `NotATranscript`: the path is neither a `.jsonl` file nor a directory (or
//!   does not exist). Give a record file, or the directory that holds them (the
//!   projects directory of the agent, one project's directory or one session's).
//!
//! A line that cannot be read is not an error: it is recorded as an unreadable
//! input (ADR-42) and the rest of the file is read. The reason in the record
//! says what was wrong with the line and never quotes it; to find the line,
//! compute the SHA-256 of its bytes without the line break and look for it in
//! the record file of that name.
//!
//! [`decode`] does not fail at all: a record or a body it cannot read is an
//! unreadable input in the batch (ADR-42), kept by the digest and the size of
//! its own bytes. The reason says which key was wrong and never quotes a value.
//! To find the record, compute the SHA-256 of its bytes as the provider wrote
//! them inside the body and look for that digest among the unreadable records of
//! the ledger.

mod events;
mod made;
mod shape;
mod site;
mod tied;
mod transcript;

pub use events::decode;
pub use transcript::TranscriptFiles;
