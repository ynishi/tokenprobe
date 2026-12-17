//! What the hooks of one tool call saw, as values: the mark kept before the call
//! and the sighting made after it, and the rules that work on them (ADR-60,
//! ADR-61, ADR-66, ADR-70, ADR-71, ADR-75).
//!
//! The module does not read a journal, resolve a short hash or tell a clock: the
//! outcomes of the journals ([`JournalSpans`]) and the repository's answers
//! ([`HashLookup`]) are carried in as the edge made them. What a sighting claims
//! is worked out here, by [`SightingContent::claims`]; the values it returns are
//! in [`evidence`](super::evidence), and the whole picture is in the module
//! [`link`](super).
//!
//! ```text
//! HeadMark { key, marks }                the hook before the call (TERM-4)
//!   compare(other) --> Same | Differs(Key?, Journal(id)*)
//!
//! CommitSighting { seen_at, content }    the hook after the call (TERM-24)
//!   content: SightingContent { run, call }
//!     claims()   --> SightingClaims
//!     compare()  --> Same | Differs(Run | Call | End | Span)*
//!     identity() --> ByCall(CallKey) | ByContent(&SightingContent)
//!     journals() --> NoCallId | NoMark | MarkElsewhere | RepositoryUnread
//!                    | Read(&JournalSpans)
//!     keeping()  --> Keep | Empty                              (ADR-75)
//!   name()       --> Identified(CallKey) | Unidentified { run, seen_at }
//! ```
//!
//! Invariants, besides those of the module [`link`](super):
//!
//! - Two sightings are compared by their content alone, so no function lists a
//!   field it does not compare.
//! - Whether a sighting is worth keeping is [`SightingContent::keeping`] alone
//!   (ADR-75).
//! - A [`HeadMark`] holds the marks of every journal, as [`HeadMarks`] does: its
//!   comparison is of the key and of each journal.
//!
//! The constructors take their values as they are: any combination of fields is
//! something a hook can see, so none is refused.

use std::collections::btree_map::Entry;
use std::collections::{BTreeMap, BTreeSet};

use crate::domain::commit::{CommitHash, EntryKind, HashLookup, Resolved, ShortHash};
use crate::domain::compare::Comparison;
use crate::domain::ids::{SessionId, ToolCallId};
use crate::domain::journal::{
    HeadMarks, JournalId, JournalReading, JournalSpans, Lost, NoPositionAtMark, NotRead, NowState,
    PlacedEntry, Unread,
};
use crate::domain::nonempty::NonEmpty;
use crate::domain::observation::SeenRun;
use crate::domain::time::Timestamp;

use super::evidence::{Evidence, ShortClaim, SightingClaims};

/// The key of a mark, and the identity of a sighting that has the id of its call:
/// the session and the id of the tool call (ADR-60, ADR-61).
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct CallKey {
    session: SessionId,
    call: ToolCallId,
}

impl CallKey {
    /// The key of the call `call` of `session`.
    pub fn new(session: SessionId, call: ToolCallId) -> CallKey {
        Self { session, call }
    }

    /// The session of the call.
    pub fn session(&self) -> &SessionId {
        &self.session
    }

    /// The id of the tool call.
    pub fn call(&self) -> &ToolCallId {
        &self.call
    }
}

/// What the hook before a tool call kept (TERM-4: a mark kept before a tool
/// call): its key, the session and the id of the call, and the mark of every
/// journal of the repository (ADR-61). A mark has no time, so nothing in it is
/// left out of a comparison.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HeadMark {
    key: CallKey,
    marks: HeadMarks,
}

impl HeadMark {
    /// The mark kept under `key`.
    pub fn new(key: CallKey, marks: HeadMarks) -> HeadMark {
        Self { key, marks }
    }

    /// The key the mark is found again by.
    pub fn key(&self) -> &CallKey {
        &self.key
    }

    /// The mark of every journal of the repository.
    pub fn marks(&self) -> &HeadMarks {
        &self.marks
    }

    /// Compares two marks and names everything that differs (ADR-43, ADR-71): the
    /// key, and every journal marked in one and not the other or marked
    /// otherwise.
    ///
    /// A different key is a difference like any other, as
    /// [`Fact::compare`](crate::domain::observation::Fact::compare) lists
    /// `FactField::Key`, not an error: the caller decides what two marks under
    /// different keys mean.
    pub fn compare(&self, other: &HeadMark) -> Comparison<MarkField> {
        let mut differing = BTreeSet::new();
        if self.key != other.key {
            differing.insert(MarkField::Key);
        }
        let ours = self.marks.marks();
        let theirs = other.marks.marks();
        let journals: BTreeSet<&JournalId> = ours.keys().chain(theirs.keys()).collect();
        for journal in journals {
            if ours.get(journal) != theirs.get(journal) {
                differing.insert(MarkField::Journal(*journal));
            }
        }
        Comparison::of(differing)
    }
}

/// One thing in which two marks can differ.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum MarkField {
    /// The key: the session or the id of the call.
    Key,
    /// The mark of this journal, or whether it is marked at all.
    Journal(JournalId),
}

/// What the hook saw after one tool call (TERM-24): an observation, kept as
/// received (ADR-66). When it was seen is held apart from what was seen, which
/// alone is compared and claimed from (ADR-71), as an
/// [`Observation`](crate::domain::observation::Observation) holds its id apart
/// from its [`Fact`](crate::domain::observation::Fact).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CommitSighting {
    seen_at: Timestamp,
    content: SightingContent,
}

impl CommitSighting {
    /// The sighting of `content`, seen at `seen_at`.
    pub fn new(seen_at: Timestamp, content: SightingContent) -> CommitSighting {
        Self { seen_at, content }
    }

    /// When the hook looked.
    pub fn seen_at(&self) -> Timestamp {
        self.seen_at
    }

    /// What the hook saw: the part that is compared and claimed from.
    pub fn content(&self) -> &SightingContent {
        &self.content
    }

