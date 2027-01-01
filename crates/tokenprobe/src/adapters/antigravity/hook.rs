//! The input and the answer of a hook of the Antigravity CLI, and what is sent of a hook to
//! `listen` (ADR-188).
//!
//! ```text
//! the input ─> Happened
//!                Call     a model is about to be called: the two conversations, the number of the
//!                         step to come and the directory; `opens`: the first time in this go
//!                Tie      a tool call started a subagent, or sent one a message: ids alone
//!                Unread   what is read of it is missing or cannot be used: the member
//!                Other    nothing
//!          ─> heard ─> what `listen` is sent, and, at the first model call of a go, an event to
//!                      answer
//!
//! Sent: Place | Tie | Unread ─> the body that `listen` takes ─> notice
//!       Place  ─> the session, what was looked at, the directory
//!       Tie    ─> what is told of the subagent
//!       Unread ─> refused, and so counted there
//! what the agent is told ─> written ─> JSON
//! ```
//!
//! Of the input the name of the event, the ids of the two conversations and of the tool call, the
//! two numbers, the name of the tool, whether it failed and the directory are read. Of the tool that
//! sends a message the receiver is read too, and of the one that starts a subagent the id in its
//! result: the text the id is in goes no further than this module. No other member is made a value.

use serde::{Deserialize, Serialize};
use serde_json::Value;
use serde_json::value::RawValue;
use tokenprobe_core::domain::evidence::KnownBy;
use tokenprobe_core::domain::seen::{Look, StepNumber};
use tokenprobe_core::domain::subagent::Subagent;
use tokenprobe_core::domain::words::{AgentId, AgentKey, SessionId, ToolCallId};

pub use super::run::RunOf;
use super::run::{Untold, run_of};
use crate::adapters::shared::hook::{
    Answer, FromHook, Happened as Of, Heard, Input, NotAnInput, On, ToAgent,
};
use crate::adapters::shared::place::Noticed;

/// The path the hooks are sent to.
pub const PATH: &str = "/v1/hooks/antigravity";

/// The most bytes of context a hook gives the agent here. No document of the client says how many
/// it takes.
pub const LIMIT: usize = 10_000;

/// The events of the client the hooks are for.
pub mod event {
    /// A model is about to be called.
    pub const PRE_INVOCATION: &str = "PreInvocation";
    /// A tool call is done.
    pub const POST_TOOL: &str = "PostToolUse";
}

/// The tools whose call ties a subagent.
const STARTS_A_SUBAGENT: &str = "invoke_subagent";
const SENDS_A_MESSAGE: &str = "send_message";

/// The members read of the input, as the client writes them.
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Written {
    #[serde(rename = "hookEventName")]
    event: String,
    conversation_id: Option<Value>,
    root_conversation_id: Option<Value>,
    invocation_num: Option<Value>,
    initial_num_steps: Option<Value>,
    cwd: Option<Value>,
    tool_call: Option<Box<RawValue>>,
    error: Option<Value>,
    result: Option<Box<RawValue>>,
}

/// What is read of a tool call.
#[derive(Deserialize)]
struct Tool {
    id: Option<Value>,
    name: Option<Value>,
    args: Option<Box<RawValue>>,
}

/// What is read of what a tool that sends a message was given.
#[derive(Deserialize)]
struct Addressed {
    #[serde(rename = "Recipient")]
    recipient: Option<Value>,
}

/// What the client runs the hook for.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Happened {
    /// A model is about to be called.
    Call {
        /// What `listen` is sent of it.
        place: Place,
        /// The first time in this go.
        opens: bool,
        /// The run the model is called in.
        run: RunOf,
    },
    /// A tool call started a subagent, or sent one a message.
    Tie(Tie),
    /// What is read of this hook is missing or cannot be used: the first such member.
    Unread(Member),
    /// Something else.
    Other,
}

/// A member of the input that is read.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Member {
    /// The conversation of the run.
    ConversationId,
    /// The conversation all of it belongs to.
    RootConversationId,
    /// Which call of the model in this go it is.
    InvocationNum,
    /// The number of the step to come.
    InitialNumSteps,
    /// The directory.
    Cwd,
    /// The name of the tool.
    ToolName,
    /// The tool call.
    ToolCallId,
    /// Whether the tool failed.
    Error,
    /// Who a message is sent to.
    Recipient,
    /// The subagent that was started, in the result.
    Result,
}

