//! What the readers of Claude Code's events and records say of a call, as values of the core.

use crate::reader::domain::attributes::AttributeValue;
use crate::reader::domain::measured::Measured;
use crate::reader::domain::observation::{Fact, RunRef, SourcePath};
use crate::reader::ports::UnreadableInput;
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

/// The call a reader found.
fn received(fact: &Fact) -> Result<Received, NotAWord> {
    let run = match fact.run() {
        RunRef::Main => Run::Main,
        RunRef::Agent { id, .. } => Run::Agent {
            id: AgentId::new(id.as_str())?,
            name: attribute(fact, AGENT_NAME)
                .filter(|name| *name != NO_NAME)
                .map(AgentName::new)
                .transpose()?,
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
        purpose: attribute(fact, PURPOSE).and_then(|text| Purpose::new(text).ok()),
        at: seen(fact.occurred_at()).map(|at| Moment(at.as_unix_nanos())),
        cost: seen(fact.reported_cost())
            .map(|cost| ReportedCost::new(&cost.to_string()))
            .transpose()?,
    };
    let split = seen(fact.cache_write_split());
    let tokens = fact.tokens();
    Ok(Received {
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
    })
}

/// What a reader found: the calls, and what it could not read.
#[derive(Clone, Default)]
pub struct Found {
    /// The calls.
    pub calls: Vec<Received>,
    /// The inputs that could not be read.
    pub unread: Vec<Unread>,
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
            Ok(call) => found.calls.push(call),
            Err(why) => {
                // Its bytes are gone; the id tells it from others.
                let id = fact.key().request_id().as_str();
                let digest = Sha256::digest(id);
                let digest: String = digest.iter().map(|byte| format!("{byte:02x}")).collect();
                let why = format!("a call holds a value that is no word: {why}");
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
