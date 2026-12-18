//! The tools whose calls tokenprobe keeps a record of before they run, by the
//! names Claude Code gives them: the one table of those names (ADR-64, REQ-9,
//! ADR-112).
//!
//! ```text
//! TIED_TOOLS   "Bash"                            ─> Tied::Bash
//!              "Agent"                           ─> Tied::SubagentStart
//!              "SendMessage"                     ─> Tied::SubagentMessage
//!              "mcp__tokenprobe__work_start"     ─> Tied::WorkMark(Start)    (TiedCall::WorkMark
//!              "mcp__tokenprobe__work_continue"  ─> Tied::WorkMark(Continue)  { tool, worktree })
//!              "mcp__tokenprobe__work_stop"      ─> Tied::WorkMark(Stop)
//!              "mcp__tokenprobe__work_say"       ─> Tied::WorkSay            (TiedCall::WorkSay)
//!   (tokenprobe's names are infra::work_tools' qualified names; work_status
//!    writes nothing and is not here)
//!
//! tied(name)      the tool `name` is, or none: not taken
//! name_of(tool)   the name of a tool, for a matcher of the settings
//! matcher()       the seven names joined by "|": the matcher of the hook before a tool call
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

use crate::domain::tie::MarkTool;
use crate::infra::work_tools::WorkTool;

/// A tool whose call is kept a record of, without what its input says.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Tied {
    /// The tool that runs a shell command.
    Bash,
    /// The tool that starts a subagent.
    SubagentStart,
    /// The tool that sends a message to a running agent.
    SubagentMessage,
    /// One of tokenprobe's three tools that mark work (ADR-112).
    WorkMark(MarkTool),
    /// tokenprobe's tool that states work done or dropped (ADR-112).
    WorkSay,
}

/// The names Claude Code gives the tools, as measured with v2.1.341 to v2.1.352
/// (tokenprobe's tools with v2.1.351, non-interactive), and the tool each is:
/// the one place they are written.
const TIED_TOOLS: [(&str, Tied); 7] = [
    ("Bash", Tied::Bash),
    ("Agent", Tied::SubagentStart),
    ("SendMessage", Tied::SubagentMessage),
    (WorkTool::Start.qualified(), Tied::WorkMark(MarkTool::Start)),
    (
        WorkTool::Continue.qualified(),
        Tied::WorkMark(MarkTool::Continue),
    ),
    (WorkTool::Stop.qualified(), Tied::WorkMark(MarkTool::Stop)),
    (WorkTool::Say.qualified(), Tied::WorkSay),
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
        assert_eq!(
            matcher(),
            "Bash|Agent|SendMessage|mcp__tokenprobe__work_start|mcp__tokenprobe__work_continue|\
             mcp__tokenprobe__work_stop|mcp__tokenprobe__work_say"
        );
    }

    #[test]
    fn tokenprobes_names_are_those_of_its_tools_that_write() {
        // The table names each tool that writes by the name the server's tool
        // is given, and not `work_status`, which writes nothing.
        for tool in WorkTool::ALL {
            let expected = match tool {
                WorkTool::Start => Some(Tied::WorkMark(MarkTool::Start)),
                WorkTool::Continue => Some(Tied::WorkMark(MarkTool::Continue)),
                WorkTool::Stop => Some(Tied::WorkMark(MarkTool::Stop)),
                WorkTool::Say => Some(Tied::WorkSay),
                WorkTool::Status => None,
            };
            assert_eq!(
                tool.mark(),
                match expected {
                    Some(Tied::WorkMark(mark)) => Some(mark),
                    _ => None,
                },
                "{tool:?}"
            );
            assert_eq!(tied(tool.qualified()), expected, "{tool:?}");
            assert_eq!(expected.is_some(), tool.tied(), "{tool:?}");
        }
        assert_eq!(tied("mcp__other__work_start"), None);
    }
}
