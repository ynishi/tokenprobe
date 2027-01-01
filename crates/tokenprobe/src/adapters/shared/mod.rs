//! What the adapters share: the values each of them makes or takes, and what is done with them in
//! one way for all. An adapter reads a form of its own and makes these values itself, so what is
//! outside of the adapters takes the same from any of them. Nothing here names an agent or holds a
//! word of one, and what reads the forms of the wire is not named either; a test sees to it.
//!
//! ```text
//! the input of a hook ──> its adapter ──> hook ───> what is answered, what `listen` is sent
//! a record, a delivery ─> its adapter ──> read ───> what was told, and what was counted
//! where records are ───> its adapter ──> found ──> the records that are there
//! a request ──────────> the list ──────> request ─> the tool call
//! ```
//!
//! | module | holds |
//! |---|---|
//! | [`hook`] | what a hook says, what is answered to it, what `listen` takes of it |
//! | [`read`] | what a record or a delivery told, and which files are records |
//! | [`found`] | the records that are there, and how each is followed |
//! | [`request`] | what a request to the MCP server says of its tool call |
//! | [`place`] | the worktree and the repository of a directory, and what a hook noticed of a place |
//! | [`repos`] | which directory is which repository |
//! | [`unread`] | an input that cannot be read, as it is kept |
//! | [`time`] | times as text |
//! | [`shell`] | the words of a command as a shell takes them |

pub mod found;
pub mod hook;
pub mod place;
pub mod read;
pub mod repos;
pub mod request;
pub mod shell;
pub mod time;
pub mod unread;
