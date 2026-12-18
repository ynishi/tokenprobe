//! The names of tokenprobe's own tools, which an agent calls to mark work
//! inside the prompt it is working in (ADR-112): the one place they are
//! written. The server of the tools, the table of the tools the hook takes
//! ([`crate::infra::claude_code`]) and the settings `setup --print` writes all
//! read them from here, so a tool the server offers is a tool the hook takes.
//!
//! ```text
//! SERVER "tokenprobe"
//! WorkTool   name             tied (the hook keeps its records)   qualified
//!   Start    work_start       yes                                 mcp__tokenprobe__work_start
//!   Continue work_continue    yes                                 mcp__tokenprobe__work_continue
//!   Stop     work_stop        yes                                 mcp__tokenprobe__work_stop
//!   Status   work_status      no (it writes nothing)              mcp__tokenprobe__work_status
//!   Say      work_say         yes                                 mcp__tokenprobe__work_say
//! ```
//!
//! The qualified name is the name the agent gives a tool of a server of the
//! Model Context Protocol, `mcp__<server>__<tool>`, as measured with Claude
//! Code 2.1.351 (ADR-112's materials). The server must be registered under
//! [`SERVER`] for the hook to take its tools.

use crate::domain::tie::MarkTool;

/// The name the server of tokenprobe's tools is registered under.
pub const SERVER: &str = "tokenprobe";

/// One of tokenprobe's tools.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum WorkTool {
    /// Starts a piece of work in a scope.
    Start,
    /// Continues a piece of work started before.
    Continue,
    /// Stops the work open in a scope.
    Stop,
    /// Tells the work open in every scope; it writes nothing.
    Status,
    /// States a piece of work done or dropped.
    Say,
}

impl WorkTool {
    /// Every tool, in the order of the type.
    pub const ALL: [WorkTool; 5] = [
        WorkTool::Start,
        WorkTool::Continue,
        WorkTool::Stop,
        WorkTool::Status,
        WorkTool::Say,
    ];

    /// The tool's name, as the server offers it.
    pub fn name(self) -> &'static str {
        match self {
            WorkTool::Start => "work_start",
            WorkTool::Continue => "work_continue",
            WorkTool::Stop => "work_stop",
            WorkTool::Status => "work_status",
            WorkTool::Say => "work_say",
        }
    }

    /// Whether the hook keeps the records of a call of the tool before it: every
    /// tool that writes. `work_status` writes nothing and needs none.
    pub fn tied(self) -> bool {
        !matches!(self, WorkTool::Status)
    }

    /// Whether the tool marks work (start, continue, stop): the hook keeps the
    /// worktree of the call's directory on its tie.
    pub fn marks(self) -> bool {
        self.mark().is_some()
    }

    /// The marking tool this is, as the tie of its call names it, if it marks
    /// work.
    pub fn mark(self) -> Option<MarkTool> {
        match self {
            WorkTool::Start => Some(MarkTool::Start),
            WorkTool::Continue => Some(MarkTool::Continue),
            WorkTool::Stop => Some(MarkTool::Stop),
            WorkTool::Status | WorkTool::Say => None,
        }
    }

    /// The name the agent gives the tool: `mcp__<SERVER>__<name>`. It is
    /// written whole so that the table of the hook can hold it; a test checks
    /// that it is made of [`SERVER`] and [`WorkTool::name`].
    pub const fn qualified(self) -> &'static str {
        match self {
            WorkTool::Start => "mcp__tokenprobe__work_start",
            WorkTool::Continue => "mcp__tokenprobe__work_continue",
            WorkTool::Stop => "mcp__tokenprobe__work_stop",
            WorkTool::Status => "mcp__tokenprobe__work_status",
            WorkTool::Say => "mcp__tokenprobe__work_say",
        }
    }

    /// The tool a name the server is called with names, if any.
    pub fn from_name(name: &str) -> Option<WorkTool> {
        WorkTool::ALL.into_iter().find(|tool| tool.name() == name)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_tool_has_one_name_and_is_found_by_it() {
        for tool in WorkTool::ALL {
            assert_eq!(WorkTool::from_name(tool.name()), Some(tool));
            assert_eq!(tool.qualified(), format!("mcp__{SERVER}__{}", tool.name()));
        }
        assert_eq!(WorkTool::from_name("work_place"), None);
    }

    #[test]
    fn the_tools_that_write_are_tied_and_three_of_them_mark() {
        let tied: Vec<WorkTool> = WorkTool::ALL.into_iter().filter(|t| t.tied()).collect();
        assert_eq!(
            tied,
            [
                WorkTool::Start,
                WorkTool::Continue,
                WorkTool::Stop,
                WorkTool::Say
            ]
        );
        let marking = WorkTool::ALL.into_iter().filter(|t| t.marks()).count();
        assert_eq!(marking, 3);
    }
}
