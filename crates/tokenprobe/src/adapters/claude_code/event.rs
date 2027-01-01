//! One request body of the provider's log export, in the OTLP JSON encoding (ADR-4, ADR-5, ADR-42,
//! ADR-170, REQ-37, REQ-59, REQ-67, REQ-72).
//!
//! ```text
//! body bytes
//!   │  not JSON, not an object, no `resourceLogs` array, an entry on the way to the
//!   │  records that is not an object ────────────────────> one unread input (the body)
//!   v
//! resourceLogs[] ─> resource.attributes[] ─> the version the provider reports
//!                └> scopeLogs[] ─> logRecords[]     each kept as its own raw text
//!                                       │
//!                    the kind first, from `event.name`
//!                      │ cannot be told ───────────────────> unread input (the record)
//!                      ├─ another name ────────────────────> nothing else of it is read
//!                      ├─ `tool_result`: `tool_use_id` and `request_id` alone
//!                      │    one missing, no word or twice ─> counted: it ties nothing
//!                      │    else ──────────────────────────> a tool call of that call
//!                      └─ `api_request`
//!                           no `request_id` ───────────────> counted: without an id
//!                           a value that is not valid ─────> unread input (the record)
//!                           else ──────────────────────────> what the event says of the call,
//!                                                            and what its subagent runs under
//! ```
//!
//! The encoding of an attribute is `{"key": text, "value": {"stringValue" | "intValue" |
//! "doubleValue" | "boolValue" | "arrayValue": ...}}`, with exactly one of these in the value. An
//! `intValue` and a `timeUnixNano` are read from a JSON number and from a JSON string of digits.
//!
//! - The cost (REQ-67) is `cost_usd_micros` divided by one million, built as decimal text, so no float
//!   is on the way. Without it, it is `cost_usd` as the text of its number, one with an exponent written
//!   out as the plain decimal it is. With neither it is absent, which is not zero (REQ-4).
//! - The run is told by `agent_id`, and what that subagent runs under by `parent_agent_id`: the session
//!   itself when there is none. A parent with no agent is unread.
//! - A time of zero is one the provider did not know, so it is absent and not the epoch.
//! - The prompt is `prompt.id`: of a subagent it is the one the session was in at the time, and not the
//!   one the call served (ADR-149).
//! - The split of the cache writes is there when both lifetimes are, and unread when only one is.
//!
//! Invariants:
//!
//! - Every record of a body whose envelope can be read is accounted for once: a call, another event,
//!   one without an id, a tool result that ties a tool call or nothing, or an unread input.
//! - A cost, an `agent.name`, a `query_source` that is no word, and a `prompt.id` that cannot be used
//!   are left out and counted: the call is read with its tokens. Anything else that is there and is not
//!   valid, a key that is there twice among it, makes the record unread, and the reason names the key
//!   and quotes no value. So does one of those in `CHECKED`, of which nothing but the type is asked: a
//!   record with one of another type is of a form that is not known.
//! - Of a record the keys of its attributes are read, and the value only of those `Key` names.
//! - Decoding never fails, and reads no clock and no file.
//!
//! To find an unread record, compute the SHA-256 of its bytes, as the provider wrote them inside of the
//! body, and look for that digest. Its reason says which key to look at.

use std::collections::{HashMap, HashSet};

use serde::Deserialize;
use serde::de::IgnoredAny;
use serde_json::value::RawValue;
use tokenprobe_core::app::intake::Told;
use tokenprobe_core::domain::call::{CacheWriteSplit, Path, Run, Source, Statement, Tokens};
use tokenprobe_core::domain::subagent::Parent;
use tokenprobe_core::domain::words::{
    AgentId, AgentKey, CallId, Model, Moment, NotAWord, PromptId, Purpose, ReportedCost, SessionId,
    ToolCallId,
};

use crate::adapters::claude_code::facts::{Telling, Unused, agent_name, count, no_word};
use crate::adapters::claude_code::json::{Member, Obj, opens_an_object};

/// The kind of record that is one call.
const CALL_EVENT: &str = "api_request";
/// The kind of record that is the result of one tool call.
const TOOL_RESULT_EVENT: &str = "tool_result";

