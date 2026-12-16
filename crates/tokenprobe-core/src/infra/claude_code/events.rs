//! The provider's log export as an [`EventBatch`]: one request body of the OTLP
//! JSON encoding in, the facts of its call events out (ADR-4, ADR-5, ADR-7,
//! ADR-21, ADR-40, ADR-41, ADR-42, REQ-1, REQ-3, REQ-6, REQ-8, REQ-35, REQ-37).
//! The attributes it reads and the ones it keeps are listed once, in
//! [`super`].
//!
//! ```text
//! body bytes
//!   │  not JSON, not an object, no `resourceLogs` array,
//!   │  a `resourceLogs`, `resource` or `scopeLogs` entry that is not an object
//!   │  ──────────────────────────────────────────────────> ONE unreadable input
//!   │                                                        (the body's bytes)
//!   v
//! resourceLogs[] ──> resource.attributes[]  ──> the version the provider reports
//!                └─> scopeLogs[] ──> logRecords[]   each kept as its own raw text
//!                                       │
//!                    record: the kind first, from `event.name`
//!                      │ not an object, no attributes, `event.name` missing, not
//!                      │ text or twice ─────────────────────────────> unreadable input
//!                      │                                              (the record's bytes)
//!                      ├─ a name other than the call event ──────────> other events
//!                      │    nothing else of the record is read, whatever it holds
//!                      └─ the call event
//!                           an attribute that cannot be scanned, a key twice,
//!                           a value missing, of another encoding,
//!                           or refused by the domain ──────────────> unreadable input
//!                           no `request_id` ───────────────────────> without call key
//!                           else ──────────────────────────────────> one Fact
//! ```
//!
//! The encoding of an attribute is
//! `{"key": text, "value": {"stringValue" | "intValue" | "doubleValue" |
//! "boolValue" | "arrayValue": ...}}`, with exactly one of the five in the
//! value. An `intValue` is read from a JSON number, and also from a JSON string
//! of digits, which the encoding allows for 64-bit integers; a `timeUnixNano` is
//! read from a JSON string of digits, and also from a JSON number.
//!
//! Where a figure comes from:
//!
//! - The cost (REQ-6, ADR-7) is `cost_usd_micros` divided by one million, built
//!   as decimal text (the integer part, a point, six digits) and parsed by the
//!   domain's decimal, so no float is on the way. Without it, `cost_usd` is read
//!   as the text of its JSON number, whether the provider wrote it as a
//!   `doubleValue` or, for a whole number, as an `intValue`; a text the domain
//!   refuses (an exponent, a sign) makes the record unreadable. With both,
//!   `cost_usd_micros` is used and `cost_usd` is not read. With neither the cost
//!   is absent, which is not zero (REQ-4).
//! - The run (ADR-21) is told by `agent_id` and `parent_agent_id`: neither is the
//!   main run, a parent with no agent is unreadable.
//! - The time is the record's `timeUnixNano`, to the nanosecond. A time of 0 means
//!   the provider did not know it, so the time is absent and not the epoch.
//! - The prompt is `prompt.id`, absent when the attribute is not there.
//! - The cache write split is present when both `cache_creation_5m_tokens` and
//!   `cache_creation_1h_tokens` are, absent when both are not, and unreadable
//!   when only one is.
//!
//! Invariants:
//!
//! - Every record of every body is accounted for exactly once: it gave a fact,
//!   it was another event, it lacked the call's key, or it was unreadable, so
//!   `records read = facts + other events + without call key + unreadable inputs`
//!   for the records of a body whose envelope can be read. A body whose
//!   envelope cannot be read is one unreadable input, and none of its records is
//!   counted. One malformed `resourceLogs`, `resource` or `scopeLogs` entry
//!   makes the whole body that one unreadable input, because the records below
//!   it cannot be told apart from the ones it holds.
//! - The kind of a record is decided first, from `event.name`, and a record of
//!   another event is counted as another event whatever its other attributes
//!   look like: nothing else of it is read. A record is unreadable instead when
//!   it cannot be scanned far enough to find `event.name`: it is not an object,
//!   it has no attributes, an attribute is not an object with a key that is
//!   text, or `event.name` is missing, is not text or appears twice. For the
//!   call event, an attribute that cannot be scanned and a key that appears
//!   twice are refused as well.
//! - One fact for each record of the call event that can be read. The adapter
//!   chooses nothing: a call received twice, or with other values, is told apart
//!   at the intake, where sameness is decided (ADR-40, ADR-43).
//! - Nothing identifying and nothing about content is read: the structures
//!   that read a record name only the members used, a record's attributes are
//!   first read for their keys alone, and the value of an attribute is read only
//!   when its key is one of the `Key` variants of this module, which are the ones
//!   listed in [`super`]. A key is written once, there, and a lookup takes a
//!   `Key`, so a key that is not scanned cannot be asked for.
//! - A record's raw bytes are held only while it is read; the batch keeps the
//!   digest and the size of an unreadable one and never its bytes.
//! - A value that is there and is not valid is never dropped quietly: a kept
//!   attribute of another encoding than the one stated (the price of not
//!   guessing: the whole call is unreadable), an id the domain refuses, a count
//!   that is not a whole number of zero or more, a time that is not digits or
//!   that 64 bits cannot hold, a key that appears twice, make an unreadable
//!   input whose reason names the key, and never quotes a value.
//! - A member that is an object is read from a JSON object only, never by
//!   position from an array.
//! - Decoding never fails: what cannot be read is in the batch, and the batch is
//!   made from the bytes alone, with no clock and no file.
//!
//! # Errors
//!
//! None is returned. A record that cannot be read is an unreadable input
//! (ADR-42), and its reason says what was wrong without quoting it. To find the
//! record, compute the SHA-256 of its bytes, as the provider wrote them inside
//! the body, and look for that digest among the unreadable records of the
//! ledger. To fix the cause, read the reason: a key named there is missing, of
//! another encoding, or holds a value the domain refuses. A whole body that is
//! unreadable has a digest of the body's bytes.

