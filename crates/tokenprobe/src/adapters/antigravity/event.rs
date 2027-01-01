//! The events of the Antigravity CLI in one delivery of the log export (ADR-187, REQ-37, REQ-72).
//! The envelope and the form of the attributes are read by `adapters::wire`; what the events and
//! attributes of the provider mean is read here.
//!
//! ```text
//! a record ─> the kind first, from `event.name`
//!               │ cannot be told ─────────────────────> unread input
//!               ├─ the response ─> no response id ────> counted: without an id
//!               │                  a value not valid ──> unread input
//!               │                  else ───────────────> the call, made on the go of its strand;
//!               │                                        its conversation is that of the strand
//!               ├─ a step ──────────────────────────────> the conversation all of the strand is of,
//!               │                                        and the go of the step by its number
//!               ├─ a tool call ─────────────────────────> the same, and the tool call asked for on
//!               │                                        that go, with the token it is known by
//!               └─ another name ────────────────────────> nothing else of it is read
//! ```
//!
//! - The conversation of the event of a response is that of the run alone; that of the events of the
//!   steps and tool calls is that of the whole. Both name the run by the strand. Which session and
//!   run that makes is not said here.
//! - The input tokens are without what was read from the cache, and the output tokens hold the
//!   thinking. By what lifetime the cache was written is not told.
//! - The model is the one that answered, as it was received.
//!
//! Invariants:
//!
//! - Every record is accounted for once.
//! - No attribute of a resource and no body of a record is read, and of a record the values of those
//!   `Key` names alone.
//! - A reason names a key and quotes no value.
//! - Decoding never fails, and reads no clock and no file.

use std::collections::BTreeMap;

use serde_json::value::RawValue;
use tokenprobe_core::app::intake::Told;
use tokenprobe_core::domain::call::{
    AskedOn, Call, Client, OnStrand, Path, Run, Source, Statement, Tokens, Unasked, Unread,
};
use tokenprobe_core::domain::seen::StepNumber;
use tokenprobe_core::domain::strand::Strand;
use tokenprobe_core::domain::words::{
    CallId, ClientName, Model, Moment, ProviderName, SessionId, StrandId, ToolCallId, ToolName,
    TurnId,
};

use crate::adapters::antigravity::provider::CLIENT;
use crate::adapters::shared::read::Decoded;
use crate::adapters::shared::unread;
use crate::adapters::wire::otlp::{
    self, Attributes, Resource, UNSCANNABLE, keys, missing, time_of, twice,
};

/// The event of one response of a model.
const RESPONSE_EVENT: &str = "antigravity.gen_ai.usage";
/// The event of one step that is done.
const STEP_EVENT: &str = "antigravity.step.completed";
/// The event of one tool call.
const TOOL_EVENT: &str = "antigravity.tool.execution";

keys! {
    EventName => "event.name",
    Strand => "antigravity.trajectory_id",
    Go => "antigravity.execution_id",
    Conversation => "gen_ai.conversation.id",
    ResponseId => "gen_ai.response.id",
    ResponseModel => "gen_ai.response.model",
    Provider => "gen_ai.provider.name",
    InputTokens => "gen_ai.usage.input_tokens",
    OutputTokens => "gen_ai.usage.output_tokens",
    CacheReadTokens => "gen_ai.usage.cache_read.input_tokens",
    CacheCreationTokens => "gen_ai.usage.cache_creation.input_tokens",
    ToolCallId => "gen_ai.tool.call.id",
    ToolName => "gen_ai.tool.name",
    StepIndex => "antigravity.step.index",
}

/// What a response event says.
struct Response {
    call: CallId,
    statement: Statement,
    /// The go of a strand that made the call, when it names both.
    on: Option<OnStrand>,
}

/// What a tool event says of a tool call that is tied.
struct Asked {
    root: SessionId,
    tool_call: ToolCallId,
    on: OnStrand,
    /// The number of its step.
    step: u64,
    tool: Option<ToolName>,
    /// Whether it names a tool in a way that cannot be used.
    unused_name: bool,
    /// The other id its client knows it by.
    token: ToolCallId,
}

