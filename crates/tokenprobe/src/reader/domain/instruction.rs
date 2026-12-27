//! The instruction a call of a subagent answers, as the links of its record tell it.

use crate::reader::domain::ids::{AgentId, PromptId, RequestId, SessionId};

/// The instruction a call of a subagent's run answers.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Answers {
    /// The run's opening instruction: placed through the start of the run.
    Opening,
    /// The file holds more than one line of the shape of an opening instruction,
    /// and the links reach one: none is chosen.
    OpeningNotUnique,
    /// A later instruction the main run sent, with the prompt id its line
    /// carries (`None`: it carries none).
    MainRun(Option<PromptId>),
    /// A message another run sent: the run the line names.
    OtherRun(AgentId),
    /// A response of the run that started this one, copied into this run's file.
    Copied,
    /// The links end before an instruction.
    NotReached(WalkEnd),
}

/// Where the parent links ended before an instruction.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum WalkEnd {
    /// A line that marks a compaction and names no line of the file.
    Compaction,
    /// A line whose origin is not known as an instruction: of a kind not
    /// known, or of the kind of an instruction on a line not of its shape.
    UnknownOrigin,
    /// A line with no parent that is not the opening instruction.
    NoParent,
    /// A parent that is not in the file.
    ParentNotInFile,
    /// A member the way needs is there and cannot be used.
    Unusable,
}

/// The instruction a call answers, named by the session, the agent id and the
/// request id of the call (ADR-40), written once.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CallInstruction {
    session: SessionId,
    agent: AgentId,
    request: RequestId,
    answers: Answers,
}

impl CallInstruction {
    /// What the call `request` of the run of `agent` in `session` answers.
    pub fn new(session: SessionId, agent: AgentId, request: RequestId, answers: Answers) -> Self {
        Self {
            session,
            agent,
            request,
            answers,
        }
    }

    /// The session.
    pub fn session(&self) -> &SessionId {
        &self.session
    }

    /// The agent of the run.
    pub fn agent(&self) -> &AgentId {
        &self.agent
    }

    /// The request id of the call.
    pub fn request(&self) -> &RequestId {
        &self.request
    }

    /// What the call answers.
    pub fn answers(&self) -> &Answers {
        &self.answers
    }
}
