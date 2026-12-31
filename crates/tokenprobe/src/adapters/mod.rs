//! What tokenprobe knows of the agents it labels the work of. Each has a module of its own, which is
//! the one place that knows its words: what it writes and sends becomes values of the core there, and
//! what is told it is put into its form.
//!
//! ```text
//! the records, the events, the hooks of an agent ─> its module ─> values of the core
//! ```
//!
//! | module | holds |
//! |---|---|
//! | [`claude_code`] | Claude Code |
//!
//! All of them are in the one program, whichever a user has: there is no feature to choose. A module
//! here names the core and nothing else of this crate, so one agent is added beside another and
//! changes none; a test sees to it.

pub mod claude_code;