/// What a body told.
#[derive(Debug)]
pub struct Decoded {
    /// For the use case that takes it in.
    pub told: Told,
    /// The values that could not be used. What held one is told without it.
    pub unused: Unused,
    /// Records of the kind that carries a call, without what identifies it.
    pub without_id: u64,
    /// Tool results that did not name both a tool call and the call that asked for it.
    pub untied: u64,
}

// ---- the keys that are read ----------------------------------------------

/// Defines the keys from one list, so that one cannot be scanned and have no name.
macro_rules! keys {
    ($($variant:ident => $name:literal),+ $(,)?) => {
        /// The attributes whose values are read.
        #[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
        enum Key {
            $($variant),+
        }

        impl Key {
            const ALL: &'static [Key] = &[$(Key::$variant),+];

            /// The key as the provider writes it.
            fn name(self) -> &'static str {
                match self {
                    $(Key::$variant => $name),+
                }
            }
        }
    };
}

keys! {
    EventName => "event.name",
    RequestId => "request_id",
    ToolUseId => "tool_use_id",
    SessionId => "session.id",
    Model => "model",
    PromptId => "prompt.id",
    AgentId => "agent_id",
    ParentAgentId => "parent_agent_id",
    InputTokens => "input_tokens",
    OutputTokens => "output_tokens",
    CacheReadTokens => "cache_read_tokens",
    CacheCreationTokens => "cache_creation_tokens",
    CacheCreation5mTokens => "cache_creation_5m_tokens",
    CacheCreation1hTokens => "cache_creation_1h_tokens",
    CostUsdMicros => "cost_usd_micros",
    CostUsd => "cost_usd",
    QuerySource => "query_source",
    AgentName => "agent.name",
    Effort => "effort",
    Speed => "speed",
    DurationMs => "duration_ms",
    TtftMs => "ttft_ms",
    EventSequence => "event.sequence",
    ServiceVersion => "service.version",
}

/// The attributes of a call of which the type alone is asked, with the one each has.
const CHECKED: [(Key, Encoding); 5] = [
    (Key::Effort, Encoding::Text),
    (Key::Speed, Encoding::Text),
    (Key::DurationMs, Encoding::Int),
    (Key::TtftMs, Encoding::Int),
    (Key::EventSequence, Encoding::Int),
];

// ---- the envelope -------------------------------------------------------

#[derive(Deserialize, Default)]
#[serde(default, rename_all = "camelCase")]
struct Body {
    resource_logs: Option<Vec<Obj<ResourceLogs>>>,
}

#[derive(Deserialize, Default)]
#[serde(default, rename_all = "camelCase")]
struct ResourceLogs {
    resource: Option<Obj<Resource>>,
    scope_logs: Option<Vec<Obj<ScopeLogs>>>,
}

#[derive(Deserialize, Default)]
#[serde(default)]
struct Resource {
    attributes: Option<Vec<Box<RawValue>>>,
}

#[derive(Deserialize, Default)]
#[serde(default, rename_all = "camelCase")]
struct ScopeLogs {
    log_records: Option<Vec<Box<RawValue>>>,
}

/// What a log record is read for: its time, and its attributes, kept as raw text so that no value is
/// read before its key is known to be wanted.
#[derive(Deserialize, Default)]
#[serde(default, rename_all = "camelCase")]
struct LogRecord {
    time_unix_nano: Option<Box<RawValue>>,
    attributes: Option<Vec<Box<RawValue>>>,
}

/// The key of an attribute, and nothing else of it.
#[derive(Deserialize, Default)]
#[serde(default)]
struct KeyOf {
    key: Member<String>,
}

/// The value of an attribute, whose key is wanted.
#[derive(Deserialize, Default)]
#[serde(default)]
struct Attribute {
    value: Option<Obj<AnyValue>>,
}

