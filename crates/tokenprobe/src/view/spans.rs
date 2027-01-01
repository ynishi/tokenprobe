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
//! - The ids are digests of the session and of the call, so the same ledger gives the same lines. A
//!   span has to have both. Where the session is not handed over, the call stands in its place: the
//!   spans of one session are then not told by a common id. That of the span is made of the call
//!   whatever is handed over.
//! - Each attribute says of which fields of the rows its value is, and is written only where all of
//!   them are handed over. `tokenprobe.left_out` on the scope names the fields that are not.
//! - A span has to have a time, so there are none where that of the call is not handed over.
//! - Neither how long a call took nor when a tool call was made is known: a span starts and ends at
//!   the time of its call, and a tool call is none.

use crate::adapters::claude_code::time::time_text;
use crate::adapters::{client_name, provider_of};
use serde::Serialize;
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use tokenprobe_core::domain::call::{Paths, Run, Tokens};
use tokenprobe_core::domain::price::Absent;
use tokenprobe_core::domain::route::Served;
use tokenprobe_core::domain::row::{CallRow, Placed, Source};
use tokenprobe_core::domain::tag::Tag;
use uuid::Uuid;

use super::form;
use super::handed::{Field, Handed};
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

/// The time of the calls is not handed over.
#[derive(Debug, thiserror::Error)]
#[error("a span has to have a time, and the settings leave out `at`; no span is written")]
pub struct NoTime;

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
    attributes: Vec<Attribute<'a>>,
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

/// The attributes of a scope or of a span, as far as they are handed over.
struct Attributes<'a> {
    handed: &'a Handed,
    held: Vec<Attribute<'a>>,
}

impl<'a> Attributes<'a> {
    fn of(handed: &'a Handed) -> Attributes<'a> {
        let held = Vec::new();
        Attributes { handed, held }
    }

    /// Adds one whose value is of these fields; with none, of no field.
    fn add(&mut self, of: &[Field], attribute: Attribute<'a>) {
        self.add_each(of, [attribute]);
    }

    fn add_each(&mut self, of: &[Field], attributes: impl IntoIterator<Item = Attribute<'a>>) {
        if self.handed.hands_all(of) {
            self.held.extend(attributes);
        }
    }
}

/// The spans with what is handed over, the time among it.
pub struct Spans {
    handed: Handed,
}

impl Spans {
    pub fn of(handed: Handed) -> Result<Spans, NoTime> {
        if handed.hands(Field::At) {
            Ok(Spans { handed })
        } else {
            Err(NoTime)
        }
    }