    /// How the sighting is named where what it claims is reported: made from
    /// [`SightingContent::identity`] and, for one identified by its content, the
    /// time it was seen.
    pub fn name(&self) -> SightingName {
        match self.content.identity() {
            SightingIdentity::ByCall(key) => SightingName::Identified(key),
            SightingIdentity::ByContent(content) => SightingName::Unidentified {
                run: content.run().clone(),
                seen_at: self.seen_at,
            },
        }
    }
}

/// What the hook saw, without when: the part of a sighting that is compared
/// (ADR-43, ADR-71), that names a sighting without the id of its call (ADR-60),
/// and that claims.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SightingContent {
    run: SeenRun,
    call: SightedCall,
}

impl SightingContent {
    /// The content of a sighting made in `run`.
    pub fn new(run: SeenRun, call: SightedCall) -> SightingContent {
        Self { run, call }
    }

    /// The run the hook named.
    pub fn run(&self) -> &SeenRun {
        &self.run
    }

    /// What the hook saw of the call.
    pub fn call(&self) -> &SightedCall {
        &self.call
    }

    /// What the sighting claims: the one rule (ADR-61, ADR-63, ADR-70).
    ///
    /// Each commit gets one [`Evidence`]:
    ///
    /// | call | named in the output | among the entries added | evidence |
    /// |---|---|---|---|
    /// | succeeded | yes | yes | `NamedAndAdded` |
    /// | succeeded | yes | no | `NamedOnly` |
    /// | succeeded | no | yes | `AddedOnly` |
    /// | failed | not read | yes | `AddedInFailedCall` |
    ///
    /// A commit that is neither named nor added is not claimed. The entries added
    /// are those [`JournalSpans::added`] reads as added, without the entries that
    /// only moved HEAD (ADR-70). A printed short hash that names no commit is a
    /// [`ShortClaim`], one for each short hash, the first printed.
    pub fn claims(&self) -> SightingClaims {
        let (named, shorts) = self.printed();
        let mut held: BTreeMap<CommitHash, (PlacedEntry, Vec<PlacedEntry>)> = BTreeMap::new();
        for placed in self.held_entries() {
            match held.entry(placed.entry().new_commit().clone()) {
                Entry::Vacant(slot) => {
                    slot.insert((placed, Vec::new()));
                }
                Entry::Occupied(mut slot) => slot.get_mut().1.push(placed),
            }
        }
        let mut claimed = named.clone();
        claimed.extend(held.keys().cloned());
        let mut commits = BTreeMap::new();
        for commit in claimed {
            let is_named = named.contains(&commit);
            let held_here = held
                .remove(&commit)
                .map(|(head, tail)| NonEmpty::with_head(head, tail));
            if let Some(evidence) = evidence_of(self.call.end(), is_named, held_here) {
                commits.insert(commit, evidence);
            }
        }
        SightingClaims::new(commits, shorts)
    }

    /// Every field in which two contents differ (ADR-43, ADR-71), in the order the
    /// fields are declared; none is [`Comparison::Same`].
    ///
    /// The time a sighting was seen is not a field of the content, so it is never
    /// compared.
    pub fn compare(&self, other: &SightingContent) -> Comparison<SightingField> {
        let mut differing = BTreeSet::new();
        if self.run != other.run {
            differing.insert(SightingField::Run);
        }
        if self.call.id() != other.call.id() {
            differing.insert(SightingField::Call);
        }
        if self.call.end() != other.call.end() {
            differing.insert(SightingField::End);
        }
        if self.call.span() != other.call.span() {
            differing.insert(SightingField::Span);
        }
        Comparison::of(differing)
    }

