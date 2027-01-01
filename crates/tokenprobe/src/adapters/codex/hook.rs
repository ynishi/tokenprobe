//! The input and the answer of a hook of Codex, and what is sent of a hook to `listen` (ADR-186).
//!
//! ```text
//! the input ─> heard ─> an event to answer
//!                Prompt            the user gave a message, with its turn
//!                SubagentStart     with the id of the subagent
//!                Other             no answer
//!              or what `listen` is sent
//!                Place             a tool call is about to run, or a run ends
//!                Unread            a hook of a place that lacks what tells one: the member
//!
//! Sent: Place  ─> the body that `listen` takes ─> notice ─> the place
//!       Unread ─> the body that `listen` takes ─> refused, and so counted there
//! what the agent is told ─> written ─> JSON
//! ```
//!
//! Of the input the name of the event, the ids of the session, the turn, the subagent and the tool
//! call, and the directory are read: no message, nothing a tool was given and no answer is made a
//! value. An input that names a subagent is of one, and with an id that cannot be used no place is
//! told of it. Of a hook of a place that cannot be read, the name of one member is sent, as it is
//! written here, and nothing of what it holds.

use serde::{Deserialize, Deserializer, Serialize};
use serde_json::Value;
use tokenprobe_core::domain::label::Placed;
use tokenprobe_core::domain::seen::Look;
use tokenprobe_core::domain::words::{AgentId, NotAWord, PromptId, SessionId, ToolCallId};

use super::run::run_of;
use crate::adapters::shared::hook::{
    Answer, FromHook, Happened, Heard, Input, NotAnInput, On, ToAgent,
};
use crate::adapters::shared::place::Noticed;

/// The path the hooks of a place are sent to.
pub const PATH: &str = "/v1/hooks/codex";

/// The most bytes of context a hook gives Codex here: by its source, it puts more aside in a file.
pub const LIMIT: usize = 10_000;

/// The events of Codex the hooks are for.
pub mod event {
    /// The user gave a message.
    pub const PROMPT: &str = "UserPromptSubmit";
    /// A subagent starts.
    pub const SUBAGENT: &str = "SubagentStart";
    /// A tool call is about to run.
    pub const PRE_TOOL: &str = "PreToolUse";
    /// The agent is about to stop.
    pub const STOP: &str = "Stop";
    /// A subagent is about to stop.
    pub const SUBAGENT_STOP: &str = "SubagentStop";
    /// All of them.
    pub const ALL: [&str; 5] = [PROMPT, SUBAGENT, PRE_TOOL, STOP, SUBAGENT_STOP];
}

/// The members read of the input, as Codex writes them.
#[derive(Deserialize)]
struct Written {
    hook_event_name: String,
    session_id: Option<Value>,
    turn_id: Option<Value>,
    /// Whatever it holds: that it is there says that a subagent is meant.
    #[serde(default, deserialize_with = "there")]
    agent_id: Option<Value>,
    tool_use_id: Option<Value>,
    cwd: Option<Value>,
}

fn there<'de, D: Deserializer<'de>>(from: D) -> Result<Option<Value>, D::Error> {
    Value::deserialize(from).map(Some)
}

/// A member of the input that a hook of a place is told by.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Member {
    /// The session.
    SessionId,
    /// The turn.
    TurnId,
    /// The subagent.
    AgentId,
    /// The tool call.
    ToolUseId,
    /// The directory.
    Cwd,
}

impl Member {
    /// As Codex writes it.
    pub fn name(self) -> &'static str {
        match self {
            Member::SessionId => "session_id",
            Member::TurnId => "turn_id",
            Member::AgentId => "agent_id",
            Member::ToolUseId => "tool_use_id",
            Member::Cwd => "cwd",
        }
    }
}