/// What a record was.
enum Kind {
    Other,
    WithoutId,
    Response(Box<Response>),
    /// The strand is of the session; and the number of the step with its go, where both are said.
    Step(StrandId, SessionId, Option<(u64, TurnId)>),
    /// A step that does not say both.
    UnplacedStep,
    Asked(Box<Asked>),
    Untied,
}

/// All that is gathered of the records, each call and strand once.
#[derive(Default)]
struct Gathered {
    calls: BTreeMap<CallId, Call>,
    unasked: Unasked,
    strands: BTreeMap<StrandId, Strand>,
    unread: Vec<Unread>,
}

impl Gathered {
    fn strand(&mut self, id: StrandId) -> &mut Strand {
        self.strands
            .entry(id.clone())
            .or_insert_with(|| Strand::named(id))
    }

    fn told(self) -> Told {
        Told {
            calls: self.calls.into_values().collect(),
            unasked: self.unasked,
            strands: self.strands.into_values().collect(),
            unread: self.unread,
            ..Told::default()
        }
    }
}

/// Reads the resources of this client in one delivery, received at `at`.
///
/// Of the values that could not be used it counts ways alone: the events of a response or a step that
/// do not say on which strand and go they are, or whose the strand is; those of a step that does not
/// say its number; and those of a tool call whose tool name cannot be used, which ties the tool call
/// all the same and names no tool. Without an id are events of a response, and untied events of a
/// tool call.
pub(crate) fn decode(resources: Vec<Resource>, at: Moment) -> Decoded {
    let mut gathered = Gathered::default();
    let mut heard = Decoded::default();
    for record in resources.into_iter().flat_map(|resource| resource.records) {
        match read_record(&record) {
            Ok(Kind::Response(response)) => {
                let Response {
                    call,
                    statement,
                    on,
                } = *response;
                if let Some(on) = &on {
                    let own = statement.session.clone();
                    gathered.strand(on.strand.clone()).is_known_as(own);
                } else {
                    heard.unused.ways += 1;
                }
                let held = gathered
                    .calls
                    .entry(call.clone())
                    .or_insert_with(|| Call::named(call));
                held.says(statement);
                held.made_on(on);
            }
            Ok(Kind::Step(strand, root, step)) => {
                let strand = gathered.strand(strand);
                strand.is_of(root);
                match step {
                    // The client counts the steps of a conversation from zero.
                    Some((number, go)) => {
                        strand.has_step(StepNumber::counted_from_zero(number), go)
                    }
                    None => heard.unused.ways += 1,
                }
            }
            Ok(Kind::Asked(asked)) => {
                let Asked {
                    root,
                    tool_call,
                    on,
                    step,
                    tool,
                    unused_name,
                    token,
                } = *asked;
                heard.unused.ways += u64::from(unused_name);
                let strand = gathered.strand(on.strand.clone());
                strand.is_of(root);
                strand.has_step(StepNumber::counted_from_zero(step), on.turn.clone());
                let client = ClientName::new(CLIENT).ok();
                let told = gathered.unasked.asked_on(tool_call, AskedOn { on, client });
                told.known_as(token);
                if let Some(tool) = tool {
                    told.is_of(tool);
                }
            }
            Ok(Kind::Other) => {}
            Ok(Kind::WithoutId) => heard.without_id += 1,
            Ok(Kind::UnplacedStep) => heard.unused.ways += 1,
            Ok(Kind::Untied) => heard.untied += 1,
            Err(why) => {
                let input = unread::input(record.get().as_bytes(), &why, Path::Event, at);
                gathered.unread.extend(input);
            }
        }
    }
    heard.told = gathered.told();
    heard
}

fn read_record(record: &RawValue) -> Result<Kind, String> {
    let record = otlp::record(record)?;
    let attributes = record
        .attributes
        .ok_or_else(|| "the record has no attributes, so no `event.name`".to_owned())?;
    let scanned = Attributes::<Key>::of(&attributes);

    // The kind first. Another event is one whatever else it holds.
    if scanned.is_repeated(Key::EventName) {
        return Err(twice(Key::EventName));
    }
    match scanned.text(Key::EventName)?.as_deref() {
        Some(RESPONSE_EVENT) => response_of(&scanned, record.time.as_deref()),
        Some(STEP_EVENT) => Ok(step_of(&scanned)),
        Some(TOOL_EVENT) => Ok(tool_of(&scanned)),
        Some(_) => Ok(Kind::Other),
        None if scanned.is_unscannable() => Err(UNSCANNABLE.to_owned()),
        None => Err(missing(Key::EventName)),
    }
}