/// The encodings of a value, each kept as raw text so that its type is checked by the one that asks
/// for it.
#[derive(Deserialize, Default)]
#[serde(default, rename_all = "camelCase")]
struct AnyValue {
    string_value: Option<Box<RawValue>>,
    int_value: Option<Box<RawValue>>,
    double_value: Option<Box<RawValue>>,
    bool_value: Option<Box<RawValue>>,
    array_value: Option<Box<RawValue>>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Encoding {
    Text,
    Int,
    Double,
    Bool,
    Array,
}

/// A value in exactly one of the encodings.
struct Value {
    encoding: Encoding,
    raw: Box<RawValue>,
}

impl AnyValue {
    /// The value, when exactly one of the encodings is there.
    fn single(self) -> Option<Value> {
        let all = [
            (Encoding::Text, self.string_value),
            (Encoding::Int, self.int_value),
            (Encoding::Double, self.double_value),
            (Encoding::Bool, self.bool_value),
            (Encoding::Array, self.array_value),
        ];
        let mut there = all.into_iter().filter_map(|(encoding, raw)| {
            Some(Value {
                encoding,
                raw: raw?,
            })
        });
        let first = there.next()?;
        there.next().is_none().then_some(first)
    }
}

/// A whole number as the encoding gives it: a JSON number, or a JSON string.
#[derive(Deserialize)]
#[serde(untagged)]
enum IntForm {
    Unsigned(u64),
    Signed(i64),
    Digits(String),
}

/// Why a text is not a whole number that is read.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum IntFault {
    /// It is not a whole number written as a JSON number or as digits.
    NotWhole,
    /// It is digits, and more of them than a count holds.
    TooLarge,
}

/// The whole number `raw` holds, as a JSON number or as a string of digits.
fn integer_of(raw: &str) -> Result<i128, IntFault> {
    let digits = |text: &str| !text.is_empty() && text.bytes().all(|byte| byte.is_ascii_digit());
    match serde_json::from_str::<IntForm>(raw) {
        Ok(IntForm::Unsigned(number)) => Ok(i128::from(number)),
        Ok(IntForm::Signed(number)) => Ok(i128::from(number)),
        Ok(IntForm::Digits(text)) if digits(&text) => text
            .parse::<u64>()
            .map(i128::from)
            .map_err(|_| IntFault::TooLarge),
        Ok(IntForm::Digits(_)) => Err(IntFault::NotWhole),
        // A number of digits alone that was not read is too large, and not another kind of number.
        Err(_) if digits(raw.strip_prefix('-').unwrap_or(raw)) => Err(IntFault::TooLarge),
        Err(_) => Err(IntFault::NotWhole),
    }
}

impl Value {
    fn text(&self) -> Option<String> {
        let text = || serde_json::from_str::<String>(self.raw.get()).ok();
        (self.encoding == Encoding::Text).then(text).flatten()
    }

    fn integer(&self) -> Result<i128, IntFault> {
        if self.encoding == Encoding::Int {
            integer_of(self.raw.get())
        } else {
            Err(IntFault::NotWhole)
        }
    }

    /// The text of a number written as a `doubleValue` (its JSON text) or as an `intValue` (its
    /// digits).
    fn number_text(&self) -> Option<String> {
        match self.encoding {
            Encoding::Double => Some(self.raw.get().to_owned()),
            Encoding::Int => integer_of(self.raw.get())
                .ok()
                .map(|number| number.to_string()),
            Encoding::Text | Encoding::Bool | Encoding::Array => None,
        }
    }
}

// ---- the attributes of one record ----------------------------------------

/// The attributes of a record or a resource: the raw text of those whose values may be read.
struct Scanned {
    wanted: HashMap<Key, Box<RawValue>>,
    repeated: Vec<String>,
    /// Whether an attribute was not an object with a key that is text.
    unscannable: bool,
}

/// Reads the key of each attribute, keeps the raw text of those [`Key`] names, and notes each key met
/// a second time and each attribute that has no key.
fn scan(attributes: Vec<Box<RawValue>>) -> Scanned {
    let mut seen: HashSet<String> = HashSet::new();
    let mut scanned = Scanned {
        wanted: HashMap::new(),
        repeated: Vec::new(),
        unscannable: false,
    };
    for raw in attributes {
        let Ok(Obj(KeyOf {
            key: Member::Is(key),
        })) = serde_json::from_str(raw.get())
        else {
            scanned.unscannable = true;
            continue;
        };
        if !seen.insert(key.clone()) {
            scanned.repeated.push(key);
        } else if let Some(known) = Key::ALL.iter().find(|known| known.name() == key) {
            scanned.wanted.insert(*known, raw);
        }
    }
    scanned
}

