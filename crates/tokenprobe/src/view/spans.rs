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
//!   miss it. A call without a time is no span; how many there are is said when all are written.
//! - The ids are made from the session and the call, so the same ledger gives the same lines.
//! - Neither how long a call took nor when a tool call was made is known: a span starts and ends at
//!   the time of its call, and a tool call is none.

use serde::Serialize;
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use tokenprobe_claude::time::time_text;
use tokenprobe_core::domain::call::{Paths, Run, Tokens};
use tokenprobe_core::domain::price::Absent;
use tokenprobe_core::domain::route::Served;
use tokenprobe_core::domain::row::{CallRow, Marks, Placed};
use uuid::Uuid;

use super::rows::{absent, source, stopped, unlabelled};
use crate::system;

/// The version of the conventions that is followed.
const CONVENTIONS: &str = "0.1.0";
/// `SPAN_KIND_CLIENT` of OTLP.
const CLIENT: u8 = 3;

/// The input with the cache in it is more than a count holds.
#[derive(Debug, thiserror::Error)]
#[error("the tokens of the call {0} are more than a count holds")]
pub struct TooMany(String);

/// A line: what an exporter of OTLP sends.
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct TracesData<'a> {
    resource_spans: [ResourceSpans<'a>; 1],
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct ResourceSpans<'a> {
    resource: Resource<'a>,
    scope_spans: [ScopeSpans<'a>; 1],
}

#[derive(Serialize)]
struct Resource<'a> {
    attributes: [Attribute<'a>; 1],
}

#[derive(Serialize)]
struct ScopeSpans<'a> {
    scope: Scope<'a>,
    spans: [Span<'a>; 1],
}

/// What made the span, and what holds for all of its attributes.
#[derive(Serialize)]
struct Scope<'a> {
    name: &'static str,
    version: &'static str,
    attributes: [Attribute<'a>; 4],
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct Span<'a> {
    trace_id: String,
    span_id: String,
    name: String,
    kind: u8,
    start_time_unix_nano: String,
    end_time_unix_nano: String,
    attributes: Vec<Attribute<'a>>,
}

#[derive(Serialize)]
struct Attribute<'a> {
    key: &'a str,
    value: Held,
}

/// The value of an attribute, under the name of its type.
#[derive(Serialize)]
enum Held {
    #[serde(rename = "stringValue")]
    Text(String),
    /// OTLP writes a whole number as its digits.
    #[serde(rename = "intValue")]
    Count(String),
    #[serde(rename = "arrayValue")]
    Texts { values: Vec<Held> },
}

/// The line of a call; none for one that has no time.
pub fn line(row: &CallRow) -> Result<Option<Value>, TooMany> {
    let at = row.whole.at.and_then(|at| u64::try_from(at.nanos()).ok());
    let Some(at) = at else { return Ok(None) };
    let from = match &row.marks.placed {
        Placed::Given { source: from, .. } => {
            let mut texts = Vec::new();
            flat("tokenprobe.account.from", &source(from), &mut texts);
            texts
        }
        Placed::Unlabelled(_) => Vec::new(),
    };
    let resource = Resource {
        attributes: [text("service.name", "tokenprobe")],
    };
    let scope = Scope {
        name: "tokenprobe",
        version: system::VERSION,
        attributes: [
            text("tokenprobe.semconv.genai", CONVENTIONS),
            text(
                "tokenprobe.conversion.gen_ai.usage.input_tokens",
                "input + cache_read + cache_write; the input of the ledger is without cache",
            ),
            text(
                "tokenprobe.span.time",
                "start and end are the time the call was made; how long it took is not known",
            ),
            text(
                "tokenprobe.cost.reported",
                "what the provider reported, in USD; not a bill",
            ),
        ],
    };
    let scope_spans = [ScopeSpans {
        scope,
        spans: [span(row, at, &from)?],
    }];
    let resource_spans = [ResourceSpans {
        resource,
        scope_spans,
    }];
    Ok(Some(json!(TracesData { resource_spans })))
}