use std::collections::{HashMap, HashSet};
use std::hash::Hash;
use std::str::FromStr;

use serde::Deserialize;
use serde::de::IgnoredAny;
use serde_json::value::RawValue;

use super::shape::{Member, kept, opens_an_object, unreadable_of};
use crate::app::ports::{AdapterId, AdapterIdError, EventBatch, IgnoredEvents, UnreadableInput};
use crate::domain::attributes::{AttributeName, AttributeValue, Attributes};
use crate::domain::cost::{Currency, Decimal, DecimalError, ReportedCost};
use crate::domain::ids::{AgentId, IdError, ModelId, PromptId, RequestId, SessionId};
use crate::domain::measured::{AbsentReason, Measured};
use crate::domain::observation::{Fact, ObservationKey, RunRef};
use crate::domain::time::Timestamp;
use crate::domain::tokens::{CacheWriteSplit, TokenCounts};
use crate::infra::object::Obj;

/// The name the adapter reads facts under.
const ADAPTER_NAME: &str = "claude-code-events";

/// The adapter's name and version, which the ledger keeps with every fact and
/// every unreadable input this adapter received.
///
/// It returns the checked result of [`AdapterId::new`]; for the constants used
/// here that result is always `Ok`, which the test below checks, and the ledger
/// builds it once when it is opened.
pub(crate) fn adapter_id() -> Result<AdapterId, AdapterIdError> {
    AdapterId::new(ADAPTER_NAME, env!("CARGO_PKG_VERSION"))
}

/// The kind of record that is one call.
const CALL_EVENT: &str = "api_request";

// ---- the keys that are read ----------------------------------------------

/// A set of attribute keys whose values may be read: the one definition of
/// which keys are scanned, and the only thing a lookup takes.
trait AttrKey: Copy + Eq + Hash + 'static {
    /// Every key of the set, which is what a scan looks for.
    const ALL: &'static [Self];

    /// The key as the provider writes it.
    fn name(self) -> &'static str;
}

