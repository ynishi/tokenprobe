//! The form a link is kept in.

use serde::{Deserialize, Serialize};
use tokenprobe_core::domain::route::{Answers, Link, Place};
use tokenprobe_core::domain::words::{AgentId, CallId, PromptId, SessionId, ToolCallId, ToolName};

use super::dto::{NotAnEntry, word};

#[derive(Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum LinkDto {
    Started {
        session: String,
        agent: String,
        by: Option<StarterDto>,
    },
    UsedInMain {
        session: String,
        tool_call: String,
        prompt: Option<String>,
        to: Option<String>,
    },
    UsedInAgent {
        session: String,
        tool_call: String,
        agent: String,
        answers: AnswersDto,
    },
    Continues {
        session: String,
        prompt: String,
        tool_call: String,
    },
    Asked {
        tool_call: String,
        call: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        tool: Option<String>,
    },
    Answered {
        session: String,
        agent: String,
        call: String,
        answers: AnswersDto,
    },
}

/// The tool call that started a subagent; no `agent` stands for the session itself.
#[derive(Serialize, Deserialize)]
pub struct StarterDto {
    tool_call: String,
    agent: Option<String>,
}

#[derive(Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AnswersDto {
    Opening,
    Later { prompt: Option<String> },
    OtherAgent(String),
    Copied,
    Untold,
}

impl From<Link> for LinkDto {
    fn from(link: Link) -> LinkDto {
        match link {
            Link::Started { session, agent, by } => LinkDto::Started {
                session: session.to_string(),
                agent: agent.to_string(),
                by: by.map(|(tool_call, place)| StarterDto {
                    tool_call: tool_call.to_string(),
                    agent: match place {
                        Place::Main => None,
                        Place::Agent(id) => Some(id.to_string()),
                    },
                }),
            },
            Link::UsedInMain {
                session,
                tool_call,
                prompt,
                to,
            } => LinkDto::UsedInMain {
                session: session.to_string(),
                tool_call: tool_call.to_string(),
                prompt: prompt.map(|id| id.to_string()),
                to: to.map(|id| id.to_string()),
            },
            Link::UsedInAgent {
                session,
                tool_call,
                agent,
                answers,
            } => LinkDto::UsedInAgent {
                session: session.to_string(),
                tool_call: tool_call.to_string(),
                agent: agent.to_string(),
                answers: answers.into(),
            },
            Link::Continues {
                session,
                prompt,
                tool_call,
            } => LinkDto::Continues {
                session: session.to_string(),
                prompt: prompt.to_string(),
                tool_call: tool_call.to_string(),
            },
            Link::Asked {
                tool_call,
                call,
                tool,
            } => LinkDto::Asked {
                tool_call: tool_call.to_string(),
                call: call.to_string(),
                tool: tool.map(|name| name.to_string()),
            },
            Link::Answered {
                session,
                agent,
                call,
                answers,
            } => LinkDto::Answered {
                session: session.to_string(),
                agent: agent.to_string(),
                call: call.to_string(),
                answers: answers.into(),
            },
        }
    }
}

impl TryFrom<LinkDto> for Link {
    type Error = NotAnEntry;

    fn try_from(dto: LinkDto) -> Result<Link, NotAnEntry> {
        Ok(match dto {
            LinkDto::Started { session, agent, by } => Link::Started {
                session: SessionId::new(&session)?,
                agent: AgentId::new(&agent)?,
                by: by.map(starter).transpose()?,
            },
            LinkDto::UsedInMain {
                session,
                tool_call,
                prompt,
                to,
            } => Link::UsedInMain {
                session: SessionId::new(&session)?,
                tool_call: ToolCallId::new(&tool_call)?,
                prompt: word(prompt.as_ref(), PromptId::new)?,
                to: word(to.as_ref(), AgentId::new)?,
            },
            LinkDto::UsedInAgent {
                session,
                tool_call,
                agent,
                answers,
            } => Link::UsedInAgent {
                session: SessionId::new(&session)?,
                tool_call: ToolCallId::new(&tool_call)?,
                agent: AgentId::new(&agent)?,
                answers: answers.try_into()?,
            },
            LinkDto::Continues {
                session,
                prompt,
                tool_call,
            } => Link::Continues {
                session: SessionId::new(&session)?,
                prompt: PromptId::new(&prompt)?,
                tool_call: ToolCallId::new(&tool_call)?,
            },
            LinkDto::Asked {
                tool_call,
                call,
                tool,
            } => Link::Asked {
                tool_call: ToolCallId::new(&tool_call)?,
                call: CallId::new(&call)?,
                tool: word(tool.as_ref(), ToolName::new)?,
            },
            LinkDto::Answered {
                session,
                agent,
                call,
                answers,
            } => Link::Answered {
                session: SessionId::new(&session)?,
                agent: AgentId::new(&agent)?,
                call: CallId::new(&call)?,
                answers: answers.try_into()?,
            },
        })
    }
}