impl Scanned {
    fn is_repeated(&self, key: Key) -> bool {
        self.repeated.iter().any(|repeated| repeated == key.name())
    }

    /// The value of the attribute `key`: none when it is not there.
    fn value(&self, key: Key) -> Result<Option<Value>, String> {
        let name = key.name();
        let Some(raw) = self.wanted.get(&key) else {
            return Ok(None);
        };
        let Obj(attribute) = serde_json::from_str::<Obj<Attribute>>(raw.get())
            .map_err(|_| format!("`{name}` cannot be read as an attribute with a value"))?;
        let Obj(any) = attribute
            .value
            .ok_or_else(|| format!("`{name}` has no value"))?;
        let single = any.single().ok_or_else(|| {
            format!("`{name}` does not hold exactly one value of the encodings known")
        })?;
        Ok(Some(single))
    }

    fn text(&self, key: Key) -> Result<Option<String>, String> {
        let text = |value: Value| {
            value
                .text()
                .ok_or_else(|| format!("`{}` is not text", key.name()))
        };
        self.value(key)?.map(text).transpose()
    }

    fn integer(&self, key: Key) -> Result<Option<i128>, String> {
        let number = |value: Value| {
            value.integer().map_err(|fault| match fault {
                IntFault::NotWhole => format!("`{}` is not a whole number", key.name()),
                IntFault::TooLarge => {
                    format!(
                        "`{}` is a whole number that does not fit in 64 bits",
                        key.name()
                    )
                }
            })
        };
        self.value(key)?.map(number).transpose()
    }

    fn count(&self, key: Key) -> Result<Option<u64>, String> {
        let count = |number: i128| {
            u64::try_from(number).map_err(|_| {
                format!(
                    "`{}` is not a whole number of zero or more that 64 bits can hold",
                    key.name()
                )
            })
        };
        self.integer(key)?.map(count).transpose()
    }

    fn required_count(&self, key: Key) -> Result<u64, String> {
        self.count(key)?.ok_or_else(|| missing(key))
    }

    /// The word the attribute `key` holds: none when it is not there.
    fn word<T>(&self, key: Key, of: fn(&str) -> Result<T, NotAWord>) -> Result<Option<T>, String> {
        let word = |text: String| {
            let refused = |why| format!("`{}` cannot be used: {}", key.name(), no_word(why));
            of(&text).map_err(refused)
        };
        self.text(key)?.map(word).transpose()
    }

    fn required_word<T>(&self, key: Key, of: fn(&str) -> Result<T, NotAWord>) -> Result<T, String> {
        self.word(key, of)?.ok_or_else(|| missing(key))
    }

    /// The word the one attribute `key` holds: none when it is not there, is there twice, or holds
    /// what is no word. Which of these it is makes no difference: it ties nothing, and is counted.
    fn sole_word<T>(&self, key: Key, of: fn(&str) -> Result<T, NotAWord>) -> Option<T> {
        if self.is_repeated(key) {
            return None;
        }
        self.word(key, of).ok().flatten()
    }
}

fn missing(key: Key) -> String {
    format!("`{}` is missing", key.name())
}

// ---- values, checked ----------------------------------------------------

/// The time of a record. A time of zero is one the provider did not know, which is absent.
fn time_of(raw: Option<&RawValue>) -> Result<Option<Moment>, String> {
    const WRONG: &str = "`timeUnixNano` is not digits of a count of nanoseconds that 64 bits hold";
    const TOO_LARGE: &str = "`timeUnixNano` is a whole number that does not fit in 64 bits";
    let Some(raw) = raw else {
        return Ok(None);
    };
    let nanos = match integer_of(raw.get()) {
        Ok(number) if number >= 0 => i64::try_from(number).map_err(|_| TOO_LARGE.to_owned())?,
        Ok(_) | Err(IntFault::NotWhole) => return Err(WRONG.to_owned()),
        Err(IntFault::TooLarge) => return Err(TOO_LARGE.to_owned()),
    };
    Ok((nanos != 0).then(|| Moment::at(nanos)))
}

