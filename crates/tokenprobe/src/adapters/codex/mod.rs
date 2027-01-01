//! What tokenprobe knows of Codex, and the only place that knows its words: the session records it
//! writes, what its requests to an MCP server say, what its hooks hand over and take, and what it is
//! set to. What is read becomes values of the core, so nothing past this module sees a member of the
//! provider's (ADR-185, ADR-186).
//!
//! ```text
//! a session record ─> record ─> intake::Told ─> the use cases of the core
//! the `_meta` of a request ─> provider ─> the tool call, and the prompt or the subagent it is in
//! the input of a hook ─> hook ─> what is heard, and what `listen` is sent and takes
//! the names, the program and its ledger ─> settings ─> the text of what to set
//! ```
//!
//! | module | holds |
//! |---|---|
//! | [`record`] | the lines of one session record |
//! | [`files`] | where the records are, and whose each one is |
//! | [`provider`] | the words that more than one part asks |
//! | [`hook`] | the input and the answer of a hook, and what goes to `listen` |
//! | [`settings`] | the text of what to set |
//! | `run` | the one place that tells the session itself from a subagent |

pub mod files;
pub mod hook;
pub mod provider;
pub mod record;
mod run;
pub mod settings;
