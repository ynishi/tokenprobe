//! The adapter for Claude Code: reads the session records the agent writes
//! into facts (ADR-4, ADR-19, REQ-3, REQ-37).
//!
//! This is the only place that knows the provider's words. What it hands to
//! [`crate::app`] is a [`crate::app::ports::TranscriptBatch`] of domain values,
//! so nothing past this module sees a provider's member name.
//!
//! ```text
//! TranscriptFiles::new(path) ──> TranscriptSource::read()      (see `transcript`)
//!                                      │
//!        files ──> lines ──> facts | unreadable inputs | ignored lines
//! ```
//!
//! What is there:
//!
//! - [`TranscriptFiles`]: the session records of a file or a directory, as a
//!   [`crate::app::ports::TranscriptSource`].
//! - `adapter_id`: the name and version the facts it reads are received under,
//!   built once when a ledger is opened.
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
//!   `message.id`, `message.model`, `message.stop_reason` and, in
//!   `message.usage`, `input_tokens`, `output_tokens`, `cache_read_input_tokens`,
//!   `cache_creation_input_tokens`, `cache_creation.ephemeral_5m_input_tokens`,
//!   `cache_creation.ephemeral_1h_input_tokens`, `service_tier`, `speed`,
//!   `inference_geo`, `output_tokens_details.thinking_tokens` and
//!   `server_tool_use.web_search_requests` and `.web_fetch_requests`.
//! - The meta file beside a subagent's record: `parentAgentId`.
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
//! # What the path may be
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

mod transcript;

pub use transcript::TranscriptFiles;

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