/// The most characters a cost has written out, and the furthest from zero its exponent can be.
const MOST_COST_TEXT: usize = 256;

/// A number written with an exponent as the plain decimal it is, one without as it is; none when it
/// cannot be written out within [`MOST_COST_TEXT`].
fn plain_decimal(text: &str) -> Option<String> {
    let plain = match text.split_once(['e', 'E']) {
        None => text.to_owned(),
        Some((mantissa, exponent)) => {
            let exponent: i64 = exponent.parse().ok()?;
            let shift = usize::try_from(exponent.unsigned_abs()).ok()?;
            let (integer, fraction) = mantissa.split_once('.').unwrap_or((mantissa, ""));
            let digits = format!("{integer}{fraction}");
            let all_digits = digits.bytes().all(|byte| byte.is_ascii_digit());
            if integer.is_empty() || shift > MOST_COST_TEXT || !all_digits {
                return None;
            }
            let point = if exponent < 0 {
                integer.len().checked_sub(shift)
            } else {
                Some(integer.len().saturating_add(shift))
            };
            match point {
                None | Some(0) => {
                    let zeros = "0".repeat(shift.saturating_sub(integer.len()));
                    format!("0.{zeros}{digits}")
                }
                Some(point) => match digits.split_at_checked(point) {
                    Some((before, after)) if !after.is_empty() => format!("{before}.{after}"),
                    _ => {
                        let zeros = "0".repeat(point.saturating_sub(digits.len()));
                        format!("{digits}{zeros}")
                    }
                },
            }
        }
    };
    (plain.len() <= MOST_COST_TEXT).then_some(plain)
}

/// The one form of a decimal: digits with at most one point and a digit on each side of it, the zeros
/// that say nothing taken off. None for any other text, and for more digits than a real cost has.
fn decimal(text: &str) -> Option<String> {
    let (integer, fraction) = match text.split_once('.') {
        Some((_, "")) => return None,
        Some(parts) => parts,
        None => (text, ""),
    };
    let digits = |text: &str| text.bytes().all(|byte| byte.is_ascii_digit());
    if integer.is_empty() || !digits(integer) || !digits(fraction) {
        return None;
    }
    let fraction = fraction.trim_end_matches('0');
    // What a count of the last digit cannot hold is no cost of a call.
    format!("{integer}{fraction}").parse::<u128>().ok()?;
    let integer = integer.trim_start_matches('0');
    let integer = if integer.is_empty() { "0" } else { integer };
    Some(if fraction.is_empty() {
        integer.to_owned()
    } else {
        format!("{integer}.{fraction}")
    })
}

/// `micros` millionths of a dollar as the decimal they are, built as text so that no float is on the
/// way.
fn usd_from_micros(micros: u64) -> Option<String> {
    decimal(&format!("{}.{:06}", micros / 1_000_000, micros % 1_000_000))
}

/// The cost that is there cannot be used.
struct UnusableCost;

/// The cost the record reports: `cost_usd_micros`, else `cost_usd`, else none.
fn cost_of(scanned: &Scanned) -> Result<Option<ReportedCost>, UnusableCost> {
    let text = match scanned
        .count(Key::CostUsdMicros)
        .map_err(|_| UnusableCost)?
    {
        Some(micros) => usd_from_micros(micros),
        None => match scanned.value(Key::CostUsd).map_err(|_| UnusableCost)? {
            None => return Ok(None),
            Some(value) => value
                .number_text()
                .and_then(|text| plain_decimal(&text))
                .and_then(|plain| decimal(&plain)),
        },
    };
    let cost = text.and_then(|text| ReportedCost::new(&text).ok());
    cost.map(Some).ok_or(UnusableCost)
}

/// Whether those of [`CHECKED`] that are there have the type stated.
fn checked(scanned: &Scanned) -> Result<(), String> {
    for (key, encoding) in CHECKED {
        if encoding == Encoding::Text {
            scanned.text(key)?;
        } else if let Some(number) = scanned.integer(key)? {
            i64::try_from(number).map_err(|_| {
                format!(
                    "`{}` is a whole number that does not fit in 64 bits",
                    key.name()
                )
            })?;
        }
    }
    Ok(())
}

// ---- one record ---------------------------------------------------------

