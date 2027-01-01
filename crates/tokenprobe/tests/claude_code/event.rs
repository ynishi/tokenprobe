//! One body of the log export, decoded as a whole: what it tells of calls and of subagents.

use std::fs;
use std::path::Path;

use serde_json::{Value, json};
use tokenprobe::adapters::claude_code::event::Decoded;
use tokenprobe::adapters::{Agent, decode_logs};
use tokenprobe_core::domain::call::{Path as Told, Run, Statement};
use tokenprobe_core::domain::subagent::Parent;
use tokenprobe_core::domain::words::{AgentId, Moment};

const FIXTURES: &str = concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/tests/fixtures/claude_code_events"
);

/// What a body told, all of which is of Claude Code.
fn decode(body: &[u8], at: Moment) -> Decoded {
    let mut parts = decode_logs(body, at);
    let (Some((Agent::ClaudeCode, decoded)), true) = (parts.pop(), parts.is_empty()) else {
        panic!("one part, of Claude Code")
    };
    decoded
}

fn fixture(name: &str) -> Decoded {
    let body = fs::read(Path::new(FIXTURES).join(name)).expect("a fixture");
    decode(&body, Moment::at(0))
}

fn text(key: &str, value: &str) -> Value {
    json!({ "key": key, "value": { "stringValue": value } })
}

fn whole(key: &str, value: u64) -> Value {
    json!({ "key": key, "value": { "intValue": value } })
}

/// The attributes of a call event.
fn call() -> Vec<Value> {
    let counts = ["input", "output", "cache_read", "cache_creation"];
    let mut attributes = vec![
        text("event.name", "api_request"),
        text("request_id", "r"),
        text("session.id", "s"),
        text("model", "m"),
    ];
    attributes.extend(counts.map(|kind| whole(&format!("{kind}_tokens"), 1)));
    attributes
}

/// What a body with one record of these attributes tells.
fn of(attributes: Vec<Value>) -> Decoded {
    of_resource(json!({}), attributes)
}

fn of_resource(resource: Value, attributes: Vec<Value>) -> Decoded {
    let body = json!({ "resourceLogs": [{ "resource": resource,
        "scopeLogs": [{ "logRecords": [{ "timeUnixNano": "7", "attributes": attributes }] }] }] });
    decode(body.to_string().as_bytes(), Moment::at(0))
}

/// The one statement a body tells.
fn said(decoded: &Decoded) -> &Statement {
    assert!(decoded.told.unread.is_empty(), "{:?}", decoded.told.unread);
    let [call] = decoded.told.calls.as_slice() else {
        panic!("one call: {decoded:?}")
    };
    call.statements().next().expect("a statement")
}

fn why_unread(decoded: &Decoded) -> &str {
    let [unread] = decoded.told.unread.as_slice() else {
        panic!("one unread: {decoded:?}")
    };
    assert!(decoded.told.calls.is_empty());
    unread.why.as_str()
}

fn with(more: Value) -> Vec<Value> {
    let mut attributes = call();
    attributes.push(more);
    attributes
}

#[test]
fn the_calls_of_a_body_are_told_and_nothing_that_identifies() {
    let decoded = fixture("calls.json");
    let calls = decoded
        .told
        .calls
        .iter()
        .filter(|call| call.statements().next().is_some());
    assert_eq!(calls.count(), 3);
    assert!(decoded.told.unread.is_empty());
    // The id of a tool call is one of the two that a tool result is read for (ADR-170).
    let told = format!("{decoded:?}").replace("marker-tool-use-id", "");
    assert!(!told.contains("marker-"), "{told}");
}

/// The one thing an event says that a record says later: what a subagent runs under.
#[test]
fn an_event_tells_what_its_subagent_runs_under() {
    let id = |text: &str| AgentId::new(text).expect("an id");
    for (parent, under) in [(None, Parent::Main), (Some("b"), Parent::Agent(id("b")))] {
        let mut attributes = with(text("agent_id", "a"));
        attributes.extend(parent.map(|parent| text("parent_agent_id", parent)));
        let decoded = of(attributes);
        assert_eq!(
            said(&decoded).run,
            Run::Agent {
                id: id("a"),
                name: None
            }
        );
        let [subagent] = decoded.told.subagents.as_slice() else {
            panic!("{decoded:?}")
        };
        assert_eq!(
            (
                subagent.key().session.as_str(),
                subagent.key().agent.as_str()
            ),
            ("s", "a")
        );
        assert_eq!(subagent.parent(), Ok(&under));
        assert!(subagent.starter().is_err() && subagent.beginning().is_err());
    }
    assert!(of(call()).told.subagents.is_empty());
    let orphan = of(with(text("parent_agent_id", "b")));
    assert!(why_unread(&orphan).contains("the run cannot be told"));
}

#[test]
fn an_event_says_what_it_carries_and_leaves_the_rest_absent() {
    let decoded = of(call());
    let bare = said(&decoded);
    assert_eq!((bare.path(), bare.at), (Told::Event, Some(Moment::at(7))));
    assert_eq!(
        (&bare.prompt, bare.cost(), bare.purpose()),
        (&None, None, None)
    );
    assert_eq!(bare.tokens.cache_write_split, None);

    let mut attributes = call();
    attributes.extend([
        text("prompt.id", "p"),
        text("query_source", "compact"),
        whole("cost_usd_micros", 42_100),
        json!({ "key": "cost_usd", "value": { "doubleValue": 9 } }),
        whole("cache_creation_5m_tokens", 1),
        whole("cache_creation_1h_tokens", 0),
    ]);
    let decoded = of(attributes);
    let full = said(&decoded);
    assert_eq!(full.prompt.as_ref().map(|id| id.as_str()), Some("p"));
    assert_eq!(full.cost().map(|cost| cost.as_str()), Some("0.0421"));
    assert_eq!(
        full.purpose().map(|purpose| purpose.as_str()),
        Some("compact")
    );
    assert!(full.tokens.cache_write_split.is_some());
}