    /// The line of a call; none for one that has no time.
    pub fn line(&self, row: &CallRow) -> Result<Option<Value>, TooMany> {
        let handed = &self.handed;
        let at = row.whole.at.and_then(|at| u64::try_from(at.nanos()).ok());
        let Some(at) = at else { return Ok(None) };
        let from = match &row.marks.placed {
            Placed::Given { source: from, .. } => {
                let mut texts = Vec::new();
                flat("tokenprobe.account.from", &source(from, handed), &mut texts);
                texts
            }
            Placed::Unlabelled(_) => Vec::new(),
        };
        let resource = Resource {
            attributes: [text("service.name", "tokenprobe")],
        };
        let scope_spans = [ScopeSpans {
            scope: scope(handed),
            spans: [span(row, at, &from, handed)?],
        }];
        let resource_spans = [ResourceSpans {
            resource,
            scope_spans,
        }];
        Ok(Some(json!(TracesData { resource_spans })))
    }
}

fn scope(handed: &Handed) -> Scope<'_> {
    let mut attributes = Attributes::of(handed);
    attributes.add(&[], text("tokenprobe.semconv.genai", CONVENTIONS));
    attributes.add(
        &[Field::Tokens],
        text(
            "tokenprobe.conversion.gen_ai.usage.input_tokens",
            "input + cache_read + cache_write; the input of the ledger is without cache",
        ),
    );
    attributes.add(
        &[Field::At],
        text(
            "tokenprobe.span.time",
            "start and end are the time the call was made; how long it took is not known",
        ),
    );
    attributes.add(
        &[Field::ReportedCost],
        text(
            "tokenprobe.cost.reported",
            "what the provider reported, in USD; not a bill",
        ),
    );
    let left_out = handed.left_out();
    if !left_out.is_empty() {
        let names = left_out.into_iter().map(str::to_string);
        attributes.add(&[], texts("tokenprobe.left_out", names));
    }
    Scope {
        name: "tokenprobe",
        version: system::VERSION,
        attributes: attributes.held,
    }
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
fn span<'a>(
    row: &CallRow,
    at: u64,
    from: &'a [(String, String)],
    handed: &'a Handed,
) -> Result<Span<'a>, TooMany> {
    let whole = &row.whole;
    let mut attributes = Attributes::of(handed);
    attributes.add(&[], text("gen_ai.operation.name", "chat"));
    // Of each call by itself: none is written where none was received.
    if let Some(provider) = provider_of(whole.client.as_ref()) {
        attributes.add(&[], text("gen_ai.provider.name", provider));
    }
    let client = client_name(whole.client.as_ref().map(|client| &client.name));
    attributes.add(&[Field::Client], text("tokenprobe.client", client));
    attributes.add(
        &[Field::Session],
        text("gen_ai.conversation.id", whole.session.as_str()),
    );
    attributes.add(
        &[Field::Call],
        text("tokenprobe.call.id", whole.id.as_str()),
    );
    // The name of the span has it too.
    let model = whole.model.as_ref().filter(|_| handed.hands(Field::Model));
    if let Some(model) = model {
        attributes.add(
            &[Field::Model],
            text("gen_ai.response.model", model.as_str()),
        );
    }
    match &whole.tokens {
        Some(tokens) if handed.hands(Field::Tokens) => {
            let usage = usage(tokens).ok_or_else(|| TooMany(whole.id.to_string()))?;
            attributes.add_each(&[Field::Tokens], usage);
        }
        // No span fails for what is left out of it.
        Some(_) => {}
        None => attributes.add(
            &[Field::Tokens],
            text("tokenprobe.tokens.absent", "records_differ"),
        ),
    }
    match &whole.run {
        Err(_) => attributes.add(&[Field::Run], text("tokenprobe.run", "untold")),
        Ok(Run::Main) => attributes.add(&[Field::Run], text("tokenprobe.run", "main")),
        Ok(Run::Agent { id, name }) => {
            attributes.add(&[Field::Run], text("tokenprobe.run", "agent"));
            attributes.add(&[Field::Run], text("tokenprobe.run.agent_id", id.as_str()));
            let name = name
                .as_ref()
                .map(|name| text("tokenprobe.run.agent_name", name.as_str()));
            attributes.add_each(&[Field::Run], name);
        }
    }
    match &row.served {
        Served::Prompt { id, .. } => attributes.add(
            &[Field::Serves, Field::Prompt],
            text("tokenprobe.prompt.served", id.as_str()),
        ),
        Served::Stopped { why, .. } => attributes.add(
            &[Field::Serves],
            text("tokenprobe.prompt.absent", stopped(*why)),
        ),
    }
    let purpose = whole
        .purpose
        .as_ref()
        .map(|purpose| text("tokenprobe.purpose", purpose.as_str()));
    attributes.add_each(&[Field::Purpose], purpose);
    attributes.add(
        &[Field::ReportedCost],
        match row.reported() {
            Ok(cost) => text("tokenprobe.cost.reported", cost.as_str()),
            // That no event told of it is of `received` too; without that it is as the rows say it.
            Err(Absent::NoEvent) if attributes.handed.hands(Field::Received) => {
                text("tokenprobe.cost.absent", "no_event")
            }
            Err(why) => text("tokenprobe.cost.absent", absent(why)),
        },
    );
    let received_by = match whole.paths {
        Paths::Both => "both",
        Paths::EventsAlone => "events",
        Paths::RecordsAlone => "records",
    };
    attributes.add(
        &[Field::Received],
        text("tokenprobe.received_by", received_by),
    );
    match &row.marks.placed {
        Placed::Given {
            account,
            path,
            source,
            ..
        } => {
            let id = Uuid::from_u128(account.number()).to_string();
            let path = path.iter().map(|name| name.to_string());
            let strength = source.strength.word();
            let given = [
                text("tokenprobe.account.id", &id),
                texts("tokenprobe.account.path", path),
                text("tokenprobe.account.strength", strength),
            ];
            attributes.add_each(&[Field::Account], given);
            let from = from.iter().map(|(key, value)| text(key, value));
            attributes.add_each(&[Field::Account], from);
        }
        Placed::Unlabelled(why) => attributes.add(
            &[Field::Account],
            text("tokenprobe.account.absent", unlabelled(why)),
        ),
    }
    let tags = form::tags(&row.marks, handed);
    let names = tags.iter().map(|(tag, _)| tag.to_string());
    attributes.add(&[Field::Tags], texts("tokenprobe.tags", names));
    attributes.add_each(&[Field::Tags], tags_from(&tags, handed));
    let groups = row.marks.groups.iter().map(|name| name.to_string());
    attributes.add(&[Field::Groups], texts("tokenprobe.groups", groups));
    let trace_of = if handed.hands(Field::Session) {
        whole.session.as_str()
    } else {
        whole.id.as_str()
    };
    Ok(Span {
        trace_id: id_of("trace", trace_of, 16),
        span_id: id_of("span", whole.id.as_str(), 8),
        name: model.map_or("chat".to_string(), |model| format!("chat {model}")),
        kind: CLIENT,
        start_time_unix_nano: at.to_string(),
        end_time_unix_nano: at.to_string(),
        attributes: attributes.held,
    })
}

/// The strings of a source and what is true or false in it, each named by its place.
fn flat(key: &str, value: &Value, texts: &mut Vec<(String, String)>) {
    match value {
        Value::String(value) => texts.push((key.to_string(), value.clone())),
        Value::Bool(value) => texts.push((key.to_string(), value.to_string())),
        Value::Object(fields) => {
            for (field, value) in fields {
                flat(&format!("{key}.{field}"), value, texts);
            }
        }
        _ => {}
    }
}

/// What gave each tag: who, when, how sure, and all of what it rests on that is handed over.
fn tags_from(given: &[(&Tag, Vec<&Source>)], handed: &Handed) -> [Attribute<'static>; 5] {
    let (mut tags, mut writers, mut times) = (Vec::new(), Vec::new(), Vec::new());
    let (mut strengths, mut sources) = (Vec::new(), Vec::new());
    for (tag, from) in given {
        for one in from {
            tags.push(tag.to_string());
            writers.push(one.by.to_string());
            times.push(one.at.map(time_text).unwrap_or_default());
            strengths.push(one.strength.word().to_string());
            sources.push(source(one, handed).to_string());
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
