//! What a request to the MCP server says of its tool call.

use serde_json::Value;
use tokenprobe_core::domain::evidence::KnownBy;
use tokenprobe_core::domain::label::Placed;

/// What a request to the MCP server says of its tool call.
pub struct Requested<'a> {
    /// The member of `_meta` the id is in.
    pub member: &'static str,
    /// The id, of whatever type it is.
    pub id: &'a Value,
    /// The prompt or the subagent the tool call is in, when the request says it.
    pub within: Option<Placed>,
    /// By what the id is known: how sure a label is that is kept on it follows from that (REQ-49).
    pub known_by: KnownBy,
}
