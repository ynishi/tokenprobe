//! What tokenprobe knows of the Antigravity CLI, and the only place that knows its words: the events
//! it sends, what its requests to an MCP server say, what its hooks hand over and take, and what it
//! is set to. What is read becomes values of the core, so nothing past this module sees a member of
//! the provider's (ADR-187, ADR-188).
//!
//! ```text
//! a resource of the log export ─> event ─> intake::Told ─> the use cases of the core
//! the `_meta` of a request ─> provider ─> the tool call, and the subagent it is in
//! the input of a hook ─> hook ─> what is heard, and what `listen` is sent and takes
//! the names, the program, the endpoint ─> settings ─> the text of what to set
//! ```
//!
//! | module | holds |
//! |---|---|
//! | [`event`] | the events of one delivery |
//! | [`provider`] | the words that more than one part asks |
//! | [`hook`] | the input and the answer of a hook, and what goes to `listen` |
//! | [`settings`] | the text of what to set |
//! | `run` | the one place that tells the session itself from a subagent |
//!
//! Its records are not read.

pub mod event;
pub mod hook;
pub mod provider;
mod run;
pub mod settings;
