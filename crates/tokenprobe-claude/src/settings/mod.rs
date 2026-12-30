//! What Claude Code is to be set to, and the changing of it: so that it sends its events to `listen`,
//! has the tool `label`, may use it without asking, and has its agent label every message.
//!
//! ```text
//! the program, the ledger, the endpoint ─> wanted ─> file: the edits of `settings.json`
//!                                                └─> client: the MCP server, by the command of Claude Code
//! ```
//!
//! What is shown, asked about and recorded is the command's.
//!
//! | module | holds |
//! |---|---|
//! | [`wanted`] | the values to set, and which hook is tokenprobe's |
//! | [`file`](mod@file) | the settings file of Claude Code |
//! | [`client`] | the MCP server as Claude Code has it, and its command |

pub mod client;
pub mod file;
pub mod wanted;