/// What an event says of a call.
struct Said {
    call: CallId,
    statement: Statement,
    /// What the subagent the call is of runs under.
    under: Option<(AgentKey, Parent)>,
    unused: Unused,
}

/// What a record was.
enum Kind {
    /// A record of another event.
    Other,
    /// A record of the call event without what identifies the call.
    WithoutId,
    Call(Box<Said>),
    /// A tool result that says which call asked for its tool call.
    Asked(CallId, ToolCallId),
    /// A tool result that does not say both.
    Untied,
}

/// The reason for an attribute that cannot be scanned.
const UNSCANNABLE: &str = "an attribute has no key that is text";

/// Reads a record of a resource whose version is of the type known, or `version` says why it is not.
fn read_record(record: &str, version: &Result<(), String>) -> Result<Kind, String> {
    let Obj(record) = serde_json::from_str::<Obj<LogRecord>>(record).map_err(|_| {
        "the record is not a JSON object, or a member of it has an unexpected shape".to_owned()
    })?;
    let attributes = record
        .attributes
        .ok_or_else(|| "the record has no attributes, so no `event.name`".to_owned())?;
    let scanned = scan(attributes);

    // The kind first. Another event is one whatever else it holds.
    if scanned.is_repeated(Key::EventName) {
        return Err(format!(
            "`{}` appears more than once",
            Key::EventName.name()
        ));
    }
    match scanned.text(Key::EventName)?.as_deref() {
        Some(CALL_EVENT) => {}
        Some(TOOL_RESULT_EVENT) => return Ok(asked_of(&scanned)),
        Some(_) => return Ok(Kind::Other),
        None if scanned.unscannable => return Err(UNSCANNABLE.to_owned()),
        None => return Err(missing(Key::EventName)),
    }

    // The call event: everything it holds must be readable.
    if scanned.unscannable {
        return Err(UNSCANNABLE.to_owned());
    }
    if let Some(repeated) = scanned.repeated.first() {
        // A key that is not known is not quoted.
        return Err(
            match Key::ALL.iter().find(|known| known.name() == repeated) {
                Some(known) => format!("`{}` appears more than once", known.name()),
                None => "an attribute key appears more than once".to_owned(),
            },
        );
    }
    let Some(said) = said_of(&scanned, record.time_unix_nano.as_deref())? else {
        return Ok(Kind::WithoutId);
    };
    version.clone()?;
    checked(&scanned)?;
    Ok(Kind::Call(Box::new(said)))
}

/// The tool call a tool result names and the call that asked for it. No other value of the record is
/// read.
fn asked_of(scanned: &Scanned) -> Kind {
    let tool_call = scanned.sole_word(Key::ToolUseId, ToolCallId::new);
    let call = scanned.sole_word(Key::RequestId, CallId::new);
    match (call, tool_call) {
        (Some(call), Some(tool_call)) => Kind::Asked(call, tool_call),
        _ => Kind::Untied,
    }
}

