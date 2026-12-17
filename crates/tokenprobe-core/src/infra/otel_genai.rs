//! The calls of a ledger as OpenTelemetry GenAI spans: the one place the
//! ledger's counts are translated into the names and the rules of that
//! convention (REQ-39, REQ-5, ADR-52, ADR-53, ADR-54).
//!
//! The form of what is written (every attribute, the conversion, the version
//! of the conventions the lines follow, the time of a span, how the ids are
//! made) is described in the part of the crate doc of `tokenprobe` that is
//! about `export --format otel-genai`, and nowhere else. This is the doc of the
//! code that writes it.
//!
//! ```text
//! Calls + Pricing ──export──> a plan: one entry for each call, in the order of Calls::iter
//!                               │    time there   -> Planned::Span (conversion, ids, attributes)
//!                               │    time absent  -> Planned::WithoutTime
//!                               v
//!                         GenAiExport { plan, resource, scope }
//!                               ├─ without_time() ─> the entries that are WithoutTime, counted
//!                               └─ lines() ─────────> TracesData for each Span, with the scope
//!                                                      (which holds that count) ──serde──> a line
//! ```
//!
//! Invariants:
//!
//! - A call is one span, and a call whose time is absent is not one: it is not
//!   given a time of 0 (REQ-4, ADR-53). The calls left out are counted once, from
//!   the plan the spans are made from, and that count is what the scope of every
//!   line says and what [`GenAiExport::without_time`] returns.
//! - The input the conventions ask for is the ledger's input plus the cache
//!   reads plus the cache writes, added with checked arithmetic (ADR-52). The
//!   ledger's own input is kept in an attribute beside it, and nothing in the
//!   domain folds cache into input (REQ-5): the conversion is made here, at the
//!   edge, and is written on every line.
//! - A cache attribute of the conventions is not written when its count is 0.
//!   When the tokens of a call are absent, no usage attribute is written, and an
//!   attribute of its own says why: an absent value is never written as 0
//!   (REQ-4).
//! - The names of the conventions are the constants listed in
//!   [`GEN_AI_ATTRIBUTES`], and every other name is under [`NAMESPACE`]. The
//!   tests read the lists, so a name is written once.
//! - A line is a function of the calls and the pricing: the ids are digests and
//!   there is no clock and no random source, so the same ledger gives the same
//!   lines (ADR-54).
//! - The names of the kinds the ledger has (a kind of mark, why a value is
//!   absent, a kind of run, why a call is unpriced) are those of
//!   [`wire_names`]; this module names none of them itself.
//! - Nothing is written that the ledger does not hold: no text of the work, no
//!   path of a file, and no path of the ledger or of a price table.
//!
//! # Errors
//!
//! [`OtelError`] says why calls cannot be exported. Nothing has been written
//! when it is returned, because the plan is made whole before any line.
//!
//! - `Tokens`: the input of a call with its cache reads and cache writes is
//!   more than 64 bits hold. Such a count is not real; look at the record it was
//!   read from.
//! - `Cost`: the cost computed for a call does not fit the decimal type. Look
//!   at the prices of the table.
//! - `BeforeEpoch`: the time of a call is before 1970-01-01, which the time of a
//!   span cannot hold. Look at the record it was read from.
//!
//! Each error names the call by its request id, a value the export writes too.

use std::slice;

use serde::Serialize;
use sha2::{Digest, Sha256};

use crate::domain::call::{Call, Calls};
use crate::domain::cost::DecimalError;
use crate::domain::hex::lower_hex;
use crate::domain::measured::Measured;
use crate::domain::observation::{Parent, RunRef};
use crate::domain::price::{CallCost, Pricing, TableCost, TableRef};
use crate::domain::time::Timestamp;
use crate::domain::tokens::{TokenCounts, TokenError};
use crate::infra::rfc3339::date_text;
use crate::infra::wire_names;

/// The version of the OpenTelemetry GenAI conventions the lines follow
/// (semantic-conventions-genai, stability Development). Every scope of an export
/// names it.
pub const SEMCONV_VERSION: &str = "0.1.0";

/// The name of the service: the value of `service.name`, the name of the scope,
/// and the start of the namespace and of the labels of the ids. It is written
/// here and nowhere else.
macro_rules! service {
    () => {
        "tokenprobe"
    };
}

/// The namespace of every name that the conventions do not have.
macro_rules! namespace {
    () => {
        concat!(service!(), ".")
    };
}

/// What every name that the conventions do not have starts with.
pub const NAMESPACE: &str = namespace!();

/// The name of the service in the resource of every line.
pub const SERVICE_NAME: &str = "service.name";

/// The value of `service.name`, and the name of the scope.
const SERVICE: &str = service!();

/// The operation every span is of: the conventions' name for a chat completion.
const OPERATION: &str = "chat";

/// The provider every call of the ledger comes from, as the conventions name it.
const PROVIDER: &str = "anthropic";

/// The kind of a span that is a client's call: `SPAN_KIND_CLIENT` of the trace
/// definition.
const SPAN_KIND_CLIENT: u8 = 3;

/// The text a trace id is made from, before the session id (ADR-54).
const TRACE_LABEL: &str = concat!(service!(), " trace\n");

/// The text a span id is made from, before the request id (ADR-54).
const SPAN_LABEL: &str = concat!(service!(), " span\n");

/// What the scope says the conversion of the input is, on every line (REQ-5).
pub const CONVERSION_TEXT: &str =
    "input + cache_read + cache_write; the ledger's input excludes cache";

/// What the scope says the time of a span is, on every line (ADR-53).
pub const SPAN_TIME_TEXT: &str =
    "start and end are the time the call happened; the duration is not known";