impl Member {
    /// As the client writes it.
    pub fn name(self) -> &'static str {
        match self {
            Member::ConversationId => "conversationId",
            Member::RootConversationId => "rootConversationId",
            Member::InvocationNum => "invocationNum",
            Member::InitialNumSteps => "initialNumSteps",
            Member::Cwd => "cwd",
            Member::ToolName => "toolCall.name",
            Member::ToolCallId => "toolCall.id",
            Member::Error => "error",
            Member::Recipient => "toolCall.args.Recipient",
            Member::Result => "result",
        }
    }
}

/// What goes to `listen`: written by the hook and read by `listen`, by this one type.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Sent {
    /// Where a model is about to be called.
    Place(Place),
    /// What a tool call ties.
    Tie(Tie),
    /// A hook that could not be read, by the member it lacks.
    Unread(Member),
}

/// The ids, the number and the directory of a hook before a model call. It holds a directory, so it
/// is not written anywhere but to `listen`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Place {
    session: String,
    own: String,
    step: u64,
    directory: String,
}

/// What a tool call ties, by ids alone.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case", deny_unknown_fields)]
pub enum Tie {
    /// It started a subagent.
    Started {
        /// The session.
        session: String,
        /// The tool call.
        tool_call: String,
        /// The subagent.
        agent: String,
    },
    /// It sent a message to a run.
    Messaged {
        /// The session.
        session: String,
        /// The tool call.
        tool_call: String,
        /// Who it was sent to.
        to: String,
    },
}

/// What `listen` takes of a body.
pub enum Seen {
    /// A place, to ask the branch of.
    Place {
        /// The session.
        session: SessionId,
        /// What was looked at.
        look: Look,
        /// The directory of the run.
        directory: String,
    },
    /// What is told of a subagent.
    Tie(Box<Subagent>),
}

impl Sent {
    /// The body it is sent as.
    pub fn written(&self) -> Result<Vec<u8>, serde_json::Error> {
        serde_json::to_vec(self)
    }

    /// Reads such a body. Refused where it tells nothing: no such body, one with an id that cannot
    /// be used, or that of a hook that could not be read.
    pub fn read(body: &[u8]) -> Result<Seen, NotAnInput> {
        match serde_json::from_slice(body).map_err(|_| NotAnInput)? {
            Sent::Place(place) => {
                let session = SessionId::new(&place.session).map_err(|_| NotAnInput)?;
                let own = SessionId::new(&place.own).map_err(|_| NotAnInput)?;
                let look = Look::Called {
                    own,
                    // The client counts the steps of a conversation from zero.
                    step: StepNumber::counted_from_zero(place.step),
                    within: None,
                };
                Ok(Seen::Place {
                    session,
                    look,
                    directory: place.directory,
                })
            }
            Sent::Tie(tie) => tie.told().map(|told| Seen::Tie(Box::new(told))),
            Sent::Unread(_) => Err(NotAnInput),
        }
    }
}

impl Tie {
    /// What it tells of the subagent: that the tool call seems to have started it, or sent it a
    /// message.
    fn told(self) -> Result<Subagent, NotAnInput> {
        let (session, tool_call, agent, starts) = match self {
            Tie::Started {
                session,
                tool_call,
                agent,
            } => (session, tool_call, agent, true),
            Tie::Messaged {
                session,
                tool_call,
                to,
            } => (session, tool_call, to, false),
        };
        let key = AgentKey {
            session: SessionId::new(&session).map_err(|_| NotAnInput)?,
            agent: AgentId::new(&agent).map_err(|_| NotAnInput)?,
        };
        let tool_call = ToolCallId::new(&tool_call).map_err(|_| NotAnInput)?;
        let mut subagent = Subagent::named(key);
        if starts {
            // The id of the subagent was taken out of a text, the result of the tool.
            subagent.started_by(tool_call, KnownBy::OutOfText);
        } else {
            subagent.was_sent(tool_call);
        }
        Ok(subagent)
    }
}

