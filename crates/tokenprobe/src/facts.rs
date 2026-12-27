//! What the readers of Claude Code's events and records say of a call, as values of the core.
//!
//! The type of a subagent or a reported cost that is no word of the core is left off its call,
//! which keeps its tokens, and is counted as a value that could not be used.

use crate::reader::domain::attributes::AttributeValue;
use crate::reader::domain::measured::Measured;
use crate::reader::domain::observation::{Fact, RunRef, SourcePath};
use crate::reader::ports::{UnreadableInput, Unused};
use sha2::{Digest as _, Sha256};
use tokenprobe_core::domain::call::{CacheWriteSplit, Call, Run, Tokens};
use tokenprobe_core::domain::received::{Path, Received, Unread};
use tokenprobe_core::domain::words::{
    AgentId, AgentName, CallId, Digest, MOST_BYTES, Model, Moment, NotAWord, PromptId, Purpose,
    Reason, ReportedCost, SessionId,
};

/// The attribute the readers keep the type of a subagent under.
const AGENT_NAME: &str = "claude_code.agent_name";
/// What the events say of the type of every subagent they do not name.
const NO_NAME: &str = "custom";
/// The attribute the reader of the events keeps what a call was for under.
const PURPOSE: &str = "claude_code.query_source";
/// The purposes of the calls Claude Code does not write in its session records, as measured with
/// it. A purpose not listed is taken for one it writes, so that a new one is seen as missing.
const NOT_IN_RECORDS: [&str; 3] = ["generate_session_title", "agent_summary", "compact"];

/// Whether Claude Code writes no record of the calls for this purpose.
pub fn is_never_recorded(purpose: &Purpose) -> bool {
    NOT_IN_RECORDS.contains(&purpose.as_str())
}

fn seen<T>(value: &Measured<T>) -> Option<&T> {
    match value {
        Measured::Present(value) => Some(value),
        Measured::Absent(_) => None,
    }
}

fn attribute<'a>(fact: &'a Fact, name: &str) -> Option<&'a str> {
    let mut attributes = fact.attributes().iter();
    let (_, value) = attributes.find(|(held, _)| held.as_str() == name)?;
    match value {
        AttributeValue::Text(text) => Some(text),
        _ => None,
    }
}

/// The call a reader found, and the values of it that could not be used.
fn received(fact: &Fact) -> Result<(Received, Unused), NotAWord> {
    let mut unused = Unused::default();
    let run = match fact.run() {
        RunRef::Main => Run::Main,
        RunRef::Agent { id, .. } => Run::Agent {
            id: AgentId::new(id.as_str())?,
            name: attribute(fact, AGENT_NAME)
                .filter(|name| *name != NO_NAME)
                .and_then(|name| {
                    let word = AgentName::new(name).ok();
                    unused.agent_names = u64::from(word.is_none());
                    word
                }),
        },
    };
    let call = Call {
        id: CallId::new(fact.key().request_id().as_str())?,
        session: SessionId::new(fact.session().as_str())?,
        run,
        prompt: seen(fact.prompt())
            .map(|id| PromptId::new(id.as_str()))
            .transpose()?,
        model: Some(Model::new(fact.model().as_str())?),
        // An empty one says nothing.
        purpose: attribute(fact, PURPOSE)
            .filter(|text| !text.trim().is_empty())
            .and_then(|text| {
                let word = Purpose::new(text).ok();
                unused.purposes = u64::from(word.is_none());
                word
            }),
        at: seen(fact.occurred_at()).map(|at| Moment(at.as_unix_nanos())),
        cost: seen(fact.reported_cost()).and_then(|cost| {
            let word = ReportedCost::new(&cost.to_string()).ok();
            unused.costs = u64::from(word.is_none());
            word
        }),
    };
    let split = seen(fact.cache_write_split());
    let tokens = fact.tokens();
    let received = Received {
        path: match fact.key().path() {
            SourcePath::Event => Path::Event,
            SourcePath::Transcript => Path::Record,
        },
        call,
        tokens: Tokens {
            input: tokens.input(),
            output: tokens.output(),
            cache_read: tokens.cache_read(),
            cache_write: tokens.cache_write(),
            cache_write_split: split.map(|split| CacheWriteSplit {
                five_minutes: split.five_minutes(),
                one_hour: split.one_hour(),
            }),
        },
    };
    Ok((received, unused))
}

