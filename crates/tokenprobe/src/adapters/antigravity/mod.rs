//! What tokenprobe knows of the Antigravity CLI, and the only place that knows its words: the events
//! it sends, what its requests to an MCP server say, and what it is set to. What is read becomes
//! values of the core, so nothing past this module sees a member of the provider's (ADR-187).
//!
//! ```text
//! a resource of the log export ─> event ─> intake::Told ─> the use cases of the core
//! the `_meta` of a request ─> provider ─> the tool call, and the subagent it is in
//! the names, the program, the endpoint ─> settings ─> the text of what to set
//! ```
//!
//! | module | holds |
//! |---|---|
//! | [`event`] | the events of one delivery |
//! | [`provider`] | the words that more than one part asks |
//! | [`settings`] | the text of what to set |
//!
//! Its records and its hooks are not read.

pub mod event;
pub mod provider;
pub mod settings;