/// Defines a set of attribute keys from one list: the enum, its `ALL` and its
/// `name()` are all made from that list, so a key cannot be in one and not in
/// another.
macro_rules! attr_keys {
    ($(#[$meta:meta])* $enum_name:ident { $($variant:ident => $name:literal),+ $(,)? }) => {
        $(#[$meta])*
        #[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
        enum $enum_name {
            $($variant),+
        }

        impl AttrKey for $enum_name {
            const ALL: &'static [Self] = &[$(Self::$variant),+];

            fn name(self) -> &'static str {
                match self {
                    $(Self::$variant => $name),+
                }
            }
        }
    };
}

attr_keys! {
    /// The attributes of a record whose values are read.
    Key {
        EventName => "event.name",
        RequestId => "request_id",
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
        Effort => "effort",
        Speed => "speed",
        AgentName => "agent.name",
        DurationMs => "duration_ms",
        TtftMs => "ttft_ms",
        EventSequence => "event.sequence",
    }
}

attr_keys! {
    /// The attributes of the resource whose values are read.
    ResourceKey {
        ServiceVersion => "service.version",
    }
}

/// The attributes kept as text: the provider's key, and the name in the fact.
const TEXT_ATTRIBUTES: &[(Key, &str)] = &[
    (Key::QuerySource, kept::QUERY_SOURCE),
    (Key::Effort, kept::EFFORT),
    (Key::Speed, kept::SPEED),
    (Key::AgentName, kept::AGENT_NAME),
];

/// The attributes kept as whole numbers: the provider's key, and the name in the
/// fact.
const INTEGER_ATTRIBUTES: &[(Key, &str)] = &[
    (Key::DurationMs, kept::DURATION_MS),
    (Key::TtftMs, kept::TTFT_MS),
    (Key::EventSequence, kept::EVENT_SEQUENCE),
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

/// What a log record is read for: its time, and its attributes, kept as raw
/// text so that no value is read before its key is known to be wanted.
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

/// The five encodings of a value, each kept as raw text so that its type is
/// checked by the one that asks for it.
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

/// A value in exactly one of the five encodings.
struct Value {
    encoding: Encoding,
    raw: Box<RawValue>,
}

impl AnyValue {
    /// The value, when exactly one of the five encodings is there.
    fn single(self) -> Option<Value> {
        let mut found = Vec::new();
        for (encoding, raw) in [
            (Encoding::Text, self.string_value),
            (Encoding::Int, self.int_value),
            (Encoding::Double, self.double_value),
            (Encoding::Bool, self.bool_value),
            (Encoding::Array, self.array_value),
        ] {
            if let Some(raw) = raw {
                found.push(Value { encoding, raw });
            }
        }
        if found.len() == 1 { found.pop() } else { None }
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

/// Why a text is not a whole number the adapter reads.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum IntFault {
    /// It is not a whole number written as a JSON number or as digits.
    NotWhole,
    /// It is digits, and 64 bits cannot hold them.
    TooLarge,
}

/// The whole number `raw` holds, as a JSON number or as a string of digits.
fn integer_of(raw: &str) -> Result<i128, IntFault> {
    match serde_json::from_str::<IntForm>(raw) {
        Ok(IntForm::Unsigned(number)) => Ok(i128::from(number)),
        Ok(IntForm::Signed(number)) => Ok(i128::from(number)),
        Ok(IntForm::Digits(text)) => digits_of(&text),
        Err(_) => {
            // A JSON number of digits that 64 bits cannot hold is too large, not
            // another kind of number.
            let digits = match raw.strip_prefix('-') {
                Some(rest) => rest,
                None => raw,
            };
            if !digits.is_empty() && digits.bytes().all(|byte| byte.is_ascii_digit()) {
                Err(IntFault::TooLarge)
            } else {
                Err(IntFault::NotWhole)
            }
        }
    }
}

/// The number a text of ASCII digits and nothing else holds.
fn digits_of(text: &str) -> Result<i128, IntFault> {
    if text.is_empty() || !text.bytes().all(|byte| byte.is_ascii_digit()) {
        return Err(IntFault::NotWhole);
    }
    match text.parse::<u64>() {
        Ok(number) => Ok(i128::from(number)),
        Err(_) => Err(IntFault::TooLarge),
    }
}

impl Value {
    fn text(&self) -> Option<String> {
        match (
            self.encoding,
            serde_json::from_str::<String>(self.raw.get()),
        ) {
            (Encoding::Text, Ok(text)) => Some(text),
            _ => None,
        }
    }

    fn integer(&self) -> Result<i128, IntFault> {
        if self.encoding == Encoding::Int {
            integer_of(self.raw.get())
        } else {
            Err(IntFault::NotWhole)
        }
    }

    /// The text of a number written as a `doubleValue` (its JSON text) or as an
    /// `intValue` (its digits).
    fn number_text(&self) -> Option<String> {
        match self.encoding {
            Encoding::Double => Some(self.raw.get().to_owned()),
            Encoding::Int => match integer_of(self.raw.get()) {
                Ok(number) => Some(number.to_string()),
                Err(_) => None,
            },
            _ => None,
        }
    }
}

// ---- the attributes of one record ----------------------------------------

/// The attributes of a record whose keys are read, with the raw text of those
/// whose values may be.
struct Scanned<K: AttrKey> {
    wanted: HashMap<K, Box<RawValue>>,
    repeated: Vec<String>,
    /// Whether an attribute was not an object with a key that is text.
    unscannable: bool,
}

/// Reads the key of each attribute, keeps the raw text of the ones `K` names,
/// and notes each key met a second time and each attribute that has no key.
fn scan<K: AttrKey>(attributes: Vec<Box<RawValue>>) -> Scanned<K> {
    let mut seen: HashSet<String> = HashSet::new();
    let mut wanted: HashMap<K, Box<RawValue>> = HashMap::new();
    let mut repeated = Vec::new();
    let mut unscannable = false;
    for raw in attributes {
        let key = match serde_json::from_str::<Obj<KeyOf>>(raw.get()) {
            Ok(Obj(KeyOf {
                key: Member::Is(key),
            })) => key,
            _ => {
                unscannable = true;
                continue;
            }
        };
        if !seen.insert(key.clone()) {
            repeated.push(key);
        } else if let Some(known) = K::ALL.iter().copied().find(|known| known.name() == key) {
            wanted.insert(known, raw);
        }
    }
    Scanned {
        wanted,
        repeated,
        unscannable,
    }
}

impl<K: AttrKey> Scanned<K> {
    /// Whether the key `key` was met more than once.
    fn is_repeated(&self, key: K) -> bool {
        self.repeated.iter().any(|repeated| repeated == key.name())
    }

    /// The value of the attribute `key`: none when it is not there.
    fn value(&self, key: K) -> Result<Option<Value>, String> {
        let name = key.name();
        let Some(raw) = self.wanted.get(&key) else {
            return Ok(None);
        };
        let Obj(attribute) = serde_json::from_str::<Obj<Attribute>>(raw.get())
            .map_err(|_| format!("`{name}` cannot be read as an attribute with a value"))?;
        match attribute.value {
            Some(Obj(any)) => any.single().map(Some).ok_or_else(|| {
                format!("`{name}` does not hold exactly one value of the encodings known")
            }),
            None => Err(format!("`{name}` has no value")),
        }
    }

    fn text(&self, key: K) -> Result<Option<String>, String> {
        match self.value(key)? {
            None => Ok(None),
            Some(value) => value
                .text()
                .map(Some)
                .ok_or_else(|| format!("`{}` is not text", key.name())),
        }
    }

    fn required_text(&self, key: K) -> Result<String, String> {
        self.text(key)?
            .ok_or_else(|| format!("`{}` is missing", key.name()))
    }

    fn integer(&self, key: K) -> Result<Option<i128>, String> {
        match self.value(key)? {
            None => Ok(None),
            Some(value) => match value.integer() {
                Ok(number) => Ok(Some(number)),
                Err(IntFault::NotWhole) => Err(format!("`{}` is not a whole number", key.name())),
                Err(IntFault::TooLarge) => Err(format!(
                    "`{}` is a whole number that does not fit in 64 bits",
                    key.name()
                )),
            },
        }
    }

    fn count(&self, key: K) -> Result<Option<u64>, String> {
        match self.integer(key)? {
            None => Ok(None),
            Some(number) => u64::try_from(number).map(Some).map_err(|_| {
                format!(
                    "`{}` is not a whole number of zero or more that 64 bits can hold",
                    key.name()
                )
            }),
        }
    }

    fn required_count(&self, key: K) -> Result<u64, String> {
        self.count(key)?
            .ok_or_else(|| format!("`{}` is missing", key.name()))
    }
}

// ---- values, checked ----------------------------------------------------

fn id_of<T>(text: &str, key: Key) -> Result<T, String>
where
    T: for<'a> TryFrom<&'a str, Error = IdError>,
{
    T::try_from(text)
        .map_err(|error| format!("`{}` is not an id the ledger accepts: {error}", key.name()))
}

fn optional_id_of<T>(scanned: &Scanned<Key>, key: Key) -> Result<Option<T>, String>
where
    T: for<'a> TryFrom<&'a str, Error = IdError>,
{
    match scanned.text(key)? {
        None => Ok(None),
        Some(text) => id_of(&text, key).map(Some),
    }
}

fn attribute_name(name: &str) -> Result<AttributeName, String> {
    AttributeName::try_from(name).map_err(|error| format!("an attribute name is refused: {error}"))
}

/// The time of a record, to the nanosecond. A time of 0 is a time the provider
/// did not know, which is absent and not the epoch.
fn time_of(raw: Option<&RawValue>) -> Result<Measured<Timestamp>, String> {
    const WRONG: &str = "`timeUnixNano` is not digits of a count of nanoseconds that 64 bits hold";
    const TOO_LARGE: &str = "`timeUnixNano` is a whole number that does not fit in 64 bits";
    let Some(raw) = raw else {
        return Ok(Measured::Absent(AbsentReason::NotCarried));
    };
    let number = match integer_of(raw.get()) {
        Ok(number) => number,
        Err(IntFault::NotWhole) => return Err(WRONG.to_owned()),
        Err(IntFault::TooLarge) => return Err(TOO_LARGE.to_owned()),
    };
    if number < 0 {
        return Err(WRONG.to_owned());
    }
    let nanos = i64::try_from(number).map_err(|_| TOO_LARGE.to_owned())?;
    if nanos == 0 {
        return Ok(Measured::Absent(AbsentReason::NotCarried));
    }
    Ok(Measured::Present(Timestamp::from_unix_nanos(nanos)))
}

/// `micros` millionths of a dollar as the decimal they are, built as text so
/// that no float is on the way.
fn usd_from_micros(micros: u64) -> Result<Decimal, DecimalError> {
    Decimal::from_str(&format!("{}.{:06}", micros / 1_000_000, micros % 1_000_000))
}

/// The cost the record reports: `cost_usd_micros`, else `cost_usd`, else none.
fn cost_of(scanned: &Scanned<Key>) -> Result<Measured<ReportedCost>, String> {
    if let Some(micros) = scanned.count(Key::CostUsdMicros)? {
        let amount = usd_from_micros(micros).map_err(|error| {
            format!(
                "`{}` is not a cost the ledger holds: {error}",
                Key::CostUsdMicros.name()
            )
        })?;
        return Ok(Measured::Present(ReportedCost::new(Currency::Usd, amount)));
    }
    let Some(value) = scanned.value(Key::CostUsd)? else {
        return Ok(Measured::Absent(AbsentReason::NotCarried));
    };
    let name = Key::CostUsd.name();
    let text = value
        .number_text()
        .ok_or_else(|| format!("`{name}` is not a number"))?;
    let amount = Decimal::from_str(&text)
        .map_err(|_| format!("`{name}` is not a plain decimal the ledger accepts"))?;
    Ok(Measured::Present(ReportedCost::new(Currency::Usd, amount)))
}

/// The attributes a fact keeps, from the record and from the resource's version.
fn attributes_of(
    scanned: &Scanned<Key>,
    version: &Result<Option<String>, String>,
) -> Result<Attributes, String> {
    let mut pairs: Vec<(AttributeName, AttributeValue)> = Vec::new();
    match version {
        Ok(Some(text)) => pairs.push((
            attribute_name(kept::VERSION)?,
            AttributeValue::Text(text.clone()),
        )),
        Ok(None) => {}
        Err(reason) => return Err(reason.clone()),
    }
    for (source, name) in TEXT_ATTRIBUTES {
        if let Some(text) = scanned.text(*source)? {
            pairs.push((attribute_name(name)?, AttributeValue::Text(text)));
        }
    }
    for (source, name) in INTEGER_ATTRIBUTES {
        if let Some(number) = scanned.integer(*source)? {
            let number = i64::try_from(number).map_err(|_| {
                format!(
                    "`{}` is a whole number that does not fit in 64 bits",
                    source.name()
                )
            })?;
            pairs.push((attribute_name(name)?, AttributeValue::Integer(number)));
        }
    }
    Attributes::new(pairs).map_err(|error| format!("the attributes are refused: {error}"))
}

// ---- one record ---------------------------------------------------------

/// What a record was.
enum Kind {
    /// A record of another event.
    Other,
    /// A record of the call event without what identifies the call.
    WithoutCallKey,
    /// A call.
    Call(Box<Fact>),
    /// A record that cannot be read, and why.
    Unreadable(String),
}

/// The reason for an attribute that cannot be scanned.
const UNSCANNABLE: &str = "an attribute has no key that is text";

fn read_record(record: &str, version: &Result<Option<String>, String>) -> Kind {
    let Obj(record) = match serde_json::from_str::<Obj<LogRecord>>(record) {
        Ok(record) => record,
        Err(_) => {
            return Kind::Unreadable(
                "the record is not a JSON object, or a member of it has an unexpected shape"
                    .to_owned(),
            );
        }
    };
    let Some(attributes) = record.attributes else {
        return Kind::Unreadable("the record has no attributes, so no `event.name`".to_owned());
    };
    let scanned = scan::<Key>(attributes);

    // The kind first. Another event is counted as one whatever else it holds.
    let name = Key::EventName.name();
    if scanned.is_repeated(Key::EventName) {
        return Kind::Unreadable(format!("`{name}` appears more than once"));
    }
    match scanned.text(Key::EventName) {
        Err(reason) => return Kind::Unreadable(reason),
        Ok(None) if scanned.unscannable => return Kind::Unreadable(UNSCANNABLE.to_owned()),
        Ok(None) => return Kind::Unreadable(format!("`{name}` is missing")),
        Ok(Some(kind)) if kind != CALL_EVENT => return Kind::Other,
        Ok(Some(_)) => {}
    }

    // The call event: everything it holds must be readable.
    if scanned.unscannable {
        return Kind::Unreadable(UNSCANNABLE.to_owned());
    }
    if let Some(repeated) = scanned.repeated.first() {
        return Kind::Unreadable(
            match Key::ALL.iter().find(|known| known.name() == repeated) {
                Some(known) => format!("`{}` appears more than once", known.name()),
                None => "an attribute key appears more than once".to_owned(),
            },
        );
    }
    match call_of(&scanned, record.time_unix_nano.as_deref(), version) {
        Ok(Some(fact)) => Kind::Call(Box::new(fact)),
        Ok(None) => Kind::WithoutCallKey,
        Err(reason) => Kind::Unreadable(reason),
    }
}

/// The fact of a call record, or none when the record has no request id.
fn call_of(
    scanned: &Scanned<Key>,
    time: Option<&RawValue>,
    version: &Result<Option<String>, String>,
) -> Result<Option<Fact>, String> {
    let Some(request) = scanned.text(Key::RequestId)? else {
        return Ok(None);
    };
    let key = ObservationKey::Event(id_of::<RequestId>(&request, Key::RequestId)?);
    let session = id_of::<SessionId>(&scanned.required_text(Key::SessionId)?, Key::SessionId)?;
    let model = id_of::<ModelId>(&scanned.required_text(Key::Model)?, Key::Model)?;
    let prompt = match scanned.text(Key::PromptId)? {
        Some(text) => Measured::Present(id_of::<PromptId>(&text, Key::PromptId)?),
        None => Measured::Absent(AbsentReason::NotCarried),
    };
    let agent = optional_id_of::<AgentId>(scanned, Key::AgentId)?;
    let parent = optional_id_of::<AgentId>(scanned, Key::ParentAgentId)?;
    let run = RunRef::from_ids(agent, parent).map_err(|error| {
        format!(
            "the run cannot be told from `{}` and `{}`: {error}",
            Key::AgentId.name(),
            Key::ParentAgentId.name()
        )
    })?;
    let occurred_at = time_of(time)?;
    let tokens = TokenCounts::new(
        scanned.required_count(Key::InputTokens)?,
        scanned.required_count(Key::OutputTokens)?,
        scanned.required_count(Key::CacheReadTokens)?,
        scanned.required_count(Key::CacheCreationTokens)?,
    );
    let split = match (
        scanned.count(Key::CacheCreation5mTokens)?,
        scanned.count(Key::CacheCreation1hTokens)?,
    ) {
        (Some(five_minutes), Some(one_hour)) => {
            Measured::Present(CacheWriteSplit::new(five_minutes, one_hour))
        }
        (None, None) => Measured::Absent(AbsentReason::NotCarried),
        _ => {
            return Err(format!(
                "`{}` and `{}` must both be there or both be missing",
                Key::CacheCreation5mTokens.name(),
                Key::CacheCreation1hTokens.name()
            ));
        }
    };
    let reported_cost = cost_of(scanned)?;
    let attributes = attributes_of(scanned, version)?;
    Ok(Some(Fact::new(
        key,
        session,
        run,
        prompt,
        model,
        occurred_at,
        tokens,
        split,
        reported_cost,
        attributes,
    )))
}

// ---- the resource -------------------------------------------------------

/// The version the resource reports: none when it reports none, or why it cannot
/// be read.
fn version_of(resource: Option<Resource>) -> Result<Option<String>, String> {
    let Some(attributes) = resource.and_then(|resource| resource.attributes) else {
        return Ok(None);
    };
    let scanned = scan::<ResourceKey>(attributes);
    let name = ResourceKey::ServiceVersion.name();
    if scanned.unscannable {
        return Err("an attribute of the resource has no key that is text".to_owned());
    }
    if scanned.is_repeated(ResourceKey::ServiceVersion) {
        return Err(format!("`{name}` of the resource appears more than once"));
    }
    scanned.text(ResourceKey::ServiceVersion)
}

// ---- one body -----------------------------------------------------------

/// The reason for a body that is not JSON: where it stops being JSON, and no
/// word of what it says.
fn not_json(error: &serde_json::Error) -> String {
    format!(
        "the body is not valid JSON (it stops being so at column {})",
        error.column()
    )
}

/// The `resourceLogs` of a body, or why the body cannot be read as a delivery.
fn read_body(body: &[u8]) -> Result<Vec<Obj<ResourceLogs>>, String> {
    if !opens_an_object(body) {
        return match serde_json::from_slice::<IgnoredAny>(body) {
            Ok(_) => Err("the body is JSON but not an object".to_owned()),
            Err(error) => Err(not_json(&error)),
        };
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

/// What the records of a body gave.
#[derive(Default)]
struct Found {
    facts: Vec<Fact>,
    unreadable: Vec<UnreadableInput>,
    other_events: u64,
    without_call_key: u64,
}

impl Found {
    fn add(&mut self, record: &RawValue, version: &Result<Option<String>, String>) {
        match read_record(record.get(), version) {
            Kind::Call(fact) => self.facts.push(*fact),
            Kind::Other => {
                // One step per record: the count cannot reach `u64::MAX`.
                self.other_events = self.other_events.saturating_add(1);
            }
            Kind::WithoutCallKey => {
                self.without_call_key = self.without_call_key.saturating_add(1);
            }
            Kind::Unreadable(reason) => {
                let input = unreadable_of(record.get().as_bytes(), reason);
                self.unreadable.push(match session_of(record.get()) {
                    Some(session) => input.in_session(session),
                    None => input,
                });
            }
        }
    }
}

/// The session a record that could not be read names, when its attributes can
/// be scanned and name one the ledger accepts exactly once. Only what the bytes
/// of the record say: a record whose session cannot be told is of none (ADR-84).
fn session_of(record: &str) -> Option<SessionId> {
    let Obj(record) = serde_json::from_str::<Obj<LogRecord>>(record).ok()?;
    let scanned = scan::<Key>(record.attributes?);
    if scanned.unscannable || scanned.is_repeated(Key::SessionId) {
        return None;
    }
    let text = scanned.text(Key::SessionId).ok()??;
    SessionId::try_from(text.as_str()).ok()
}

/// Reads one request body of the provider's log export into a batch.
///
/// It never fails: a record that cannot be read is an unreadable input of the
/// batch, kept by the digest and size of its own bytes, and a body that cannot be
/// read as a delivery at all is one unreadable input, kept by the digest and size
/// of the body (ADR-42). The module documentation says what is read and the
/// documentation of [`super`] which attributes are kept.
pub fn decode(body: &[u8]) -> EventBatch {
    let resource_logs = match read_body(body) {
        Ok(list) => list,
        Err(reason) => {
            return EventBatch::new(
                Vec::new(),
                vec![unreadable_of(body, reason)],
                IgnoredEvents::default(),
            );
        }
    };
    let mut found = Found::default();
    for Obj(ResourceLogs {
        resource,
        scope_logs,
    }) in resource_logs
    {
        let version = version_of(resource.map(|Obj(resource)| resource));
        let Some(scopes) = scope_logs else {
            continue;
        };
        for Obj(scope) in scopes {
            let Some(records) = scope.log_records else {
                continue;
            };
            for record in &records {
                found.add(record, &version);
            }
        }
    }
    EventBatch::new(
        found.facts,
        found.unreadable,
        IgnoredEvents::new(found.other_events, found.without_call_key),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_adapter_is_named_and_versioned_from_the_package() {
        let adapter = adapter_id().expect("valid");
        assert_eq!(adapter.name(), "claude-code-events");
        assert_eq!(adapter.version(), env!("CARGO_PKG_VERSION"));
    }

    fn usd(micros: u64) -> String {
        usd_from_micros(micros).expect("a decimal").to_string()
    }

    #[test]
    fn micros_are_millionths_of_a_dollar_written_as_decimal_text() {
        assert_eq!(usd(0), "0");
        assert_eq!(usd(1), "0.000001");
        assert_eq!(usd(42_100), "0.0421");
        assert_eq!(usd(1_000_000), "1");
        assert_eq!(usd(1_234_567), "1.234567");
        assert_eq!(usd(u64::MAX), "18446744073709.551615");
    }

    #[test]
    fn a_whole_number_is_read_from_a_number_or_from_digits_and_from_nothing_else() {
        assert_eq!(integer_of("5"), Ok(5));
        assert_eq!(integer_of("-5"), Ok(-5));
        assert_eq!(integer_of("\"5\""), Ok(5));
        assert_eq!(integer_of("\"007\""), Ok(7));
        assert_eq!(integer_of("18446744073709551615"), Ok(i128::from(u64::MAX)));
        assert_eq!(integer_of("5.5"), Err(IntFault::NotWhole));
        assert_eq!(integer_of("5.0"), Err(IntFault::NotWhole));
        assert_eq!(integer_of("\"\""), Err(IntFault::NotWhole));
        assert_eq!(integer_of("\"-5\""), Err(IntFault::NotWhole));
        assert_eq!(integer_of("\"5 \""), Err(IntFault::NotWhole));
        assert_eq!(integer_of("true"), Err(IntFault::NotWhole));
        assert_eq!(
            integer_of("\"18446744073709551616\""),
            Err(IntFault::TooLarge)
        );
        assert_eq!(integer_of("18446744073709551616"), Err(IntFault::TooLarge));
    }

    #[test]
    fn every_key_has_its_own_name_and_is_scanned() {
        let mut names: Vec<&str> = Key::ALL.iter().map(|key| key.name()).collect();
        names.sort_unstable();
        let count = names.len();
        names.dedup();
        assert_eq!(names.len(), count);
    }

    /// A body of one record, with `attributes` as pairs of a key and a text.
    fn body_of(attributes: &[(&str, &str)]) -> Vec<u8> {
        let attributes: Vec<String> = attributes
            .iter()
            .map(|(key, value)| format!(r#"{{"key":"{key}","value":{{"stringValue":"{value}"}}}}"#))
            .collect();
        format!(
            r#"{{"resourceLogs":[{{"scopeLogs":[{{"logRecords":[{{"timeUnixNano":"1","attributes":[{}]}}]}}]}}]}}"#,
            attributes.join(",")
        )
        .into_bytes()
    }

    #[test]
    fn an_unreadable_record_names_its_session_when_its_attributes_say_one_once() {
        // The call has a session and a request id, and lacks the model.
        let batch = decode(&body_of(&[
            ("event.name", "api_request"),
            ("session.id", "s1"),
            ("request_id", "r1"),
        ]));
        assert_eq!(batch.unreadable().len(), 1);
        assert_eq!(
            batch.unreadable()[0].session(),
            Some(&SessionId::try_from("s1").expect("valid"))
        );
        // No session, or two of them, or one the ledger refuses: none.
        for attributes in [
            vec![("event.name", "api_request"), ("request_id", "r1")],
            vec![
                ("event.name", "api_request"),
                ("session.id", "s1"),
                ("session.id", "s2"),
                ("request_id", "r1"),
            ],
            vec![
                ("event.name", "api_request"),
                ("session.id", ""),
                ("request_id", "r1"),
            ],
        ] {
            let batch = decode(&body_of(&attributes));
            assert_eq!(batch.unreadable().len(), 1, "{attributes:?}");
            assert_eq!(batch.unreadable()[0].session(), None, "{attributes:?}");
        }
    }

    #[test]
    fn a_body_that_is_not_an_object_is_one_unreadable_input_of_its_own_bytes() {
        for body in [&b""[..], b"[]", b"not json", b"{\"a\":1}", b"{} trailing"] {
            let batch = decode(body);
            assert!(batch.facts().is_empty());
            assert_eq!(batch.unreadable().len(), 1);
            assert_eq!(
                batch.unreadable()[0],
                unreadable_of(body, batch.unreadable()[0].reason().to_owned())
            );
        }
    }
}