#[test]
fn a_value_beside_the_tokens_that_cannot_be_used_is_counted_and_the_call_is_told() {
    let double = |value: Value| json!({ "key": "cost_usd", "value": { "doubleValue": value } });
    let counts = |decoded: &Decoded| {
        let unused = decoded.unused;
        (
            unused.ways,
            unused.costs,
            unused.agent_names,
            unused.purposes,
        )
    };
    for (more, counted) in [
        (whole("prompt.id", 7), (1, 0, 0, 0)),
        (text("prompt.id", " "), (1, 0, 0, 0)),
        (double(json!(-1)), (0, 1, 0, 0)),
        (text("cost_usd_micros", "5"), (0, 1, 0, 0)),
        (whole("agent.name", 7), (0, 0, 1, 0)),
        (text("agent.name", "a\nb"), (0, 0, 1, 0)),
        (text("query_source", &"p".repeat(300)), (0, 0, 0, 1)),
        // An empty purpose, and the name of every subagent that is not named, say nothing.
        (text("query_source", ""), (0, 0, 0, 0)),
        (text("agent.name", "custom"), (0, 0, 0, 0)),
    ] {
        let decoded = of(with(more.clone()));
        let said = said(&decoded);
        assert_eq!(
            (&said.prompt, said.cost(), said.purpose()),
            (&None, None, None),
            "{more}"
        );
        assert_eq!(counts(&decoded), counted, "{more}");
    }
}

#[test]
fn a_call_event_that_is_not_valid_is_unread_and_its_reason_names_the_key() {
    let without = |key: &str| {
        let mut attributes = call();
        attributes.retain(|held| held["key"] != key);
        attributes
    };
    for (attributes, why) in [
        (without("model"), "`model` is missing"),
        (without("input_tokens"), "`input_tokens` is missing"),
        (
            with(text("model", "secret")),
            "`model` appears more than once",
        ),
        (
            with(json!({ "key": 7 })),
            "an attribute has no key that is text",
        ),
        (with(whole("agent_id", 7)), "`agent_id` is not text"),
        (
            with(whole("cache_creation_5m_tokens", 1)),
            "must both be there or both be missing",
        ),
        // Of these the type alone is asked.
        (with(whole("effort", 7)), "`effort` is not text"),
        (
            with(text("duration_ms", "secret")),
            "`duration_ms` is not a whole number",
        ),
    ] {
        let decoded = of(attributes);
        let told = why_unread(&decoded);
        assert!(told.contains(why) && !told.contains("secret"), "{told}");
    }
    let resource = json!({ "attributes": [whole("service.version", 7)] });
    let decoded = of_resource(resource, call());
    assert_eq!(why_unread(&decoded), "`service.version` is not text");
}

#[test]
fn a_record_that_is_no_call_is_counted_or_passed_over() {
    let mut without_id = call();
    without_id.remove(1);
    let decoded = of(without_id);
    assert_eq!((decoded.without_id, decoded.told.calls.len()), (1, 0));
    // Another event is passed over whatever else it holds.
    let decoded = of(vec![text("event.name", "startup"), json!({ "key": 7 })]);
    assert!(decoded.told.calls.is_empty() && decoded.told.unread.is_empty());
}

#[test]
fn a_tool_result_ties_its_tool_call_to_the_call_that_asked_for_it() {
    let result = |ids: Vec<Value>| {
        let mut attributes = vec![text("event.name", "tool_result")];
        attributes.extend(ids);
        of(attributes)
    };
    let decoded = result(vec![text("tool_use_id", "t"), text("request_id", "r")]);
    let [call] = decoded.told.calls.as_slice() else {
        panic!("{decoded:?}")
    };
    let tools: Vec<_> = call
        .tool_calls()
        .iter()
        .map(|(id, tool)| (id.as_str(), tool.tool()))
        .collect();
    assert_eq!((call.id().as_str(), tools), ("r", vec![("t", None)]));
    // The response itself is not told by it.
    assert_eq!((call.statements().count(), decoded.untied), (0, 0));
    for ids in [
        vec![text("tool_use_id", "t")],
        vec![text("tool_use_id", ""), text("request_id", "r")],
        vec![
            text("tool_use_id", "t"),
            text("request_id", "r"),
            text("request_id", "q"),
        ],
    ] {
        let decoded = result(ids);
        assert!(decoded.told.calls.is_empty() && decoded.told.unread.is_empty());
        assert_eq!(decoded.untied, 1);
    }
}

#[test]
fn a_body_that_is_no_delivery_is_one_unread_input_of_its_own_bytes() {
    for body in [&b""[..], b"[]", b"not json", b"{\"a\":1}", b"{} trailing"] {
        let decoded = decode(body, Moment::at(0));
        let size = decoded.told.unread.first().map(|unread| unread.size);
        assert_eq!(
            (decoded.told.unread.len(), size),
            (1, Some(body.len() as u64))
        );
        assert!(decoded.told.calls.is_empty());
    }
}
