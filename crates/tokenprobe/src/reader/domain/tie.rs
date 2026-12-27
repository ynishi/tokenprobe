//! What the session records say of how subagents were started and spoken to.

use crate::reader::domain::ids::{AgentId, PromptId, SessionId, ToolCallId};
use crate::reader::domain::instruction::Answers;
use crate::reader::domain::observation::Parent;

/// A tool call, named by its session and its id.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct CallKey {
    session: SessionId,
    call: ToolCallId,
}

impl CallKey {
    /// The key of the call `call` of `session`.
    pub fn new(session: SessionId, call: ToolCallId) -> CallKey {
        Self { session, call }
    }

    /// The session of the call.
    pub fn session(&self) -> &SessionId {
        &self.session
    }

    /// The id of the tool call.
    pub fn call(&self) -> &ToolCallId {
        &self.call
    }
}

/// A tool whose call ties a subagent to the run that made it.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum UsedTool {
    /// The tool that starts a subagent.
    SubagentStart,
    /// A message to a running agent: the agent the record names as its addressee.
    SubagentMessage {
        /// The addressee.
        to: Addressee,
    },
}

/// What a record of a tool call says of the prompt the call was made in.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum CarriedPrompt {
    /// The record carried this prompt id.
    Carried(PromptId),
    /// The record carried no prompt id.
    NotCarried,
    /// The way to the prompt id needs a member that cannot be used (ADR-161).
    Unusable,
}

impl CarriedPrompt {
    /// The prompt id carried, if any.
    pub fn prompt(&self) -> Option<&PromptId> {
        match self {
            Self::Carried(prompt) => Some(prompt),
            Self::NotCarried | Self::Unusable => None,
        }
    }
}

/// The agent a message is addressed to, as a record says.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Addressee {
    /// This agent.
    Agent(AgentId),
    /// The record named no addressee.
    NotCarried,
}

/// The run a transcript's line of a tool call was written in, and what the line
/// says of where the call stands in it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ToolUseRun {
    /// In the main run's file: the prompt the parent links lead to. A prompt id that is not an id
    /// makes the line an unreadable input.
    Main {
        /// The prompt the line's parent links lead to.
        prompt: CarriedPrompt,
    },
    /// In a subagent's file: the instruction the line answers.
    Agent {
        /// The subagent.
        agent: AgentId,
        /// The instruction its parent links lead to.
        answers: Answers,
    },
}

/// A tool call as a transcript wrote it: the line holding its `tool_use`, in the
/// file of one run.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TranscriptToolUse {
    key: CallKey,
    tool: UsedTool,
    run: ToolUseRun,
}

impl TranscriptToolUse {
    /// The line of the tool call `key`, of `tool`, in the file of `run`.
    pub fn new(key: CallKey, tool: UsedTool, run: ToolUseRun) -> Self {
        Self { key, tool, run }
    }

    /// The session and the id of the tool call.
    pub fn key(&self) -> &CallKey {
        &self.key
    }

    /// The tool.
    pub fn tool(&self) -> &UsedTool {
        &self.tool
    }

    /// The run of the file and what the line says in it.
    pub fn run(&self) -> &ToolUseRun {
        &self.run
    }
}

/// What a subagent transcript's metadata says of the tool call that started the
/// run.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum StartedBy {
    /// The tool call `toolUseId` names, made in the run `parentAgentId` names
    /// (the main run when the metadata names none: the metadata says so of a run
    /// the main run started).
    ToolCall {
        /// The tool call that started the run.
        tool_call: ToolCallId,
        /// The run it was made in.
        parent: Parent,
    },
    /// The metadata named no tool call.
    NotCarried,
}

/// That a subagent's run was started, from its transcript's metadata (REQ-9),
/// named by the session and the agent id, written once.
///
/// It is not held by a run's place ([`RunRef`](crate::reader::domain::observation::RunRef)):
/// a run is compared and keyed by its place, and a start read later would make two
/// runs of one.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RunStart {
    session: SessionId,
    agent: AgentId,
    by: StartedBy,
}

impl RunStart {
    /// The start of the run of `agent` in `session`.
    pub fn new(session: SessionId, agent: AgentId, by: StartedBy) -> Self {
        Self { session, agent, by }
    }

    /// The session.
    pub fn session(&self) -> &SessionId {
        &self.session
    }

    /// The agent whose run was started.
    pub fn agent(&self) -> &AgentId {
        &self.agent
    }

    /// What started it.
    pub fn by(&self) -> &StartedBy {
        &self.by
    }
}