/// What a call record says, or none when it has no request id.
fn said_of(scanned: &Scanned, time: Option<&RawValue>) -> Result<Option<Said>, String> {
    let Some(call) = scanned.word(Key::RequestId, CallId::new)? else {
        return Ok(None);
    };
    let session = scanned.required_word(Key::SessionId, SessionId::new)?;
    let model = scanned.required_word(Key::Model, Model::new)?;
    let mut unused = Unused::default();
    let prompt = scanned
        .word(Key::PromptId, PromptId::new)
        .unwrap_or_else(|_| {
            unused.ways = 1;
            None
        });
    let agent = scanned.word(Key::AgentId, AgentId::new)?;
    let parent = scanned.word(Key::ParentAgentId, AgentId::new)?;
    let name = scanned.text(Key::AgentName).and_then(|text| {
        let name = text.as_deref().map(agent_name).transpose();
        name.map(Option::flatten)
            .map_err(|why| no_word(why).to_owned())
    });
    let name = name.unwrap_or_else(|_| {
        unused.agent_names = 1;
        None
    });
    // An empty one says nothing.
    let purpose = scanned
        .text(Key::QuerySource)?
        .filter(|text| !text.trim().is_empty());
    let purpose = purpose.and_then(|text| {
        let word = Purpose::new(&text).ok();
        unused.purposes = u64::from(word.is_none());
        word
    });
    let (run, under) = match (agent, parent) {
        (None, None) => (Run::Main, None),
        (None, Some(_)) => {
            return Err(format!(
                "`{}` is there and `{}` is not, so the run cannot be told",
                Key::ParentAgentId.name(),
                Key::AgentId.name()
            ));
        }
        (Some(id), parent) => {
            let key = AgentKey {
                session: session.clone(),
                agent: id.clone(),
            };
            let parent = parent.map_or(Parent::Main, Parent::Agent);
            (Run::Agent { id, name }, Some((key, parent)))
        }
    };
    let lifetimes = (
        scanned.count(Key::CacheCreation5mTokens)?,
        scanned.count(Key::CacheCreation1hTokens)?,
    );
    let cache_write_split = match lifetimes {
        (Some(five_minutes), Some(one_hour)) => Some(CacheWriteSplit {
            five_minutes,
            one_hour,
        }),
        (None, None) => None,
        (Some(_), None) | (None, Some(_)) => {
            return Err(format!(
                "`{}` and `{}` must both be there or both be missing",
                Key::CacheCreation5mTokens.name(),
                Key::CacheCreation1hTokens.name()
            ));
        }
    };
    let tokens = Tokens {
        input: scanned.required_count(Key::InputTokens)?,
        output: scanned.required_count(Key::OutputTokens)?,
        cache_read: scanned.required_count(Key::CacheReadTokens)?,
        cache_write: scanned.required_count(Key::CacheCreationTokens)?,
        cache_write_split,
    };
    let cost = cost_of(scanned).unwrap_or_else(|UnusableCost| {
        unused.costs = 1;
        None
    });
    let statement = Statement {
        from: Source::Event { purpose, cost },
        session,
        run,
        prompt,
        model: Some(model),
        at: time_of(time)?,
        tokens,
        client: None,
    };
    Ok(Some(Said {
        call,
        statement,
        under,
        unused,
    }))
}

// ---- one body -----------------------------------------------------------

/// Whether the version a resource reports, when it reports one, is of the type known.
fn version_of(resource: Option<Obj<Resource>>) -> Result<(), String> {
    let Some(attributes) = resource.and_then(|Obj(resource)| resource.attributes) else {
        return Ok(());
    };
    let scanned = scan(attributes);
    if scanned.unscannable {
        return Err("an attribute of the resource has no key that is text".to_owned());
    }
    if scanned.is_repeated(Key::ServiceVersion) {
        let name = Key::ServiceVersion.name();
        return Err(format!("`{name}` of the resource appears more than once"));
    }
    scanned.text(Key::ServiceVersion).map(|_| ())
}

/// The `resourceLogs` of a body, or why the body cannot be read as a delivery.
fn read_body(body: &[u8]) -> Result<Vec<Obj<ResourceLogs>>, String> {
    // Where it stops being JSON, and no word of what it says.
    let not_json = |error: &serde_json::Error| {
        format!(
            "the body is not valid JSON (it stops being so at column {})",
            error.column()
        )
    };
    if !opens_an_object(body) {
        return Err(match serde_json::from_slice::<IgnoredAny>(body) {
            Ok(_) => "the body is JSON but not an object".to_owned(),
            Err(error) => not_json(&error),
        });
    }
    match serde_json::from_slice::<Obj<Body>>(body) {
        Ok(Obj(Body {
            resource_logs: Some(list),
        })) => Ok(list),
        Ok(Obj(Body {
            resource_logs: None,
        })) => Err("the body has no `resourceLogs` array".to_owned()),
        Err(error) if error.is_data() => Err(
            "`resourceLogs`, or a member below it that holds records, is not of the form expected"
                .to_owned(),
        ),
        Err(error) => Err(not_json(&error)),
    }
}

