//! The instruction a call of a subagent's run answers, as the transcript import
//! reads it from the subagent's file by parent links, and kept named by the
//! session, the agent id and the call's request id (ADR-40).
//!
//! ```text
//! call of agent a (session, a, request id)
//!   └ parent links within a's file, to the first of:
//!       a line of the copy ──────────────────────────> Copied
//!       the opening instruction (one such line) ─────> Opening
//!       the opening instruction (more than one) ─────> OpeningNotUnique
//!       a meta line, origin coordinator ─────────────> MainRun(its prompt id)
//!       a meta line, origin peer ────────────────────> OtherRun(the sender)
//!       a compact summary, no parent, a parent not
//!       in the file, an origin of another kind ──────> NotReached(why)
//! CallInstructions   (session, agent, request id) ─> Kept(Answers) | Disputed | NotSeen
//! ```
//!
//! Invariants:
//!
//! - An instruction holds ids and words, never the text of a line.
//! - It is decided by the equality of ids and the shape of lines, never by time
//!   or by the order of lines; this module only holds what the reader decided.

use crate::domain::ids::{AgentId, PromptId, RequestId, SessionId};
use crate::domain::prompt::PromptRef;
use crate::domain::tie::{Kept, Read};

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
    /// A compact summary: it names no line before it.
    CompactSummary,
    /// A line whose origin is not known as an instruction: of a kind not
    /// known, or of the kind of an instruction on a line not of its shape.
    UnknownOrigin,
    /// A line with no parent that is not the opening instruction.
    NoParent,
    /// A parent that is not in the file.
    ParentNotInFile,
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

    /// The key it is kept and found by.
    pub fn kept_key(&self) -> (SessionId, AgentId, RequestId) {
        (
            self.session.clone(),
            self.agent.clone(),
            self.request.clone(),
        )
    }
}

/// The instructions of the calls of a ledger.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct CallInstructions(Kept<(SessionId, AgentId, RequestId), Answers>);

impl CallInstructions {
    /// The instructions kept, by session, agent id and request id.
    pub fn new(kept: Kept<(SessionId, AgentId, RequestId), Answers>) -> Self {
        Self(kept)
    }

    /// What the call `request` of the run of `agent` in `session` answers.
    pub fn of(
        &self,
        session: &SessionId,
        agent: &AgentId,
        request: &RequestId,
    ) -> Read<'_, Answers> {
        self.0
            .read(&(session.clone(), agent.clone(), request.clone()))
    }

    /// Every prompt a later instruction of the main run names, of the
    /// instructions with no dispute, each with the session of its call: the
    /// prompts a route can reach through an instruction. A prompt may come more
    /// than once.
    pub fn prompts(&self) -> impl Iterator<Item = PromptRef> + '_ {
        self.0
            .undisputed()
            .filter_map(|((session, _, _), answers)| match answers {
                Answers::MainRun(Some(prompt)) => {
                    Some(PromptRef::new(session.clone(), prompt.clone()))
                }
                Answers::Opening
                | Answers::OpeningNotUnique
                | Answers::MainRun(None)
                | Answers::OtherRun(_)
                | Answers::Copied
                | Answers::NotReached(_) => None,
            })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn session() -> SessionId {
        SessionId::try_from("s1").expect("valid")
    }

    fn agent(text: &str) -> AgentId {
        AgentId::try_from(text).expect("valid")
    }

    fn request(text: &str) -> RequestId {
        RequestId::try_from(text).expect("valid")
    }

    #[test]
    fn an_instruction_is_found_by_its_session_agent_and_request() {
        let given = CallInstruction::new(
            session(),
            agent("a1"),
            request("r1"),
            Answers::OtherRun(agent("a2")),
        );
        let found = CallInstructions::new(Kept::new(
            [(given.kept_key(), given.answers().clone())],
            [(session(), agent("a1"), request("r2"))],
        ));
        assert_eq!(
            found.of(&session(), &agent("a1"), &request("r1")),
            Read::Kept(&Answers::OtherRun(agent("a2")))
        );
        assert_eq!(
            found.of(&session(), &agent("a1"), &request("r2")),
            Read::Disputed
        );
        assert_eq!(
            found.of(&session(), &agent("a2"), &request("r1")),
            Read::NotSeen,
            "another agent's call of the same request id is another key"
        );
    }
}