    /// What identifies the sighting (ADR-60): its key when the hook input carried
    /// the id of the call, else its content. The one place this is decided.
    pub fn identity(&self) -> SightingIdentity<'_> {
        match &self.call {
            SightedCall::Identified { id, .. } => {
                SightingIdentity::ByCall(CallKey::new(self.run.session().clone(), id.clone()))
            }
            SightedCall::Unidentified { .. } => SightingIdentity::ByContent(self),
        }
    }

    /// Whether the sighting read the journals, and what they said (ADR-61): the
    /// one match on [`SightedCall`] and [`CallSpan`] for it. The entries a
    /// sighting holds, whether it is kept and the counts of what was not read are
    /// made from it.
    pub fn journals(&self) -> JournalsRead<'_> {
        match &self.call {
            SightedCall::Unidentified { .. } => JournalsRead::NoCallId,
            SightedCall::Identified { span, .. } => match span {
                CallSpan::NoMark => JournalsRead::NoMark,
                CallSpan::MarkElsewhere => JournalsRead::MarkElsewhere,
                CallSpan::RepositoryUnread => JournalsRead::RepositoryUnread,
                CallSpan::Journals(spans) => JournalsRead::Read(spans),
            },
        }
    }

    /// Whether the sighting is worth keeping (ADR-75): the one place this is
    /// decided.
    ///
    /// It is [`Keeping::Keep`] when any of these holds, and [`Keeping::Empty`]
    /// when none does:
    ///
    /// 1. The output of a call that succeeded named a short hash, answered or
    ///    not.
    /// 2. [`JournalSpans::added`] reads an entry of any kind, a move of HEAD
    ///    included, in a call that succeeded or failed.
    /// 3. Something that could hide a commit could not be told, by
    ///    [`SightingContent::journals`]:
    ///
    ///    | journals | could not be told |
    ///    |---|---|
    ///    | `NoCallId` | never: the call is kept for 1 alone |
    ///    | `NoMark`, `MarkElsewhere`, `RepositoryUnread` | always |
    ///    | `Read` | when a journal gave the call no span for a reason in the next table |
    ///
    ///    | a journal gave no span, [`Unread`] | could not be told |
    ///    |---|---|
    ///    | `Kept(Lost(TooShort))`, `Kept(Lost(EntryDiffers))`, `Kept(WorktreeGone)`, `Kept(OffNow)`, `Kept(Unreadable)` | yes |
    ///    | `NoPosition(Unreadable)`, `Unmarked(Unreadable)` | yes |
    ///    | `NoPosition(Off)`, `NoPosition(NoEntries)`, `Unmarked(On)` | no |
    ///
    /// From a journal in one of the last three states nothing added during the
    /// call is read (ADR-61), so a commit made there is drawn from the output
    /// only and the state is no count worth keeping (ADR-75).
    pub fn keeping(&self) -> Keeping {
        if self.names_a_short_hash() || self.adds_an_entry() || self.leaves_untold() {
            Keeping::Keep
        } else {
            Keeping::Empty
        }
    }

    /// Whether the output of a call that succeeded named a short hash.
    fn names_a_short_hash(&self) -> bool {
        match self.call.end() {
            CallEnd::Succeeded(printed) => !printed.is_empty(),
            CallEnd::Failed => false,
        }
    }

    /// Whether an entry of any kind was read as added.
    fn adds_an_entry(&self) -> bool {
        match self.journals() {
            JournalsRead::NoCallId
            | JournalsRead::NoMark
            | JournalsRead::MarkElsewhere
            | JournalsRead::RepositoryUnread => false,
            JournalsRead::Read(spans) => !spans.added().is_empty(),
        }
    }

    /// Whether something that could hide a commit could not be told.
    fn leaves_untold(&self) -> bool {
        match self.journals() {
            JournalsRead::NoCallId => false,
            JournalsRead::NoMark | JournalsRead::MarkElsewhere | JournalsRead::RepositoryUnread => {
                true
            }
            JournalsRead::Read(spans) => spans
                .readings()
                .into_iter()
                .any(|(_, reading)| journal_left_untold(reading)),
        }
    }

    /// The entries read as added that add a commit: the one match on the kind of
    /// an entry (ADR-70).
    ///
    /// Empty for a sighting without the id of its call, whose call found no mark,
    /// found one taken in another repository or could not read the repository: no
    /// journal was read.
    fn held_entries(&self) -> Vec<PlacedEntry> {
        let spans = match self.journals() {
            JournalsRead::NoCallId
            | JournalsRead::NoMark
            | JournalsRead::MarkElsewhere
            | JournalsRead::RepositoryUnread => return Vec::new(),
            JournalsRead::Read(spans) => spans,
        };
        spans
            .added()
            .into_iter()
            .filter(|placed| match placed.entry().kind() {
                EntryKind::Amend { .. } | EntryKind::Other { .. } => true,
                EntryKind::Moved { .. } => false,
            })
            .collect()
    }

    /// The commits the output names, and a claim for each printed short hash that
    /// names none, the first printed of each (ADR-60). A call that failed has no
    /// output read.
    fn printed(&self) -> (BTreeSet<CommitHash>, Vec<ShortClaim>) {
        let mut named = BTreeSet::new();
        let mut shorts: Vec<ShortClaim> = Vec::new();
        let CallEnd::Succeeded(printed) = self.call.end() else {
            return (named, shorts);
        };
        for item in printed {
            let claim = match item {
                Printed::Answered(lookup) => match lookup.resolve() {
                    Resolved::One(commit) => {
                        named.insert(commit);
                        continue;
                    }
                    Resolved::Unresolved(why) => ShortClaim::Unresolved {
                        short: lookup.asked().clone(),
                        why,
                    },
                },
                Printed::Unanswered(short) => ShortClaim::Unanswered(short.clone()),
            };
            if shorts.iter().all(|kept| kept.short() != claim.short()) {
                shorts.push(claim);
            }
        }
        (named, shorts)
    }
}

/// The evidence of one commit: the one place a call's end, whether the output
/// names the commit and the entries added that hold it are put together.
///
/// `None` when the commit is neither named nor added, and for a call that failed
/// whatever is named: its output is not read.
fn evidence_of(
    end: &CallEnd,
    named: bool,
    held: Option<NonEmpty<PlacedEntry>>,
) -> Option<Evidence> {
    match (end, named, held) {
        (CallEnd::Succeeded(_), true, Some(held)) => Some(Evidence::NamedAndAdded(held)),
        (CallEnd::Succeeded(_), true, None) => Some(Evidence::NamedOnly),
        (CallEnd::Succeeded(_), false, Some(held)) => Some(Evidence::AddedOnly(held)),
        (CallEnd::Succeeded(_), false, None) => None,
        (CallEnd::Failed, _, Some(held)) => Some(Evidence::AddedInFailedCall(held)),
        (CallEnd::Failed, _, None) => None,
    }
}

/// Whether a journal that was read for the call, or gave it no span, left
/// something that could hide a commit untold: the one match on [`Unread`] and the
/// reasons in it for [`SightingContent::keeping`]. No arm is a catch-all, so a
/// new state of a journal fails to compile here.
fn journal_left_untold(reading: JournalReading) -> bool {
    match reading {
        JournalReading::Read => false,
        JournalReading::Unread(why) => match why {
            Unread::Kept(not_read) => match not_read {
                NotRead::Lost(Lost::TooShort | Lost::EntryDiffers)
                | NotRead::WorktreeGone
                | NotRead::OffNow
                | NotRead::Unreadable => true,
            },
            Unread::NoPosition(at_mark) => match at_mark {
                NoPositionAtMark::Off | NoPositionAtMark::NoEntries => false,
                NoPositionAtMark::Unreadable => true,
            },
            Unread::Unmarked(state) => match state {
                NowState::On => false,
                NowState::Unreadable => true,
            },
        },
    }
}

