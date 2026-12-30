//! The tools whose calls tie a subagent to the run that started it or spoke to it, by the names
//! Claude Code gives them: the one place they are written.

/// What a tool does that ties a subagent to another run.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Tied {
    /// It starts one, or several as a workflow.
    Start,
    /// It sends a message to a running one.
    Message,
}

/// What the tool named `name` does, if it is one of them.
pub(super) fn tied(name: &str) -> Option<Tied> {
    match name {
        "Agent" | "Workflow" => Some(Tied::Start),
        "SendMessage" => Some(Tied::Message),
        _ => None,
    }
}
