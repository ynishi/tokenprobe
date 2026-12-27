//! The tools whose calls tie a subagent to the run that started it or spoke to it, by the names
//! Claude Code gives them: the one place they are written.

/// A tool whose call ties a subagent to another run.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Tied {
    /// The tool that starts a subagent.
    SubagentStart,
    /// The tool that sends a message to a running agent.
    SubagentMessage,
}

/// The tool named `name`, if it is one of them.
pub(super) fn tied(name: &str) -> Option<Tied> {
    match name {
        "Agent" => Some(Tied::SubagentStart),
        "SendMessage" => Some(Tied::SubagentMessage),
        _ => None,
    }
}