/// The event of a response: everything it holds that is read must be readable.
fn response_of(scanned: &Attributes<Key>, time: Option<&RawValue>) -> Result<Kind, String> {
    if scanned.is_unscannable() {
        return Err(UNSCANNABLE.to_owned());
    }
    if let Some(why) = scanned.why_repeated() {
        return Err(why);
    }
    let Some(call) = scanned.word(Key::ResponseId, CallId::new)? else {
        return Ok(Kind::WithoutId);
    };
    let session = scanned.required_word(Key::Conversation, SessionId::new)?;
    let strand = scanned.word(Key::Strand, StrandId::new)?;
    let go = scanned.word(Key::Go, TurnId::new)?;
    let name = ClientName::new(CLIENT).map_err(|_| "the name of the client is no word")?;
    let tokens = Tokens {
        input: scanned.required_count(Key::InputTokens)?,
        output: scanned.required_count(Key::OutputTokens)?,
        cache_read: scanned.required_count(Key::CacheReadTokens)?,
        cache_write: scanned.required_count(Key::CacheCreationTokens)?,
        cache_write_split: None,
    };
    let statement = Statement {
        from: Source::Event {
            purpose: None,
            cost: None,
        },
        session,
        run: Run::Main,
        prompt: None,
        model: scanned.word(Key::ResponseModel, Model::new)?,
        at: time_of(time)?,
        tokens,
        client: Some(Client {
            name,
            provider: scanned.word(Key::Provider, ProviderName::new)?,
        }),
    };
    let on = strand
        .zip(go)
        .map(|(strand, turn)| OnStrand { strand, turn });
    Ok(Kind::Response(Box::new(Response {
        call,
        statement,
        on,
    })))
}

fn step_of(scanned: &Attributes<Key>) -> Kind {
    let strand = scanned.sole_word(Key::Strand, StrandId::new);
    let root = scanned.sole_word(Key::Conversation, SessionId::new);
    match (strand, root) {
        (Some(strand), Some(root)) => {
            let go = scanned.sole_word(Key::Go, TurnId::new);
            Kind::Step(strand, root, number_of_step(scanned).zip(go))
        }
        _ => Kind::UnplacedStep,
    }
}

/// The number of the step an event is of; none when it is not there, is there twice or is no number.
fn number_of_step(scanned: &Attributes<Key>) -> Option<u64> {
    (!scanned.is_repeated(Key::StepIndex))
        .then(|| scanned.count(Key::StepIndex).ok().flatten())
        .flatten()
}

/// A tool event ties its tool call only when it says all of it: the strand, the go, the session,
/// the tool call and the step.
fn tool_of(scanned: &Attributes<Key>) -> Kind {
    let strand = scanned.sole_word(Key::Strand, StrandId::new);
    let turn = scanned.sole_word(Key::Go, TurnId::new);
    let root = scanned.sole_word(Key::Conversation, SessionId::new);
    let tool_call = scanned.sole_word(Key::ToolCallId, ToolCallId::new);
    let step = number_of_step(scanned);
    let (Some(strand), Some(turn), Some(root), Some(tool_call), Some(step)) =
        (strand, turn, root, tool_call, step)
    else {
        return Kind::Untied;
    };
    // What the client sends an MCP server with a request, made as it makes it. It is compared as a
    // whole and nothing is read out of it.
    let Ok(token) = ToolCallId::new(&format!("{}:{step}", strand.as_str())) else {
        return Kind::Untied;
    };
    // A name that cannot be used, or is there twice, is counted and costs the tool call nothing.
    let tool = scanned.sole_word(Key::ToolName, ToolName::new);
    let unused_name =
        scanned.is_repeated(Key::ToolName) || scanned.word(Key::ToolName, ToolName::new).is_err();
    Kind::Asked(Box::new(Asked {
        on: OnStrand { strand, turn },
        root,
        tool_call,
        step,
        tool,
        unused_name,
        token,
    }))
}

