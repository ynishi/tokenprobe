//! The calls as spans of the OpenTelemetry GenAI conventions, for a tool that reads those. Each line
//! is a whole `TracesData` of the JSON form of OTLP, with one span.
//!
//! What always holds:
//!
//! - The input the conventions ask for has the cache in it: input, cache reads and cache writes
//!   together. The input without cache stands beside it, and each line says how it was made.
//! - What the conventions have no name for is under `tokenprobe.`: the labels and the cost among it.
//!   What gave the account is under `tokenprobe.account.from.`. The lists under
//!   `tokenprobe.tags.from.` go together, one place for each thing that gave a tag: the tag, who
//!   gave it, when, how sure it is, and as `source` all of what it rests on, the JSON text of
//!   what the rows have in `from`. Who, when and how sure of the tag of an account are those of
//!   the account. The tag of the work a call served is worked out when the lines are made and was
//!   received at no time: its place for when is an empty text, the one value written that says
//!   nothing, so that the lists stay together.
//! - The cost is the one the provider reported and no other: `tokenprobe.cost.absent` says why it
//!   reported none, not that nothing is known. The lines worked out from prices are on the rows
//!   alone, where each has its ground beside it.
//! - A value that is absent is not written, never as zero; why there is none is, where a reader would
//!   miss it. A call without a time is no span, and the scope of each line counts them.
//! - The ids are made from the session and the call, so the same ledger gives the same lines.
//! - Neither how long a call took nor when a tool call was made is known: a span starts and ends at
//!   the time of its call, and a tool call is none.

use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use tokenprobe_core::app::Sorted;
use tokenprobe_core::domain::book::Book;
use tokenprobe_core::domain::call::{Run, Tokens};
use tokenprobe_core::domain::received::Paths;
use tokenprobe_core::domain::route::Served;
use tokenprobe_core::domain::row::{CallRow, Marks, Placed, Row};
use uuid::Uuid;

use crate::reader::domain::time::Timestamp;
use crate::reader::rfc3339::time_text;
use crate::view::{source, stopped, strength, unlabelled};

/// The version of the conventions that is followed.
const CONVENTIONS: &str = "0.1.0";
/// `SPAN_KIND_CLIENT` of OTLP.
const CLIENT: u8 = 3;

/// The lines, and how many calls are none for having no time.
pub struct Spans {
    /// A line for each call that has a time.
    pub lines: Vec<Value>,
    /// The calls that have none.
    pub without_time: usize,
}

/// The input with the cache in it is more than a count holds.
#[derive(Debug, thiserror::Error)]
#[error("the tokens of the call {0} are more than a count holds")]
pub struct TooMany(String);

/// The calls as spans.
pub fn spans(sorted: &Sorted) -> Result<Spans, TooMany> {
    let calls = sorted.rows.iter().filter_map(|row| match row {
        Row::Call(row) => Some(row),
        Row::ToolCall(_) => None,
    });
    let mut spans = Vec::new();
    let mut without_time = 0;
    for row in calls {
        match row.whole.call.at.and_then(|at| u64::try_from(at.0).ok()) {
            Some(at) => spans.push(span(row, at, &sorted.book)?),
            None => without_time += 1,
        }
    }
    let version = env!("CARGO_PKG_VERSION");
    let resource = json!({ "attributes": [text("service.name", "tokenprobe")] });
    let scope = json!({ "name": "tokenprobe", "version": version, "attributes": [
        text("tokenprobe.semconv.genai", CONVENTIONS),
        text("tokenprobe.conversion.gen_ai.usage.input_tokens",
             "input + cache_read + cache_write; the input of the ledger is without cache"),
        text("tokenprobe.span.time",
             "start and end are the time the call was made; how long it took is not known"),
        text("tokenprobe.cost.reported", "what the provider reported, in USD; not a bill"),
        count("tokenprobe.export.calls_without_time", without_time as u64),
    ]});
    let line = |span: Value| {
        let scope_spans = json!([{ "scope": scope, "spans": [span] }]);
        json!({ "resourceSpans": [{ "resource": resource, "scopeSpans": scope_spans }] })
    };
    Ok(Spans {
        lines: spans.into_iter().map(line).collect(),
        without_time,
    })
}

fn text(key: &str, value: &str) -> Value {
    json!({ "key": key, "value": { "stringValue": value } })
}

/// OTLP writes a whole number as its digits.
fn count(key: &str, value: u64) -> Value {
    json!({ "key": key, "value": { "intValue": value.to_string() } })
}

fn texts(key: &str, values: impl Iterator<Item = String>) -> Value {
    let values: Vec<Value> = values
        .map(|value| json!({ "stringValue": value }))
        .collect();
    json!({ "key": key, "value": { "arrayValue": { "values": values } } })
}

/// The first `bytes` bytes of the digest of a label and an id, as hexadecimal digits.
fn id_of(label: &str, id: &str, bytes: usize) -> String {
    let digest = Sha256::digest(format!("tokenprobe {label}\n{id}"));
    digest
        .iter()
        .take(bytes)
        .map(|byte| format!("{byte:02x}"))
        .collect()
}