/// Declares attribute names as constants and the list of them, from one list,
/// so that the list cannot differ from the constants.
///
/// `$name_of` says how the text is made a name: a name of the conventions is the
/// text, and every other name is the text under the namespace, which is the one
/// place the namespace is put before a name.
macro_rules! attribute_names {
    ($list:ident, $name_of:ident; $($(#[$meta:meta])* $name:ident = $text:literal),+ $(,)?) => {
        $($(#[$meta])* pub const $name: &str = $name_of!($text);)+

        /// Every name declared with it, in the order of the declaration.
        pub const $list: &[&str] = &[$($name),+];
    };
}

/// A name of the conventions: the text as it is.
macro_rules! convention_name {
    ($text:literal) => {
        $text
    };
}

/// A name of ours: the text under the namespace.
macro_rules! own_name {
    ($text:literal) => {
        concat!(namespace!(), $text)
    };
}

attribute_names! {
    GEN_AI_ATTRIBUTES, convention_name;
    /// The operation of the span.
    OPERATION_NAME = "gen_ai.operation.name",
    /// The provider of the model.
    PROVIDER_NAME = "gen_ai.provider.name",
    /// The model that answered, as the ledger records it.
    RESPONSE_MODEL = "gen_ai.response.model",
    /// The session of the call, as the ledger holds it.
    CONVERSATION_ID = "gen_ai.conversation.id",
    /// The input of the call, with its cache reads and cache writes.
    USAGE_INPUT_TOKENS = "gen_ai.usage.input_tokens",
    /// The output of the call.
    USAGE_OUTPUT_TOKENS = "gen_ai.usage.output_tokens",
    /// The cache reads of the call, when not 0.
    USAGE_CACHE_READ_INPUT_TOKENS = "gen_ai.usage.cache_read.input_tokens",
    /// The cache writes of the call, when not 0.
    USAGE_CACHE_WRITE_INPUT_TOKENS = "gen_ai.usage.cache_write.input_tokens",
}

attribute_names! {
    SPAN_ATTRIBUTES, own_name;
    /// The input of the call as the ledger counts it, without cache.
    INPUT_TOKENS_EXCLUDING_CACHE = "usage.input_tokens_excluding_cache",
    /// Why the tokens of the call are absent.
    TOKENS_ABSENT = "tokens.absent",
    /// The request id of the call.
    REQUEST_ID = "request_id",
    /// The kind of the call's run: `main` or `agent`.
    RUN_KIND = "run.kind",
    /// The id of the agent of the call's run, for an agent.
    RUN_AGENT_ID = "run.agent_id",
    /// The kind of the run that started the agent, for an agent.
    RUN_PARENT_KIND = "run.parent.kind",
    /// The id of the agent that started the agent, when an agent did.
    RUN_PARENT_AGENT_ID = "run.parent.agent_id",
    /// The prompt the call answered.
    PROMPT_ID = "prompt.id",
    /// Why the prompt of the call is absent.
    PROMPT_ABSENT = "prompt.absent",
    /// Which paths observed the call.
    PRESENCE = "presence",
    /// The kinds of mark the call carries.
    MARKS = "marks",
    /// The cache writes that live five minutes.
    CACHE_WRITE_FIVE_MINUTES = "cache_write.five_minutes",
    /// The cache writes that live one hour.
    CACHE_WRITE_ONE_HOUR = "cache_write.one_hour",
    /// Why the split of the cache writes is absent.
    CACHE_WRITE_SPLIT_ABSENT = "cache_write.split_absent",
    /// The cost the provider reported.
    COST_REPORTED_AMOUNT = "cost.reported.amount",
    /// The currency of the cost the provider reported.
    COST_REPORTED_CURRENCY = "cost.reported.currency",
    /// Why the cost the provider reported is absent.
    COST_REPORTED_ABSENT = "cost.reported.absent",
    /// Whether a cost was computed for the call: priced, unpriced, or not
    /// computed.
    COST_COMPUTED_STATE = "cost.computed.state",
    /// The cost computed for the call from a price table, in the currency of
    /// the table.
    COST_COMPUTED_AMOUNT = "cost.computed.amount",
    /// Why the call is unpriced.
    COST_COMPUTED_UNPRICED = "cost.computed.unpriced",
    /// Why the value an unpriced call lacks is absent, for the reasons that rest
    /// on one.
    COST_COMPUTED_UNPRICED_CAUSE = "cost.computed.unpriced_cause",
    /// The version of the price table a result of pricing came from.
    PRICE_TABLE_VERSION = "price_table.version",
    /// The date of that table.
    PRICE_TABLE_DATE = "price_table.date",
    /// The currency of that table.
    PRICE_TABLE_CURRENCY = "price_table.currency",
    /// The SHA-256 of the file of that table.
    PRICE_TABLE_SHA256 = "price_table.sha256",
}

attribute_names! {
    SCOPE_ATTRIBUTES, own_name;
    /// The version of the GenAI conventions the lines follow.
    SCOPE_SEMCONV_GENAI = "semconv.genai",
    /// How the input of the conventions is made from the ledger's.
    SCOPE_CONVERSION_INPUT_TOKENS = "conversion.gen_ai.usage.input_tokens",
    /// What the time of a span is.
    SCOPE_SPAN_TIME = "span.time",
    /// How many calls were not exported as spans, for having no time.
    SCOPE_CALLS_WITHOUT_TIME = "export.calls_without_time",
}

/// Why calls cannot be exported. Each says which call, by its request id, which
/// the export writes as well.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum OtelError {
    /// The input of a call with its cache reads and cache writes does not fit.
    #[error(
        "the tokens of the call {request_id} cannot be converted to the input of the conventions"
    )]
    Tokens {
        /// The request id of the call.
        request_id: String,
        /// Why.
        #[source]
        source: TokenError,
    },
    /// The cost computed for a call does not fit.
    #[error("the cost of the call {request_id} cannot be computed")]
    Cost {
        /// The request id of the call.
        request_id: String,
        /// Why.
        #[source]
        source: DecimalError,
    },
    /// The time of a call is before the Unix epoch.
    #[error(
        "the call {request_id} happened before 1970-01-01, which the time of a span cannot hold"
    )]
    BeforeEpoch {
        /// The request id of the call.
        request_id: String,
    },
}

// ---- the shape of a line (OTLP, JSON) -----------------------------------------