#[cfg(test)]
mod tests {
    use std::collections::HashSet;

    use serde_json::{Value, json};

    use super::*;
    use crate::adapters::wire::otlp::Key as _;

    fn attribute(key: &str, value: Value) -> Value {
        let value = match value {
            Value::Number(number) => json!({ "intValue": number.to_string() }),
            other => json!({ "stringValue": other }),
        };
        json!({ "key": key, "value": value })
    }

    fn record(attributes: &[(&str, Value)]) -> Value {
        let attributes: Vec<Value> = attributes
            .iter()
            .map(|(key, value)| attribute(key, value.clone()))
            .collect();
        json!({ "timeUnixNano": "1900000000000000000", "attributes": attributes })
    }

    fn heard(records: Vec<Value>) -> Decoded {
        let body = json!({ "resourceLogs": [{ "scopeLogs": [{ "logRecords": records }] }] });
        let resources = otlp::resources(body.to_string().as_bytes()).expect("a delivery");
        decode(resources, Moment::at(1))
    }

    fn response() -> Vec<(&'static str, Value)> {
        vec![
            ("event.name", json!(RESPONSE_EVENT)),
            ("antigravity.trajectory_id", json!("strand-1")),
            ("antigravity.execution_id", json!("go-1")),
            ("gen_ai.conversation.id", json!("conversation-1")),
            ("gen_ai.response.id", json!("response-1")),
            ("gen_ai.response.model", json!("model-x")),
            ("gen_ai.provider.name", json!("API_PROVIDER_GOOGLE_GEMINI")),
            ("gen_ai.usage.input_tokens", json!(100)),
            ("gen_ai.usage.output_tokens", json!(20)),
            ("gen_ai.usage.cache_read.input_tokens", json!(30)),
            ("gen_ai.usage.cache_creation.input_tokens", json!(0)),
            ("gen_ai.usage.reasoning.output_tokens", json!(5)),
        ]
    }

    fn without(key: &str) -> Value {
        let left: Vec<_> = response()
            .into_iter()
            .filter(|(name, _)| *name != key)
            .collect();
        record(&left)
    }

    #[test]
    fn a_response_is_a_call_with_the_four_kinds_of_tokens_as_they_came() {
        let heard = heard(vec![record(&response())]);
        let statements: Vec<&Statement> =
            heard.told.calls.iter().flat_map(Call::statements).collect();
        assert_eq!(statements.len(), 1);
        assert_eq!(
            statements[0].tokens,
            Tokens {
                input: 100,
                output: 20,
                cache_read: 30,
                cache_write: 0,
                cache_write_split: None,
            }
        );
        assert_eq!(heard.told.strands.len(), 1);
        assert_eq!(
            (heard.unused.ways, heard.without_id, heard.untied),
            (0, 0, 0)
        );
    }

    #[test]
    fn a_response_that_lacks_what_it_counts_by_is_unread_and_the_reason_holds_no_value() {
        for key in [
            "gen_ai.conversation.id",
            "gen_ai.usage.input_tokens",
            "gen_ai.usage.output_tokens",
            "gen_ai.usage.cache_read.input_tokens",
            "gen_ai.usage.cache_creation.input_tokens",
        ] {
            let heard = heard(vec![without(key)]);
            assert!(heard.told.calls.is_empty(), "{key}");
            let why: Vec<&str> = heard
                .told
                .unread
                .iter()
                .map(|unread| unread.why.as_str())
                .collect();
            assert_eq!(why, [format!("`{key}` is missing")]);
        }
    }

    #[test]
    fn a_response_without_its_id_is_counted_and_one_without_its_strand_or_go_is_kept() {
        let none = heard(vec![without("gen_ai.response.id")]);
        assert_eq!((none.without_id, none.told.calls.len()), (1, 0));
        for key in ["antigravity.trajectory_id", "antigravity.execution_id"] {
            let heard = heard(vec![without(key)]);
            assert_eq!((heard.unused.ways, heard.told.calls.len()), (1, 1), "{key}");
            assert!(heard.told.strands.is_empty(), "{key}");
        }
    }