/// What a reader found: the calls, and what it could not read.
#[derive(Clone, Default)]
pub struct Found {
    /// The calls.
    pub calls: Vec<Received>,
    /// The inputs that could not be read.
    pub unread: Vec<Unread>,
    /// The values left off these calls here. What the reader itself could not use is on its
    /// batch.
    pub unused: Unused,
}

/// The calls a reader read, and what it could not.
pub fn found(facts: &[Fact], unreadable: &[UnreadableInput], path: Path, at: Moment) -> Found {
    let mut found = Found::default();
    let unread = |digest: &str, size: u64, why: &str| {
        let why = shortened(why);
        Some(Unread {
            digest: Digest::new(digest).ok()?,
            size,
            path,
            why: Reason::new(why).ok()?,
            at,
        })
    };
    for input in unreadable {
        let input = unread(input.digest().as_str(), input.size(), input.reason());
        found.unread.extend(input);
    }
    for fact in facts {
        match received(fact) {
            Ok((call, unused)) => {
                found.calls.push(call);
                found.unused.add(unused);
            }
            Err(why) => {
                // Its bytes are gone; the id tells it from others.
                let id = fact.key().request_id().as_str();
                let digest = Sha256::digest(id);
                let digest: String = digest.iter().map(|byte| format!("{byte:02x}")).collect();
                let why = format!(
                    "a call holds a value that is no word: {why} (the digest is that of its id)"
                );
                found.unread.extend(unread(&digest, 0, &why));
            }
        }
    }
    found
}

/// The start of a text that is no longer than a word may be.
fn shortened(text: &str) -> &str {
    let mut end = text.len().min(MOST_BYTES);
    while !text.is_char_boundary(end) {
        end -= 1;
    }
    &text[..end]
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::reader::domain::attributes::{AttributeName, Attributes};
    use crate::reader::domain::ids::{self, ModelId, RequestId};
    use crate::reader::domain::measured::AbsentReason;
    use crate::reader::domain::observation::{ObservationKey, Parent};
    use crate::reader::domain::tokens::TokenCounts;

    #[test]
    fn values_beside_the_tokens_that_are_no_words_are_left_off_and_counted() {
        let name = AttributeName::try_from(AGENT_NAME).unwrap();
        let purpose = AttributeName::try_from(PURPOSE).unwrap();
        let fact = Fact::new(
            ObservationKey::Event(RequestId::try_from("r").unwrap()),
            ids::SessionId::try_from("s").unwrap(),
            RunRef::Agent {
                id: ids::AgentId::try_from("a").unwrap(),
                parent: Parent::Main,
            },
            Measured::Absent(AbsentReason::NotCarried),
            ModelId::try_from("m").unwrap(),
            Measured::Absent(AbsentReason::NotCarried),
            TokenCounts::new(1, 2, 3, 4),
            Measured::Absent(AbsentReason::NotCarried),
            Measured::Present(format!("0.{}1", "0".repeat(300)).parse().unwrap()),
            Attributes::new(vec![
                (name, AttributeValue::Text("a\nb".to_owned())),
                (purpose, AttributeValue::Text("p".repeat(300))),
            ])
            .unwrap(),
        );
        let found = found(&[fact], &[], Path::Event, Moment(0));
        assert!(found.unread.is_empty());
        assert_eq!((found.calls.len(), found.calls[0].tokens.output), (1, 2));
        assert_eq!(found.calls[0].call.cost, None);
        assert_eq!(found.calls[0].call.purpose, None);
        let unused = found.unused;
        assert_eq!(
            (unused.agent_names, unused.costs, unused.purposes),
            (1, 1, 1)
        );
    }
}