fn span(row: &CallRow, at: u64, book: &Book) -> Result<Value, TooMany> {
    let whole = &row.whole;
    let call = &whole.call;
    let mut attributes = vec![
        text("gen_ai.operation.name", "chat"),
        text("gen_ai.provider.name", "anthropic"),
        text("gen_ai.conversation.id", call.session.as_str()),
        text("tokenprobe.call.id", call.id.as_str()),
    ];
    if let Some(model) = &call.model {
        attributes.push(text("gen_ai.response.model", model.as_str()));
    }
    match &whole.tokens {
        Some(tokens) => {
            attributes.extend(usage(tokens).ok_or_else(|| TooMany(call.id.to_string()))?);
        }
        None => attributes.push(text("tokenprobe.tokens.absent", "records_differ")),
    }
    match &call.run {
        Run::Main => attributes.push(text("tokenprobe.run", "main")),
        Run::Agent { id, name } => {
            attributes.push(text("tokenprobe.run", "agent"));
            attributes.push(text("tokenprobe.run.agent_id", id.as_str()));
            let name = name
                .as_ref()
                .map(|name| text("tokenprobe.run.agent_name", name.as_str()));
            attributes.extend(name);
        }
    }
    attributes.push(match &row.served {
        Served::Prompt { id, .. } => text("tokenprobe.prompt.served", id.as_str()),
        Served::Stopped { why, .. } => text("tokenprobe.prompt.absent", stopped(*why)),
    });
    let purpose = call
        .purpose
        .as_ref()
        .map(|purpose| text("tokenprobe.purpose", purpose.as_str()));
    attributes.extend(purpose);
    attributes.push(match (&call.cost, whole.paths) {
        (Some(cost), _) => text("tokenprobe.cost.reported", cost.as_str()),
        (None, Paths::RecordsAlone) => text("tokenprobe.cost.absent", "no_event"),
        (None, Paths::Both | Paths::EventsAlone) => text("tokenprobe.cost.absent", "not_reported"),
    });
    attributes.push(text(
        "tokenprobe.received_by",
        match whole.paths {
            Paths::Both => "both",
            Paths::EventsAlone => "events",
            Paths::RecordsAlone => "records",
        },
    ));
    match &row.marks.placed {
        Placed::Given {
            account,
            source: from,
            ..
        } => {
            let id = Uuid::from_u128(account.0).to_string();
            let path = book.charts().used().accounts().path(*account);
            let path = path.iter().map(|name| name.to_string());
            attributes.push(text("tokenprobe.account.id", &id));
            attributes.push(texts("tokenprobe.account.path", path));
            attributes.push(text("tokenprobe.account.strength", strength(from.strength)));
            flat("tokenprobe.account.from", &source(from), &mut attributes);
        }
        Placed::Unlabelled(why) => {
            attributes.push(text("tokenprobe.account.absent", unlabelled(why)));
        }
    }
    attributes.push(texts(
        "tokenprobe.tags",
        row.marks.tags.keys().map(|tag| tag.to_string()),
    ));
    attributes.extend(tags_from(&row.marks));
    attributes.push(texts(
        "tokenprobe.groups",
        row.marks.groups.iter().map(|name| name.to_string()),
    ));
    let name = call
        .model
        .as_ref()
        .map_or("chat".to_string(), |model| format!("chat {model}"));
    Ok(json!({
        "traceId": id_of("trace", call.session.as_str(), 16),
        "spanId": id_of("span", call.id.as_str(), 8),
        "name": name,
        "kind": CLIENT,
        "startTimeUnixNano": at.to_string(),
        "endTimeUnixNano": at.to_string(),
        "attributes": attributes,
    }))
}

/// The strings of a source as attributes, each named by its place in it.
fn flat(key: &str, value: &Value, attributes: &mut Vec<Value>) {
    match value {
        Value::String(value) => attributes.push(text(key, value)),
        Value::Object(fields) => {
            for (field, value) in fields {
                flat(&format!("{key}.{field}"), value, attributes);
            }
        }
        _ => {}
    }
}

/// What gave each tag: who, when, how sure, and all of what it rests on.
fn tags_from(marks: &Marks) -> [Value; 5] {
    let (mut tags, mut writers, mut times) = (Vec::new(), Vec::new(), Vec::new());
    let (mut strengths, mut sources) = (Vec::new(), Vec::new());
    for (tag, from) in &marks.tags {
        for one in from {
            tags.push(tag.to_string());
            writers.push(one.by.to_string());
            let at = one
                .at()
                .map(|at| time_text(Timestamp::from_unix_nanos(at.0)));
            times.push(at.unwrap_or_default());
            strengths.push(strength(one.strength).to_string());
            sources.push(source(one).to_string());
        }
    }
    [
        texts("tokenprobe.tags.from.tag", tags.into_iter()),
        texts("tokenprobe.tags.from.by", writers.into_iter()),
        texts("tokenprobe.tags.from.at", times.into_iter()),
        texts("tokenprobe.tags.from.strength", strengths.into_iter()),
        texts("tokenprobe.tags.from.source", sources.into_iter()),
    ]
}

fn usage(tokens: &Tokens) -> Option<Vec<Value>> {
    let input = tokens
        .input
        .checked_add(tokens.cache_read)?
        .checked_add(tokens.cache_write)?;
    let mut counts = vec![
        count("gen_ai.usage.input_tokens", input),
        count("gen_ai.usage.output_tokens", tokens.output),
        count(
            "tokenprobe.usage.input_tokens_excluding_cache",
            tokens.input,
        ),
    ];
    for (key, value) in [
        ("gen_ai.usage.cache_read.input_tokens", tokens.cache_read),
        ("gen_ai.usage.cache_write.input_tokens", tokens.cache_write),
    ] {
        if value > 0 {
            counts.push(count(key, value));
        }
    }
    if let Some(split) = tokens.cache_write_split {
        counts.push(count(
            "tokenprobe.cache_write.five_minutes",
            split.five_minutes,
        ));
        counts.push(count("tokenprobe.cache_write.one_hour", split.one_hour));
    }
    Some(counts)
}