fn starter(dto: StarterDto) -> Result<(ToolCallId, Place), NotAnEntry> {
    let place = word(dto.agent.as_ref(), AgentId::new)?.map_or(Place::Main, Place::Agent);
    Ok((ToolCallId::new(&dto.tool_call)?, place))
}

impl From<Answers> for AnswersDto {
    fn from(answers: Answers) -> AnswersDto {
        match answers {
            Answers::Opening => AnswersDto::Opening,
            Answers::Later(prompt) => AnswersDto::Later {
                prompt: prompt.map(|id| id.to_string()),
            },
            Answers::OtherAgent(id) => AnswersDto::OtherAgent(id.to_string()),
            Answers::Copied => AnswersDto::Copied,
            Answers::Untold => AnswersDto::Untold,
        }
    }
}

impl TryFrom<AnswersDto> for Answers {
    type Error = NotAnEntry;

    fn try_from(dto: AnswersDto) -> Result<Answers, NotAnEntry> {
        Ok(match dto {
            AnswersDto::Opening => Answers::Opening,
            AnswersDto::Later { prompt } => Answers::Later(word(prompt.as_ref(), PromptId::new)?),
            AnswersDto::OtherAgent(id) => Answers::OtherAgent(AgentId::new(&id)?),
            AnswersDto::Copied => Answers::Copied,
            AnswersDto::Untold => Answers::Untold,
        })
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::super::dto::shape::{choices, written};
    use super::*;

    #[test]
    fn a_link_has_the_shape_of_0_3_0() {
        choices::<LinkDto>(&[
            "started",
            "used_in_main",
            "used_in_agent",
            "continues",
            "asked",
            "answered",
        ]);
        choices::<AnswersDto>(&["opening", "later", "other_agent", "copied", "untold"]);
        let text = || "x".to_string();
        written(
            LinkDto::Started {
                session: text(),
                agent: text(),
                by: Some(StarterDto {
                    tool_call: text(),
                    agent: Some(text()),
                }),
            },
            json!({ "started": {
                "session": "x", "agent": "x", "by": { "tool_call": "x", "agent": "x" },
            }}),
        );
        written(
            LinkDto::UsedInMain {
                session: text(),
                tool_call: text(),
                prompt: Some(text()),
                to: Some(text()),
            },
            json!({ "used_in_main": {
                "session": "x", "tool_call": "x", "prompt": "x", "to": "x",
            }}),
        );
        written(
            LinkDto::Continues {
                session: text(),
                prompt: text(),
                tool_call: text(),
            },
            json!({ "continues": { "session": "x", "prompt": "x", "tool_call": "x" } }),
        );
        written(
            LinkDto::Asked {
                tool_call: text(),
                call: text(),
                tool: Some(text()),
            },
            json!({ "asked": { "tool_call": "x", "call": "x", "tool": "x" } }),
        );
        let answers = [
            (AnswersDto::Opening, json!("opening")),
            (
                AnswersDto::Later {
                    prompt: Some(text()),
                },
                json!({ "later": { "prompt": "x" } }),
            ),
            (
                AnswersDto::OtherAgent(text()),
                json!({ "other_agent": "x" }),
            ),
            (AnswersDto::Copied, json!("copied")),
            (AnswersDto::Untold, json!("untold")),
        ];
        for (answers, said) in answers {
            written(
                LinkDto::UsedInAgent {
                    session: text(),
                    tool_call: text(),
                    agent: text(),
                    answers,
                },
                json!({ "used_in_agent": {
                    "session": "x", "tool_call": "x", "agent": "x", "answers": said,
                }}),
            );
        }
        written(
            LinkDto::Answered {
                session: text(),
                agent: text(),
                call: text(),
                answers: AnswersDto::Copied,
            },
            json!({ "answered": {
                "session": "x", "agent": "x", "call": "x", "answers": "copied",
            }}),
        );
    }
}
