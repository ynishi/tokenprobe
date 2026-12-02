//! Receiving the provider's events into a ledger over a real directory: what is
//! a fact, what is counted and what is set apart as unreadable, what is never
//! kept, and how the events and the session records join in one call.
//!
//! The bodies are the synthetic ones under `tests/fixtures/claude_code_events/`,
//! and the ones the tests make from them by changing one record.

use std::fs;
use std::path::{Path, PathBuf};

use serde_json::{Value, json};
use sha2::{Digest, Sha256};

use tokenprobe_core::app::ports::{EventBatch, Scope};
use tokenprobe_core::domain::attributes::{AttributeName, AttributeValue};
use tokenprobe_core::domain::call::{Call, Calls, Finding, FindingKind, Standing};
use tokenprobe_core::domain::cost::ReportedCost;
use tokenprobe_core::domain::ids::{AgentId, PromptId};
use tokenprobe_core::domain::measured::{AbsentReason, Measured};
use tokenprobe_core::domain::observation::{Fact, Parent, RunRef};
use tokenprobe_core::domain::time::Timestamp;
use tokenprobe_core::domain::tokens::{CacheWriteSplit, TokenCounts};
use tokenprobe_core::infra::claude_code::decode;
use tokenprobe_core::infra::ledger::{Ledger, open};

const SESSION: &str = "c1000000-0000-4000-8000-000000000000";
const PROMPT: &str = "c1000000-0000-4000-8000-0000000000b1";

fn fixtures() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("tests")
        .join("fixtures")
}

fn fixture_bytes(name: &str) -> Vec<u8> {
    fs::read(fixtures().join("claude_code_events").join(name)).expect("the fixture is readable")
}

fn fixture_json(name: &str) -> Value {
    serde_json::from_slice(&fixture_bytes(name)).expect("the fixture is JSON")
}

/// A fresh, empty directory for the test `name`.
fn fresh_dir(name: &str) -> PathBuf {
    let dir = Path::new(env!("CARGO_TARGET_TMPDIR"))
        .join("event_receive")
        .join(name);
    if dir.exists() {
        fs::remove_dir_all(&dir).expect("the old directory is removed");
    }
    fs::create_dir_all(&dir).expect("the directory is created");
    dir
}

/// A ledger in a fresh directory of its own.
fn ledger_in(name: &str) -> (Ledger, PathBuf) {
    let dir = fresh_dir(name);
    (open(&dir).expect("opened"), dir)
}

/// Every file under `dir`, at any depth, in path order.
fn files_under(dir: &Path) -> Vec<PathBuf> {
    let mut found = Vec::new();
    let mut pending = vec![dir.to_path_buf()];
    while let Some(current) = pending.pop() {
        for entry in fs::read_dir(&current).expect("the directory is readable") {
            let path = entry.expect("the entry is readable").path();
            if path.is_dir() {
                pending.push(path);
            } else {
                found.push(path);
            }
        }
    }
    found.sort();
    found
}

fn hex_sha256(bytes: &[u8]) -> String {
    Sha256::digest(bytes)
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect()
}

fn request(prefix: &str, number: u8) -> String {
    format!("req_{prefix}{}{number}", "0".repeat(19))
}

fn agent(id: &str) -> AgentId {
    AgentId::try_from(id).expect("valid agent id")
}

fn calls_of(ledger: &Ledger) -> Calls {
    ledger.calls(&Scope::All).expect("calls")
}

fn call_of<'a>(calls: &'a Calls, request: &str) -> &'a Call {
    calls
        .iter()
        .find(|call| call.request_id().as_str() == request)
        .unwrap_or_else(|| panic!("a call {request}"))
}

fn tokens_of(call: &Call) -> TokenCounts {
    match call.tokens() {
        Measured::Present(tokens) => *tokens,
        Measured::Absent(reason) => panic!("tokens absent: {reason:?}"),
    }
}

fn amount_of(cost: &Measured<ReportedCost>) -> String {
    match cost {
        Measured::Present(cost) => cost.amount().to_string(),
        Measured::Absent(reason) => panic!("cost absent: {reason:?}"),
    }
}

// ---- making bodies ------------------------------------------------------

fn text(key: &str, value: &str) -> Value {
    json!({"key": key, "value": {"stringValue": value}})
}

fn int(key: &str, value: i64) -> Value {
    json!({"key": key, "value": {"intValue": value}})
}

/// The attributes of a call that can be read, and nothing more.
fn base(number: u8) -> Vec<Value> {
    vec![
        text("event.name", "api_request"),
        text("session.id", SESSION),
        text("request_id", &request("cc03", number)),
        text("model", "model-a"),
        int("input_tokens", 1),
        int("output_tokens", 2),
        int("cache_read_tokens", 3),
        int("cache_creation_tokens", 4),
    ]
}

/// `attributes` with the attribute of `attribute`'s key replaced, or added.
fn set(mut attributes: Vec<Value>, attribute: Value) -> Vec<Value> {
    let key = attribute["key"].clone();
    attributes.retain(|kept| kept["key"] != key);
    attributes.push(attribute);
    attributes
}

/// `attributes` without the attribute `key`.
fn without(mut attributes: Vec<Value>, key: &str) -> Vec<Value> {
    attributes.retain(|kept| kept["key"] != key);
    attributes
}

