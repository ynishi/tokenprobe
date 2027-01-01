//! What a hook says and how it is answered, of whichever agent it is. Each adapter reads the input
//! of its own into these values and writes the answer in its form. What to answer, and in which
//! words, is decided by the command.
//!
//! ```text
//! the input of a hook ─> the adapter ─> Heard { event: Input, sent: ToListen }
//!                                              Input { session, prompt, happened }
//!                                                Prompt            the user gave a message
//!                                                SubagentStart     with its id
//!                                                SubagentGo        a go of a subagent begins
//!                                                Labelled          the tool `label` did what it was
//!                                                                  asked
//!                                                Stop              the agent is about to stop
//!                                                Other             no answer
//! Answer { agent: Tell | Hold, user } ─> the adapter ─> what is written
//! what `listen` is sent ─> the adapter ─> FromHook: a place, or what a tool call ties
//! ```

use tokenprobe_core::domain::label::Placed;
use tokenprobe_core::domain::subagent::Subagent;
use tokenprobe_core::domain::words::{
    AgentId, AgentKey, NotAWord, PromptId, SessionId, ToolCallId,
};

use crate::adapters::shared::place::Noticed;

/// The input is not that of a hook. The error of the parser can quote it, so it is not passed on.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
#[error("the input is not that of a hook")]
pub struct NotAnInput;

/// The input of a hook.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Input {
    /// The session.
    pub session: Option<SessionId>,
    /// The prompt the session is in.
    pub prompt: Option<PromptId>,
    /// What the hook is run for.
    pub happened: Happened,
    /// The ids that are there and cannot be used: the name of the member, and why.
    pub unused: Vec<(&'static str, NotAWord)>,
}

/// What a hook is run for.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Happened {
    /// The user gave a message.
    Prompt,
    /// A subagent starts.
    SubagentStart {
        /// Its id.
        agent: Option<AgentId>,
    },
    /// A go of a subagent begins, with a client that has no hook at its start alone: it is told to
    /// label while it has no account.
    SubagentGo {
        /// Its id.
        agent: AgentId,
    },
    /// The tool `label` was called, and did what it was asked.
    Labelled(Labelled),
    /// The agent is about to stop.
    Stop {
        /// It was held before.
        held_before: bool,
    },
    /// Something else, which has no answer.
    Other,
}

/// A call of the tool `label` that is done.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Labelled {
    /// The tool call.
    pub tool_call: Option<ToolCallId>,
    /// It was given an account.
    pub account: bool,
    /// It was given a subagent to label, and not the work it was made in.
    pub agent: bool,
    /// The one that made it.
    pub within: Within,
}

/// Which run made a tool call.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Within {
    /// The session itself.
    Main,
    /// A subagent; its id, when it can be used.
    Agent(Option<AgentId>),
}

impl Input {
    /// The subagent that starts, and the prompt the session is in: what its start is told by.
    pub fn began(&self) -> Option<(AgentKey, PromptId)> {
        let Happened::SubagentStart { agent } = &self.happened else {
            return None;
        };
        let key = AgentKey {
            session: self.session.clone()?,
            agent: agent.clone()?,
        };
        Some((key, self.prompt.clone()?))
    }

    /// The tool call that gave a label, and what it was made in. One that labelled a subagent by its id
    /// put nothing on what it was made in.
    pub fn placed(&self) -> Option<(ToolCallId, Placed)> {
        let Happened::Labelled(Labelled {
            tool_call,
            agent: false,
            within,
            ..
        }) = &self.happened
        else {
            return None;
        };
        let placed = match within {
            Within::Main => Placed::InPrompt(self.prompt.clone()?),
            Within::Agent(agent) => Placed::InAgent(agent.clone()?),
        };
        Some((tool_call.clone()?, placed))
    }
}

/// What a hook answers. With neither, it writes nothing.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Answer {
    /// To the agent.
    pub agent: Option<ToAgent>,
    /// To the user, who sees it as a warning.
    pub user: Option<String>,
}

/// What the agent is answered.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ToAgent {
    /// It is told this beside what it reads.
    Tell(On, String),
    /// It does not stop, and is told why. The stop after it says that the agent was held before.
    Hold(String),
}

/// The events at which the agent can be told something.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum On {
    /// The user gave a message.
    Prompt,
    /// A subagent starts: this is the one that is told.
    SubagentStart,
    /// A tool call was done.
    ToolDone,
}

/// What a hook that runs a command says: what `listen` is sent, and what is answered.
#[derive(Default)]
pub struct Heard {
    /// An event to answer; none when the agent is answered nothing.
    pub event: Option<Input>,
    /// What `listen` is sent first.
    pub sent: Option<ToListen>,
}

/// What `listen` is sent of a hook, at the path of the hooks of its agent.
pub struct ToListen {
    /// The body.
    pub body: Vec<u8>,
    /// The member a hook lacks, of one that could not be read: a word of the code of the adapter,
    /// and nothing of the input. `listen` is sent it to count it.
    pub lacks: Option<&'static str>,
}

impl Heard {
    /// Of a hook that is answered and of which `listen` is sent nothing.
    pub(crate) fn event(input: Input) -> Heard {
        Heard {
            event: Some(input),
            sent: None,
        }
    }

    /// Of a hook that `listen` is sent and that is answered nothing.
    pub(crate) fn sent(body: Vec<u8>, lacks: Option<&'static str>) -> Heard {
        Heard {
            event: None,
            sent: Some(ToListen { body, lacks }),
        }
    }
}

/// What `listen` takes of a hook.
pub enum FromHook {
    /// A place, to ask the branch of.
    Place(Noticed),
    /// What a tool call ties of a subagent.
    Tie(Box<Subagent>),
}
