//! What tokenprobe knows of Codex, and the only place that knows its words: the session records it
//! writes and what its requests to an MCP server say. What is read becomes values of the core, so
//! nothing past this module sees a member of the provider's (ADR-185).
//!
//! ```text
//! a session record ─> record ─> intake::Told ─> the use cases of the core
//! the `_meta` of a request ─> provider ─> the tool call, and the prompt or the subagent it is in
//! ```
//!
//! | module | holds |
//! |---|---|
//! | [`record`] | the lines of one session record |
//! | [`files`] | where the records are, and whose each one is |
//! | [`provider`] | the words that more than one part asks |
//! | `run` | the one place that tells the session itself from a subagent |

pub mod files;
pub mod provider;
pub mod record;
mod run;
