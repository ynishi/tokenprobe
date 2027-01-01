//! The input and the answer of a hook, as Claude Code writes the one and reads the other. What to
//! answer, and in which words, is decided by the command.
//!
//! ```text
//! the input that runs a command ─> heard ─> Input { session, prompt, happened }
//!                Prompt            the user gave a message
//!                SubagentStart     with its id: what its start is told by
//!                Labelled          the tool `label` did what it was asked: with the tool call, and
//!                                  what that was given and made in
//!                Stop              the agent is about to stop
//!                Other             no answer
//!
//! the input sent to `listen` ─> notice ─> the place it tells of (`stand`)
//! Answer { agent: Tell | Hold, user } ─> written ─> JSON
//! ```
//!
//! Of the input the name of the event, the ids of the session, the prompt, the subagent and the tool
//! call, whether the agent was held before, the name of the tool and, of its input, whether an account
//! and a subagent are named, are read: no prompt, no result of a tool and no path is. An id that is no
//! word is as one that is not there, and is told of in [`Input::unused`].

use serde::de::IgnoredAny;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use tokenprobe_core::domain::words::{AgentId, NotAWord, PromptId, SessionId, ToolCallId};

use crate::adapters::claude_code::settings::wanted::event;
use crate::adapters::claude_code::stand;
use crate::adapters::shared::hook::{
    Answer, FromHook, Happened, Heard, Input, Labelled, NotAnInput, On, ToAgent, Within,
};

/// The most characters of context Claude Code takes from a hook as it is.
pub const LIMIT: usize = 10_000;

/// The variable that says whether a person is there, and what it holds when one is.
pub const ATTENDED: (&str, &str) = ("CLAUDE_CODE_SESSION_ATTENDED", "1");

/// The members read of the input, as Claude Code writes them.
#[derive(Deserialize)]
struct Written {
    hook_event_name: String,
    session_id: Option<String>,
    prompt_id: Option<String>,
    agent_id: Option<String>,
    #[serde(default)]
    stop_hook_active: bool,
    tool_name: Option<String>,
    tool_use_id: Option<String>,
    tool_input: Option<ToolInput>,
}

/// What is read of the input of a tool: whether these are named, and not what they are.
#[derive(Deserialize)]
struct ToolInput {
    account: Option<IgnoredAny>,
    agent: Option<IgnoredAny>,
}

/// What a hook that runs a command says. `label` is the name Claude Code gives the tool `label`.
pub fn heard(input: &str, label: &str) -> Result<Heard, NotAnInput> {
    read(input, label).map(Heard::event)
}

/// What a hook that is sent to `listen` tells it: none for a hook that tells of no place.
pub fn notice(body: &[u8]) -> Result<Option<FromHook>, NotAnInput> {
    stand::read(body).map(|noticed| noticed.map(FromHook::Place))
}

/// Reads the input of a hook. `label` is the name Claude Code gives the tool `label`.
fn read(text: &str, label: &str) -> Result<Input, NotAnInput> {
    let written: Written = serde_json::from_str(text).map_err(|_| NotAnInput)?;
    let mut ids = Ids(Vec::new());
    let session = ids.id("session_id", written.session_id.as_deref(), SessionId::new);
    let prompt = ids.id("prompt_id", written.prompt_id.as_deref(), PromptId::new);
    let agent = ids.id("agent_id", written.agent_id.as_deref(), AgentId::new);
    let happened = match written.hook_event_name.as_str() {
        event::PROMPT => Happened::Prompt,
        event::SUBAGENT => Happened::SubagentStart { agent },
        event::STOP => Happened::Stop {
            held_before: written.stop_hook_active,
        },
        event::TOOL if written.tool_name.as_deref() == Some(label) => {
            let named = written.tool_input;
            Happened::Labelled(Labelled {
                tool_call: ids.id(
                    "tool_use_id",
                    written.tool_use_id.as_deref(),
                    ToolCallId::new,
                ),
                account: named.as_ref().is_some_and(|named| named.account.is_some()),
                agent: named.is_some_and(|named| named.agent.is_some()),
                within: match written.agent_id {
                    None => Within::Main,
                    Some(_) => Within::Agent(agent),
                },
            })
        }
        _ => Happened::Other,
    };
    Ok(Input {
        session,
        prompt,
        happened,
        unused: ids.0,
    })
}

/// The ids of an input as they are read, with those that cannot be used.
struct Ids(Vec<(&'static str, NotAWord)>);

impl Ids {
    /// The id a member holds; none when it is not there, or cannot be used.
    fn id<T>(
        &mut self,
        member: &'static str,
        text: Option<&str>,
        of: fn(&str) -> Result<T, NotAWord>,
    ) -> Option<T> {
        match of(text?) {
            Ok(id) => Some(id),
            Err(why) => {
                self.0.push((member, why));
                None
            }
        }
    }
}

/// The name Claude Code has for an event at which the agent can be told something.
fn event_of(on: On) -> &'static str {
    match on {
        On::Prompt => event::PROMPT,
        On::SubagentStart => event::SUBAGENT,
        On::ToolDone => event::TOOL,
    }
}

/// An answer, as Claude Code reads it.
#[derive(Default, Serialize)]
#[serde(rename_all = "camelCase")]
struct AnswerDto<'a> {
    #[serde(skip_serializing_if = "Option::is_none")]
    hook_specific_output: Option<Told<'a>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    system_message: Option<&'a str>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct Told<'a> {
    hook_event_name: &'static str,
    additional_context: &'a str,
}

