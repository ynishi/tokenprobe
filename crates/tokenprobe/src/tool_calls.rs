//! Which call asked for which tool call, and which prompt a notice of a finished tool call began,
//! as links of the core. The reader of the session records tells both, from the one read of each
//! file that gives the calls; the reader of the events tells the first, of each tool result.

use tokenprobe_core::domain::route::Link;
use tokenprobe_core::domain::words::{CallId, PromptId, SessionId, ToolCallId, ToolName};

use crate::reader::ports::{AskedToolCall, Notice, ToolCalls};

/// The links of what the records say of tool calls. An id that is no word ties nothing: the call
/// it is of was not kept either.
pub fn links_of_tool_calls(tool_calls: &ToolCalls) -> Vec<Link> {
    let asked = tool_calls.asked.iter().filter_map(asked);
    let continued = tool_calls.notices.iter().flat_map(continued);
    asked.chain(continued).collect()
}

/// The link of one tool call to the call that asked for it.
pub fn asked(read: &AskedToolCall) -> Option<Link> {
    Some(Link::Asked {
        tool_call: ToolCallId::new(read.tool_call.as_str()).ok()?,
        call: CallId::new(read.call.as_str()).ok()?,
        tool: read.tool.as_ref().and_then(|name| ToolName::new(name).ok()),
    })
}

/// A link for each tool call the notice names; the core follows none when there are several.
fn continued(notice: &Notice) -> Vec<Link> {
    let session = SessionId::new(notice.session.as_str()).ok();
    let prompt = PromptId::new(notice.prompt.as_str()).ok();
    let (Some(session), Some(prompt)) = (session, prompt) else {
        return Vec::new();
    };
    let ids = notice.tool_calls.iter();
    let ids = ids.filter_map(|id| ToolCallId::new(id.as_str()).ok());
    let link = |tool_call| Link::Continues {
        session: session.clone(),
        prompt: prompt.clone(),
        tool_call,
    };
    ids.map(link).collect()
}