fn text<'a>(key: &'a str, value: &str) -> Attribute<'a> {
    let value = Held::Text(value.to_string());
    Attribute { key, value }
}

fn count(key: &str, value: u64) -> Attribute<'_> {
    let value = Held::Count(value.to_string());
    Attribute { key, value }
}

fn texts(key: &str, values: impl Iterator<Item = String>) -> Attribute<'_> {
    let values = values.map(Held::Text).collect();
    let value = Held::Texts { values };
    Attribute { key, value }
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

/// The span of a call made at `at`. `from` is what gave its account, each text by its name.
fn span<'a>(row: &CallRow, at: u64, from: &'a [(String, String)]) -> Result<Span<'a>, TooMany> {
    let whole = &row.whole;
    let mut attributes = vec![
        text("gen_ai.operation.name", "chat"),
        text("gen_ai.provider.name", "anthropic"),
        text("gen_ai.conversation.id", whole.session.as_str()),
        text("tokenprobe.call.id", whole.id.as_str()),
    ];
    if let Some(model) = &whole.model {
        attributes.push(text("gen_ai.response.model", model.as_str()));
    }
    match &whole.tokens {
        Some(tokens) => {
            attributes.extend(usage(tokens).ok_or_else(|| TooMany(whole.id.to_string()))?);
        }
        None => attributes.push(text("tokenprobe.tokens.absent", "records_differ")),
    }
    match &whole.run {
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
    let purpose = whole
        .purpose
        .as_ref()
        .map(|purpose| text("tokenprobe.purpose", purpose.as_str()));
    attributes.extend(purpose);
    attributes.push(match row.reported() {
        Ok(cost) => text("tokenprobe.cost.reported", cost.as_str()),
        Err(Absent::NoEvent) => text("tokenprobe.cost.absent", "no_event"),
        Err(why) => text("tokenprobe.cost.absent", absent(why)),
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
            path,
            source,
            ..
        } => {
            let id = Uuid::from_u128(account.number()).to_string();
            let path = path.iter().map(|name| name.to_string());
            attributes.push(text("tokenprobe.account.id", &id));
            attributes.push(texts("tokenprobe.account.path", path));
            attributes.push(text("tokenprobe.account.strength", source.strength.word()));
            attributes.extend(from.iter().map(|(key, value)| text(key, value)));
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
    let name = whole
        .model
        .as_ref()
        .map_or("chat".to_string(), |model| format!("chat {model}"));
    Ok(Span {
        trace_id: id_of("trace", whole.session.as_str(), 16),
        span_id: id_of("span", whole.id.as_str(), 8),
        name,
        kind: CLIENT,
        start_time_unix_nano: at.to_string(),
        end_time_unix_nano: at.to_string(),
        attributes,
    })
}

/// The strings of a source, each named by its place in it.
fn flat(key: &str, value: &Value, texts: &mut Vec<(String, String)>) {
    match value {
        Value::String(value) => texts.push((key.to_string(), value.clone())),
        Value::Object(fields) => {
            for (field, value) in fields {
                flat(&format!("{key}.{field}"), value, texts);
            }
        }
        _ => {}
    }
}

/// What gave each tag: who, when, how sure, and all of what it rests on.
fn tags_from(marks: &Marks) -> [Attribute<'static>; 5] {
    let (mut tags, mut writers, mut times) = (Vec::new(), Vec::new(), Vec::new());
    let (mut strengths, mut sources) = (Vec::new(), Vec::new());
    for (tag, from) in &marks.tags {
        for one in from {
            tags.push(tag.to_string());
            writers.push(one.by.to_string());
            times.push(one.at.map(time_text).unwrap_or_default());
            strengths.push(one.strength.word().to_string());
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

fn usage(tokens: &Tokens) -> Option<Vec<Attribute<'static>>> {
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