/// What a hook that runs a command says. A hook of a place tells `listen` and is answered nothing;
/// the turn of a subagent that starts is its own and no prompt.
pub fn heard(input: &str) -> Result<Heard, NotAnInput> {
    let written: Written = serde_json::from_str(input).map_err(|_| NotAnInput)?;
    let name = written.hook_event_name.as_str();
    let of_place = matches!(name, event::PRE_TOOL | event::STOP | event::SUBAGENT_STOP);
    // A member that is no text: a hook of a place says which, any other input is refused.
    let mut texts = [
        &written.session_id,
        &written.turn_id,
        &written.tool_use_id,
        &written.cwd,
    ]
    .into_iter()
    .flatten();
    if !of_place && !texts.all(Value::is_string) {
        return Err(NotAnInput);
    }
    let mut unused = Vec::new();
    let session = id(
        &mut unused,
        Member::SessionId,
        &written.session_id,
        SessionId::new,
    );
    let turn = id(&mut unused, Member::TurnId, &written.turn_id, PromptId::new);
    let of_subagent = written.agent_id.is_some();
    let named = written.agent_id.as_ref().and_then(Value::as_str);
    let agent = session.as_ref().zip(named).and_then(|(session, thread)| {
        run_of(session, thread)
            .map_err(|why| unused.push((Member::AgentId.name(), why)))
            .ok()
            .flatten()
    });
    let (happened, prompt) = match name {
        // None for one of a subagent, and where the id cannot be used.
        event::PROMPT => (Happened::Prompt, turn.filter(|_| !of_subagent)),
        event::SUBAGENT => (Happened::SubagentStart { agent }, None),
        _ if of_place => {
            let tool_call = id(
                &mut unused,
                Member::ToolUseId,
                &written.tool_use_id,
                ToolCallId::new,
            );
            // A subagent that cannot be told is not taken for the session itself.
            let is_told = (agent.is_some() || !of_subagent)
                && (agent.is_some() || name != event::SUBAGENT_STOP);
            let is_named = tool_call.is_some() || name != event::PRE_TOOL;
            let directory = written.cwd.as_ref().and_then(Value::as_str);
            // The first member that is missing or cannot be used is the one that is said.
            let place = match (&session, &turn, directory) {
                (None, _, _) => Sent::Unread(Member::SessionId),
                (_, None, _) => Sent::Unread(Member::TurnId),
                _ if !is_told => Sent::Unread(Member::AgentId),
                _ if !is_named => Sent::Unread(Member::ToolUseId),
                (_, _, None) => Sent::Unread(Member::Cwd),
                (Some(session), Some(turn), Some(directory)) => Sent::Place(Place {
                    session: session.as_str().to_string(),
                    turn: turn.as_str().to_string(),
                    agent: agent.as_ref().map(|agent| agent.as_str().to_string()),
                    tool_call: tool_call
                        .filter(|_| name == event::PRE_TOOL)
                        .map(|id| id.as_str().to_string()),
                    directory: directory.to_string(),
                }),
            };
            return to_listen(&place);
        }
        _ => (Happened::Other, None),
    };
    Ok(Heard::event(Input {
        session,
        prompt,
        happened,
        unused,
    }))
}

/// What `listen` is sent of a hook of a place.
fn to_listen(sent: &Sent) -> Result<Heard, NotAnInput> {
    let lacks = match sent {
        Sent::Unread(member) => Some(member.name()),
        Sent::Place(_) => None,
    };
    // A value of texts alone is always written.
    let body = sent.written().map_err(|_| NotAnInput)?;
    Ok(Heard::sent(body, lacks))
}

/// What a hook that is sent to `listen` tells it: the place. The command `hook` sends what tells of
/// one, or that it could not read one.
pub fn notice(body: &[u8]) -> Result<Option<FromHook>, NotAnInput> {
    let seen = Sent::read(body)?;
    let noticed = Noticed::at(seen.session, seen.look, seen.directory)?;
    Ok(Some(FromHook::Place(noticed)))
}

/// The id a member holds; none when it is not there, or cannot be used.
fn id<T>(
    unused: &mut Vec<(&'static str, NotAWord)>,
    member: Member,
    held: &Option<Value>,
    of: fn(&str) -> Result<T, NotAWord>,
) -> Option<T> {
    match of(held.as_ref()?.as_str()?) {
        Ok(id) => Some(id),
        Err(why) => {
            unused.push((member.name(), why));
            None
        }
    }
}

/// What goes to `listen`: written by the hook and read by `listen`, by this one type.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Sent {
    /// A place.
    Place(Place),
    /// A hook of a place that could not be read, by the member it lacks.
    Unread(Member),
}