/// What identifies a sighting (ADR-60). Two identities are equal when they name
/// the same call, or when the contents are equal: what the sightings hold other
/// than the time they were seen (ADR-60, ADR-71).
///
/// It borrows the content: a store names a sighting without the id of its call by
/// a digest made from the content, and reads it only for that.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SightingIdentity<'a> {
    /// The session and the id of the call.
    ByCall(CallKey),
    /// The content itself; the store names it by a digest of this content.
    ByContent(&'a SightingContent),
}

/// Whether the hook input carried the id of the tool call.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SightedCall {
    /// With the id: the mark can be looked for.
    Identified {
        /// The id of the tool call.
        id: ToolCallId,
        /// How the call ended, and what its output named.
        end: CallEnd,
        /// What the journals said after the call.
        span: CallSpan,
    },
    /// Without it: no mark can be found, so nothing is read from the journals, and
    /// every commit drawn from it is an estimate (ADR-61).
    Unidentified {
        /// How the call ended, and what its output named.
        end: CallEnd,
    },
}

impl SightedCall {
    /// The id of the tool call, when the hook input carried it.
    fn id(&self) -> Option<&ToolCallId> {
        match self {
            Self::Identified { id, .. } => Some(id),
            Self::Unidentified { .. } => None,
        }
    }

    /// How the call ended.
    fn end(&self) -> &CallEnd {
        match self {
            Self::Identified { end, .. } | Self::Unidentified { end } => end,
        }
    }

    /// What the journals said, when the call has the id a mark is found by.
    fn span(&self) -> Option<&CallSpan> {
        match self {
            Self::Identified { span, .. } => Some(span),
            Self::Unidentified { .. } => None,
        }
    }
}

/// What was read from the journals for the call.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CallSpan {
    /// No mark was found for the call: the journals were not read (ADR-61).
    NoMark,
    /// A mark was found for the call, and it was taken in another repository
    /// ([`MarkOrigin::Elsewhere`](crate::domain::journal::MarkOrigin::Elsewhere)):
    /// this repository's journals were not read (ADR-75).
    MarkElsewhere,
    /// A mark was found for the call, and the repository could not be read at the
    /// hook after it: neither where the mark was taken nor what any journal says
    /// could be told, so no journal is said to have been read or not (ADR-75).
    RepositoryUnread,
    /// What each journal said after the call (ADR-68).
    Journals(JournalSpans),
}

/// Whether a sighting read the journals, and what they said (ADR-61): made by
/// [`SightingContent::journals`] alone.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum JournalsRead<'a> {
    /// The hook input had no id of the call: no mark can be found.
    NoCallId,
    /// The call found no mark.
    NoMark,
    /// The call found a mark taken in another repository: no journal was read
    /// (ADR-75).
    MarkElsewhere,
    /// The call found a mark and the repository could not be read: no journal was
    /// read (ADR-75).
    RepositoryUnread,
    /// What each journal said after the call.
    Read(&'a JournalSpans),
}

/// Whether a sighting is worth keeping (ADR-75): made by
/// [`SightingContent::keeping`] alone.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Keeping {
    /// It names a short hash, adds an entry, or leaves something that could hide
    /// a commit untold.
    Keep,
    /// It has none of these: it would claim nothing and say nothing that is
    /// counted.
    Empty,
}

/// How the call ended, as the hook after it was named (ADR-61).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CallEnd {
    /// PostToolUse: the output was read for short hashes (ADR-60), in the order
    /// printed.
    Succeeded(Vec<Printed>),
    /// PostToolUseFailure: the output is not read.
    Failed,
}

/// One short hash found in the output, with what the repository answered.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Printed {
    /// The repository's answer (ADR-60); it holds the short hash asked.
    Answered(HashLookup),
    /// The repository's answer could not be read as an answer to this short hash
    /// (`HashLookupError`), or the repository could not be asked; the short hash
    /// is kept, not dropped.
    Unanswered(ShortHash),
}

/// How a sighting is named where what it claims is reported (REQ-27).
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum SightingName {
    /// By its key, the session of its run and the id of its call: its identity
    /// (ADR-60).
    Identified(CallKey),
    /// By its run and when it was seen. Not its identity (ADR-60 identifies it by
    /// its content), only a name to report it by.
    Unidentified {
        /// The run the hook named.
        run: SeenRun,
        /// When the hook looked.
        seen_at: Timestamp,
    },
}

impl SightingName {
    /// The session of the sighting's run: the one place a name is read for its
    /// session, so a range of one session picks the sightings the same way
    /// whichever way they are named.
    pub fn session(&self) -> &SessionId {
        match self {
            Self::Identified(key) => key.session(),
            Self::Unidentified { run, .. } => run.session(),
        }
    }
}

