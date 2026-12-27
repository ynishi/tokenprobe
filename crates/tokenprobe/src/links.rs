//! What the session records say of how subagents were started and spoken to, as links of the
//! core.

use crate::reader::domain::instruction;
use crate::reader::domain::observation::Parent;
use crate::reader::domain::tie::{Addressee, CarriedPrompt, RunStart, StartedBy, ToolUseRun};
use crate::reader::domain::tie::{TranscriptToolUse, UsedTool};
use crate::reader::ports::TranscriptRecords;
use tokenprobe_core::domain::route::{Answers, Link, Place};
use tokenprobe_core::domain::words::{AgentId, CallId, NotAWord, PromptId, SessionId, ToolCallId};

/// The links of the records read, each or why it is none.
pub fn links_of(records: &TranscriptRecords) -> Vec<Result<Link, NotAWord>> {
    let starts = records.run_starts().iter().map(started);
    let uses = records.tool_uses().iter().filter_map(|used| {
        let to = addressee(used.tool())?;
        // Kept as made in no prompt, it would dispute a later record that tells which.
        let unusable = ToolUseRun::Main {
            prompt: CarriedPrompt::Unusable,
        };
        if *used.run() == unusable {
            return None;
        }
        Some(tool_use(used, to))
    });
    let answered = records.instructions().iter().map(|read| {
        Ok(Link::Answered {
            session: SessionId::new(read.session().as_str())?,
            agent: AgentId::new(read.agent().as_str())?,
            call: CallId::new(read.request().as_str())?,
            answers: answers(read.answers())?,
        })
    });
    starts.chain(uses).chain(answered).collect()
}

fn started(start: &RunStart) -> Result<Link, NotAWord> {
    let by = match start.by() {
        StartedBy::NotCarried => None,
        StartedBy::ToolCall { tool_call, parent } => {
            let place = match parent {
                Parent::Main => Place::Main,
                Parent::Agent(id) => Place::Agent(AgentId::new(id.as_str())?),
            };
            Some((ToolCallId::new(tool_call.as_str())?, place))
        }
    };
    Ok(Link::Started {
        session: SessionId::new(start.session().as_str())?,
        agent: AgentId::new(start.agent().as_str())?,
        by,
    })
}

/// The subagent a tool sent a message to, none for the tool that starts one. A message whose
/// addressee is not told ties nothing, and gives no link.
fn addressee(tool: &UsedTool) -> Option<Option<AgentIdText<'_>>> {
    match tool {
        UsedTool::SubagentStart => Some(None),
        UsedTool::SubagentMessage {
            to: Addressee::Agent(to),
        } => Some(Some(to.as_str())),
        UsedTool::SubagentMessage {
            to: Addressee::NotCarried,
        } => None,
    }
}

type AgentIdText<'a> = &'a str;

fn tool_use(used: &TranscriptToolUse, to: Option<AgentIdText<'_>>) -> Result<Link, NotAWord> {
    let session = SessionId::new(used.key().session().as_str())?;
    let tool_call = ToolCallId::new(used.key().call().as_str())?;
    Ok(match used.run() {
        ToolUseRun::Main { prompt } => Link::UsedInMain {
            session,
            tool_call,
            prompt: prompt
                .prompt()
                .map(|id| PromptId::new(id.as_str()))
                .transpose()?,
            to: to.map(AgentId::new).transpose()?,
        },
        ToolUseRun::Agent {
            agent,
            answers: read,
        } => Link::UsedInAgent {
            session,
            tool_call,
            agent: AgentId::new(agent.as_str())?,
            answers: answers(read)?,
        },
    })
}

fn answers(read: &instruction::Answers) -> Result<Answers, NotAWord> {
    Ok(match read {
        instruction::Answers::Opening => Answers::Opening,
        instruction::Answers::MainRun(prompt) => {
            let prompt = prompt.as_ref().map(|id| PromptId::new(id.as_str()));
            Answers::Later(prompt.transpose()?)
        }
        instruction::Answers::OtherRun(agent) => Answers::OtherAgent(AgentId::new(agent.as_str())?),
        instruction::Answers::Copied => Answers::Copied,
        instruction::Answers::OpeningNotUnique | instruction::Answers::NotReached(_) => {
            Answers::Untold
        }
    })
}