/// Reads one request body of the provider's log export, received at `at`.
pub fn decode(body: &[u8], at: Moment) -> Decoded {
    let mut telling = Telling::new(Path::Event);
    let mut unused = Unused::default();
    let (mut without_id, mut untied) = (0, 0);
    let resource_logs = read_body(body).unwrap_or_else(|why| {
        telling.unread(body, &why, at);
        Vec::new()
    });
    for Obj(ResourceLogs {
        resource,
        scope_logs,
    }) in resource_logs
    {
        let version = version_of(resource);
        let scopes = scope_logs.into_iter().flatten();
        for record in scopes.filter_map(|Obj(scope)| scope.log_records).flatten() {
            match read_record(record.get(), &version) {
                Ok(Kind::Call(said)) => {
                    let Said {
                        call,
                        statement,
                        under,
                        unused: left_out,
                    } = *said;
                    telling.call(&call).says(statement);
                    if let Some((subagent, parent)) = under {
                        telling.subagent(&subagent).is_under(parent);
                    }
                    unused.add(left_out);
                }
                Ok(Kind::Asked(call, tool_call)) => {
                    telling.call(&call).asked_for(tool_call);
                }
                Ok(Kind::Other) => {}
                Ok(Kind::WithoutId) => count(&mut without_id),
                Ok(Kind::Untied) => count(&mut untied),
                Err(why) => telling.unread(record.get().as_bytes(), &why, at),
            }
        }
    }
    Decoded {
        told: telling.told(),
        unused,
        without_id,
        untied,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn micros_are_millionths_of_a_dollar_written_as_decimal_text() {
        for (micros, text) in [
            (0, "0"),
            (1, "0.000001"),
            (42_100, "0.0421"),
            (1_000_000, "1"),
            (1_234_567, "1.234567"),
            (u64::MAX, "18446744073709.551615"),
        ] {
            assert_eq!(usd_from_micros(micros).as_deref(), Some(text));
        }
    }

    #[test]
    fn a_decimal_has_one_form_and_any_other_text_is_none() {
        for (text, form) in [
            ("123", "123"),
            ("0.0421", "0.0421"),
            ("0.10", "0.1"),
            ("5.000", "5"),
            ("0.000", "0"),
            ("007.5", "7.5"),
        ] {
            assert_eq!(decimal(text).as_deref(), Some(form), "{text}");
        }
        let long = "9".repeat(40);
        for text in [
            "", "-1", "+1", "1e3", "1,000", " 1", "a", ".5", "5.", ".", "1.2.3", &long,
        ] {
            assert_eq!(decimal(text), None, "{text:?}");
        }
        assert_eq!(
            decimal(&format!("1.{}", "0".repeat(60))).as_deref(),
            Some("1")
        );
    }

    #[test]
    fn a_whole_number_is_read_from_a_number_or_from_digits_and_from_nothing_else() {
        for (raw, number) in [
            ("5", Ok(5)),
            ("-5", Ok(-5)),
            ("\"5\"", Ok(5)),
            ("\"007\"", Ok(7)),
            ("18446744073709551615", Ok(i128::from(u64::MAX))),
            ("5.5", Err(IntFault::NotWhole)),
            ("5.0", Err(IntFault::NotWhole)),
            ("\"\"", Err(IntFault::NotWhole)),
            ("\"-5\"", Err(IntFault::NotWhole)),
            ("\"5 \"", Err(IntFault::NotWhole)),
            ("true", Err(IntFault::NotWhole)),
            ("\"18446744073709551616\"", Err(IntFault::TooLarge)),
            ("18446744073709551616", Err(IntFault::TooLarge)),
        ] {
            assert_eq!(integer_of(raw), number, "{raw}");
        }
    }

    #[test]
    fn a_number_with_an_exponent_is_written_out() {
        for (text, plain) in [
            ("1.5e-7", "0.00000015"),
            ("5E-1", "0.5"),
            ("15e-1", "1.5"),
            ("1.25e1", "12.5"),
            ("1e+2", "100"),
            ("0.25", "0.25"),
        ] {
            assert_eq!(plain_decimal(text).as_deref(), Some(plain), "{text}");
        }
        for text in ["-1e2", "1e", "1e999999", "e5"] {
            assert_eq!(plain_decimal(text), None, "{text}");
        }
    }

    #[test]
    fn every_key_has_its_own_name() {
        let names: HashSet<&str> = Key::ALL.iter().map(|key| key.name()).collect();
        assert_eq!(names.len(), Key::ALL.len());
    }
}
