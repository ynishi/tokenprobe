//! The adapter for Claude Code: reads the session records the agent writes, and
//! the events it exports, into facts (ADR-4, ADR-19, REQ-3, REQ-37).
//!
//! This is the only place that knows the provider's words. What it hands to
//! [`crate::app`] is a [`crate::app::ports::TranscriptBatch`] or an
//! [`crate::app::ports::EventBatch`] of domain values, so nothing past this
//! module sees a provider's member name.
//!
//! ```text
//! TranscriptFiles::new(path) ──> TranscriptSource::read()      (see `transcript`)
//!                                      │
//!        files ──> lines ──> facts | unreadable inputs | ignored lines
//!
//! decode(body) ──> EventBatch                                   (see `events`)
//!                                      │
//!        body ──> records ──> facts | unreadable inputs | ignored events
//! ```
//!
//! What is there:
//!
//! - [`TranscriptFiles`]: the session records of a file or a directory, as a
//!   [`crate::app::ports::TranscriptSource`].
//! - [`decode`]: one request body of the log export in the OTLP JSON encoding,
//!   as an [`crate::app::ports::EventBatch`].
//! - `adapter_id` and `events_adapter_id`: the names and versions the facts each
//!   path reads are received under, built once when a ledger is opened.
//! - `kind_reader`: the [`crate::app::ports::KindReader`] that reads the kind of
//!   a call from the fact of its event (see "The kind of a call").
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
//!   gives a call its prompt, ADR-44).
//! - A line of `type` `assistant`: `timestamp`, `sessionId`, `agentId`,
//!   `requestId`, `version`, `requestedModel`, `effort`, `isSidechain`,
//!   `isApiErrorMessage`, `message.id`, `message.model`, `message.stop_reason`
//!   and, in `message.usage`, `input_tokens`, `output_tokens`,
//!   `cache_read_input_tokens`, `cache_creation_input_tokens`,
//!   `cache_creation.ephemeral_5m_input_tokens`,
//!   `cache_creation.ephemeral_1h_input_tokens`, `service_tier`, `speed`,
//!   `inference_geo`, `output_tokens_details.thinking_tokens` and
//!   `server_tool_use.web_search_requests` and `.web_fetch_requests`.
//! - The meta file beside a subagent's record: `parentAgentId`.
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
//! ```
//!
//! An attribute whose member is not there is not kept; a member that is there
//! with a value of another JSON type is not left out silently: the line is an
//! unreadable input that names the member. A record carries no cost per call, so
//! the fact's reported cost is absent (REQ-4).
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
//!   Fix the cause (permissions, a file removed during the read) and run again.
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
mod kinds;
mod shape;
mod transcript;

pub use events::decode;
pub use transcript::TranscriptFiles;

pub(crate) use events::adapter_id as events_adapter_id;
pub(crate) use kinds::{ClaudeCodeKinds, kind_reader};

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