/// One field of a sighting's content, the unit of comparison between two
/// (ADR-43).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum SightingField {
    /// The run the hook named.
    Run,
    /// The id of the call, or that there is none.
    Call,
    /// How the call ended, with the short hashes and the answers.
    End,
    /// What the journals said after the call, or that nothing was read for it: no
    /// mark, a mark of another repository, or a repository that could not be
    /// read.
    Span,
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::domain::commit::fixtures::{amended, checked_out, commit, made, object, short_of};
    use crate::domain::commit::{Candidate, JournalEntry, ObjectHash, UnresolvedReason};
    use crate::domain::journal::fixtures::placed;
    use crate::domain::journal::{
        JournalMark, JournalPlace, JournalsNow, NoPositionAtMark, Position, Tail,
    };
    use crate::domain::link::evidence::Strength;
    use crate::domain::link::links::fixtures::{gained, spans_from};
    use crate::domain::observation::SeenPlace;
    use std::num::NonZeroU64;

    fn session(text: &str) -> SessionId {
        SessionId::try_from(text).expect("a valid session id")
    }

    fn tool(text: &str) -> ToolCallId {
        ToolCallId::try_from(text).expect("a valid tool call id")
    }

    fn journal(byte: u8) -> JournalId {
        JournalId::from_sha256(&[byte; 32])
    }

    fn place(n: u64) -> JournalPlace {
        JournalPlace::new(NonZeroU64::new(n).expect("a place is 1 or more"))
    }

    fn run(text: &str) -> SeenRun {
        SeenRun::new(session(text), SeenPlace::Main)
    }

    fn at(nanos: i64) -> Timestamp {
        Timestamp::from_unix_nanos(nanos)
    }

    /// The entry every journal of a test has at its position, at place 3.
    fn newest() -> JournalEntry {
        made(Some(1), 2)
    }

    fn kept_at_three() -> JournalMark {
        JournalMark::Kept(Position::new(place(3), newest()))
    }

    /// What the journals said when each `(journal, entries)` held its position and
    /// gained those entries.
    fn spans_of(journals: Vec<(u8, Vec<JournalEntry>)>) -> JournalSpans {
        let list: Vec<_> = journals
            .iter()
            .map(|(id, _)| (journal(*id), kept_at_three()))
            .collect();
        let marks = HeadMarks::new(NonEmpty::new(list).expect("a journal")).expect("each once");
        let now = JournalsNow::new(vec![]).expect("none listed");
        marks.since(&now, |question| {
            let added = journals
                .iter()
                .find(|(id, _)| &journal(*id) == question.journal())
                .map(|(_, entries)| entries.clone())
                .unwrap_or_default();
            let mut read = vec![newest()];
            read.extend(added);
            Tail::Entries(read)
        })
    }

    /// The spans of one journal that gained `entries`.
    fn one_journal(entries: Vec<JournalEntry>) -> CallSpan {
        CallSpan::Journals(spans_of(vec![(1, entries)]))
    }

    /// What the repository answered for the first 7 characters of commit `byte`:
    /// that commit.
    fn answered(byte: u8) -> Printed {
        let asked = short_of(&object(byte), 7);
        let candidates = vec![Candidate::Commit(commit(byte))];
        Printed::Answered(HashLookup::new(asked, candidates).expect("a prefix"))
    }

    /// A commit whose name begins with `asked` and goes on with `fill`: two of
    /// them are different commits that one short hash names.
    fn sharing(asked: &ShortHash, fill: char) -> CommitHash {
        let rest = fill.to_string().repeat(40 - asked.as_str().len());
        let text = format!("{}{rest}", asked.as_str());
        let object = ObjectHash::try_from(text.as_str()).expect("a valid object hash");
        CommitHash::from_object(object)
    }

    fn identified(end: CallEnd, span: CallSpan) -> SightingContent {
        let call = SightedCall::Identified {
            id: tool("toolu_1"),
            end,
            span,
        };
        SightingContent::new(run("s1"), call)
    }

    fn unidentified(end: CallEnd) -> SightingContent {
        SightingContent::new(run("s1"), SightedCall::Unidentified { end })
    }

    fn succeeded(printed: Vec<Printed>) -> CallEnd {
        CallEnd::Succeeded(printed)
    }

    #[test]
    fn only_an_entry_that_adds_a_commit_is_held() {
        let cases = [
            (
                "amend",
                amended(1, 2),
                vec![placed(journal(1), place(4), amended(1, 2))],
            ),
            (
                "other",
                made(Some(2), 3),
                vec![placed(journal(1), place(4), made(Some(2), 3))],
            ),
            ("moved", checked_out(Some(2), 3), vec![]),
        ];
        assert_eq!(cases.len(), 3);
        for (name, entry, expected) in cases {
            let content = identified(succeeded(vec![]), one_journal(vec![entry]));
            assert_eq!(content.held_entries(), expected, "{name}");
        }
    }

    #[test]
    fn a_sighting_that_read_no_journal_holds_no_entry() {
        let end = || succeeded(vec![answered(2)]);
        let cases = [
            ("no id of the call", unidentified(end())),
            ("no mark", identified(end(), CallSpan::NoMark)),
            (
                "a mark of another repository",
                identified(end(), CallSpan::MarkElsewhere),
            ),
            (
                "a repository that was not read",
                identified(end(), CallSpan::RepositoryUnread),
            ),
        ];
        assert_eq!(cases.len(), 4);
        for (name, content) in cases {
            assert!(content.held_entries().is_empty(), "{name}");
        }
    }

    #[test]
    fn a_commit_has_the_evidence_its_end_its_name_and_its_entries_give() {
        let added = || one_journal(vec![made(Some(2), 3)]);
        let nothing = || one_journal(vec![]);
        let held = || vec![placed(journal(1), place(4), made(Some(2), 3))];
        let named = || succeeded(vec![answered(3)]);
        let unnamed = || succeeded(vec![]);
        let held_of = |evidence: &Evidence| evidence.held().to_vec();

        // Row 1: succeeded, named, added.
        let claims = identified(named(), added()).claims();
        let evidence = claims.commits().get(&commit(3)).expect("claimed");
        assert!(matches!(evidence, Evidence::NamedAndAdded(_)));
        assert_eq!(held_of(evidence), held());

        // Row 2: succeeded, named, not added.
        let claims = identified(named(), nothing()).claims();
        assert_eq!(claims.commits().get(&commit(3)), Some(&Evidence::NamedOnly));

        // Row 3: succeeded, not named, added.
        let claims = identified(unnamed(), added()).claims();
        let evidence = claims.commits().get(&commit(3)).expect("claimed");
        assert!(matches!(evidence, Evidence::AddedOnly(_)));
        assert_eq!(held_of(evidence), held());

        // Row 4: succeeded, not named, not added: not claimed.
        let claims = identified(unnamed(), nothing()).claims();
        assert!(claims.commits().is_empty());

        // Row 5: failed, added.
        let claims = identified(CallEnd::Failed, added()).claims();
        let evidence = claims.commits().get(&commit(3)).expect("claimed");
        assert!(matches!(evidence, Evidence::AddedInFailedCall(_)));
        assert_eq!(held_of(evidence), held());

        // Row 6: failed, not added: not claimed.
        let claims = identified(CallEnd::Failed, nothing()).claims();
        assert!(claims.commits().is_empty());
    }

    #[test]
    fn a_printed_short_hash_that_names_no_commit_is_a_claim_of_its_own() {
        let asked = short_of(&object(5), 7);
        let lookup = |candidates: Vec<Candidate>| {
            Printed::Answered(HashLookup::new(asked.clone(), candidates).expect("a prefix"))
        };
        let unresolved = |why: UnresolvedReason| ShortClaim::Unresolved {
            short: asked.clone(),
            why,
        };
        let unreadable = short_of(&object(6), 7);

        let cases = [
            (lookup(vec![]), unresolved(UnresolvedReason::NotFound)),
            (
                lookup(vec![
                    Candidate::Commit(sharing(&asked, '1')),
                    Candidate::Commit(sharing(&asked, '2')),
                ]),
                unresolved(UnresolvedReason::Several {
                    first: sharing(&asked, '1').as_object().clone(),
                    rest: NonEmpty::with_head(sharing(&asked, '2').as_object().clone(), vec![]),
                }),
            ),
            (
                lookup(vec![Candidate::Other(object(5))]),
                unresolved(UnresolvedReason::NotACommit(object(5))),
            ),
            (
                Printed::Unanswered(unreadable.clone()),
                ShortClaim::Unanswered(unreadable.clone()),
            ),
        ];
        assert_eq!(cases.len(), 4);
        for (printed, expected) in cases {
            let claims = unidentified(succeeded(vec![printed])).claims();
            assert_eq!(claims.shorts(), &[expected]);
            assert!(claims.commits().is_empty());
        }

        // The same commit named twice is one claim.
        let claims = unidentified(succeeded(vec![answered(5), answered(5)])).claims();
        assert_eq!(claims.commits().len(), 1);
        assert!(claims.shorts().is_empty());
    }

    #[test]
    fn a_short_hash_printed_twice_is_one_claim_the_first_printed() {
        let asked = short_of(&object(5), 7);
        let none = HashLookup::new(asked.clone(), vec![]).expect("a prefix");

        let twice = vec![Printed::Answered(none.clone()), Printed::Answered(none)];
        let claims = unidentified(succeeded(twice)).claims();
        assert_eq!(claims.shorts().len(), 1);

        let first_then_unreadable = vec![
            Printed::Answered(HashLookup::new(asked.clone(), vec![]).expect("a prefix")),
            Printed::Unanswered(asked.clone()),
        ];
        let claims = unidentified(succeeded(first_then_unreadable)).claims();
        let expected = ShortClaim::Unresolved {
            short: asked,
            why: UnresolvedReason::NotFound,
        };
        assert_eq!(claims.shorts(), &[expected]);
    }

    #[test]
    fn the_entries_of_one_commit_are_put_together_and_a_move_is_left_out() {
        // One commit added in two journals: both entries are held, in the order of
        // the journals, and with the name they make one evidence.
        let span = CallSpan::Journals(spans_of(vec![
            (2, vec![made(Some(2), 3)]),
            (1, vec![made(Some(2), 3)]),
        ]));
        let claims = identified(succeeded(vec![answered(3)]), span).claims();
        let evidence = claims.commits().get(&commit(3)).expect("claimed");
        let expected = vec![
            placed(journal(1), place(4), made(Some(2), 3)),
            placed(journal(2), place(4), made(Some(2), 3)),
        ];
        assert!(matches!(evidence, Evidence::NamedAndAdded(_)));
        assert_eq!(evidence.held(), expected.as_slice());
        assert_eq!(claims.commits().len(), 1);

        // An entry that moved HEAD to the commit and one that made it: only the
        // one that made it is held.
        let span = one_journal(vec![checked_out(Some(2), 3), made(Some(2), 3)]);
        let claims = identified(succeeded(vec![]), span).claims();
        let evidence = claims.commits().get(&commit(3)).expect("claimed");
        let expected = vec![placed(journal(1), place(5), made(Some(2), 3))];
        assert_eq!(evidence.held(), expected.as_slice());
    }

    #[test]
    fn a_sighting_without_the_id_of_its_call_names_an_estimate() {
        let claims = unidentified(succeeded(vec![answered(3)])).claims();
        let evidence = claims.commits().get(&commit(3)).expect("claimed");
        assert_eq!(evidence, &Evidence::NamedOnly);
        assert_eq!(evidence.strength(), Strength::Estimate);
    }

    #[test]
    fn two_contents_differ_in_the_fields_that_differ() {
        let base = || identified(succeeded(vec![answered(3)]), CallSpan::NoMark);
        let other_id = SightingContent::new(
            run("s1"),
            SightedCall::Identified {
                id: tool("toolu_2"),
                end: succeeded(vec![answered(3)]),
                span: CallSpan::NoMark,
            },
        );
        let other_end = identified(succeeded(vec![answered(4)]), CallSpan::NoMark);
        let other_span = identified(succeeded(vec![answered(3)]), one_journal(vec![]));
        let other_run = SightingContent::new(run("s2"), base().call().clone());
        let both = identified(CallEnd::Failed, one_journal(vec![]));

        use SightingField::{Call, End, Run, Span};
        let cases = [
            (base(), Comparison::Same),
            (other_run, differs(vec![Run])),
            (other_id, differs(vec![Call])),
            (other_end, differs(vec![End])),
            (other_span, differs(vec![Span])),
            (both, differs(vec![End, Span])),
        ];
        assert_eq!(cases.len(), 6);
        for (index, (content, expected)) in cases.into_iter().enumerate() {
            assert_eq!(base().compare(&content), expected, "case {index}");
        }
    }

    fn differs(fields: Vec<SightingField>) -> Comparison<SightingField> {
        Comparison::of(BTreeSet::from_iter(fields))
    }

    #[test]
    fn two_contents_differ_in_every_field_in_the_order_declared() {
        let base = identified(succeeded(vec![answered(3)]), CallSpan::NoMark);
        let every = SightingContent::new(
            run("s2"),
            SightedCall::Identified {
                id: tool("toolu_2"),
                end: CallEnd::Failed,
                span: one_journal(vec![]),
            },
        );

        let Comparison::Differs(fields) = base.compare(&every) else {
            panic!("the contents differ");
        };
        assert_eq!(
            fields.as_slice(),
            &[
                SightingField::Run,
                SightingField::Call,
                SightingField::End,
                SightingField::Span
            ]
        );
    }

    #[test]
    fn the_time_a_sighting_was_seen_is_not_in_what_is_compared() {
        let content = || identified(succeeded(vec![answered(3)]), CallSpan::NoMark);
        let first = CommitSighting::new(at(1), content());
        let later = CommitSighting::new(at(2), content());
        assert_ne!(first.seen_at(), later.seen_at());
        assert_eq!(first.content(), later.content());
        assert_eq!(first.content().compare(later.content()), Comparison::Same);
    }

    #[test]
    fn a_sighting_is_named_by_its_key_or_by_its_run_and_its_time() {
        let with_id = CommitSighting::new(at(7), identified(succeeded(vec![]), CallSpan::NoMark));
        let key = CallKey::new(session("s1"), tool("toolu_1"));
        assert_eq!(with_id.name(), SightingName::Identified(key));

        let without = CommitSighting::new(at(7), unidentified(succeeded(vec![])));
        let expected = SightingName::Unidentified {
            run: run("s1"),
            seen_at: at(7),
        };
        assert_eq!(without.name(), expected);
    }

    #[test]
    fn the_session_of_a_name_is_the_session_of_the_key_or_of_the_run() {
        let with_id = CommitSighting::new(at(7), identified(succeeded(vec![]), CallSpan::NoMark));
        let without = CommitSighting::new(at(7), unidentified(succeeded(vec![])));
        assert_eq!(with_id.name().session(), &session("s1"));
        assert_eq!(without.name().session(), &session("s1"));
        let other = SightingName::Unidentified {
            run: run("s2"),
            seen_at: at(7),
        };
        assert_eq!(other.session(), &session("s2"));
    }

    fn head_mark(session_text: &str, journals: Vec<(u8, JournalMark)>) -> HeadMark {
        let list: Vec<_> = journals
            .into_iter()
            .map(|(id, mark)| (journal(id), mark))
            .collect();
        let marks = HeadMarks::new(NonEmpty::new(list).expect("a journal")).expect("each once");
        HeadMark::new(CallKey::new(session(session_text), tool("toolu_1")), marks)
    }

    fn off() -> JournalMark {
        JournalMark::NoPosition(NoPositionAtMark::Off)
    }

    fn marks_differ(fields: Vec<MarkField>) -> Comparison<MarkField> {
        Comparison::of(BTreeSet::from_iter(fields))
    }

    #[test]
    fn two_marks_differ_in_the_key_and_in_each_journal_marked_otherwise() {
        let base = || head_mark("s1", vec![(1, off()), (2, kept_at_three())]);
        let other_key = head_mark("s2", vec![(1, off()), (2, kept_at_three())]);
        let other_mark = head_mark("s1", vec![(1, off()), (2, off())]);
        let other_set = head_mark("s1", vec![(1, off())]);
        let everything = head_mark("s2", vec![(1, kept_at_three()), (3, off())]);

        use MarkField::{Journal, Key};
        let cases = [
            (base(), Comparison::Same),
            (other_key, marks_differ(vec![Key])),
            (other_mark, marks_differ(vec![Journal(journal(2))])),
            (other_set, marks_differ(vec![Journal(journal(2))])),
            (
                everything,
                marks_differ(vec![
                    Key,
                    Journal(journal(1)),
                    Journal(journal(2)),
                    Journal(journal(3)),
                ]),
            ),
        ];
        assert_eq!(cases.len(), 5);
        for (index, (mark, expected)) in cases.into_iter().enumerate() {
            assert_eq!(base().compare(&mark), expected, "case {index}");
        }

        // The equality above is to a value written in the order given; the order
        // itself is pinned by a literal slice.
        let everything = head_mark("s2", vec![(1, kept_at_three()), (3, off())]);
        let Comparison::Differs(fields) = base().compare(&everything) else {
            panic!("the marks differ");
        };
        assert_eq!(
            fields.as_slice(),
            &[
                Key,
                Journal(journal(1)),
                Journal(journal(2)),
                Journal(journal(3))
            ]
        );
    }

    #[test]
    fn a_sighting_says_whether_it_read_the_journals() {
        let spans = spans_of(vec![(1, vec![made(Some(2), 3)])]);
        let with_journals = identified(succeeded(vec![]), CallSpan::Journals(spans.clone()));
        let no_mark = identified(succeeded(vec![]), CallSpan::NoMark);
        let elsewhere = identified(succeeded(vec![]), CallSpan::MarkElsewhere);
        let unread = identified(succeeded(vec![]), CallSpan::RepositoryUnread);
        let no_id = unidentified(succeeded(vec![]));
        let cases = [
            (no_id, JournalsRead::NoCallId),
            (no_mark, JournalsRead::NoMark),
            (elsewhere, JournalsRead::MarkElsewhere),
            (unread, JournalsRead::RepositoryUnread),
            (with_journals, JournalsRead::Read(&spans)),
        ];
        assert_eq!(cases.len(), 5);
        for (index, (content, expected)) in cases.iter().enumerate() {
            assert_eq!(&content.journals(), expected, "case {index}");
        }
    }

    /// A call that succeeded and named nothing, with this span.
    fn quiet(span: CallSpan) -> SightingContent {
        identified(succeeded(vec![]), span)
    }

    /// The span of a call whose only journal, journal 1, had `mark` and was
    /// answered `answer` when it was asked.
    fn journal_that(mark: JournalMark, answer: Tail) -> CallSpan {
        CallSpan::Journals(spans_from(vec![(1, mark)], vec![], vec![(1, answer)]))
    }

    /// The span of a call whose journal 1 was read and added nothing, beside
    /// journal 2, which had no mark and is found in `state`.
    fn beside_unmarked(state: NowState) -> CallSpan {
        CallSpan::Journals(spans_from(
            vec![(1, kept_at_three())],
            vec![(2, state)],
            vec![(1, gained(vec![]))],
        ))
    }

    #[test]
    fn a_call_is_kept_for_what_its_output_named_or_what_was_added() {
        let nothing = || one_journal(vec![]);
        let unanswered = Printed::Unanswered(short_of(&object(5), 7));
        let cases = [
            (
                "nothing named, added or untold",
                quiet(nothing()),
                Keeping::Empty,
            ),
            (
                "an answered short hash",
                identified(succeeded(vec![answered(3)]), nothing()),
                Keeping::Keep,
            ),
            (
                "an unanswered short hash",
                identified(succeeded(vec![unanswered.clone()]), nothing()),
                Keeping::Keep,
            ),
            (
                "failed, an entry added",
                identified(CallEnd::Failed, one_journal(vec![made(Some(2), 3)])),
                Keeping::Keep,
            ),
            (
                "failed, nothing added",
                identified(CallEnd::Failed, nothing()),
                Keeping::Empty,
            ),
            (
                "succeeded, an entry added",
                quiet(one_journal(vec![made(Some(2), 3)])),
                Keeping::Keep,
            ),
            (
                "succeeded, only a move of HEAD added",
                quiet(one_journal(vec![checked_out(Some(2), 3)])),
                Keeping::Keep,
            ),
            (
                "no id of the call, a short hash printed",
                unidentified(succeeded(vec![unanswered])),
                Keeping::Keep,
            ),
            (
                "no id of the call, nothing printed",
                unidentified(succeeded(vec![])),
                Keeping::Empty,
            ),
            (
                "no id of the call, failed",
                unidentified(CallEnd::Failed),
                Keeping::Empty,
            ),
        ];
        assert_eq!(cases.len(), 10);
        for (name, content, expected) in cases {
            assert_eq!(content.keeping(), expected, "{name}");
        }
    }

    #[test]
    fn a_call_that_leaves_something_that_could_hide_a_commit_untold_is_kept() {
        let kept = kept_at_three;
        let unreadable_mark = JournalMark::NoPosition(NoPositionAtMark::Unreadable);
        let among_read = CallSpan::Journals(spans_from(
            vec![(1, kept()), (2, kept())],
            vec![],
            vec![(1, gained(vec![])), (2, Tail::Unreadable)],
        ));
        let cases = [
            ("no mark", CallSpan::NoMark),
            ("a mark of another repository", CallSpan::MarkElsewhere),
            ("a repository not read", CallSpan::RepositoryUnread),
            (
                "a position lost: the journal ends before it",
                journal_that(kept(), Tail::Entries(vec![])),
            ),
            (
                "a position lost: the entry there differs",
                journal_that(kept(), Tail::Entries(vec![made(Some(5), 6)])),
            ),
            ("a worktree gone", journal_that(kept(), Tail::WorktreeGone)),
            ("a journal now off", journal_that(kept(), Tail::Off)),
            (
                "a journal unreadable now",
                journal_that(kept(), Tail::Unreadable),
            ),
            (
                "a journal whose mark could not be read",
                journal_that(unreadable_mark, Tail::Unreadable),
            ),
            (
                "a journal with no mark, whose state could not be told",
                beside_unmarked(NowState::Unreadable),
            ),
            ("one journal among others that were read", among_read),
        ];
        assert_eq!(cases.len(), 11);
        for (name, span) in cases {
            assert_eq!(quiet(span).keeping(), Keeping::Keep, "{name}");
        }
    }

    #[test]
    fn a_call_whose_journals_gave_no_span_in_a_state_with_nothing_to_count_is_empty() {
        let mark = JournalMark::NoPosition;
        let all = CallSpan::Journals(spans_from(
            vec![
                (1, mark(NoPositionAtMark::Off)),
                (2, mark(NoPositionAtMark::NoEntries)),
                (3, kept_at_three()),
            ],
            vec![(4, NowState::On)],
            vec![(3, gained(vec![]))],
        ));
        let cases = [
            (
                "a journal turned off at the mark",
                journal_that(mark(NoPositionAtMark::Off), Tail::Off),
            ),
            (
                "a journal with no entry at the mark",
                journal_that(mark(NoPositionAtMark::NoEntries), Tail::Off),
            ),
            (
                "a journal with no mark, found on",
                beside_unmarked(NowState::On),
            ),
            ("all of them, and a journal read", all),
        ];
        assert_eq!(cases.len(), 4);
        for (name, span) in cases {
            assert_eq!(quiet(span).keeping(), Keeping::Empty, "{name}");
        }
    }

    #[test]
    fn a_sighting_is_identified_by_its_call_or_by_its_content() {
        let with_id = identified(succeeded(vec![]), CallSpan::NoMark);
        let key = CallKey::new(session("s1"), tool("toolu_1"));
        assert_eq!(with_id.identity(), SightingIdentity::ByCall(key));

        let without = unidentified(succeeded(vec![answered(3)]));
        assert_eq!(without.identity(), SightingIdentity::ByContent(&without));

        // Without the id, different content is a different identity.
        let other = unidentified(succeeded(vec![answered(4)]));
        assert_ne!(without.identity(), other.identity());

        // The time seen is outside the content: two sightings that differ in it
        // only have one identity.
        let first = CommitSighting::new(at(1), unidentified(succeeded(vec![answered(3)])));
        let later = CommitSighting::new(at(2), unidentified(succeeded(vec![answered(3)])));
        assert_eq!(first.content().identity(), later.content().identity());
    }
}