/// The answer as it is written; none when there is nothing to say.
///
/// An agent that is held is answered with a context of its stop: Claude Code goes on for it, as it
/// does for `"decision": "block"`, but shows the user that one as a problem.
pub fn written(answer: &Answer) -> Result<Option<Value>, serde_json::Error> {
    if *answer == Answer::default() {
        return Ok(None);
    }
    let mut dto = AnswerDto {
        system_message: answer.user.as_deref(),
        ..AnswerDto::default()
    };
    let told = answer.agent.as_ref().map(|agent| match agent {
        ToAgent::Tell(on, text) => (event_of(*on), text),
        ToAgent::Hold(why) => (event::STOP, why),
    });
    dto.hook_specific_output = told.map(|(hook_event_name, text)| Told {
        hook_event_name,
        additional_context: text,
    });
    serde_json::to_value(dto).map(Some)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    use tokenprobe_core::domain::label::Placed;

    fn read_value(input: Value) -> Input {
        read(&input.to_string(), "mcp__tokenprobe__label").expect("an input")
    }

    #[test]
    fn a_start_of_a_subagent_is_told_by_the_ids_alone() {
        let start = json!({ "hook_event_name": "SubagentStart", "session_id": "s", "prompt_id": "p",
            "agent_id": "a", "agent_type": "Explore", "cwd": "/srv/secret" });
        let (key, prompt) = read_value(start.clone()).began().expect("a start");
        assert_eq!(
            (key.session.as_str(), key.agent.as_str(), prompt.as_str()),
            ("s", "a", "p")
        );
        for member in ["session_id", "prompt_id", "agent_id"] {
            let mut without = start.clone();
            without[member] = Value::Null;
            assert_eq!(read_value(without).began(), None, "{member}");
        }
        assert_eq!(
            read_value(json!({ "hook_event_name": "Stop" })).began(),
            None
        );
    }

    #[test]
    fn an_id_that_cannot_be_used_is_told_of_and_one_that_is_not_there_is_not() {
        let whole = json!({ "hook_event_name": "PostToolUse", "session_id": "s", "prompt_id": "p",
            "agent_id": "a", "tool_name": "mcp__tokenprobe__label", "tool_use_id": "t" });
        assert_eq!(read_value(whole.clone()).unused, []);
        for member in ["session_id", "prompt_id", "agent_id", "tool_use_id"] {
            let mut input = whole.clone();
            input[member] = json!("");
            assert_eq!(
                read_value(input.clone()).unused,
                [(member, NotAWord::Empty)]
            );
            input[member] = Value::Null;
            assert_eq!(read_value(input).unused, [], "{member}");
        }
    }

    /// The input after a call of the tool `label`, with more members and what the tool was given.
    fn labelled(more: Value, given: Value) -> Input {
        let mut input = json!({ "hook_event_name": "PostToolUse", "session_id": "s", "prompt_id": "p",
            "tool_name": "mcp__tokenprobe__label", "tool_use_id": "t", "tool_input": given });
        for (name, value) in more.as_object().expect("members") {
            input[name] = value.clone();
        }
        read_value(input)
    }

    #[test]
    fn a_label_is_placed_in_what_its_tool_call_was_made_in() {
        let tool_call = ToolCallId::new("t").expect("an id");
        let prompt = Placed::InPrompt(PromptId::new("p").expect("an id"));
        let agent = Placed::InAgent(AgentId::new("a").expect("an id"));
        let account = json!({ "account": "fix" });
        assert_eq!(
            labelled(json!({}), account.clone()).placed(),
            Some((tool_call.clone(), prompt))
        );
        let within = json!({ "agent_id": "a" });
        assert_eq!(
            labelled(within, account.clone()).placed(),
            Some((tool_call, agent))
        );
        // One for a subagent named by its id is on that, whoever gave it.
        let of_agent = labelled(json!({}), json!({ "account": "fix", "agent": "a" }));
        assert_eq!(of_agent.placed(), None);
        assert!(matches!(
            of_agent.happened,
            Happened::Labelled(Labelled {
                account: true,
                agent: true,
                within: Within::Main,
                ..
            })
        ));
        // A subagent whose id cannot be used is not taken for the session itself.
        assert_eq!(
            labelled(json!({ "agent_id": "" }), account.clone()).placed(),
            None
        );
        assert_eq!(
            labelled(json!({ "tool_use_id": null }), account.clone()).placed(),
            None
        );
        let other = labelled(json!({ "tool_name": "Bash" }), account);
        assert_eq!(other.happened, Happened::Other);
    }

    #[test]
    fn an_input_that_is_none_is_not_quoted() {
        let refused = read(r#"{"secret":1}"#, "mcp__tokenprobe__label").expect_err("no input");
        assert_eq!(refused.to_string(), "the input is not that of a hook");
    }

    #[test]
    fn an_answer_is_written_as_the_client_reads_it() {
        let of = |agent, user: Option<&str>| {
            written(&Answer {
                agent,
                user: user.map(str::to_owned),
            })
            .expect("JSON")
        };
        assert_eq!(of(None, None), None);
        for (on, event) in [
            (On::Prompt, "UserPromptSubmit"),
            (On::SubagentStart, "SubagentStart"),
            (On::ToolDone, "PostToolUse"),
        ] {
            assert_eq!(
                of(Some(ToAgent::Tell(on, "a".to_owned())), None),
                Some(json!({ "hookSpecificOutput":
                    { "hookEventName": event, "additionalContext": "a" } }))
            );
        }
        assert_eq!(
            of(Some(ToAgent::Hold("b".to_owned())), Some("c")),
            Some(json!({ "hookSpecificOutput":
                { "hookEventName": "Stop", "additionalContext": "b" }, "systemMessage": "c" }))
        );
        assert_eq!(of(None, Some("c")), Some(json!({ "systemMessage": "c" })));
    }
}