/// A record whose attributes also carry what identifies a person, so that no
/// case can pass by there being nothing to leak.
fn record(attributes: Vec<Value>) -> Value {
    record_at(attributes, json!("1796184001000000000"))
}

fn record_at(mut attributes: Vec<Value>, time: Value) -> Value {
    attributes.push(text("user.email", "marker-email"));
    attributes.push(text("user.id", "marker-user-id"));
    json!({"timeUnixNano": time, "attributes": attributes})
}

fn body_of(records: Vec<Value>) -> Value {
    json!({"resourceLogs": [{
        "resource": {"attributes": [text("service.version", "0.0.0-test")]},
        "scopeLogs": [{"logRecords": records}],
    }]})
}

fn bytes_of(body: &Value) -> Vec<u8> {
    serde_json::to_vec(body).expect("serialised")
}

/// What decoding a body of the records `records` gave.
fn decoded(records: Vec<Value>) -> EventBatch {
    decode(&bytes_of(&body_of(records)))
}

/// The one fact of a body of one call record with `attributes`.
fn one_fact(attributes: Vec<Value>) -> Fact {
    let batch = decoded(vec![record(attributes)]);
    assert!(
        batch.unreadable().is_empty(),
        "the record was refused: {:?}",
        batch.unreadable().first().map(|input| input.reason())
    );
    assert_eq!(batch.facts().len(), 1);
    batch.facts()[0].clone()
}

// ---- 1: three calls, and again -----------------------------------------

fn stored_fact_of(dir: &Path, request: &str) -> Value {
    files_under(&dir.join("facts"))
        .iter()
        .map(|path| {
            serde_json::from_slice::<Value>(&fs::read(path).expect("readable")).expect("JSON")
        })
        .find(|stored| stored["fact"]["key"]["request_id"] == request)
        .unwrap_or_else(|| panic!("a stored fact {request}"))
}

#[test]
fn noise_and_three_calls_give_three_facts_and_receiving_the_body_again_adds_nothing() {
    let (ledger, dir) = ledger_in("three_calls");
    let body = fixture_bytes("calls.json");

    let first = ledger.receive_events(&body).expect("received");
    let ingested = first.ingest();
    assert_eq!(
        (ingested.created(), ingested.same(), ingested.differing()),
        (3, 0, 0)
    );
    assert_eq!(first.unreadable(), 0);
    // Startup, a plugin, a prompt, a tool's decision and result, the end of a
    // subagent.
    assert_eq!(first.ignored().other_events(), 6);
    assert_eq!(first.ignored().without_call_key(), 0);
    assert_eq!(ledger.unreadable_count().expect("count"), 0);

    let calls = calls_of(&ledger);
    assert_eq!(calls.len(), 3);
    let main = request("cc02", 1);
    let child = request("cc02", 2);
    let grandchild = request("cc02", 3);

    let one = call_of(&calls, &main);
    assert_eq!(one.run(), &RunRef::Main);
    assert_eq!(tokens_of(one), TokenCounts::new(1, 2, 3, 4));
    assert_eq!(
        one.cache_write_split(),
        &Measured::Present(CacheWriteSplit::new(2, 2))
    );
    assert_eq!(amount_of(one.reported_cost()), "0.0421");
    assert_eq!(
        one.prompt(),
        &Measured::Present(PromptId::try_from(PROMPT).expect("valid"))
    );
    assert_eq!(
        one.occurred_at(),
        &Measured::Present(Timestamp::from_unix_nanos(1_796_184_001_000_000_000))
    );
    assert_eq!(one.session().as_str(), SESSION);
    assert_eq!(one.model().as_str(), "model-a");

    let two = call_of(&calls, &child);
    assert_eq!(
        two.run(),
        &RunRef::from_ids(Some(agent("a0123456789abcdef")), None).expect("a run")
    );
    assert_eq!(tokens_of(two), TokenCounts::new(10, 20, 30, 40));
    assert_eq!(
        two.cache_write_split(),
        &Measured::Present(CacheWriteSplit::new(15, 25))
    );
    assert_eq!(amount_of(two.reported_cost()), "0.123456");
    assert_eq!(
        two.occurred_at(),
        &Measured::Present(Timestamp::from_unix_nanos(1_796_184_003_000_000_000))
    );

    let three = call_of(&calls, &grandchild);
    assert_eq!(
        three.run(),
        &RunRef::Agent {
            id: agent("a1111111111111111"),
            parent: Parent::Agent(agent("a0123456789abcdef")),
        }
    );
    assert_eq!(tokens_of(three), TokenCounts::new(100, 200, 300, 400));
    assert_eq!(
        three.cache_write_split(),
        &Measured::Present(CacheWriteSplit::new(150, 250))
    );
    assert_eq!(amount_of(three.reported_cost()), "1");
    // Seen on the event path only, and nothing disagrees.
    assert!(calls.iter().all(|call| call.findings().is_empty()));

    // Only the listed attributes are kept, each of the type stated.
    assert_eq!(
        stored_fact_of(&dir, &main)["fact"]["attributes"],
        json!({
            "claude_code.version": {"text": "0.0.0-fixture"},
            "claude_code.query_source": {"text": "repl_main_thread"},
            "claude_code.effort": {"text": "high"},
            "claude_code.speed": {"text": "standard"},
            "claude_code.duration_ms": {"integer": 1200},
            "claude_code.ttft_ms": {"integer": 300},
            "claude_code.event_sequence": {"integer": 3},
        })
    );
    assert_eq!(
        stored_fact_of(&dir, &child)["fact"]["attributes"],
        json!({
            "claude_code.version": {"text": "0.0.0-fixture"},
            "claude_code.query_source": {"text": "agent:custom"},
            "claude_code.effort": {"text": "high"},
            "claude_code.speed": {"text": "standard"},
            "claude_code.agent_name": {"text": "general-purpose"},
            "claude_code.duration_ms": {"integer": 2200},
            "claude_code.ttft_ms": {"integer": 400},
            "claude_code.event_sequence": {"integer": 6},
        })
    );
    assert_eq!(files_under(&dir.join("facts")).len(), 3);

    // The same body again is the same three facts.
    let second = ledger.receive_events(&body).expect("received again");
    let again = second.ingest();
    assert_eq!(
        (again.created(), again.same(), again.differing()),
        (0, 3, 0)
    );
    assert_eq!(second.ignored().other_events(), 6);
    assert_eq!(files_under(&dir.join("facts")).len(), 3);
    assert!(files_under(&dir.join("differing")).is_empty());
}

