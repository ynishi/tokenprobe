//! What tokenprobe knows of Claude Code, and the only place that knows its words: the session
//! records it writes, the events it sends, the hooks it runs and the settings it reads. What is read
//! becomes values of the core, so nothing past this module sees a member of the provider's.
//!
//! ```text
//! a session record ─> record ─┐
//!                             ├─> facts ─> intake::Told ─> the use cases of the core
//! a body of events ─> event ──┘
//! the input of a hook ─> hook ─> what happened, by ids alone     what to answer ─> hook ─> JSON
//! the input of a hook sent to `listen` ─> stand ─> where it ran, by names alone ─> intake::Told
//! what is wanted ─> settings ─> the settings file, the MCP server
//! ```
//!
//! | module | holds |
//! |---|---|
//! | [`record`] | the session records, read one file at a time, or on as they grow |
//! | [`event`] | one body of the log export |
//! | [`facts`] | what one source told, put together as calls and subagents |
//! | [`provider`] | what is known of Claude Code and stands in none of these |
//! | [`hook`] | the input and the answer of a hook |
//! | [`stand`] | what a hook that is sent to `listen` says of a place |
//! | [`settings`] | what is wanted in Claude Code, and the changing of it |
//! | [`repos`] | which directory is which repository |
//! | [`time`] | times as text |
//!
//! # What is read of a session record
//!
//! A record is JSON lines. Each line is read through small private structures that name only the
//! members used, and every other member is ignored, because the provider adds members between
//! versions. No prompt, no output of a tool, no account and no organisation id is read. A member that
//! is an object is read from a JSON object only, never by position from an array.
//!
//! - Every line: `type`, `uuid`, `parentUuid` and `promptId` (the chain that gives a call its prompt,
//!   ADR-44); for the instruction a call of a subagent answers (ADR-149) `isMeta`,
//!   `isCompactSummary`, `origin.kind`, `origin.from`, and of the blocks of `message.content` their
//!   `type`, the `id` of a `tool_use` and the `tool_use_id` of a `tool_result`; and of a line that
//!   marks a compaction `subtype`, `logicalParentUuid` and
//!   `compactMetadata.preservedSegment.tailUuid` (ADR-160).
//! - A line of `type` `assistant`: `timestamp`, `sessionId`, `agentId`, `requestId`,
//!   `isApiErrorMessage`, `attributionSkill`, `message.id`, `message.model` and the counts of
//!   `message.usage`. Of `version`, `requestedModel`, `effort`, `isSidechain`, `message.stop_reason`
//!   and the other members of `message.usage` listed in `record` the type alone is asked: a line that
//!   has one of another type is of a form that is not known, and is not read.
//! - A line with a `requestId`: `gitBranch` and `cwd`, where it was received.
//! - A `tool_use` block of a response: `id` and `name`; of `SendMessage` `input.to`; of `Skill`
//!   `input.skill`; and of the `input` of every tool `file_path`, `path`, `notebook_path` and
//!   `command`, for the names of worktrees and of repositories in them.
//! - A line whose `toolUseResult` is an object: of its `gitOperation.commit` `sha` and `kind`, its
//!   `runId`, and the `tool_use_id` of the one `tool_result` block of the line.
//! - A line whose `origin.kind` is `task-notification` and that has no `agentId`: `sessionId`,
//!   `promptId`, and in its text what stands in `<tool-use-id>`.
//! - The meta file beside the record of a subagent: `parentAgentId`, `agentType` and `toolUseId`.
//!
//! Of a directory and of the input of a tool the names of worktrees, and those the user gave the
//! repositories, are handed on, and no path and no command.
//!
//! # What is read of a hook sent to `listen`
//!
//! `hook_event_name`, `session_id`, `prompt_id`, `agent_id`, `tool_use_id` and `cwd`; of the
//! directory the names of the worktree and of the repository alone are handed on ([`stand`]).
//!
//! # What is read of an event
//!
//! Of a record of the log export the key of each attribute is read, and the value only of those that
//! [`event`] names. Nothing that identifies a person, an account, an organisation, a host or a client,
//! and nothing about content, is read into a value.

pub mod event;
pub mod facts;
pub mod hook;
mod json;
pub mod provider;
pub mod record;
pub mod repos;
pub mod settings;
pub mod stand;
pub mod time;