/// What a hook that runs a command says. Before the first model call of a go the agent is asked for
/// a label, beside what `listen` is sent.
pub fn heard(input: &str) -> Result<Heard, NotAnInput> {
    // A value of texts and numbers alone is always written.
    let body = |sent: Sent| sent.written().map_err(|_| NotAnInput);
    Ok(match said(input)? {
        Happened::Call { place, opens, run } => {
            let event = opens.then(|| {
                let (session, happened) = match run {
                    RunOf::Itself(session) => (session, Of::Prompt),
                    RunOf::Subagent(key) => (key.session, Of::SubagentGo { agent: key.agent }),
                };
                // The go is not named, so the label of this one is given with the tool alone.
                Input {
                    session: Some(session),
                    prompt: None,
                    happened,
                    unused: Vec::new(),
                }
            });
            let sent = Heard::sent(body(Sent::Place(place))?, None);
            Heard { event, ..sent }
        }
        Happened::Tie(tie) => Heard::sent(body(Sent::Tie(tie))?, None),
        Happened::Unread(member) => Heard::sent(body(Sent::Unread(member))?, Some(member.name())),
        Happened::Other => Heard::default(),
    })
}

/// What a hook that is sent to `listen` tells it: the place, or what a tool call ties. The command
/// `hook` sends these, or that it could not read one.
pub fn notice(body: &[u8]) -> Result<Option<FromHook>, NotAnInput> {
    match Sent::read(body)? {
        Seen::Place {
            session,
            look,
            directory,
        } => {
            let noticed = Noticed::at(session, look, directory)?;
            Ok(Some(FromHook::Place(noticed)))
        }
        Seen::Tie(subagent) => Ok(Some(FromHook::Tie(subagent))),
    }
}

/// Reads what the input of a hook says.
pub(super) fn said(input: &str) -> Result<Happened, NotAnInput> {
    let written: Written = serde_json::from_str(input).map_err(|_| NotAnInput)?;
    let happened = match written.event.as_str() {
        event::PRE_INVOCATION => before_a_call(&written),
        event::POST_TOOL => after_a_tool(&written),
        _ => Ok(Happened::Other),
    };
    Ok(happened.unwrap_or_else(Happened::Unread))
}

/// The run of the two conversations of an input.
fn run_said(written: &Written) -> Result<RunOf, Member> {
    let own = written.conversation_id.as_ref().and_then(Value::as_str);
    let root = written
        .root_conversation_id
        .as_ref()
        .and_then(Value::as_str);
    run_of(own, root).map_err(|why| match why {
        Untold::Own => Member::ConversationId,
        Untold::Root => Member::RootConversationId,
    })
}

/// The two ids of a run: the session, and the conversation of the run itself.
fn ids(run: &RunOf) -> (&str, &str) {
    match run {
        RunOf::Itself(session) => (session.as_str(), session.as_str()),
        RunOf::Subagent(key) => (key.session.as_str(), key.agent.as_str()),
    }
}

fn before_a_call(written: &Written) -> Result<Happened, Member> {
    let run = run_said(written)?;
    let number = |held: &Option<Value>, member| held.as_ref().and_then(Value::as_u64).ok_or(member);
    let invocation = number(&written.invocation_num, Member::InvocationNum)?;
    let step = number(&written.initial_num_steps, Member::InitialNumSteps)?;
    let directory = written.cwd.as_ref().and_then(Value::as_str);
    let directory = directory.ok_or(Member::Cwd)?;
    let (session, own) = ids(&run);
    let place = Place {
        session: session.to_string(),
        own: own.to_string(),
        step,
        directory: directory.to_string(),
    };
    Ok(Happened::Call {
        place,
        opens: invocation == 0,
        run,
    })
}