    #[test]
    fn a_tool_event_that_does_not_say_all_of_it_ties_nothing() {
        let all = [
            ("event.name", json!(TOOL_EVENT)),
            ("antigravity.trajectory_id", json!("strand-1")),
            ("antigravity.execution_id", json!("go-1")),
            ("gen_ai.conversation.id", json!("conversation-1")),
            ("gen_ai.tool.call.id", json!("tool-call-1")),
            ("gen_ai.tool.name", json!("run")),
            ("antigravity.step.index", json!(3)),
        ];
        let tied = heard(vec![record(&all)]);
        assert_eq!((tied.untied, tied.told.unasked.is_empty()), (0, false));
        for key in [
            "antigravity.trajectory_id",
            "antigravity.execution_id",
            "gen_ai.conversation.id",
            "gen_ai.tool.call.id",
            "antigravity.step.index",
        ] {
            let left: Vec<_> = all
                .iter()
                .filter(|(name, _)| *name != key)
                .cloned()
                .collect();
            let heard = heard(vec![record(&left)]);
            assert_eq!(heard.untied, 1, "{key}");
            assert!(heard.told.is_empty(), "{key}");
        }
    }

    #[test]
    fn a_tool_name_that_cannot_be_used_is_counted_and_the_tool_call_is_kept() {
        let all = [
            ("event.name", json!(TOOL_EVENT)),
            ("antigravity.trajectory_id", json!("strand-1")),
            ("antigravity.execution_id", json!("go-1")),
            ("gen_ai.conversation.id", json!("conversation-1")),
            ("gen_ai.tool.call.id", json!("tool-call-1")),
            ("antigravity.step.index", json!(3)),
        ];
        let named = |names: &[Value]| {
            let mut attributes = all.to_vec();
            attributes.extend(names.iter().map(|name| ("gen_ai.tool.name", name.clone())));
            let heard = heard(vec![record(&attributes)]);
            let tool_calls = heard.told.unasked.tool_calls();
            let tools: Vec<bool> = tool_calls
                .values()
                .map(|one| one.tool().is_some())
                .collect();
            (heard.unused.ways, heard.untied, tools)
        };
        assert_eq!(named(&[json!("run")]), (0, 0, vec![true]));
        assert_eq!(named(&[]), (0, 0, vec![false]));
        assert_eq!(named(&[json!("")]), (1, 0, vec![false]));
        assert_eq!(named(&[json!(7)]), (1, 0, vec![false]));
        assert_eq!(named(&[json!("run"), json!("run")]), (1, 0, vec![false]));
    }

    #[test]
    fn a_step_and_a_tool_event_say_of_which_go_the_step_of_a_number_is() {
        let step = [
            ("event.name", json!(STEP_EVENT)),
            ("antigravity.trajectory_id", json!("strand-1")),
            ("antigravity.execution_id", json!("go-1")),
            ("gen_ai.conversation.id", json!("conversation-1")),
            ("antigravity.step.index", json!(0)),
        ];
        let tool = [
            ("event.name", json!(TOOL_EVENT)),
            ("antigravity.trajectory_id", json!("strand-1")),
            ("antigravity.execution_id", json!("go-2")),
            ("gen_ai.conversation.id", json!("conversation-1")),
            ("gen_ai.tool.call.id", json!("tool-call-1")),
            ("antigravity.step.index", json!(3)),
        ];
        let told = heard(vec![record(&step), record(&tool)]);
        assert_eq!(told.unused.ways, 0);
        let steps = told.told.strands[0].every_step().keys();
        let numbers: Vec<u64> = steps.map(|step| step.number()).collect();
        assert_eq!(numbers, [0, 3]);

        // One that does not say the number or the go names its session all the same, and is counted.
        for key in ["antigravity.step.index", "antigravity.execution_id"] {
            let left: Vec<_> = step
                .iter()
                .filter(|(name, _)| *name != key)
                .cloned()
                .collect();
            let told = heard(vec![record(&left)]);
            assert_eq!((told.unused.ways, told.told.strands.len()), (1, 1), "{key}");
            assert!(told.told.strands[0].every_step().is_empty(), "{key}");
        }
    }

    #[test]
    fn every_key_has_its_own_name() {
        let names: HashSet<&str> = Key::ALL.iter().map(|key| key.name()).collect();
        assert_eq!(names.len(), Key::ALL.len());
    }
}