// ---- 2: the cost --------------------------------------------------------

fn cost_of(attributes: Vec<Value>) -> Measured<ReportedCost> {
    one_fact(attributes).reported_cost().clone()
}

fn double(key: &str, value: f64) -> Value {
    json!({"key": key, "value": {"doubleValue": value}})
}

#[test]
fn the_cost_is_the_micros_exactly_or_the_decimal_text_of_cost_usd_or_absent() {
    // Micros only.
    let micros = set(base(1), int("cost_usd_micros", 42_100));
    assert_eq!(amount_of(&cost_of(micros)), "0.0421");
    let one_micro = set(base(1), int("cost_usd_micros", 1));
    assert_eq!(amount_of(&cost_of(one_micro)), "0.000001");
    let zero = set(base(1), int("cost_usd_micros", 0));
    assert_eq!(amount_of(&cost_of(zero)), "0");

    // `cost_usd` only: the text of the JSON number.
    let plain = set(base(1), double("cost_usd", 0.0421));
    assert_eq!(amount_of(&cost_of(plain)), "0.0421");
    let whole = set(base(1), double("cost_usd", 3.0));
    assert_eq!(amount_of(&cost_of(whole)), "3");

    // Both: the micros are used, and `cost_usd` is not.
    let both = set(
        set(base(1), int("cost_usd_micros", 42_100)),
        double("cost_usd", 9.5),
    );
    assert_eq!(amount_of(&cost_of(both)), "0.0421");

    // Neither: absent, which is not zero.
    assert_eq!(cost_of(base(1)), Measured::Absent(AbsentReason::NotCarried));
}

#[test]
fn a_cost_usd_the_domain_refuses_makes_the_record_unreadable_and_micros_make_it_irrelevant() {
    // An exponent: the JSON number is made with a placeholder and its text
    // changed, because a float would write it in a form of its own.
    let with_exponent = bytes_of(&body_of(vec![record(set(
        base(1),
        double("cost_usd", 7.25),
    ))]));
    let with_exponent = String::from_utf8(with_exponent)
        .expect("text")
        .replace("7.25", "1.5e-2");
    let batch = decode(with_exponent.as_bytes());
    assert!(batch.facts().is_empty());
    assert_eq!(batch.unreadable().len(), 1);
    assert!(
        batch.unreadable()[0].reason().contains("`cost_usd`"),
        "{}",
        batch.unreadable()[0].reason()
    );

    // A negative amount is not a decimal the domain accepts either.
    let negative = decoded(vec![record(set(base(1), double("cost_usd", -0.5)))]);
    assert!(negative.facts().is_empty());
    assert_eq!(negative.unreadable().len(), 1);

    // A negative count of micros is not a cost.
    let negative_micros = decoded(vec![record(set(base(1), int("cost_usd_micros", -1)))]);
    assert!(negative_micros.facts().is_empty());
    assert!(
        negative_micros.unreadable()[0]
            .reason()
            .contains("`cost_usd_micros`")
    );

    // With micros, `cost_usd` is not read, so what it holds does not matter.
    let text_cost = json!({"key": "cost_usd", "value": {"stringValue": "not a number"}});
    let fact = one_fact(set(set(base(1), int("cost_usd_micros", 5)), text_cost));
    assert_eq!(amount_of(fact.reported_cost()), "0.000005");
}

// ---- 3: each refusal ----------------------------------------------------

