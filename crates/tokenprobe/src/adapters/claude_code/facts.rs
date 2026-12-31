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

use sha2::{Digest as _, Sha256};
use tokenprobe_core::app::intake::Told;
use tokenprobe_core::domain::call::{Call, Path, Unasked, Unread};
use tokenprobe_core::domain::subagent::Subagent;
use tokenprobe_core::domain::words::{
    AgentKey, AgentName, CallId, Digest, MOST_BYTES, Moment, NotAWord, Reason, ToolCallId,
};

/// Values that were there and could not be used, by kind. What held one was read all the same,
/// without it: its tokens are kept.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Unused {
    /// The types of subagents, as their calls name them.
    pub agent_names: u64,
    /// The ids of subagents that a workflow started, as their records are named for them.
    pub agent_ids: u64,
    /// The addressees of messages to subagents.
    pub addressees: u64,
    /// Reported costs.
    pub costs: u64,
    /// What calls were for, as their events state it.
    pub purposes: u64,
    /// The ways from calls to their prompts, one for each call: a member of a record that only leads
    /// to the prompt, or the prompt id of an event.
    pub ways: u64,
    /// Commits a record says a tool call made, in a form that cannot be used.
    pub commits: u64,
    /// Names of branches, worktrees and repositories that are no word, and members for them of
    /// another type.
    pub sites: u64,
    /// Names of skills that are no word, and members for them of another type: of a response, and of
    /// a tool call that loads one.
    pub skills: u64,
}

impl Unused {
    /// Adds the counts of `other`.
    pub fn add(&mut self, other: Unused) {
        let Unused {
            agent_names,
            agent_ids,
            addressees,
            costs,
            purposes,
            ways,
            commits,
            sites,
            skills,
        } = other;
        for (count, more) in [
            (&mut self.agent_names, agent_names),
            (&mut self.agent_ids, agent_ids),
            (&mut self.addressees, addressees),
            (&mut self.costs, costs),
            (&mut self.purposes, purposes),
            (&mut self.ways, ways),
            (&mut self.commits, commits),
            (&mut self.sites, sites),
            (&mut self.skills, skills),
        ] {
            *count = count.saturating_add(more);
        }
    }
}

/// Adds one to a count that is as long as an input at most.
pub(crate) fn count(count: &mut u64) {
    *count = count.saturating_add(1);
}

/// What one source tells, as it is put together.
#[derive(Debug)]
pub(crate) struct Telling {
    path: Path,
    at: Moment,
    calls: BTreeMap<CallId, Call>,
    unasked: Unasked,
    subagents: BTreeMap<AgentKey, Subagent>,
    unread: Vec<Unread>,
    read_since: BTreeSet<Digest>,
}

impl Telling {
    /// Nothing yet, of a source of this path that is read at `at`.
    pub(crate) fn new(path: Path, at: Moment) -> Telling {
        Telling {
            path,
            at,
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

    /// An input that cannot be read: the digest and the size of its bytes, and why. The reason never
    /// quotes it.
    pub(crate) fn unread(&mut self, bytes: &[u8], why: &str) {
        // A digest is a word, and so is every reason the readers give.
        let (Ok(digest), Ok(why)) = (digest_of(bytes), Reason::new(shortened(why))) else {
            return;
        };
        self.unread.push(Unread {
            digest,
            size: size_of(bytes),
            path: self.path,
            why,
            at: self.at,
        });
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
            subagents: self.subagents.into_values().collect(),
            unread: self.unread,
            read_since: self.read_since,
            // A record and an event say nothing of what was looked at.
            seen: BTreeSet::new(),
        }
    }
}

/// The inputs that could not be read before, by their sizes: only one of the same size is asked for its
/// digest, so that reading a long record costs no digest of each line.
#[derive(Debug, Clone, Default)]
pub(crate) struct UnreadBefore(BTreeMap<u64, BTreeSet<Digest>>);

impl UnreadBefore {
    pub(crate) fn of(unread: &[Unread]) -> UnreadBefore {
        let mut sizes: BTreeMap<u64, BTreeSet<Digest>> = BTreeMap::new();
        for one in unread {
            let of_size = sizes.entry(one.size).or_default();
            of_size.insert(one.digest.clone());
        }
        UnreadBefore(sizes)
    }

    /// The digest of these bytes, when they are one of them.
    fn is_among(&self, bytes: &[u8]) -> Option<Digest> {
        let of_size = self.0.get(&size_of(bytes))?;
        let digest = digest_of(bytes).ok()?;
        of_size.contains(&digest).then_some(digest)
    }
}

/// The name an input that cannot be read is kept by.
fn digest_of(bytes: &[u8]) -> Result<Digest, NotAWord> {
    let digest: String = Sha256::digest(bytes)
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect();
    Digest::new(&digest)
}

fn size_of(bytes: &[u8]) -> u64 {
    u64::try_from(bytes.len()).unwrap_or(u64::MAX)
}

/// The start of a text that is no longer than a word may be.
fn shortened(text: &str) -> &str {
    let mut end = text.len().min(MOST_BYTES);
    while !text.is_char_boundary(end) {
        end -= 1;
    }
    &text[..end]
}

/// What the events say of the type of every subagent they do not name.
const NO_NAME: &str = "custom";

/// The type of a subagent, as an event or a meta file gives it: none when that says nothing, and an
/// error when it is no word.
pub(crate) fn agent_name(text: &str) -> Result<Option<AgentName>, NotAWord> {
    if text == NO_NAME {
        Ok(None)
    } else {
        AgentName::new(text).map(Some)
    }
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_is_said_of_one_id_is_of_one_call() {
        let mut telling = Telling::new(Path::Record, Moment::at(0));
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
        let mut telling = Telling::new(Path::Event, Moment::at(7));
        telling.unread(b"abc", &"é".repeat(MOST_BYTES));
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