fn after_a_tool(written: &Written) -> Result<Happened, Member> {
    let tool: Option<Tool> = written
        .tool_call
        .as_ref()
        .and_then(|raw| serde_json::from_str(raw.get()).ok());
    let tool = tool.ok_or(Member::ToolName)?;
    let name = tool.name.as_ref().and_then(Value::as_str);
    let name = name.ok_or(Member::ToolName)?;
    if name != STARTS_A_SUBAGENT && name != SENDS_A_MESSAGE {
        return Ok(Happened::Other);
    }
    match &written.error {
        None => {}
        Some(Value::String(error)) if error.is_empty() => {}
        // A tool that failed started nothing and sent nothing.
        Some(Value::String(_)) => return Ok(Happened::Other),
        Some(_) => return Err(Member::Error),
    }
    let run = run_said(written)?;
    let (session, own) = ids(&run);
    let tool_call = tool.id.as_ref().and_then(Value::as_str);
    let tool_call = tool_call.and_then(|id| ToolCallId::new(id).ok());
    let tool_call = tool_call.ok_or(Member::ToolCallId)?.as_str().to_string();
    let session_of_all = session.to_string();
    let tie = if name == SENDS_A_MESSAGE {
        let addressed: Option<Addressed> = tool
            .args
            .as_ref()
            .and_then(|raw| serde_json::from_str(raw.get()).ok());
        let to = addressed.and_then(|args| args.recipient);
        let to = to.as_ref().and_then(Value::as_str);
        let to = run_of(to, Some(session)).map_err(|_| Member::Recipient)?;
        // What is reported back to the session itself is no instruction to a subagent.
        let RunOf::Subagent(to) = to else {
            return Ok(Happened::Other);
        };
        Tie::Messaged {
            session: session_of_all,
            tool_call,
            to: to.agent.as_str().to_string(),
        }
    } else {
        let text: Option<String> = written
            .result
            .as_ref()
            .and_then(|raw| serde_json::from_str(raw.get()).ok());
        let text = text.ok_or(Member::Result)?;
        let agent = started(&text, [session, own]).ok_or(Member::Result)?;
        Tie::Started {
            session: session_of_all,
            tool_call,
            agent,
        }
    };
    Ok(Happened::Tie(tie))
}

/// The one conversation a text names beside these; none where it names none, or several.
fn started(text: &str, beside: [&str; 2]) -> Option<String> {
    let mut found = text
        .split(|c: char| !(c.is_ascii_alphanumeric() || c == '-'))
        .filter(|word| has_the_form_of_a_conversation(word) && !beside.contains(word));
    let first = found.next()?;
    found.all(|other| other == first).then(|| first.to_string())
}

/// Whether a word has the form of a UUID.
fn has_the_form_of_a_conversation(word: &str) -> bool {
    let groups = word.split('-').map(str::len);
    groups.eq([8, 4, 4, 4, 12]) && word.chars().all(|c| c == '-' || c.is_ascii_hexdigit())
}

/// An answer to a hook, as the client reads it. An answer with a member it does not know is dropped
/// whole.
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct Told<'a> {
    inject_steps: [Step<'a>; 1],
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct Step<'a> {
    system_message: Message<'a>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct Message<'a> {
    system_message: &'a str,
}

/// The answer that tells the agent this before the model is called.
fn told_to_agent(text: &str) -> Told<'_> {
    let system_message = Message {
        system_message: text,
    };
    Told {
        inject_steps: [Step { system_message }],
    }
}