enum Outcome {
    /// An unreadable input whose reason contains the text.
    Unreadable(&'static str),
    WithoutCallKey,
    OtherEvent,
}

struct Case {
    name: &'static str,
    record: Value,
    outcome: Outcome,
}

fn case(name: &'static str, record: Value, outcome: Outcome) -> Case {
    Case {
        name,
        record,
        outcome,
    }
}

fn cases() -> Vec<Case> {
    use Outcome::{OtherEvent, Unreadable, WithoutCallKey};
    vec![
        case(
            "no event.name",
            record(without(base(1), "event.name")),
            Unreadable("`event.name` is missing"),
        ),
        case(
            "event.name that is not text",
            record(set(base(1), int("event.name", 5))),
            Unreadable("`event.name` is not text"),
        ),
        case(
            "event.name twice",
            record(
                set(base(1), text("event.name", "tool_result"))
                    .into_iter()
                    .chain([text("event.name", "tool_result")])
                    .collect(),
            ),
            Unreadable("`event.name` appears more than once"),
        ),
        case(
            "another event whose other attributes cannot be read",
            record(
                set(base(1), text("event.name", "tool_result"))
                    .into_iter()
                    .chain([json!(5), text("model", "a"), text("model", "b")])
                    .collect(),
            ),
            OtherEvent,
        ),
        case(
            "no event.name and an attribute that is not an object",
            json!({"timeUnixNano": "1", "attributes": [5]}),
            Unreadable("an attribute has no key that is text"),
        ),
        case(
            "another event",
            record(set(base(1), text("event.name", "tool_result"))),
            OtherEvent,
        ),
        case(
            "no request_id",
            record(without(base(1), "request_id")),
            WithoutCallKey,
        ),
        case(
            "a request_id that is not text",
            record(set(base(1), int("request_id", 5))),
            Unreadable("`request_id` is not text"),
        ),
        case(
            "no session.id",
            record(without(base(1), "session.id")),
            Unreadable("`session.id` is missing"),
        ),
        case(
            "an empty session.id",
            record(set(base(1), text("session.id", ""))),
            Unreadable("`session.id` is not an id the ledger accepts"),
        ),
        case(
            "no model",
            record(without(base(1), "model")),
            Unreadable("`model` is missing"),
        ),
        case(
            "no token count",
            record(without(base(1), "cache_read_tokens")),
            Unreadable("`cache_read_tokens` is missing"),
        ),
        case(
            "a negative token count",
            record(set(base(1), int("input_tokens", -1))),
            Unreadable("`input_tokens` is not a whole number of zero or more"),
        ),
        case(
            "a token count that is a float in an int value",
            record(set(
                base(1),
                json!({"key": "output_tokens", "value": {"intValue": 2.5}}),
            )),
            Unreadable("`output_tokens` is not a whole number"),
        ),
        case(
            "a token count that is a double value",
            record(set(base(1), double("output_tokens", 2.0))),
            Unreadable("`output_tokens` is not a whole number"),
        ),
        case(
            "a token count as a text that is not digits",
            record(set(
                base(1),
                json!({"key": "output_tokens", "value": {"intValue": "2x"}}),
            )),
            Unreadable("`output_tokens` is not a whole number"),
        ),
        case(
            "a time that is not digits",
            record_at(base(1), json!("17961840010000000x")),
            Unreadable("`timeUnixNano`"),
        ),
        case(
            "a time that 64 bits cannot hold",
            record_at(base(1), json!("9223372036854775808")),
            Unreadable("`timeUnixNano`"),
        ),
        case(
            "a token count of digits that 64 bits cannot hold",
            record(set(
                base(1),
                json!({"key": "input_tokens", "value": {"intValue": "99999999999999999999999"}}),
            )),
            Unreadable("`input_tokens` is a whole number that does not fit in 64 bits"),
        ),
        case(
            "a negative time",
            record_at(base(1), json!(-5)),
            Unreadable("`timeUnixNano`"),
        ),
        case(
            "a time that is a float",
            record_at(base(1), json!(1.5)),
            Unreadable("`timeUnixNano`"),
        ),
        case(
            "one split key without the other",
            record(set(base(1), int("cache_creation_5m_tokens", 1))),
            Unreadable("`cache_creation_5m_tokens` and `cache_creation_1h_tokens`"),
        ),
        case(
            "a parent without an agent",
            record(set(base(1), text("parent_agent_id", "a0123456789abcdef"))),
            Unreadable("the run cannot be told"),
        ),
        case(
            "a key twice",
            record(
                set(base(1), text("model", "model-a"))
                    .into_iter()
                    .chain([text("model", "model-b")])
                    .collect(),
            ),
            Unreadable("`model` appears more than once"),
        ),
        case(
            "a key that is not read, twice",
            record(
                base(1)
                    .into_iter()
                    .chain([
                        text("terminal.type", "marker-terminal"),
                        text("terminal.type", "marker-terminal"),
                    ])
                    .collect(),
            ),
            Unreadable("an attribute key appears more than once"),
        ),
        case(
            "a kept attribute of the wrong encoding (text as a number)",
            record(set(base(1), int("effort", 5))),
            Unreadable("`effort` is not text"),
        ),
        case(
            "a kept attribute of the wrong encoding (number as a text)",
            record(set(base(1), text("duration_ms", "12"))),
            Unreadable("`duration_ms` is not a whole number"),
        ),
        case(
            "a value with two encodings",
            record(set(
                base(1),
                json!({"key": "model", "value": {"stringValue": "model-a", "intValue": 1}}),
            )),
            Unreadable("`model` does not hold exactly one value"),
        ),
        case(
            "a value with no encoding",
            record(set(base(1), json!({"key": "model", "value": {}}))),
            Unreadable("`model` does not hold exactly one value"),
        ),
        case(
            "an attribute with no value",
            record(set(base(1), json!({"key": "model"}))),
            Unreadable("`model` has no value"),
        ),
        case(
            "an attribute with no key",
            record(
                base(1)
                    .into_iter()
                    .chain([json!({"value": {"stringValue": "marker-email"}})])
                    .collect(),
            ),
            Unreadable("an attribute has no key that is text"),
        ),
        case(
            "a record with no attributes",
            json!({"timeUnixNano": "1"}),
            Unreadable("no attributes"),
        ),
        case(
            "a record that is not an object",
            json!(5),
            Unreadable("the record is not a JSON object"),
        ),
        case(
            "a record that is an array of attributes",
            json!([{"key": "event.name", "value": {"stringValue": "api_request"}}]),
            Unreadable("the record is not a JSON object"),
        ),
    ]
}

/// A call that can be read, of its own request id, to stand around a case.
fn good(number: u8) -> Value {
    record(base(number))
}

#[test]
fn each_refusal_is_counted_where_it_belongs_and_the_other_records_are_still_read() {
    for case in cases() {
        let raw = serde_json::to_string(&case.record).expect("serialised");
        let batch = decoded(vec![good(10), case.record, good(11)]);
        let name = case.name;
        assert_eq!(batch.facts().len(), 2, "{name}: the other records are read");
        assert_eq!(
            batch.facts()[0].key().request_id().as_str(),
            request("cc03", 10)
        );
        assert_eq!(
            batch.facts()[1].key().request_id().as_str(),
            request("cc03", 11)
        );
        let ignored = batch.ignored();
        match case.outcome {
            Outcome::Unreadable(expected) => {
                assert_eq!(batch.unreadable().len(), 1, "{name}");
                assert_eq!(
                    (ignored.other_events(), ignored.without_call_key()),
                    (0, 0),
                    "{name}"
                );
                let input = &batch.unreadable()[0];
                assert!(
                    input.reason().contains(expected),
                    "{name}: `{}` does not contain `{expected}`",
                    input.reason()
                );
                assert!(
                    !input.reason().contains("marker"),
                    "{name}: {}",
                    input.reason()
                );
                // The record is kept by the digest and size of its own bytes.
                assert_eq!(
                    input.digest().as_str(),
                    hex_sha256(raw.as_bytes()),
                    "{name}"
                );
                assert_eq!(
                    input.size(),
                    u64::try_from(raw.len()).expect("fits"),
                    "{name}"
                );
            }
            Outcome::WithoutCallKey => {
                assert!(batch.unreadable().is_empty(), "{name}");
                assert_eq!(
                    (ignored.other_events(), ignored.without_call_key()),
                    (0, 1),
                    "{name}"
                );
            }
            Outcome::OtherEvent => {
                assert!(batch.unreadable().is_empty(), "{name}");
                assert_eq!(
                    (ignored.other_events(), ignored.without_call_key()),
                    (1, 0),
                    "{name}"
                );
            }
        }
    }
}

#[test]
fn a_refusal_through_the_ledger_is_recorded_once_and_the_rest_is_stored() {
    let (ledger, _) = ledger_in("refusal_in_ledger");
    let refused = record(without(base(1), "session.id"));
    let body = bytes_of(&body_of(vec![good(1), refused.clone(), good(2), refused]));
    let report = ledger.receive_events(&body).expect("received");
    assert_eq!(report.ingest().created(), 2);
    // The same record twice is met twice and is one record of the ledger.
    assert_eq!(report.unreadable(), 2);
    assert_eq!(ledger.unreadable_count().expect("count"), 1);
}

// ---- 4: a body that cannot be read at all ------------------------------

#[test]
fn a_body_that_is_not_a_delivery_is_one_unreadable_input_of_its_own_bytes() {
    let bodies: [&[u8]; 8] = [
        b"",
        b"not json",
        b"[]",
        b"5",
        b"{\"a\": 1}",
        b"{\"resourceLogs\": null}",
        b"{\"resourceLogs\": 5}",
        b"{\"resourceLogs\": [5]}",
    ];
    for body in bodies {
        let batch = decode(body);
        let shown = String::from_utf8_lossy(body);
        assert!(batch.facts().is_empty(), "{shown}");
        assert_eq!(batch.ignored().other_events(), 0, "{shown}");
        assert_eq!(batch.ignored().without_call_key(), 0, "{shown}");
        assert_eq!(batch.unreadable().len(), 1, "{shown}");
        let input = &batch.unreadable()[0];
        assert_eq!(input.digest().as_str(), hex_sha256(body), "{shown}");
        assert_eq!(
            input.size(),
            u64::try_from(body.len()).expect("fits"),
            "{shown}"
        );
    }

    // Through the ledger, the one input is recorded and nothing else.
    let (ledger, dir) = ledger_in("not_a_delivery");
    let report = ledger.receive_events(b"not json").expect("received");
    assert_eq!(report.unreadable(), 1);
    assert_eq!(report.ingest().created(), 0);
    assert_eq!(ledger.unreadable_count().expect("count"), 1);
    assert!(files_under(&dir.join("facts")).is_empty());
}

// ---- 5: the encodings the OTLP JSON allows -----------------------------

#[test]
fn an_int_value_as_a_string_of_digits_and_a_time_as_a_number_are_read() {
    let attributes = set(
        set(
            set(
                base(1),
                json!({"key": "input_tokens", "value": {"intValue": "7"}}),
            ),
            json!({"key": "cost_usd_micros", "value": {"intValue": "42100"}}),
        ),
        json!({"key": "duration_ms", "value": {"intValue": "1500"}}),
    );
    let batch = decoded(vec![record_at(
        attributes,
        json!(1_796_184_001_000_000_001u64),
    )]);
    assert!(batch.unreadable().is_empty());
    assert_eq!(batch.facts().len(), 1);
    let fact = &batch.facts()[0];
    assert_eq!(fact.tokens(), &TokenCounts::new(7, 2, 3, 4));
    assert_eq!(amount_of(fact.reported_cost()), "0.0421");
    assert_eq!(
        fact.occurred_at(),
        &Measured::Present(Timestamp::from_unix_nanos(1_796_184_001_000_000_001))
    );
    assert_eq!(fact.attributes().len(), 2);
}

#[test]
fn a_missing_time_a_missing_prompt_and_a_missing_split_are_absent_and_not_zero() {
    let batch = decoded(vec![json!({"attributes": base(1)})]);
    assert!(batch.unreadable().is_empty());
    let fact = &batch.facts()[0];
    assert_eq!(
        fact.occurred_at(),
        &Measured::Absent(AbsentReason::NotCarried)
    );
    assert_eq!(fact.prompt(), &Measured::Absent(AbsentReason::NotCarried));
    assert_eq!(
        fact.cache_write_split(),
        &Measured::Absent(AbsentReason::NotCarried)
    );
    assert_eq!(
        fact.reported_cost(),
        &Measured::Absent(AbsentReason::NotCarried)
    );
    // The resource's version is the only attribute there is.
    assert_eq!(fact.attributes().len(), 1);
}

// ---- 6: privacy ---------------------------------------------------------

/// Every marker value the fixtures put where nothing may keep it, one for each
/// attribute that identifies or holds content, and the general prefix. The
/// resource's `service.version` is kept on purpose and has no marker.
const MARKERS: &[&str] = &[
    "marker-email",
    "marker-user-id",
    "marker-account-uuid",
    "marker-account-id",
    "marker-organization-id",
    "marker-repository-url",
    "marker-vcs-owner",
    "marker-vcs-repository",
    "marker-branch",
    "marker-vcs-revision",
    "marker-terminal",
    "marker-prompt-text",
    "marker-tool-input",
    "marker-client-request-id",
    "marker-os",
    "marker-os-version",
    "marker-arch",
    "marker-base-url",
    "marker-tool-use-id",
    "marker-response-text",
    "marker-tool-parameters",
    "marker-",
    "tool_input",
];

fn assert_no_marker_in_files(dir: &Path) {
    for path in files_under(dir) {
        let held = String::from_utf8_lossy(&fs::read(&path).expect("readable")).into_owned();
        for marker in MARKERS {
            assert!(!held.contains(marker), "{marker} is in {}", path.display());
        }
    }
}

#[test]
fn nothing_that_identifies_or_holds_content_is_in_any_file_of_the_ledger() {
    let (ledger, dir) = ledger_in("privacy");
    let report = ledger
        .receive_events(&fixture_bytes("calls.json"))
        .expect("received");
    assert_eq!(report.ingest().created(), 3);
    assert_no_marker_in_files(&dir);

    // The facts keep attributes under the provider's name for this path only.
    let batch = decode(&fixture_bytes("calls.json"));
    for fact in batch.facts() {
        assert!(
            fact.attributes()
                .iter()
                .all(|(name, _)| name.as_str().starts_with("claude_code."))
        );
    }

    // The refused records carry markers too: no reason quotes one, and no file
    // of a ledger that took them in holds one.
    let (refusing, refusing_dir) = ledger_in("privacy_refused");
    let records: Vec<Value> = cases().into_iter().map(|case| case.record).collect();
    let body = bytes_of(&body_of(records));
    let report = refusing.receive_events(&body).expect("received");
    assert!(report.unreadable() > 0);
    assert_no_marker_in_files(&refusing_dir);
    for input in decode(&body).unreadable() {
        assert!(!input.reason().contains("marker"), "{}", input.reason());
    }
}

// ---- 7: every record is accounted for ----------------------------------

fn records_in(body: &Value) -> usize {
    let mut count = 0;
    for resource in body["resourceLogs"].as_array().expect("resourceLogs") {
        for scope in resource["scopeLogs"].as_array().expect("scopeLogs") {
            count += scope["logRecords"].as_array().expect("logRecords").len();
        }
    }
    count
}

fn accounted(batch: &EventBatch) -> usize {
    batch.facts().len()
        + usize::try_from(batch.ignored().other_events()).expect("fits")
        + usize::try_from(batch.ignored().without_call_key()).expect("fits")
        + batch.unreadable().len()
}

#[test]
fn every_record_of_every_body_is_accounted_for_exactly_once() {
    let mut bodies: Vec<(String, Vec<u8>, usize)> = Vec::new();
    for entry in fs::read_dir(fixtures().join("claude_code_events")).expect("readable") {
        let path = entry.expect("an entry").path();
        if path
            .extension()
            .is_some_and(|extension| extension == "json")
        {
            let bytes = fs::read(&path).expect("readable");
            let value: Value = serde_json::from_slice(&bytes).expect("JSON");
            bodies.push((path.display().to_string(), bytes, records_in(&value)));
        }
    }
    assert!(bodies.len() >= 2);

    let mut every_case: Vec<Value> = cases().into_iter().map(|case| case.record).collect();
    every_case.push(good(1));
    let made = body_of(every_case);
    bodies.push(("the cases".to_owned(), bytes_of(&made), records_in(&made)));

    for (name, bytes, records) in bodies {
        let batch = decode(&bytes);
        assert_eq!(accounted(&batch), records, "{name}");
    }
}

// ---- 8: the two paths in one ledger ------------------------------------

fn transcripts() -> PathBuf {
    fixtures().join("claude_code").join("nested")
}

fn paired(name: &str, events: &[u8]) -> Ledger {
    let (ledger, _) = ledger_in(name);
    let imported = ledger.import_transcripts(&transcripts()).expect("imported");
    assert_eq!(imported.ingest().created(), 4);
    let received = ledger.receive_events(events).expect("received");
    assert_eq!(received.ingest().created(), 4);
    assert_eq!(received.unreadable(), 0);
    ledger
}

#[test]
fn calls_seen_on_both_paths_agree_when_the_counts_are_equal_and_the_cost_is_the_events() {
    let ledger = paired("both_paths_equal", &fixture_bytes("nested_events.json"));
    let calls = calls_of(&ledger);
    assert_eq!(calls.len(), 4);
    for (number, amount) in [(1, "0.001"), (2, "0.002"), (3, "0.003"), (4, "0.004")] {
        let call = call_of(&calls, &request("ee02", number));
        assert_eq!(
            call.standing(),
            Standing::Agrees,
            "call {number}: {:?}",
            call.findings()
        );
        assert!(call.findings().is_empty());
        assert_eq!(amount_of(call.reported_cost()), amount);
    }
    let first = call_of(&calls, &request("ee02", 1));
    assert_eq!(tokens_of(first), TokenCounts::new(1, 2, 3, 4));
    assert_eq!(first.run(), &RunRef::Main);
    let last = call_of(&calls, &request("ee02", 4));
    assert_eq!(tokens_of(last), TokenCounts::new(1000, 2000, 3000, 4000));
    assert_eq!(
        last.run(),
        &RunRef::Agent {
            id: agent("a1111111111111111"),
            parent: Parent::Agent(agent("a0123456789abcdef")),
        }
    );
}

#[test]
fn a_call_whose_counts_differ_between_the_paths_has_the_finding_and_the_events_values() {
    let mut body = fixture_json("nested_events.json");
    let attributes = body["resourceLogs"][0]["scopeLogs"][0]["logRecords"][1]["attributes"]
        .as_array_mut()
        .expect("attributes");
    for attribute in attributes {
        if attribute["key"] == "input_tokens" {
            attribute["value"]["intValue"] = json!(11);
        }
    }
    let ledger = paired("both_paths_differ", &bytes_of(&body));
    let calls = calls_of(&ledger);

    let changed = call_of(&calls, &request("ee02", 2));
    // A finding that points to a disagreement puts the call in disagreement.
    assert_eq!(changed.standing(), Standing::Disagrees);
    assert!(changed.findings().has(FindingKind::TokensDiffer));
    assert_eq!(tokens_of(changed), TokenCounts::new(11, 20, 30, 40));
    let diff = changed
        .findings()
        .iter()
        .find_map(|finding| match finding {
            Finding::TokensDiffer(diff) => Some(*diff),
            _ => None,
        })
        .expect("a tokens finding");
    assert_eq!(diff.event(), &TokenCounts::new(11, 20, 30, 40));
    assert_eq!(diff.transcript(), &TokenCounts::new(10, 20, 30, 40));
    assert_eq!(amount_of(changed.reported_cost()), "0.002");

    // The others still agree.
    for number in [1, 3, 4] {
        assert_eq!(
            call_of(&calls, &request("ee02", number)).standing(),
            Standing::Agrees
        );
    }
}

// ---- more cases of the cost, the time and the envelope -------------------

/// A body of one call whose `cost_usd` is the JSON number `raw`, written as
/// text, because a float would write it in a form of its own.
fn body_with_cost_usd(raw: &str) -> Vec<u8> {
    let body = bytes_of(&body_of(vec![record(set(
        base(1),
        double("cost_usd", 7.25),
    ))]));
    String::from_utf8(body)
        .expect("text")
        .replace("7.25", raw)
        .into_bytes()
}

#[test]
fn cost_usd_may_be_an_int_value_or_a_double_with_trailing_zeros_and_what_the_domain_refuses_is_unreadable()
 {
    // A whole number is an `intValue`.
    for (value, expected) in [(0, "0"), (5, "5")] {
        let fact = one_fact(set(
            base(1),
            json!({"key": "cost_usd", "value": {"intValue": value}}),
        ));
        assert_eq!(amount_of(fact.reported_cost()), expected);
    }
    // Digits in a string are the same whole number.
    let digits = one_fact(set(
        base(1),
        json!({"key": "cost_usd", "value": {"intValue": "12"}}),
    ));
    assert_eq!(amount_of(digits.reported_cost()), "12");

    // A double with a trailing zero is the same amount.
    let batch = decode(&body_with_cost_usd("0.10"));
    assert!(batch.unreadable().is_empty());
    assert_eq!(amount_of(batch.facts()[0].reported_cost()), "0.1");

    // An exponent and a sign are refused, for either encoding.
    let exponent = decode(&body_with_cost_usd("1.5e-2"));
    let negative_double = decode(&body_with_cost_usd("-0.5"));
    let negative_int = decoded(vec![record(set(
        base(1),
        json!({"key": "cost_usd", "value": {"intValue": -5}}),
    ))]);
    for batch in [exponent, negative_double, negative_int] {
        assert!(batch.facts().is_empty());
        assert_eq!(batch.unreadable().len(), 1);
        assert!(batch.unreadable()[0].reason().contains("`cost_usd`"));
    }
}

#[test]
fn a_time_of_zero_is_a_time_that_is_not_known_and_not_the_epoch() {
    for time in [json!("0"), json!(0)] {
        let batch = decoded(vec![record_at(base(1), time)]);
        assert!(batch.unreadable().is_empty());
        assert_eq!(batch.facts().len(), 1);
        assert_eq!(
            batch.facts()[0].occurred_at(),
            &Measured::Absent(AbsentReason::NotCarried)
        );
    }
}

#[test]
fn an_int_value_of_digits_with_leading_zeros_is_read_and_one_of_too_many_digits_is_refused() {
    let leading = one_fact(set(
        base(1),
        json!({"key": "input_tokens", "value": {"intValue": "007"}}),
    ));
    assert_eq!(leading.tokens(), &TokenCounts::new(7, 2, 3, 4));

    let batch = decoded(vec![record(set(
        base(1),
        json!({"key": "input_tokens", "value": {"intValue": "123456789012345678901234567890"}}),
    ))]);
    assert!(batch.facts().is_empty());
    assert_eq!(batch.unreadable().len(), 1);
    let reason = batch.unreadable()[0].reason();
    assert!(reason.contains("does not fit in 64 bits"), "{reason}");
    assert!(!reason.contains("not a whole number"), "{reason}");
}

/// The version a fact keeps, as text.
fn version_kept(fact: &Fact) -> Option<String> {
    let name = AttributeName::try_from("claude_code.version").expect("a name");
    match fact.attributes().get(&name) {
        Some(AttributeValue::Text(version)) => Some(version.clone()),
        _ => None,
    }
}

fn resource_with(versions: &[&str], scopes: Vec<Vec<Value>>) -> Value {
    let attributes: Vec<Value> = versions
        .iter()
        .map(|version| text("service.version", version))
        .collect();
    let scope_logs: Vec<Value> = scopes
        .into_iter()
        .map(|records| json!({"logRecords": records}))
        .collect();
    json!({"resource": {"attributes": attributes}, "scopeLogs": scope_logs})
}

#[test]
fn every_resource_and_scope_of_a_body_is_read_and_a_call_carries_its_own_resources_version() {
    let body = json!({"resourceLogs": [
        resource_with(&["1.0.0"], vec![vec![good(1), good(2)], vec![good(3)]]),
        resource_with(&["2.0.0"], vec![Vec::new(), vec![good(4)]]),
    ]});
    let batch = decode(&bytes_of(&body));
    assert!(batch.unreadable().is_empty());
    let kept: Vec<(String, Option<String>)> = batch
        .facts()
        .iter()
        .map(|fact| {
            (
                fact.key().request_id().as_str().to_owned(),
                version_kept(fact),
            )
        })
        .collect();
    let expected: Vec<(String, Option<String>)> =
        [(1, "1.0.0"), (2, "1.0.0"), (3, "1.0.0"), (4, "2.0.0")]
            .iter()
            .map(|(number, version)| (request("cc03", *number), Some((*version).to_owned())))
            .collect();
    assert_eq!(kept, expected);

    // A body whose records are all empty lists gives nothing, and loses nothing.
    let empty = json!({"resourceLogs": [resource_with(&[], vec![Vec::new()])]});
    let nothing = decode(&bytes_of(&empty));
    assert!(nothing.facts().is_empty());
    assert!(nothing.unreadable().is_empty());
    assert_eq!(nothing.ignored().other_events(), 0);
    assert_eq!(nothing.ignored().without_call_key(), 0);
}

#[test]
fn a_repeated_version_in_one_resource_makes_its_calls_unreadable_and_nothing_else_of_it_or_of_another()
 {
    let other_event = record(set(base(9), text("event.name", "tool_result")));
    let body = json!({"resourceLogs": [
        resource_with(&["1.0.0", "1.0.1"], vec![vec![good(1), other_event, good(2)]]),
        resource_with(&["2.0.0"], vec![vec![good(3)]]),
    ]});
    let batch = decode(&bytes_of(&body));
    assert_eq!(batch.facts().len(), 1);
    assert_eq!(
        batch.facts()[0].key().request_id().as_str(),
        request("cc03", 3)
    );
    assert_eq!(version_kept(&batch.facts()[0]), Some("2.0.0".to_owned()));
    assert_eq!(batch.unreadable().len(), 2);
    for input in batch.unreadable() {
        assert!(
            input.reason().contains("`service.version`"),
            "{}",
            input.reason()
        );
    }
    // The other event of the resource is still counted, whatever the resource.
    assert_eq!(batch.ignored().other_events(), 1);
    assert_eq!(batch.ignored().without_call_key(), 0);
}