/// The ids and the directory of a hook of a place. It holds a directory, so it is not written
/// anywhere but to `listen`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Place {
    session: String,
    turn: String,
    agent: Option<String>,
    /// The tool call that is about to run; none at the end of a run.
    tool_call: Option<String>,
    directory: String,
}

/// What `listen` takes of it.
pub struct Seen {
    /// The session.
    pub session: SessionId,
    /// What was looked at.
    pub look: Look,
    /// The directory the tool call runs in, or the run stands in.
    pub directory: String,
}

impl Sent {
    /// The body it is sent as.
    pub fn written(&self) -> Result<Vec<u8>, serde_json::Error> {
        serde_json::to_vec(self)
    }

    /// Reads such a body. Refused where it tells of no place: no such body, or that of a hook that
    /// could not be read.
    pub fn read(body: &[u8]) -> Result<Seen, NotAnInput> {
        let sent = serde_json::from_slice(body).map_err(|_| NotAnInput)?;
        let Sent::Place(sent) = sent else {
            return Err(NotAnInput);
        };
        let session = SessionId::new(&sent.session).map_err(|_| NotAnInput)?;
        let within = match &sent.agent {
            Some(agent) => AgentId::new(agent).map(Placed::InAgent),
            None => PromptId::new(&sent.turn).map(Placed::InPrompt),
        };
        let within = within.map_err(|_| NotAnInput)?;
        let look = match &sent.tool_call {
            Some(tool_call) => Look::Asked {
                tool_call: ToolCallId::new(tool_call).map_err(|_| NotAnInput)?,
                within: Some(within),
            },
            None => Look::Ended(within),
        };
        Ok(Seen {
            session,
            look,
            directory: sent.directory,
        })
    }
}

/// An answer to a hook, as Codex reads it.
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct Told<'a> {
    hook_specific_output: Output<'a>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct Output<'a> {
    hook_event_name: &'static str,
    additional_context: &'a str,
}