/// The answer as it is written; none when there is nothing to say to it. The user is shown nothing.
pub fn written(answer: &Answer) -> Result<Option<Value>, serde_json::Error> {
    let told = match &answer.agent {
        // One hook tells both: before the first model call of a go.
        Some(ToAgent::Tell(On::Prompt | On::SubagentStart, text)) => Some(text),
        Some(ToAgent::Tell(On::ToolDone, _) | ToAgent::Hold(_)) | None => None,
    };
    let told = told.map(|text| told_to_agent(text));
    told.map(serde_json::to_value).transpose()
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    const ROOT: &str = "00000000-0000-4000-8000-000000000001";
    const CHILD: &str = "00000000-0000-4000-8000-000000000002";
    const OTHER: &str = "00000000-0000-4000-8000-000000000003";
    /// What stands where the user, the conversation or a path would.
    const MARK: &str = "words-that-are-not-read";

    fn with(mut input: Value, more: Value) -> Value {
        for (name, value) in more.as_object().expect("members") {
            input[name] = value.clone();
        }
        input
    }

    fn call(more: Value) -> Value {
        let input = json!({
            "hookEventName": "PreInvocation",
            "conversationId": ROOT,
            "rootConversationId": ROOT,
            "invocationNum": 0,
            "initialNumSteps": 0,
            "cwd": "/srv/demo",
            "lastUserInput": MARK,
            "transcriptPath": "/srv/words-that-are-not-read",
            "workspacePaths": [MARK],
        });
        with(input, more)
    }

    fn tool(name: &str, more: Value) -> Value {
        let input = json!({
            "hookEventName": "PostToolUse",
            "conversationId": ROOT,
            "rootConversationId": ROOT,
            "cwd": "/srv/demo",
            "error": "",
            "lastUserInput": MARK,
            "result": format!("{MARK} {CHILD}: started by {ROOT}"),
            "toolCall": {
                "id": "tool-1",
                "name": name,
                "args": { "Recipient": CHILD, "Message": MARK },
            },
        });
        with(input, more)
    }

    fn of(input: &Value) -> Happened {
        said(&input.to_string()).expect("an input")
    }

    /// The body that is sent, which holds nothing that is not read.
    fn body(sent: Sent) -> Vec<u8> {
        let body = sent.written().expect("JSON");
        let text = String::from_utf8(body.clone()).expect("a text");
        assert!(!text.contains(MARK), "{text}");
        assert_eq!(serde_json::from_slice::<Sent>(&body).ok(), Some(sent));
        body
    }

    #[test]
    fn a_hook_before_a_model_call_sends_the_two_conversations_the_step_and_the_directory() {
        let Happened::Call { place, opens, run } = of(&call(json!({}))) else {
            panic!("a call");
        };
        assert!(opens);
        assert_eq!(run, RunOf::Itself(SessionId::new(ROOT).expect("a word")));
        let Ok(Seen::Place {
            session,
            look,
            directory,
        }) = Sent::read(&body(Sent::Place(place)))
        else {
            panic!("a place");
        };
        assert_eq!((session.as_str(), directory.as_str()), (ROOT, "/srv/demo"));
        let looked = Look::Called {
            own: session.clone(),
            step: StepNumber::First,
            within: None,
        };
        assert_eq!(look, looked);

        let child = call(json!({ "conversationId": CHILD, "invocationNum": 2 }));
        let Happened::Call { opens, run, .. } = of(&child) else {
            panic!("a call");
        };
        let key = AgentKey {
            session: SessionId::new(ROOT).expect("a word"),
            agent: AgentId::new(CHILD).expect("a word"),
        };
        assert_eq!((opens, run), (false, RunOf::Subagent(key)));
    }

    #[test]
    fn a_hook_before_a_model_call_that_lacks_a_member_names_it() {
        for (more, lacks) in [
            (json!({ "conversationId": null }), Member::ConversationId),
            (json!({ "conversationId": "" }), Member::ConversationId),
            (
                json!({ "rootConversationId": null }),
                Member::RootConversationId,
            ),
            (json!({ "invocationNum": null }), Member::InvocationNum),
            (json!({ "invocationNum": "0" }), Member::InvocationNum),
            (json!({ "invocationNum": -1 }), Member::InvocationNum),
            (json!({ "initialNumSteps": null }), Member::InitialNumSteps),
            (json!({ "initialNumSteps": 1.5 }), Member::InitialNumSteps),
            (json!({ "cwd": null }), Member::Cwd),
            (json!({ "cwd": [MARK] }), Member::Cwd),
        ] {
            let input = call(more);
            assert_eq!(of(&input), Happened::Unread(lacks), "{input}");
            let body = body(Sent::Unread(lacks));
            assert!(Sent::read(&body).is_err(), "it is counted as unread");
        }
    }

    #[test]
    fn a_tool_call_that_started_a_subagent_or_sent_a_message_ties_ids_alone() {
        let started = Tie::Started {
            session: ROOT.to_string(),
            tool_call: "tool-1".to_string(),
            agent: CHILD.to_string(),
        };
        let messaged = Tie::Messaged {
            session: ROOT.to_string(),
            tool_call: "tool-1".to_string(),
            to: CHILD.to_string(),
        };
        for (name, tie) in [("invoke_subagent", started), ("send_message", messaged)] {
            for more in [json!({}), json!({ "error": null })] {
                assert_eq!(of(&tool(name, more)), Happened::Tie(tie.clone()), "{name}");
            }
            let Ok(Seen::Tie(told)) = Sent::read(&body(Sent::Tie(tie))) else {
                panic!("a tie");
            };
            assert_eq!(told.key().agent.as_str(), CHILD);
            let starts = name == "invoke_subagent";
            assert_eq!(told.starter().is_ok(), starts);
            assert_eq!(told.every_message().len(), usize::from(!starts));
        }
        // A subagent that started one of its own is not the one that was started.
        let own = tool(
            "invoke_subagent",
            json!({ "conversationId": CHILD, "result": format!("{CHILD} {OTHER} {OTHER}") }),
        );
        let Happened::Tie(Tie::Started { agent, .. }) = of(&own) else {
            panic!("a start");
        };
        assert_eq!(agent, OTHER);
    }

    #[test]
    fn a_result_that_names_no_conversation_or_several_is_not_read() {
        for result in [
            json!(null),
            json!(7),
            json!({ "id": CHILD }),
            json!(MARK),
            json!(format!("{ROOT}")),
            json!(format!("{CHILD} and {OTHER}")),
        ] {
            let input = tool("invoke_subagent", json!({ "result": result }));
            assert_eq!(of(&input), Happened::Unread(Member::Result), "{input}");
        }
    }

    #[test]
    fn a_tool_that_failed_or_reports_back_ties_nothing() {
        let failed = tool("invoke_subagent", json!({ "error": MARK }));
        assert_eq!(of(&failed), Happened::Other);
        let back = tool(
            "send_message",
            json!({
                "conversationId": CHILD,
                "toolCall": { "id": "tool-1", "name": "send_message", "args": { "Recipient": ROOT } },
            }),
        );
        assert_eq!(of(&back), Happened::Other);
        // Of any other tool nothing more is read.
        let other = tool("run_command", json!({ "conversationId": null, "error": 7 }));
        assert_eq!(of(&other), Happened::Other);
    }

    #[test]
    fn a_hook_after_a_tool_that_lacks_a_member_names_it() {
        let called = |more: Value| json!({ "toolCall": more });
        for (name, more, lacks) in [
            (
                "send_message",
                json!({ "toolCall": null }),
                Member::ToolName,
            ),
            (
                "send_message",
                json!({ "toolCall": MARK }),
                Member::ToolName,
            ),
            (
                "send_message",
                called(json!({ "id": "t" })),
                Member::ToolName,
            ),
            ("send_message", json!({ "error": 7 }), Member::Error),
            (
                "send_message",
                json!({ "conversationId": null }),
                Member::ConversationId,
            ),
            (
                "invoke_subagent",
                json!({ "rootConversationId": null }),
                Member::RootConversationId,
            ),
            (
                "send_message",
                called(json!({ "name": "send_message" })),
                Member::ToolCallId,
            ),
            (
                "send_message",
                called(json!({ "id": "t", "name": "send_message", "args": {} })),
                Member::Recipient,
            ),
            (
                "send_message",
                called(json!({ "id": "t", "name": "send_message", "args": { "Recipient": 7 } })),
                Member::Recipient,
            ),
        ] {
            let input = tool(name, more);
            assert_eq!(of(&input), Happened::Unread(lacks), "{input}");
        }
    }

    #[test]
    fn another_event_is_of_nothing_and_what_is_no_input_is_refused() {
        for name in ["Stop", "SessionStart", "PreToolUse", "PostInvocation"] {
            let input = call(json!({ "hookEventName": name }));
            assert_eq!(of(&input), Happened::Other);
        }
        for input in [MARK, "{}", "[]"] {
            assert_eq!(said(input), Err(NotAnInput), "{input}");
        }
        assert!(Sent::read(br#"{"secret":1}"#).is_err());
    }

    #[test]
    fn the_answer_is_one_message_of_the_system_and_nothing_else() {
        let answer = serde_json::to_value(told_to_agent("text")).expect("JSON");
        assert_eq!(
            answer,
            json!({ "injectSteps": [{ "systemMessage": { "systemMessage": "text" } }] })
        );
    }
}
