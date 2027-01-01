//! One request body of the log export, in the OTLP JSON encoding, as far as its form goes (ADR-4,
//! ADR-5, ADR-42).
//!
//! ```text
//! body bytes
//!   │  not JSON, not an object, no `resourceLogs` array, an entry on the way to the
//!   │  records that is not an object ────────────────────> why the body cannot be read
//!   v
//! resourceLogs[] ─> resource.attributes[]
//!                └> scopeLogs[] ─> logRecords[]     each kept as its own raw text
//! ```
//!
//! The encoding of an attribute is `{"key": text, "value": {"stringValue" | "intValue" |
//! "doubleValue" | "boolValue" | "arrayValue": ...}}`, with exactly one of these in the value. An
//! `intValue` and a `timeUnixNano` are read from a JSON number and from a JSON string of digits.
//!
//! Invariants:
//!
//! - Of a record the keys of its attributes are read, and the value only of those a [`Key`] of the
//!   reader names, when it is asked for.
//! - A reason names a key of the reader and quotes no value.

use std::collections::{HashMap, HashSet};
use std::hash::Hash;

use serde::Deserialize;
use serde::de::IgnoredAny;
use serde_json::value::RawValue;
use tokenprobe_core::domain::words::{Moment, NotAWord};

use crate::adapters::wire::json::{Member, Obj, opens_an_object};

// ---- the envelope -------------------------------------------------------

#[derive(Deserialize, Default)]
#[serde(default, rename_all = "camelCase")]
struct Body {
    resource_logs: Option<Vec<Obj<ResourceLogs>>>,
}

#[derive(Deserialize, Default)]
#[serde(default, rename_all = "camelCase")]
struct ResourceLogs {
    resource: Option<Obj<ResourceOf>>,
    scope_logs: Option<Vec<Obj<ScopeLogs>>>,
}

#[derive(Deserialize, Default)]
#[serde(default)]
struct ResourceOf {
    attributes: Option<Vec<Box<RawValue>>>,
}

#[derive(Deserialize, Default)]
#[serde(default, rename_all = "camelCase")]
struct ScopeLogs {
    log_records: Option<Vec<Box<RawValue>>>,
}

/// One resource of a body, its attributes and its records as they were written.
pub(crate) struct Resource {
    pub(crate) attributes: Vec<Box<RawValue>>,
    pub(crate) records: Vec<Box<RawValue>>,
}

impl From<ResourceLogs> for Resource {
    fn from(logs: ResourceLogs) -> Resource {
        let attributes = logs.resource.and_then(|Obj(resource)| resource.attributes);
        let scopes = logs.scope_logs.into_iter().flatten();
        let records = scopes.filter_map(|Obj(scope)| scope.log_records).flatten();
        Resource {
            attributes: attributes.unwrap_or_default(),
            records: records.collect(),
        }
    }
}

/// The resources of a body, or why it cannot be read as a delivery.
pub(crate) fn resources(body: &[u8]) -> Result<Vec<Resource>, String> {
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
        })) => Ok(list.into_iter().map(|Obj(logs)| logs.into()).collect()),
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

// ---- one record ----------------------------------------------------------

/// What a log record is read for: its time, and its attributes, kept as raw text so that no value is
/// read before its key is known to be wanted.
#[derive(Deserialize, Default)]
#[serde(default, rename_all = "camelCase")]
struct LogRecord {
    time_unix_nano: Option<Box<RawValue>>,
    attributes: Option<Vec<Box<RawValue>>>,
}

/// One record of a resource.
pub(crate) struct Record {
    /// Its time as it was written.
    pub(crate) time: Option<Box<RawValue>>,
    /// Its attributes; none when it has no list of them, which is not an empty one.
    pub(crate) attributes: Option<Vec<Box<RawValue>>>,
}

/// Reads a record as it was written, or why it cannot be read as one.
pub(crate) fn record(written: &RawValue) -> Result<Record, String> {
    let Obj(record) = serde_json::from_str::<Obj<LogRecord>>(written.get()).map_err(|_| {
        "the record is not a JSON object, or a member of it has an unexpected shape".to_owned()
    })?;
    Ok(Record {
        time: record.time_unix_nano,
        attributes: record.attributes,
    })
}

// ---- values --------------------------------------------------------------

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
pub(crate) enum Encoding {
    Text,
    Int,
    Double,
    Bool,
    Array,
}

