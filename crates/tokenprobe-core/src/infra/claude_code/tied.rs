//! The tools whose calls tokenprobe keeps a record of before they run, by the
//! names Claude Code gives them: the one table of those names (ADR-64, REQ-9).
//!
//! ```text
//! TIED_TOOLS   "Bash"         ─> Tied::Bash             (TiedCall::Bash)
//!              "Agent"        ─> Tied::SubagentStart    (TiedCall::SubagentStart)
//!              "SendMessage"  ─> Tied::SubagentMessage  (TiedCall::SubagentMessage { to })
//!
//! tied(name)      the tool `name` is, or none: not taken
//! name_of(tool)   the name of a tool, for a matcher of the settings
//! matcher()       "Bash|Agent|SendMessage": the matcher of the hook before a tool call
//! ```
//!
//! The hook's reader, the settings and the transcript's reader all take the
//! names from here, so a name is written once.
//!
//! Invariants:
//!
//! - Each name is in the table once, and each [`Tied`] once.
//! - A name not in the table is no tool tokenprobe keeps a record of: the hook
//!   does not take its call and the transcript's reader does not read its block.

/// A tool whose call is kept a record of, without what its input says.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Tied {
    /// The tool that runs a shell command.
    Bash,
    /// The tool that starts a subagent.
    SubagentStart,
    /// The tool that sends a message to a running agent.
    SubagentMessage,
}

/// The names Claude Code gives the tools, as measured with v2.1.341 to v2.1.352,
/// and the tool each is: the one place they are written.
const TIED_TOOLS: [(&str, Tied); 3] = [
    ("Bash", Tied::Bash),
    ("Agent", Tied::SubagentStart),
    ("SendMessage", Tied::SubagentMessage),
];

/// The tool named `name`, if it is one whose calls are kept a record of.
pub(super) fn tied(name: &str) -> Option<Tied> {
    TIED_TOOLS
        .iter()
        .find(|(known, _)| *known == name)
        .map(|(_, tool)| *tool)
}

/// The name Claude Code gives `tool`.
pub(super) fn name_of(tool: Tied) -> &'static str {
    TIED_TOOLS
        .iter()
        .find(|(_, known)| *known == tool)
        .map_or("", |(name, _)| name)
}

/// The matcher of the hook before a tool call: every name of the table, in its
/// order, joined as the settings join the names of tools.
pub(super) fn matcher() -> String {
    TIED_TOOLS
        .iter()
        .map(|(name, _)| *name)
        .collect::<Vec<_>>()
        .join("|")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_tool_has_one_name_and_every_name_one_tool() {
        for (name, tool) in TIED_TOOLS {
            assert_eq!(tied(name), Some(tool));
            assert_eq!(name_of(tool), name);
        }
        assert_eq!(tied("Edit"), None);
        assert_eq!(tied("bash"), None);
        assert_eq!(matcher(), "Bash|Agent|SendMessage");
    }
}