/// The answer as it is written; none when there is nothing to say to it. Nothing of a hook of Codex
/// is asked for after a tool call or at a stop, and the user is shown nothing.
pub fn written(answer: &Answer) -> Result<Option<Value>, serde_json::Error> {
    let told = match &answer.agent {
        Some(ToAgent::Tell(On::Prompt, text)) => Some((event::PROMPT, text)),
        Some(ToAgent::Tell(On::SubagentStart, text)) => Some((event::SUBAGENT, text)),
        Some(ToAgent::Tell(On::ToolDone, _) | ToAgent::Hold(_)) | None => None,
    };
    let told = told.map(|(event, text)| Told {
        hook_specific_output: Output {
            hook_event_name: event,
            additional_context: text,
        },
    });
    told.map(serde_json::to_value).transpose()
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn input(event: &str, more: Value) -> Value {
        let mut input = json!({
            "hook_event_name": event,
            "session_id": "s1",
            "turn_id": "t1",
            "cwd": "/srv/demo",
            "prompt": "secret message",
            "tool_input": { "command": "cat /srv/secret" },
            "last_assistant_message": "secret answer",
        });
        for (name, value) in more.as_object().expect("members") {
            input[name] = value.clone();
        }
        input
    }

    fn of(input: &Value) -> Heard {
        heard(&input.to_string()).expect("an input")
    }

    /// The event of an input that is answered, and of which `listen` is sent nothing.
    fn event_of(input: &Value) -> Input {
        let heard = of(input);
        assert!(heard.sent.is_none(), "{input}");
        heard.event.expect("an event")
    }

    fn seen(input: &Value) -> Option<(Look, String)> {
        let heard = of(input);
        assert!(heard.event.is_none(), "{input}");
        let sent = heard.sent?;
        assert_eq!(sent.lacks, None, "{input}");
        let body = sent.body;
        assert!(!String::from_utf8_lossy(&body).contains("secret"));
        let read: Sent = serde_json::from_slice(&body).expect("what was written");
        assert!(matches!(read, Sent::Place(_)), "{read:?}");
        let seen = Sent::read(&body).expect("a place");
        Some((seen.look, seen.directory))
    }

    #[test]
    fn a_message_is_the_prompt_of_its_turn_and_the_start_of_a_subagent_has_none() {
        let message = event_of(&input(event::PROMPT, json!({})));
        assert_eq!(
            (message.happened, message.prompt),
            (Happened::Prompt, PromptId::new("t1").ok())
        );
        let of_agent = event_of(&input(event::PROMPT, json!({ "agent_id": "a1" })));
        assert_eq!(
            (of_agent.happened, of_agent.prompt),
            (Happened::Prompt, None)
        );
        let start = event_of(&input(event::SUBAGENT, json!({ "agent_id": "a1" })));
        let agent = AgentId::new("a1").ok();
        assert_eq!(start.happened, Happened::SubagentStart { agent });
    }

    #[test]
    fn the_three_hooks_of_a_place_send_ids_and_the_directory() {
        let prompt = Placed::InPrompt(PromptId::new("t1").expect("a word"));
        let agent = Placed::InAgent(AgentId::new("a1").expect("a word"));
        let tool_call = ToolCallId::new("c1").expect("a word");
        let asked = |within: &Placed| Look::Asked {
            tool_call: tool_call.clone(),
            within: Some(within.clone()),
        };
        let tool = json!({ "tool_use_id": "c1" });
        let of_agent = json!({ "tool_use_id": "c1", "agent_id": "a1" });
        for (input, look) in [
            (input(event::PRE_TOOL, tool), asked(&prompt)),
            (input(event::PRE_TOOL, of_agent), asked(&agent)),
            (input(event::STOP, json!({})), Look::Ended(prompt.clone())),
            (
                input(event::SUBAGENT_STOP, json!({ "agent_id": "a1" })),
                Look::Ended(agent.clone()),
            ),
        ] {
            assert_eq!(seen(&input), Some((look, "/srv/demo".to_string())));
        }
    }

    #[test]
    fn an_event_that_is_of_no_place_sends_nothing() {
        for name in ["PostToolUse", "SessionStart"] {
            assert_eq!(event_of(&input(name, json!({}))).happened, Happened::Other);
        }
    }

    #[test]
    fn a_hook_of_a_place_that_lacks_what_tells_one_sends_the_name_of_the_member_alone() {
        let tool = |more: Value| {
            let mut all = json!({ "tool_use_id": "c1" });
            for (name, value) in more.as_object().expect("members") {
                all[name] = value.clone();
            }
            input(event::PRE_TOOL, all)
        };
        for (input, lacks) in [
            (input(event::PRE_TOOL, json!({})), Member::ToolUseId),
            (tool(json!({ "agent_id": "" })), Member::AgentId),
            (tool(json!({ "agent_id": null })), Member::AgentId),
            (tool(json!({ "agent_id": "s1" })), Member::AgentId),
            (input(event::SUBAGENT_STOP, json!({})), Member::AgentId),
            (
                input(event::STOP, json!({ "turn_id": null })),
                Member::TurnId,
            ),
            (
                input(event::STOP, json!({ "session_id": null })),
                Member::SessionId,
            ),
            (input(event::STOP, json!({ "cwd": null })), Member::Cwd),
            (
                input(event::STOP, json!({ "cwd": { "secret": "secret" } })),
                Member::Cwd,
            ),
        ] {
            let sent = of(&input).sent.expect("something for `listen`");
            assert_eq!(sent.lacks, Some(lacks.name()), "{input}");
            let body_text = String::from_utf8(sent.body.clone()).expect("a text");
            assert_eq!(body_text, format!(r#"{{"unread":"{}"}}"#, lacks.name()));
            assert!(Sent::read(&sent.body).is_err(), "it is counted as unread");
        }
    }

    #[test]
    fn an_input_and_a_body_that_are_none_are_refused() {
        assert!(matches!(heard("secret"), Err(NotAnInput)));
        assert!(Sent::read(br#"{"secret":1}"#).is_err());
    }
}