/// A value in exactly one of the encodings.
pub(crate) struct Value {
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
    pub(crate) fn number_text(&self) -> Option<String> {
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

/// The keys one reader asks for: of every other attribute the key alone is looked at.
pub(crate) trait Key: Copy + Eq + Hash + 'static {
    const ALL: &'static [Self];
    /// The key as the provider writes it.
    fn name(self) -> &'static str;
}

/// Defines the keys of a reader, as its enum `Key`, from one list, so that one cannot be scanned and
/// have no name.
macro_rules! keys {
    ($($variant:ident => $name:literal),+ $(,)?) => {
        /// The attributes whose values are read.
        #[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
        enum Key {
            $($variant),+
        }

        impl $crate::adapters::wire::otlp::Key for Key {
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
pub(crate) use keys;

/// The reason for an attribute that cannot be scanned.
pub(crate) const UNSCANNABLE: &str = "an attribute has no key that is text";

/// The reason for a key of the reader that is there twice.
pub(crate) fn twice<K: Key>(key: K) -> String {
    format!("`{}` appears more than once", key.name())
}

/// The attributes a reader asks for, of a record or a resource. Nothing is read of a value before it
/// is asked for.
pub(crate) struct Attributes<K> {
    wanted: HashMap<K, Box<RawValue>>,
    repeated: Vec<String>,
    /// Whether an attribute was not an object with a key that is text.
    unscannable: bool,
}

impl<K: Key> Attributes<K> {
    /// Reads the key of each attribute, keeps the raw text of those `K` names, and notes each key met
    /// a second time and each attribute that has no key.
    pub(crate) fn of(written: &[Box<RawValue>]) -> Attributes<K> {
        let mut seen: HashSet<String> = HashSet::new();
        let mut scanned = Attributes {
            wanted: HashMap::new(),
            repeated: Vec::new(),
            unscannable: false,
        };
        for raw in written {
            let Ok(Obj(KeyOf {
                key: Member::Is(key),
            })) = serde_json::from_str(raw.get())
            else {
                scanned.unscannable = true;
                continue;
            };
            if !seen.insert(key.clone()) {
                scanned.repeated.push(key);
            } else if let Some(known) = K::ALL.iter().find(|known| known.name() == key) {
                scanned.wanted.insert(*known, raw.clone());
            }
        }
        scanned
    }

    /// Whether an attribute was not an object with a key that is text.
    pub(crate) fn is_unscannable(&self) -> bool {
        self.unscannable
    }

    /// The reason for the first key that was met a second time, whether `K` names it or not; none
    /// when none was. A key that is not known is not quoted.
    pub(crate) fn why_repeated(&self) -> Option<String> {
        let repeated = self.repeated.first()?;
        Some(match K::ALL.iter().find(|known| known.name() == repeated) {
            Some(known) => twice(*known),
            None => "an attribute key appears more than once".to_owned(),
        })
    }

    pub(crate) fn is_repeated(&self, key: K) -> bool {
        self.repeated.iter().any(|repeated| repeated == key.name())
    }

    /// The value of the attribute `key`: none when it is not there.
    pub(crate) fn value(&self, key: K) -> Result<Option<Value>, String> {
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

    pub(crate) fn text(&self, key: K) -> Result<Option<String>, String> {
        let text = |value: Value| {
            value
                .text()
                .ok_or_else(|| format!("`{}` is not text", key.name()))
        };
        self.value(key)?.map(text).transpose()
    }

    pub(crate) fn integer(&self, key: K) -> Result<Option<i128>, String> {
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

    pub(crate) fn count(&self, key: K) -> Result<Option<u64>, String> {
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

    pub(crate) fn required_count(&self, key: K) -> Result<u64, String> {
        self.count(key)?.ok_or_else(|| missing(key))
    }

    /// The word the attribute `key` holds: none when it is not there.
    pub(crate) fn word<T>(
        &self,
        key: K,
        of: fn(&str) -> Result<T, NotAWord>,
    ) -> Result<Option<T>, String> {
        let word = |text: String| {
            let refused = |why| format!("`{}` cannot be used: {}", key.name(), no_word(why));
            of(&text).map_err(refused)
        };
        self.text(key)?.map(word).transpose()
    }

    pub(crate) fn required_word<T>(
        &self,
        key: K,
        of: fn(&str) -> Result<T, NotAWord>,
    ) -> Result<T, String> {
        self.word(key, of)?.ok_or_else(|| missing(key))
    }

    /// The word the one attribute `key` holds: none when it is not there, is there twice, or holds
    /// what is no word. Which of these it is makes no difference: it ties nothing, and is counted.
    pub(crate) fn sole_word<T>(&self, key: K, of: fn(&str) -> Result<T, NotAWord>) -> Option<T> {
        if self.is_repeated(key) {
            return None;
        }
        self.word(key, of).ok().flatten()
    }
}

/// The reason for an attribute that is not there.
pub(crate) fn missing<K: Key>(key: K) -> String {
    format!("`{}` is missing", key.name())
}

/// Why a text is no word, to follow the name of the member that holds it.
pub(crate) fn no_word(why: NotAWord) -> &'static str {
    match why {
        NotAWord::Empty => "it is empty",
        NotAWord::TooLong => "it is longer than a word may be",
        NotAWord::Control => "it holds a control character",
        NotAWord::Padded => "it has space before or after it",
        NotAWord::NotAHash => "it is no hash of a commit",
    }
}

// ---- values, checked ----------------------------------------------------

/// The time of a record. A time of zero is one the provider did not know, which is absent.
pub(crate) fn time_of(raw: Option<&RawValue>) -> Result<Option<Moment>, String> {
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

#[cfg(test)]
mod tests {
    use super::*;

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
}