/// One value of an attribute, in the form OTLP's JSON gives it: a 64-bit
/// integer is a decimal string.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
enum AnyValue {
    #[serde(rename = "stringValue")]
    Text(String),
    #[serde(rename = "intValue")]
    Int(String),
    #[serde(rename = "arrayValue")]
    Array(ArrayValue),
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
struct ArrayValue {
    values: Vec<AnyValue>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
struct KeyValue {
    key: &'static str,
    value: AnyValue,
}

fn text(key: &'static str, value: &str) -> KeyValue {
    KeyValue {
        key,
        value: AnyValue::Text(value.to_owned()),
    }
}

fn count(key: &'static str, value: u64) -> KeyValue {
    KeyValue {
        key,
        value: AnyValue::Int(value.to_string()),
    }
}

fn texts(key: &'static str, values: Vec<String>) -> KeyValue {
    KeyValue {
        key,
        value: AnyValue::Array(ArrayValue {
            values: values.into_iter().map(AnyValue::Text).collect(),
        }),
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
struct Resource {
    attributes: Vec<KeyValue>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
struct Scope {
    name: &'static str,
    version: &'static str,
    attributes: Vec<KeyValue>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
struct Span {
    trace_id: String,
    span_id: String,
    name: String,
    kind: u8,
    start_time_unix_nano: String,
    end_time_unix_nano: String,
    attributes: Vec<KeyValue>,
}

/// One line of an export: a `TracesData` of OTLP's JSON, with one resource, one
/// scope and one span. It borrows the export it came from, and is written with
/// serde.
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TracesData<'a> {
    resource_spans: [ResourceSpans<'a>; 1],
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
struct ResourceSpans<'a> {
    resource: &'a Resource,
    scope_spans: [ScopeSpans<'a>; 1],
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
struct ScopeSpans<'a> {
    scope: &'a Scope,
    spans: [&'a Span; 1],
}

// ---- the plan ------------------------------------------------------------------

/// What is made of one call: a span, or a count of a call that is not one.
#[derive(Debug, Clone, PartialEq, Eq)]
enum Planned {
    Span(Span),
    WithoutTime,
}

/// The calls of a ledger as spans, made once: what [`export`] returns.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GenAiExport {
    plan: Vec<Planned>,
    resource: Resource,
    scope: Scope,
    without_time: u64,
}

impl GenAiExport {
    /// How many calls are not spans, for having no time: the number every line's
    /// scope says, counted from the plan.
    pub fn without_time(&self) -> u64 {
        self.without_time
    }

    /// The lines, one for each call that has a time, in the order of the calls.
    pub fn lines(&self) -> Lines<'_> {
        Lines {
            export: self,
            rest: self.plan.iter(),
        }
    }
}

/// The lines of an export, as [`GenAiExport::lines`] returns them.
#[derive(Debug, Clone)]
pub struct Lines<'a> {
    export: &'a GenAiExport,
    rest: slice::Iter<'a, Planned>,
}

impl<'a> Iterator for Lines<'a> {
    type Item = TracesData<'a>;

    fn next(&mut self) -> Option<Self::Item> {
        loop {
            match self.rest.next()? {
                Planned::Span(span) => {
                    return Some(TracesData {
                        resource_spans: [ResourceSpans {
                            resource: &self.export.resource,
                            scope_spans: [ScopeSpans {
                                scope: &self.export.scope,
                                spans: [span],
                            }],
                        }],
                    });
                }
                Planned::WithoutTime => {}
            }
        }
    }
}

/// Makes the plan for the calls of a range, priced as `pricing` says.
///
/// A call that has no time is not priced: it is not a span, and pricing would
/// return that it has no time before it computed anything.
pub fn export(calls: &Calls, pricing: &Pricing<'_>) -> Result<GenAiExport, OtelError> {
    let mut plan = Vec::new();
    for call in calls.iter() {
        plan.push(match call.occurred_at() {
            Measured::Present(at) => {
                let cost = pricing.price(call).map_err(|source| OtelError::Cost {
                    request_id: call.request_id().as_str().to_owned(),
                    source,
                })?;
                Planned::Span(span_of(call, *at, &cost)?)
            }
            Measured::Absent(_) => Planned::WithoutTime,
        });
    }
    let without_time = u64::try_from(
        plan.iter()
            .filter(|planned| matches!(planned, Planned::WithoutTime))
            .count(),
    )
    .unwrap_or(u64::MAX);
    Ok(GenAiExport {
        plan,
        resource: Resource {
            attributes: vec![text(SERVICE_NAME, SERVICE)],
        },
        scope: Scope {
            name: SERVICE,
            version: env!("CARGO_PKG_VERSION"),
            attributes: vec![
                text(SCOPE_SEMCONV_GENAI, SEMCONV_VERSION),
                text(SCOPE_CONVERSION_INPUT_TOKENS, CONVERSION_TEXT),
                text(SCOPE_SPAN_TIME, SPAN_TIME_TEXT),
                count(SCOPE_CALLS_WITHOUT_TIME, without_time),
            ],
        },
        without_time,
    })
}

// ---- one span --------------------------------------------------------------------

fn span_of(call: &Call, at: Timestamp, cost: &CallCost<'_>) -> Result<Span, OtelError> {
    let nanos = u64::try_from(at.as_unix_nanos())
        .map_err(|_| OtelError::BeforeEpoch {
            request_id: call.request_id().as_str().to_owned(),
        })?
        .to_string();
    let model = call.model().as_str();
    let session = call.session().as_str();
    let mut attributes = vec![
        text(OPERATION_NAME, OPERATION),
        text(PROVIDER_NAME, PROVIDER),
        text(RESPONSE_MODEL, model),
        text(CONVERSATION_ID, session),
    ];
    usage_attributes(&mut attributes, call)?;
    about_the_call(&mut attributes, call);
    cache_write_attributes(&mut attributes, call);
    cost_attributes(&mut attributes, call, cost);
    Ok(Span {
        trace_id: lower_hex(&trace_id(session)),
        span_id: lower_hex(&span_id(call.request_id().as_str())),
        name: format!("{OPERATION} {model}"),
        kind: SPAN_KIND_CLIENT,
        start_time_unix_nano: nanos.clone(),
        end_time_unix_nano: nanos,
        attributes,
    })
}

/// The tokens of the call under the names of the conventions, with the input
/// converted (ADR-52), or why they are absent.
fn usage_attributes(attributes: &mut Vec<KeyValue>, call: &Call) -> Result<(), OtelError> {
    match call.tokens() {
        Measured::Present(tokens) => {
            let input = input_with_cache(tokens).map_err(|source| OtelError::Tokens {
                request_id: call.request_id().as_str().to_owned(),
                source,
            })?;
            attributes.push(count(USAGE_INPUT_TOKENS, input));
            attributes.push(count(USAGE_OUTPUT_TOKENS, tokens.output()));
            if tokens.cache_read() != 0 {
                attributes.push(count(USAGE_CACHE_READ_INPUT_TOKENS, tokens.cache_read()));
            }
            if tokens.cache_write() != 0 {
                attributes.push(count(USAGE_CACHE_WRITE_INPUT_TOKENS, tokens.cache_write()));
            }
            attributes.push(count(INPUT_TOKENS_EXCLUDING_CACHE, tokens.input()));
        }
        Measured::Absent(reason) => {
            attributes.push(text(TOKENS_ABSENT, wire_names::absent(*reason)));
        }
    }
    Ok(())
}

/// The input the conventions ask for: the ledger's input, the cache reads and
/// the cache writes, added with checked arithmetic.
fn input_with_cache(tokens: &TokenCounts) -> Result<u64, TokenError> {
    tokens
        .input()
        .checked_add(tokens.cache_read())
        .and_then(|sum| sum.checked_add(tokens.cache_write()))
        .ok_or(TokenError::Overflow)
}

/// What the call is, beside the names of the conventions: its request id, its
/// run and its parent, its prompt, which paths observed it and its marks.
fn about_the_call(attributes: &mut Vec<KeyValue>, call: &Call) {
    attributes.push(text(REQUEST_ID, call.request_id().as_str()));
    attributes.push(text(RUN_KIND, wire_names::run_kind(call.run())));
    if let RunRef::Agent { id, parent } = call.run() {
        attributes.push(text(RUN_AGENT_ID, id.as_str()));
        attributes.push(text(RUN_PARENT_KIND, wire_names::parent_kind(parent)));
        if let Parent::Agent(parent_id) = parent {
            attributes.push(text(RUN_PARENT_AGENT_ID, parent_id.as_str()));
        }
    }
    match call.prompt() {
        Measured::Present(prompt) => attributes.push(text(PROMPT_ID, prompt.as_str())),
        Measured::Absent(reason) => {
            attributes.push(text(PROMPT_ABSENT, wire_names::absent(*reason)));
        }
    }
    attributes.push(text(PRESENCE, wire_names::presence(call.observed_by())));
    attributes.push(texts(
        MARKS,
        call.findings()
            .iter()
            .map(|finding| wire_names::finding(finding.kind()).to_owned())
            .collect(),
    ));
}

/// The split of the cache writes by lifetime, or why it is absent.
fn cache_write_attributes(attributes: &mut Vec<KeyValue>, call: &Call) {
    match call.cache_write_split() {
        Measured::Present(split) => {
            attributes.push(count(CACHE_WRITE_FIVE_MINUTES, split.five_minutes()));
            attributes.push(count(CACHE_WRITE_ONE_HOUR, split.one_hour()));
        }
        Measured::Absent(reason) => {
            attributes.push(text(CACHE_WRITE_SPLIT_ABSENT, wire_names::absent(*reason)));
        }
    }
}

/// The cost the provider reported and what the table made of the call, each
/// with the table it came from (ADR-47). An amount is a decimal string, never
/// rounded (ADR-49).
fn cost_attributes(attributes: &mut Vec<KeyValue>, call: &Call, cost: &CallCost<'_>) {
    match call.reported_cost() {
        Measured::Present(reported) => {
            attributes.push(text(COST_REPORTED_AMOUNT, &reported.amount().to_string()));
            attributes.push(text(
                COST_REPORTED_CURRENCY,
                wire_names::currency(reported.currency()),
            ));
        }
        Measured::Absent(reason) => {
            attributes.push(text(COST_REPORTED_ABSENT, wire_names::absent(*reason)));
        }
    }
    attributes.push(text(COST_COMPUTED_STATE, wire_names::call_cost_state(cost)));
    let table: Option<&TableRef> = match cost {
        CallCost::NotComputed => None,
        CallCost::Table(TableCost::Priced(priced)) => {
            attributes.push(text(COST_COMPUTED_AMOUNT, &priced.amount().to_string()));
            Some(priced.table())
        }
        CallCost::Table(TableCost::Unpriced(unpriced)) => {
            attributes.push(text(
                COST_COMPUTED_UNPRICED,
                wire_names::unpriced(unpriced.reason().kind()),
            ));
            if let Some(cause) = unpriced.reason().absent_reason() {
                attributes.push(text(
                    COST_COMPUTED_UNPRICED_CAUSE,
                    wire_names::absent(cause),
                ));
            }
            Some(unpriced.table())
        }
    };
    // The whole reference of the table, whenever there is one (ADR-47): the
    // currency of a computed cost is the table's.
    if let Some(table) = table {
        attributes.push(text(PRICE_TABLE_VERSION, table.version().as_str()));
        attributes.push(text(PRICE_TABLE_DATE, &date_text(table.date())));
        attributes.push(text(
            PRICE_TABLE_CURRENCY,
            wire_names::currency(table.currency()),
        ));
        attributes.push(text(PRICE_TABLE_SHA256, &table.digest().to_hex()));
    }
}

// ---- ids -------------------------------------------------------------------------

/// The SHA-256 of `label` and `source`.
fn digest_of(label: &str, source: &str) -> [u8; 32] {
    let mut hasher = Sha256::new();
    hasher.update(label.as_bytes());
    hasher.update(source.as_bytes());
    hasher.finalize().into()
}

/// The trace id of the session: the first 16 bytes of the digest (ADR-54).
fn trace_id(session: &str) -> [u8; 16] {
    let [
        b0,
        b1,
        b2,
        b3,
        b4,
        b5,
        b6,
        b7,
        b8,
        b9,
        b10,
        b11,
        b12,
        b13,
        b14,
        b15,
        ..,
    ] = digest_of(TRACE_LABEL, session);
    non_zero([
        b0, b1, b2, b3, b4, b5, b6, b7, b8, b9, b10, b11, b12, b13, b14, b15,
    ])
}

/// The span id of the call: the first 8 bytes of the digest (ADR-54).
fn span_id(request: &str) -> [u8; 8] {
    let [b0, b1, b2, b3, b4, b5, b6, b7, ..] = digest_of(SPAN_LABEL, request);
    non_zero([b0, b1, b2, b3, b4, b5, b6, b7])
}

/// The id, or the id with its last byte set to 1 when every byte is 0, which
/// OTLP does not accept as an id.
fn non_zero<const N: usize>(mut id: [u8; N]) -> [u8; N] {
    if id.iter().all(|byte| *byte == 0)
        && let Some(last) = id.last_mut()
    {
        *last = 1;
    }
    id
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeSet;

    use serde_json::{Value, json};

    use super::*;
    use crate::domain::call::Received;
    use crate::domain::cost::{Currency, Decimal};
    use crate::domain::ids::ModelId;
    use crate::domain::kind::EventKind;
    use crate::domain::measured::AbsentReason;
    use crate::domain::observation::fixtures::{FactSpec, agent};
    use crate::domain::price::{
        ModelPrices, Period, PriceEntry, PriceTable, TableDate, TableDigest, TableVersion,
    };

    fn calls_of(specs: &[FactSpec]) -> Calls {
        Calls::from_evidence(
            specs
                .iter()
                .zip(1u128..)
                .map(|(spec, n)| not_stated(spec.observation(n))),
            Vec::new(),
        )
        .expect("no duplicate key")
    }

    /// An observation as received, its event not stating a kind.
    fn not_stated(observation: crate::domain::observation::Observation) -> Received {
        Received::new(observation, |_| EventKind::NotStated)
    }

    fn decimal(text: &str) -> Decimal {
        text.parse().expect("valid decimal")
    }

    /// A table that prices `example-model-small` from the epoch on, with prices
    /// per token that make a cost easy to work out by hand.
    fn table() -> PriceTable {
        PriceTable::new(
            TableRef::new(
                TableVersion::try_from("example-v").expect("valid version"),
                TableDate::new(0).expect("in range"),
                Currency::Usd,
                TableDigest::from_sha256(&[0; 32]),
            ),
            vec![PriceEntry::new(
                ModelId::try_from("example-model-small").expect("valid model id"),
                Period::new(Timestamp::from_unix_nanos(0), None).expect("a period"),
                ModelPrices::new(
                    decimal("0.000001"),
                    decimal("0.000004"),
                    decimal("0.0000001"),
                    decimal("0.00000125"),
                    decimal("0.000002"),
                )
                .expect("prices within the scale limit"),
            )],
        )
        .expect("a table")
    }

    /// The lines of an export as JSON values.
    fn lines_of(export: &GenAiExport) -> Vec<Value> {
        export
            .lines()
            .map(|line| serde_json::to_value(&line).expect("serializes"))
            .collect()
    }

    fn span(line: &Value) -> &Value {
        &line["resourceSpans"][0]["scopeSpans"][0]["spans"][0]
    }

    fn scope(line: &Value) -> &Value {
        &line["resourceSpans"][0]["scopeSpans"][0]["scope"]
    }

    /// The value of the attribute `key` of a span or of a scope, when it has one.
    fn attribute<'a>(owner: &'a Value, key: &str) -> Option<&'a Value> {
        owner["attributes"]
            .as_array()?
            .iter()
            .find(|entry| entry["key"] == key)
            .map(|entry| &entry["value"])
    }

    fn string(value: &str) -> Value {
        json!({ "stringValue": value })
    }

    fn integer(value: &str) -> Value {
        json!({ "intValue": value })
    }

    fn one_span(spec: FactSpec, pricing: &Pricing<'_>) -> Value {
        let export = export(&calls_of(&[spec]), pricing).expect("exports");
        let mut lines = lines_of(&export);
        assert_eq!(lines.len(), 1);
        lines.remove(0)
    }

    fn keys(owner: &Value) -> Vec<&str> {
        owner["attributes"]
            .as_array()
            .expect("attributes")
            .iter()
            .map(|entry| entry["key"].as_str().expect("a key"))
            .collect()
    }

    fn hex_of_digest(text: &str, bytes: usize) -> String {
        let digest: [u8; 32] = Sha256::digest(text.as_bytes()).into();
        lower_hex(&digest[..bytes])
    }

    // ---- the names ----------------------------------------------------------

    #[test]
    fn the_names_of_the_conventions_and_of_the_namespace_are_each_written_once() {
        for name in GEN_AI_ATTRIBUTES {
            assert!(name.starts_with("gen_ai."), "{name}");
        }
        for name in SPAN_ATTRIBUTES.iter().chain(SCOPE_ATTRIBUTES) {
            assert!(name.starts_with(NAMESPACE), "{name}");
        }
        let all: Vec<&&str> = GEN_AI_ATTRIBUTES
            .iter()
            .chain(SPAN_ATTRIBUTES)
            .chain(SCOPE_ATTRIBUTES)
            .collect();
        assert_eq!(all.iter().collect::<BTreeSet<_>>().len(), all.len());
        // The name of the service is neither.
        assert!(!all.contains(&&SERVICE_NAME));
    }

    #[test]
    fn every_attribute_a_span_or_a_scope_has_is_a_listed_name_or_in_the_namespace() {
        let specs = [
            FactSpec::event("r1")
                .model("example-model-small")
                .cost("0.5"),
            FactSpec::event("r2")
                .model("example-model-other")
                .no_split(),
            FactSpec::transcript("m1", "r3")
                .tokens(1, 2, 3, 4)
                .split(2, 2),
            FactSpec::transcript("m2", "r3")
                .tokens(9, 2, 3, 4)
                .split(2, 2),
            FactSpec::event("r4").no_prompt().tokens(10, 5, 3, 5),
        ];
        let table = table();
        let export = export(&calls_of(&specs), &Pricing::Table(&table)).expect("exports");
        let lines = lines_of(&export);
        assert_eq!(lines.len(), 4);
        for line in &lines {
            for key in keys(span(line)) {
                assert!(
                    GEN_AI_ATTRIBUTES.contains(&key) || key.starts_with(NAMESPACE),
                    "{key}"
                );
            }
            for key in keys(scope(line)) {
                assert!(key.starts_with(NAMESPACE), "{key}");
            }
            let resource = &line["resourceSpans"][0]["resource"];
            assert_eq!(keys(resource), [SERVICE_NAME]);
        }
    }

    // ---- the conversion (REQ-5) ------------------------------------------------

    #[test]
    fn the_input_of_the_conventions_includes_the_cache_and_the_ledgers_input_is_kept() {
        let line = one_span(
            FactSpec::event("r1").tokens(10, 20, 300, 40).split(40, 0),
            &Pricing::NoTable,
        );
        let span = span(&line);
        assert_eq!(
            attribute(span, USAGE_INPUT_TOKENS),
            Some(&integer("350")),
            "10 + 300 + 40"
        );
        assert_eq!(attribute(span, USAGE_OUTPUT_TOKENS), Some(&integer("20")));
        assert_eq!(
            attribute(span, USAGE_CACHE_READ_INPUT_TOKENS),
            Some(&integer("300"))
        );
        assert_eq!(
            attribute(span, USAGE_CACHE_WRITE_INPUT_TOKENS),
            Some(&integer("40"))
        );
        assert_eq!(
            attribute(span, INPUT_TOKENS_EXCLUDING_CACHE),
            Some(&integer("10"))
        );
    }

    #[test]
    fn the_scope_of_every_line_writes_the_conversion_the_version_and_how_the_time_is_made() {
        let export = export(
            &calls_of(&[FactSpec::event("r1"), FactSpec::event("r2")]),
            &Pricing::NoTable,
        )
        .expect("exports");
        let lines = lines_of(&export);
        assert_eq!(lines.len(), 2);
        for line in &lines {
            let scope = scope(line);
            assert_eq!(scope["name"], "tokenprobe");
            assert_eq!(scope["version"], env!("CARGO_PKG_VERSION"));
            assert_eq!(
                attribute(scope, SCOPE_SEMCONV_GENAI),
                Some(&string(SEMCONV_VERSION))
            );
            assert_eq!(
                attribute(scope, SCOPE_CONVERSION_INPUT_TOKENS),
                Some(&string(CONVERSION_TEXT))
            );
            assert_eq!(
                attribute(scope, SCOPE_SPAN_TIME),
                Some(&string(SPAN_TIME_TEXT))
            );
            assert_eq!(
                attribute(scope, SCOPE_CALLS_WITHOUT_TIME),
                Some(&integer("0"))
            );
        }
        assert_eq!(SEMCONV_VERSION, "0.1.0");
    }

    #[test]
    fn a_cache_count_of_0_is_not_written_and_one_that_is_not_0_is() {
        let none = one_span(
            FactSpec::event("r1").tokens(10, 20, 0, 0).split(0, 0),
            &Pricing::NoTable,
        );
        assert_eq!(
            attribute(span(&none), USAGE_INPUT_TOKENS),
            Some(&integer("10"))
        );
        assert_eq!(attribute(span(&none), USAGE_CACHE_READ_INPUT_TOKENS), None);
        assert_eq!(attribute(span(&none), USAGE_CACHE_WRITE_INPUT_TOKENS), None);

        let reads = one_span(
            FactSpec::event("r1").tokens(10, 20, 7, 0).split(0, 0),
            &Pricing::NoTable,
        );
        assert_eq!(
            attribute(span(&reads), USAGE_CACHE_READ_INPUT_TOKENS),
            Some(&integer("7"))
        );
        assert_eq!(
            attribute(span(&reads), USAGE_CACHE_WRITE_INPUT_TOKENS),
            None
        );
        assert_eq!(
            attribute(span(&reads), USAGE_INPUT_TOKENS),
            Some(&integer("17"))
        );
        // The 0 is a value and is kept where the ledger's input is.
        assert_eq!(
            attribute(span(&none), INPUT_TOKENS_EXCLUDING_CACHE),
            Some(&integer("10"))
        );
    }

    #[test]
    fn tokens_that_are_absent_have_no_usage_attribute_and_say_why() {
        // Two records of one request that differ, and no event: the tokens are
        // absent, with that reason.
        let line = one_span(
            FactSpec::transcript("m1", "r1")
                .tokens(1, 2, 3, 4)
                .split(2, 2),
            &Pricing::NoTable,
        );
        assert!(attribute(span(&line), USAGE_INPUT_TOKENS).is_some());

        let export = export(
            &calls_of(&[
                FactSpec::transcript("m1", "r1")
                    .tokens(1, 2, 3, 4)
                    .split(2, 2),
                FactSpec::transcript("m2", "r1")
                    .tokens(9, 2, 3, 4)
                    .split(2, 2),
            ]),
            &Pricing::NoTable,
        )
        .expect("exports");
        let lines = lines_of(&export);
        assert_eq!(lines.len(), 1);
        let span = span(&lines[0]);
        for name in [
            USAGE_INPUT_TOKENS,
            USAGE_OUTPUT_TOKENS,
            USAGE_CACHE_READ_INPUT_TOKENS,
            USAGE_CACHE_WRITE_INPUT_TOKENS,
            INPUT_TOKENS_EXCLUDING_CACHE,
        ] {
            assert_eq!(attribute(span, name), None, "{name}");
        }
        assert_eq!(
            attribute(span, TOKENS_ABSENT),
            Some(&string("ambiguous_transcript"))
        );
        assert_eq!(
            attribute(span, MARKS),
            Some(&json!({"arrayValue": {"values": [
                {"stringValue": "several_transcript_observations"}
            ]}}))
        );
    }

    #[test]
    fn a_sum_that_does_not_fit_is_an_error_and_nothing_is_made() {
        let calls = calls_of(&[FactSpec::event("r1").tokens(u64::MAX, 0, 1, 0).split(0, 0)]);
        assert_eq!(
            export(&calls, &Pricing::NoTable),
            Err(OtelError::Tokens {
                request_id: "r1".to_owned(),
                source: TokenError::Overflow
            })
        );
        // The count that fills 64 bits exactly still fits.
        let calls = calls_of(&[FactSpec::event("r1")
            .tokens(u64::MAX - 1, 0, 1, 0)
            .split(0, 0)]);
        assert!(export(&calls, &Pricing::NoTable).is_ok());
    }

    // ---- the time (ADR-53) -----------------------------------------------------

    #[test]
    fn a_span_starts_and_ends_at_the_time_of_the_call() {
        let line = one_span(
            FactSpec::event("r1").at(1_796_184_001_000_000_000),
            &Pricing::NoTable,
        );
        let span = span(&line);
        assert_eq!(span["startTimeUnixNano"], "1796184001000000000");
        assert_eq!(span["endTimeUnixNano"], "1796184001000000000");
    }

    #[test]
    fn calls_with_no_time_are_not_spans_and_are_counted_from_the_plan_the_lines_come_from() {
        let no_time = |request: &str| {
            let mut spec = FactSpec::event(request);
            spec.occurred_at = Measured::Absent(AbsentReason::NotCarried);
            spec
        };
        let specs = [
            FactSpec::event("r1"),
            no_time("r2"),
            FactSpec::event("r3"),
            no_time("r4"),
            FactSpec::event("r5"),
        ];
        let export = export(&calls_of(&specs), &Pricing::NoTable).expect("exports");
        assert_eq!(export.without_time(), 2);
        let lines = lines_of(&export);
        assert_eq!(lines.len(), 3);
        let requests: Vec<&Value> = lines
            .iter()
            .map(|line| attribute(span(line), REQUEST_ID).expect("a request id"))
            .collect();
        assert_eq!(requests, [&string("r1"), &string("r3"), &string("r5")]);
        // The count in the scope of each line is the one the export gives.
        for line in &lines {
            assert_eq!(
                attribute(scope(line), SCOPE_CALLS_WITHOUT_TIME),
                Some(&integer("2"))
            );
        }
    }

    #[test]
    fn a_time_before_the_epoch_cannot_be_the_time_of_a_span() {
        let calls = calls_of(&[FactSpec::event("r1").at(-1)]);
        assert_eq!(
            export(&calls, &Pricing::NoTable),
            Err(OtelError::BeforeEpoch {
                request_id: "r1".to_owned()
            })
        );
    }

    #[test]
    fn no_calls_are_no_lines_and_none_left_out() {
        let export = export(&calls_of(&[]), &Pricing::NoTable).expect("exports");
        assert_eq!(export.lines().count(), 0);
        assert_eq!(export.without_time(), 0);
    }

    // ---- the ids (ADR-54) --------------------------------------------------------

    #[test]
    fn a_trace_id_is_made_from_the_session_and_a_span_id_from_the_request() {
        let specs = [
            FactSpec::event("r1").session("s1"),
            FactSpec::event("r2").session("s1"),
            FactSpec::event("r3").session("s2"),
        ];
        let export = export(&calls_of(&specs), &Pricing::NoTable).expect("exports");
        let lines = lines_of(&export);
        assert_eq!(lines.len(), 3);
        let trace = |index: usize| span(&lines[index])["traceId"].as_str().expect("a text");
        let id = |index: usize| span(&lines[index])["spanId"].as_str().expect("a text");

        assert_eq!(trace(0), hex_of_digest("tokenprobe trace\ns1", 16));
        assert_eq!(trace(2), hex_of_digest("tokenprobe trace\ns2", 16));
        assert_eq!(trace(0), trace(1), "one session is one trace");
        assert_ne!(trace(0), trace(2));
        assert_eq!(trace(0).len(), 32);

        assert_eq!(id(0), hex_of_digest("tokenprobe span\nr1", 8));
        assert_eq!(id(1), hex_of_digest("tokenprobe span\nr2", 8));
        assert_eq!(id(2), hex_of_digest("tokenprobe span\nr3", 8));
        assert_eq!(id(0).len(), 16);
        let ids: BTreeSet<&str> = (0..3).map(id).collect();
        assert_eq!(ids.len(), 3, "each call has a span id of its own");
    }

    #[test]
    fn the_same_calls_give_the_same_lines() {
        let specs = [
            FactSpec::event("r1").session("s1"),
            FactSpec::event("r2").session("s2"),
        ];
        let first = lines_of(&export(&calls_of(&specs), &Pricing::NoTable).expect("exports"));
        let second = lines_of(&export(&calls_of(&specs), &Pricing::NoTable).expect("exports"));
        assert_eq!(first, second);
    }

    #[test]
    fn an_id_of_all_zero_bytes_has_its_last_byte_set_to_1() {
        assert_eq!(
            non_zero([0u8; 16]),
            [0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 1]
        );
        assert_eq!(non_zero([0u8; 8]), [0, 0, 0, 0, 0, 0, 0, 1]);
        // An id that has a byte that is not 0 is left as it is, a last byte of 0
        // included.
        let mut id = [0u8; 8];
        id[0] = 5;
        assert_eq!(non_zero(id), id);
        // The id made from a text is never all zero.
        assert!(trace_id("s1").iter().any(|byte| *byte != 0));
        assert!(span_id("r1").iter().any(|byte| *byte != 0));
    }

    // ---- what the call is ---------------------------------------------------------

    #[test]
    fn a_span_is_a_chat_of_the_model_and_a_client_span() {
        let line = one_span(
            FactSpec::event("r1")
                .model("example-model-small")
                .session("s1"),
            &Pricing::NoTable,
        );
        let span = span(&line);
        assert_eq!(span["name"], "chat example-model-small");
        assert_eq!(span["kind"], 3);
        assert_eq!(attribute(span, OPERATION_NAME), Some(&string("chat")));
        assert_eq!(attribute(span, PROVIDER_NAME), Some(&string("anthropic")));
        assert_eq!(
            attribute(span, RESPONSE_MODEL),
            Some(&string("example-model-small"))
        );
        assert_eq!(attribute(span, CONVERSATION_ID), Some(&string("s1")));
        assert_eq!(attribute(span, REQUEST_ID), Some(&string("r1")));
        assert_eq!(
            line["resourceSpans"][0]["resource"]["attributes"],
            json!([{"key": "service.name", "value": {"stringValue": "tokenprobe"}}])
        );
    }

    #[test]
    fn the_run_and_its_parent_are_written_as_kinds_and_ids() {
        let main = one_span(FactSpec::event("r1"), &Pricing::NoTable);
        assert_eq!(attribute(span(&main), RUN_KIND), Some(&string("main")));
        for name in [RUN_AGENT_ID, RUN_PARENT_KIND, RUN_PARENT_AGENT_ID] {
            assert_eq!(attribute(span(&main), name), None, "{name}");
        }

        let child = one_span(
            FactSpec::event("r1").run(RunRef::Agent {
                id: agent("a1"),
                parent: Parent::Main,
            }),
            &Pricing::NoTable,
        );
        assert_eq!(attribute(span(&child), RUN_KIND), Some(&string("agent")));
        assert_eq!(attribute(span(&child), RUN_AGENT_ID), Some(&string("a1")));
        assert_eq!(
            attribute(span(&child), RUN_PARENT_KIND),
            Some(&string("main"))
        );
        assert_eq!(attribute(span(&child), RUN_PARENT_AGENT_ID), None);

        let grandchild = one_span(
            FactSpec::event("r1").run(RunRef::Agent {
                id: agent("a2"),
                parent: Parent::Agent(agent("a1")),
            }),
            &Pricing::NoTable,
        );
        assert_eq!(
            attribute(span(&grandchild), RUN_AGENT_ID),
            Some(&string("a2"))
        );
        assert_eq!(
            attribute(span(&grandchild), RUN_PARENT_KIND),
            Some(&string("agent"))
        );
        assert_eq!(
            attribute(span(&grandchild), RUN_PARENT_AGENT_ID),
            Some(&string("a1"))
        );
    }

    #[test]
    fn an_agent_named_main_is_an_agent_and_not_the_main_run() {
        let line = one_span(
            FactSpec::event("r1").run(RunRef::Agent {
                id: agent("main"),
                parent: Parent::Agent(agent("main")),
            }),
            &Pricing::NoTable,
        );
        assert_eq!(attribute(span(&line), RUN_KIND), Some(&string("agent")));
        assert_eq!(attribute(span(&line), RUN_AGENT_ID), Some(&string("main")));
        assert_eq!(
            attribute(span(&line), RUN_PARENT_KIND),
            Some(&string("agent"))
        );
        assert_eq!(
            attribute(span(&line), RUN_PARENT_AGENT_ID),
            Some(&string("main"))
        );
    }

    #[test]
    fn the_prompt_the_split_and_the_marks_are_written_or_their_absence_is() {
        let with = one_span(
            FactSpec::event("r1")
                .prompt("p1")
                .tokens(10, 5, 3, 2)
                .split(1, 1),
            &Pricing::NoTable,
        );
        assert_eq!(attribute(span(&with), PROMPT_ID), Some(&string("p1")));
        assert_eq!(attribute(span(&with), PROMPT_ABSENT), None);
        assert_eq!(
            attribute(span(&with), PRESENCE),
            Some(&string("event_only"))
        );
        assert_eq!(
            attribute(span(&with), CACHE_WRITE_FIVE_MINUTES),
            Some(&integer("1"))
        );
        assert_eq!(
            attribute(span(&with), CACHE_WRITE_ONE_HOUR),
            Some(&integer("1"))
        );
        assert_eq!(
            attribute(span(&with), MARKS),
            Some(&json!({"arrayValue": {"values": []}}))
        );

        // No prompt and no split, and a split that does not add up to the cache
        // writes of the call, which is a mark.
        let without = one_span(
            FactSpec::event("r1")
                .no_prompt()
                .tokens(10, 5, 3, 5)
                .no_split(),
            &Pricing::NoTable,
        );
        assert_eq!(attribute(span(&without), PROMPT_ID), None);
        assert_eq!(
            attribute(span(&without), PROMPT_ABSENT),
            Some(&string("not_carried"))
        );
        assert_eq!(attribute(span(&without), CACHE_WRITE_FIVE_MINUTES), None);
        assert_eq!(
            attribute(span(&without), CACHE_WRITE_SPLIT_ABSENT),
            Some(&string("not_carried"))
        );

        let mismatch = one_span(
            FactSpec::event("r1").tokens(10, 5, 3, 5).split(1, 1),
            &Pricing::NoTable,
        );
        assert_eq!(
            attribute(span(&mismatch), MARKS),
            Some(&json!({"arrayValue": {"values": [{"stringValue": "split_mismatch"}]}}))
        );
    }

    #[test]
    fn a_response_copied_into_another_session_is_one_span_with_the_copied_mark() {
        let stored = [
            FactSpec::event("r1").session("sa"),
            FactSpec::transcript("m1", "r1").session("sa"),
        ];
        let apart = [FactSpec::transcript("m1", "r1").session("sb")];
        let calls = Calls::from_evidence(
            stored
                .iter()
                .zip(1u128..)
                .map(|(spec, n)| not_stated(spec.observation(n))),
            apart
                .iter()
                .zip(100u128..)
                .map(|(spec, n)| spec.observation(n)),
        )
        .expect("no duplicate key");
        let export = export(&calls, &Pricing::NoTable).expect("exports");
        let lines = lines_of(&export);
        assert_eq!(lines.len(), 1, "a copy is one call and one span");
        assert_eq!(
            attribute(span(&lines[0]), MARKS),
            Some(&json!({"arrayValue": {"values": [{"stringValue": "copied"}]}}))
        );
    }

    // ---- the cost -------------------------------------------------------------------

    #[test]
    fn a_priced_call_has_its_computed_cost_exactly_and_the_table_it_came_from() {
        let table = table();
        let line = one_span(
            FactSpec::event("r1")
                .model("example-model-small")
                .tokens(10, 20, 300, 40)
                .split(40, 0)
                .cost("0.5"),
            &Pricing::Table(&table),
        );
        let span = span(&line);
        // 10 input at 0.000001, 20 output at 0.000004, 300 cache reads at
        // 0.0000001 and 40 cache writes of five minutes at 0.00000125.
        assert_eq!(
            attribute(span, COST_COMPUTED_AMOUNT),
            Some(&string("0.00017"))
        );
        assert_eq!(
            attribute(span, COST_COMPUTED_STATE),
            Some(&string("priced"))
        );
        assert_eq!(attribute(span, COST_REPORTED_AMOUNT), Some(&string("0.5")));
        assert_eq!(
            attribute(span, COST_REPORTED_CURRENCY),
            Some(&string("usd"))
        );
        assert_eq!(
            attribute(span, PRICE_TABLE_CURRENCY),
            Some(&string("usd")),
            "the currency of the computed cost is the table's"
        );
        assert_eq!(
            attribute(span, PRICE_TABLE_VERSION),
            Some(&string("example-v"))
        );
        assert_eq!(
            attribute(span, PRICE_TABLE_DATE),
            Some(&string("1970-01-01"))
        );
        assert_eq!(
            attribute(span, PRICE_TABLE_SHA256),
            Some(&string(&"0".repeat(64)))
        );
        assert_eq!(attribute(span, COST_COMPUTED_UNPRICED), None);
    }

    #[test]
    fn an_unpriced_call_has_its_reason_and_its_table_and_no_amount() {
        let table = table();
        let line = one_span(
            FactSpec::event("r1").model("example-model-other"),
            &Pricing::Table(&table),
        );
        let unpriced = span(&line);
        assert_eq!(
            attribute(unpriced, COST_COMPUTED_STATE),
            Some(&string("unpriced"))
        );
        assert_eq!(
            attribute(unpriced, COST_COMPUTED_UNPRICED),
            Some(&string("model_not_in_table"))
        );
        assert_eq!(attribute(unpriced, COST_COMPUTED_UNPRICED_CAUSE), None);
        assert_eq!(attribute(unpriced, COST_COMPUTED_AMOUNT), None);
        // The call has no reported cost and no amount, and still has the whole
        // reference of the table, its currency included (ADR-47).
        assert_eq!(attribute(unpriced, COST_REPORTED_CURRENCY), None);
        assert_eq!(
            attribute(unpriced, PRICE_TABLE_VERSION),
            Some(&string("example-v"))
        );
        assert_eq!(
            attribute(unpriced, PRICE_TABLE_DATE),
            Some(&string("1970-01-01"))
        );
        assert_eq!(
            attribute(unpriced, PRICE_TABLE_CURRENCY),
            Some(&string("usd"))
        );
        assert_eq!(
            attribute(unpriced, PRICE_TABLE_SHA256),
            Some(&string(&"0".repeat(64)))
        );

        // A reason that rests on an absent value says why it is absent.
        let no_split = one_span(
            FactSpec::event("r1")
                .model("example-model-small")
                .tokens(10, 5, 3, 2)
                .no_split(),
            &Pricing::Table(&table),
        );
        assert_eq!(
            attribute(span(&no_split), COST_COMPUTED_UNPRICED),
            Some(&string("split_absent"))
        );
        assert_eq!(
            attribute(span(&no_split), COST_COMPUTED_UNPRICED_CAUSE),
            Some(&string("not_carried"))
        );
    }

    #[test]
    fn without_a_table_the_cost_is_not_computed_and_there_is_no_table() {
        let line = one_span(FactSpec::event("r1"), &Pricing::NoTable);
        let span = span(&line);
        assert_eq!(
            attribute(span, COST_COMPUTED_STATE),
            Some(&string("not_computed"))
        );
        for name in [
            COST_COMPUTED_AMOUNT,
            COST_COMPUTED_UNPRICED,
            COST_REPORTED_CURRENCY,
            PRICE_TABLE_VERSION,
            PRICE_TABLE_DATE,
            PRICE_TABLE_CURRENCY,
            PRICE_TABLE_SHA256,
        ] {
            assert_eq!(attribute(span, name), None, "{name}");
        }
        // The cost the provider did not report is absent, and says so.
        assert_eq!(attribute(span, COST_REPORTED_AMOUNT), None);
        assert_eq!(
            attribute(span, COST_REPORTED_ABSENT),
            Some(&string("not_carried"))
        );
    }

    #[test]
    fn a_computed_cost_that_does_not_fit_is_an_error_even_when_other_calls_have_no_time() {
        let big = "9".repeat(38);
        let table = PriceTable::new(
            TableRef::new(
                TableVersion::try_from("example-v").expect("valid version"),
                TableDate::new(0).expect("in range"),
                Currency::Usd,
                TableDigest::from_sha256(&[0; 32]),
            ),
            vec![PriceEntry::new(
                ModelId::try_from("example-model-small").expect("valid model id"),
                Period::new(Timestamp::from_unix_nanos(0), None).expect("a period"),
                ModelPrices::new(
                    decimal(&big),
                    decimal(&big),
                    decimal(&big),
                    decimal(&big),
                    decimal(&big),
                )
                .expect("prices within the scale limit"),
            )],
        )
        .expect("a table");
        let mut no_time = FactSpec::event("r1").model("example-model-small");
        no_time.occurred_at = Measured::Absent(AbsentReason::NotCarried);
        let calls = calls_of(&[no_time, FactSpec::event("r2").model("example-model-small")]);
        assert_eq!(
            export(&calls, &Pricing::Table(&table)),
            Err(OtelError::Cost {
                request_id: "r2".to_owned(),
                source: DecimalError::Overflow
            })
        );
    }
}
