//! What one source told, put together: everything a file of records, or a body of events, says of one
//! call becomes one [`Call`], and of one subagent one [`Subagent`].
//!
//! ```text
//! statement, site, skill, tool calls, answer, notice ─> Telling::call(id) ─────> Call     ┐
//! a commit of a tool call that no response asked for ─> Telling::unasked ──────> Unasked  ├─> Told
//! what started it, what it runs under ────────────────> Telling::subagent(key) > Subagent │
//! what cannot be read ────────────────────────────────> Telling::unread ───────> Unread   ┤
//! what is read, and could not be before ──────────────> Telling::read ─────────> Digest   ┘
//! ```
//!
//! Nothing here asks what is held already: the core joins what each source told, and neither the order
//! nor a source read again changes anything.

use std::collections::{BTreeMap, BTreeSet, HashMap};

use tokenprobe_core::app::intake::Told;
use tokenprobe_core::domain::call::{Call, Path, Unasked, Unread};
use tokenprobe_core::domain::subagent::Subagent;
use tokenprobe_core::domain::words::{
    AgentKey, AgentName, CallId, Digest, Moment, NotAWord, ToolCallId,
};

use crate::adapters::claude_code::provider::names_no_type;
use crate::adapters::shared::unread::{self, UnreadBefore};

/// Adds one to a count that is as long as an input at most.
pub(crate) fn count(count: &mut u64) {
    *count = count.saturating_add(1);
}

/// What one source tells, as it is put together.
#[derive(Clone, Debug)]
pub(crate) struct Telling {
    path: Path,
    calls: BTreeMap<CallId, Call>,
    unasked: Unasked,
    subagents: BTreeMap<AgentKey, Subagent>,
    unread: Vec<Unread>,
    read_since: BTreeSet<Digest>,
}

impl Telling {
    /// Nothing yet, of a source of this path.
    pub(crate) fn new(path: Path) -> Telling {
        Telling {
            path,
            calls: BTreeMap::new(),
            unasked: Unasked::default(),
            subagents: BTreeMap::new(),
            unread: Vec::new(),
            read_since: BTreeSet::new(),
        }
    }

    /// The call of this id, to say more of.
    pub(crate) fn call(&mut self, id: &CallId) -> &mut Call {
        self.calls
            .entry(id.clone())
            .or_insert_with(|| Call::named(id.clone()))
    }

    /// Which of the calls told of so far asked for which tool call.
    pub(crate) fn asked_by(&self) -> HashMap<ToolCallId, CallId> {
        let each = self.calls.values();
        each.flat_map(|call| {
            call.tool_calls()
                .keys()
                .map(|id| (id.clone(), call.id().clone()))
        })
        .collect()
    }

    /// The tool calls of which the source does not say which call asked for them, to say more of.
    pub(crate) fn unasked(&mut self) -> &mut Unasked {
        &mut self.unasked
    }

    /// The subagent of this key, to say more of.
    pub(crate) fn subagent(&mut self, key: &AgentKey) -> &mut Subagent {
        self.subagents
            .entry(key.clone())
            .or_insert_with(|| Subagent::named(key.clone()))
    }

    /// An input that cannot be read, met at `at`: the digest and the size of its bytes, and why. The
    /// reason never quotes it.
    pub(crate) fn unread(&mut self, bytes: &[u8], why: &str, at: Moment) {
        self.unread.extend(unread::input(bytes, why, self.path, at));
    }

    /// An input that was read. When it is one of those that could not be read before, that is told.
    pub(crate) fn read(&mut self, bytes: &[u8], before: &UnreadBefore) {
        self.read_since.extend(before.is_among(bytes));
    }

    /// All of it, for the use case that takes it in.
    pub(crate) fn told(self) -> Told {
        Told {
            calls: self.calls.into_values().collect(),
            unasked: self.unasked,
            // Each call and event of this client says its run.
            strands: Vec::new(),
            subagents: self.subagents.into_values().collect(),
            unread: self.unread,
            read_since: self.read_since,
            // A record and an event say nothing of what was looked at.
            seen: BTreeSet::new(),
        }
    }
}

/// The type of a subagent, as an event or a meta file gives it: none when that says nothing, and an
/// error when it is no word.
pub(crate) fn agent_name(text: &str) -> Result<Option<AgentName>, NotAWord> {
    if names_no_type(text) {
        Ok(None)
    } else {
        AgentName::new(text).map(Some)
    }
}

#[cfg(test)]
mod tests {
    use tokenprobe_core::domain::words::MOST_BYTES;

    use super::*;

    #[test]
    fn what_is_said_of_one_id_is_of_one_call() {
        let mut telling = Telling::new(Path::Record);
        let id = CallId::new("r").expect("a word");
        for tool in ["t", "u", "t"] {
            let tool = tokenprobe_core::domain::words::ToolCallId::new(tool).expect("a word");
            telling.call(&id).asked_for(tool);
        }
        let told = telling.told();
        assert_eq!((told.calls.len(), told.calls[0].tool_calls().len()), (1, 2));
    }

    #[test]
    fn an_unread_input_is_named_by_its_bytes_and_a_long_reason_is_cut_at_a_character() {
        let mut telling = Telling::new(Path::Event);
        telling.unread(b"abc", &"é".repeat(MOST_BYTES), Moment::at(7));
        let told = telling.told();
        let [unread] = told.unread.as_slice() else {
            panic!("one input: {told:?}")
        };
        assert_eq!(
            unread.digest.as_str(),
            "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
        );
        assert_eq!(
            (unread.size, unread.path, unread.at),
            (3, Path::Event, Moment::at(7))
        );
        assert_eq!(unread.why.as_str(), "é".repeat(MOST_BYTES / 2));
    }

    #[test]
    fn a_type_that_names_no_subagent_is_none() {
        assert_eq!(agent_name("custom"), Ok(None));
        assert!(agent_name("Explore").is_ok_and(|name| name.is_some()));
        assert_eq!(agent_name("a\nb"), Err(NotAWord::Control));
    }
}
